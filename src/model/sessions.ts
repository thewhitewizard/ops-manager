import type { TmuxWindow } from "../ipc";
import type { Health } from "./containers";

export interface SessionGroup {
  id: number;
  name: string;
  windows: TmuxWindow[];
}

const SHELLS = new Set(["ash", "bash", "dash", "fish", "ksh", "sh", "zsh"]);
const KINDS: Record<string, string> = {
  conversation: "Claude conversation",
  server: "Claude Remote Control",
};

/** Groups windows by session, sorted by name, keeping the order tmux gives them. */
export function groupWindows(windows: TmuxWindow[]): SessionGroup[] {
  const groups = new Map<number, SessionGroup>();
  for (const window of windows) {
    const group = groups.get(window.session);
    if (group) group.windows.push(window);
    else
      groups.set(window.session, {
        id: window.session,
        name: window.sessionName,
        windows: [window],
      });
  }
  return [...groups.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** A window running something stands out from a shell waiting at its prompt. */
export function healthOf(window: TmuxWindow): Health {
  if (window.dead) return "bad";
  return isIdle(window) ? "off" : "good";
}

/** The shell that keeps a server running is not waiting for anyone. */
function isIdle(window: TmuxWindow): boolean {
  return window.kind !== "server" && SHELLS.has(window.command);
}

export function describeWindow(window: TmuxWindow): string {
  // Claude leaves a shell behind when a conversation ends.
  const kind = isIdle(window) ? undefined : KINDS[window.kind];
  const program = window.dead ? "Ended" : (kind ?? programName(window.command));
  return `${program} · ${shortFolder(window.folder)}`;
}

/** Claude Code names its process after its version. */
function programName(command: string): string {
  return /^\d+\.\d+\.\d+$/.test(command) ? "claude" : command;
}

export function shortFolder(folder: string): string {
  return folder.replace(/^(\/home\/[^/]+|\/root)(?=\/|$)/, "~");
}

/** tmux names a window after its program by default: the session then says more. */
export function titleOf(window: TmuxWindow): string {
  return window.name === window.command ? window.sessionName : window.name;
}
