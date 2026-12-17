import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { Terminal } from "@xterm/xterm";
import {
  acknowledgeOutput,
  closeShell,
  openShell,
  resizeShell,
  toCommandError,
  writeShell,
  type CommandError,
  type Exit,
  type Program,
} from "../ipc";
import type { Scheme } from "../state/theme";
import { FONT_FAMILY, SEARCH_COLOURS, THEMES } from "./theme";

/** Rendered output is reported in steps of this size, not byte by byte. */
const ACKNOWLEDGE_STEP = 128 * 1024;
const SCROLLBACK_LINES = 10_000;
const RESIZE_DELAY_MS = 60;
const SCROLLBAR_WIDTH = 8;
/** Without a better sign, a shell silent for this long waits for input. */
const QUIET_MS = 400;
const CLEAR_LINE = "\x15";
/**
 * Escape, which clears the line in PowerShell, written as Windows describes
 * keys: on its own it would be read as the start of a sequence.
 */
const WINDOWS_CLEAR_LINE = "\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_";

export interface SessionEvents {
  connected(shell: number): void;
  exited(exit: Exit): void;
  failed(error: CommandError): void;
  /** Some text is now selected, or no longer is. */
  selected(some: boolean): void;
  /** Enter was pressed. */
  submitted(): void;
  /** The user wants to ask about what is selected. */
  asked(): void;
}

/** One terminal on screen and the shell behind it. */
export class TerminalSession {
  private readonly terminal: Terminal;
  private readonly fitter = new FitAddon();
  private readonly search = new SearchAddon();
  private webgl: WebglAddon | null = null;
  private shell: number | null = null;
  /**
   * Input not sent yet. It also holds what is produced before the shell's
   * identifier is known: some programs query the terminal as soon as they
   * start and hang without its answer.
   */
  private input = "";
  private sending = false;
  private accepting = false;
  /** Distinguishes the current connection from those it replaced. */
  private attempt = 0;
  private unreported = 0;
  private resizeTimer = 0;
  /** Scripts waiting for the shell to show its prompt. */
  private scripts: string[] = [];
  private prompted = false;
  private quietTimer = 0;

  constructor(
    private readonly alias: string,
    private readonly program: Program,
    private readonly events: SessionEvents,
    fontSize: number,
    private theme: Scheme,
    /** Set when the program runs on this computer, under Windows. */
    private readonly windowsBuild: number | null = null,
  ) {
    this.terminal = new Terminal({
      allowProposedApi: true,
      cursorBlink: true,
      cursorInactiveStyle: "outline",
      fontFamily: FONT_FAMILY,
      fontSize,
      lineHeight: 1.2,
      minimumContrastRatio: 4.5,
      overviewRuler: { width: SCROLLBAR_WIDTH },
      scrollback: SCROLLBACK_LINES,
      theme: THEMES[theme],
      windowsPty: windowsBuild ? { backend: "conpty", buildNumber: windowsBuild } : undefined,
    });
    this.terminal.loadAddon(this.fitter);
    this.terminal.loadAddon(this.search);
    this.terminal.loadAddon(new Unicode11Addon());
    this.terminal.loadAddon(
      new WebLinksAddon((event, url) => {
        if (event.ctrlKey || event.metaKey) void openUrl(url);
      }),
    );
    this.terminal.unicode.activeVersion = "11";
    this.terminal.attachCustomKeyEventHandler((event) => this.handleKey(event));
    this.terminal.onData((data) => {
      if (!this.accepting) return;
      this.input += data;
      if (data.includes("\r")) this.events.submitted();
      void this.sendInput();
    });
    this.terminal.onWriteParsed(() => this.watchForPrompt());
    this.terminal.onSelectionChange(() => this.reportSelection());
    this.terminal.onResize(() => this.scheduleResize());
  }

  mount(element: HTMLElement) {
    this.terminal.open(element);
    // xterm says nothing when the text selected is the same as the last time.
    element.addEventListener("mouseup", () => this.reportSelection());
    this.show();
  }

  /** Fits the terminal to its element and makes sure it is drawn by the GPU. */
  show() {
    this.fit();
    if (this.webgl) return;
    try {
      const webgl = new WebglAddon();
      // Browsers cap the number of contexts and reclaim the oldest; xterm then
      // falls back to the DOM until this terminal is shown again.
      webgl.onContextLoss(() => {
        webgl.dispose();
        this.webgl = null;
      });
      this.terminal.loadAddon(webgl);
      this.webgl = webgl;
    } catch {
      this.webgl = null;
    }
  }

  fit() {
    const element = this.terminal.element?.parentElement;
    if (element && element.clientWidth > 0 && element.clientHeight > 0) this.fitter.fit();
  }

  focus() {
    this.terminal.focus();
  }

  setFontSize(size: number) {
    this.terminal.options.fontSize = size;
    this.fit();
  }

  setTheme(theme: Scheme) {
    this.theme = theme;
    this.terminal.options.theme = THEMES[theme];
  }

  async connect() {
    this.detach();
    const attempt = ++this.attempt;
    const isCurrent = () => attempt === this.attempt;
    this.accepting = true;
    this.prompted = false;
    const { cols, rows } = this.terminal;
    try {
      const shell = await openShell(
        this.alias,
        this.program,
        { cols, rows },
        {
          output: (bytes) => {
            if (isCurrent()) this.print(bytes);
          },
          exit: (exit) => {
            if (!isCurrent()) return;
            this.accepting = false;
            // Writes are queued: wait for the last output to be on screen.
            this.terminal.write("", () => {
              if (isCurrent()) this.events.exited(exit);
            });
          },
        },
      );
      if (!isCurrent()) {
        void closeShell(shell);
        return;
      }
      this.shell = shell;
      void this.sendInput();
      this.sendSize();
      // A short program may already be over.
      if (this.accepting) this.events.connected(shell);
    } catch (error) {
      if (!isCurrent()) return;
      this.accepting = false;
      this.events.failed(toCommandError(error));
    }
  }

  /** Starts over on a clean line, keeping what is already on screen. */
  reconnect() {
    // Full-screen programs may have left the terminal in a special mode. Leaving
    // the alternate screen from the normal one would move the cursor.
    if (this.terminal.buffer.active.type === "alternate") this.terminal.write("\x1b[?1049l");
    this.terminal.write("\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?2004l\x1b[?25h\x1b[0m\r\n");
    return this.connect();
  }

  /**
   * Types a script at the prompt. Returns `false` when a full-screen program
   * is in the way.
   */
  run(script: string): boolean {
    if (this.terminal.buffer.active.type === "alternate") return false;
    this.scripts.push(script);
    if (this.prompted) this.typeScripts();
    return true;
  }

  private watchForPrompt() {
    if (this.prompted) return;
    clearTimeout(this.quietTimer);
    // Recent shells turn this mode on each time they show their prompt.
    if (this.terminal.modes.bracketedPasteMode) this.typeScripts();
    else this.quietTimer = window.setTimeout(() => this.typeScripts(), QUIET_MS);
  }

  private typeScripts() {
    this.prompted = true;
    for (const script of this.scripts.splice(0)) {
      this.terminal.input(this.windowsBuild ? WINDOWS_CLEAR_LINE : CLEAR_LINE);
      this.terminal.paste(script);
      this.terminal.input("\r");
    }
    this.terminal.scrollToBottom();
  }

  find(text: string, direction: "next" | "previous" = "next", incremental = false) {
    const options = { decorations: SEARCH_COLOURS[this.theme], incremental };
    if (direction === "next") this.search.findNext(text, options);
    else this.search.findPrevious(text, options);
  }

  endSearch() {
    this.search.clearDecorations();
    this.terminal.clearSelection();
    this.focus();
  }

  private reportSelection() {
    this.events.selected(this.terminal.hasSelection());
  }

  /** Hands over the selected text, which is then no longer selected. */
  takeSelection(): string {
    const selection = this.terminal.getSelection();
    this.terminal.clearSelection();
    return selection;
  }

  /** Right click: copies the selection, or pastes when there is none. */
  async copyOrPaste() {
    if (!this.copySelection()) await this.paste();
  }

  dispose() {
    this.detach();
    this.attempt++;
    this.terminal.dispose();
  }

  private detach() {
    clearTimeout(this.resizeTimer);
    if (this.shell !== null) void closeShell(this.shell);
    this.shell = null;
    this.accepting = false;
    this.input = "";
    clearTimeout(this.quietTimer);
    this.unreported = 0;
  }

  /** Sends input one request at a time, so that keys arrive in order. */
  private async sendInput() {
    if (this.sending) return;
    this.sending = true;
    while (this.shell !== null && this.input) {
      const data = this.input;
      this.input = "";
      await writeShell(this.shell, data);
    }
    this.sending = false;
  }

  private print(bytes: Uint8Array) {
    const attempt = this.attempt;
    this.terminal.write(bytes, () => {
      if (attempt !== this.attempt) return;
      this.unreported += bytes.length;
      if (this.unreported >= ACKNOWLEDGE_STEP && this.shell !== null) {
        void acknowledgeOutput(this.shell, this.unreported);
        this.unreported = 0;
      }
    });
  }

  private scheduleResize() {
    clearTimeout(this.resizeTimer);
    this.resizeTimer = window.setTimeout(() => this.sendSize(), RESIZE_DELAY_MS);
  }

  private sendSize() {
    const { cols, rows } = this.terminal;
    if (this.shell !== null) void resizeShell(this.shell, { cols, rows });
  }

  private copySelection(): boolean {
    const selection = this.terminal.getSelection();
    if (!selection) return false;
    void writeText(selection);
    this.terminal.clearSelection();
    return true;
  }

  private async paste() {
    // Rejects when the clipboard holds something other than text.
    const text = await readText().catch(() => "");
    if (text) this.terminal.paste(text);
  }

  /** Returns false for the keys xterm must leave alone. */
  private handleKey(event: KeyboardEvent): boolean {
    if (event.type !== "keydown" || event.altKey) return true;
    const key = event.key.toLowerCase();
    const command = event.metaKey || (event.ctrlKey && event.shiftKey);
    const plainControl = event.ctrlKey && !event.shiftKey && !event.metaKey;
    if (key === "c" && (command || (plainControl && this.terminal.hasSelection()))) {
      this.copySelection();
    } else if (key === "v" && (command || plainControl)) {
      void this.paste();
    } else if (key === "l" && command) {
      this.events.asked();
    } else {
      return true;
    }
    event.preventDefault();
    return false;
  }
}
