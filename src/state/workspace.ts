import { computed, reactive } from "vue";
import { THIS_COMPUTER, type Container, type Database, type Program, type WindowRef } from "../ipc";
import {
  neighbour,
  panesOf,
  removePane,
  resizeSplit,
  single,
  splitPane,
  type Axis,
  type Direction,
  type Layout,
} from "../model/layout";
import { baseName } from "../model/files";

/** A file shown in a pane, instead of a program. */
export interface FileContent {
  type: "file";
  path: string;
}

/** A command to run on several hosts. */
export interface BroadcastContent {
  type: "broadcast";
  /** What to start from. */
  script: string;
}

/** SQL to run on a saved database. */
export interface QueryContent {
  type: "query";
  database: number;
  /** What the editor starts with. */
  sql: string;
  /** Whether to run it at once. */
  run: boolean;
}

export type PaneStatus = "connecting" | "open" | "ended";

export interface Pane {
  id: number;
  /** Empty for a broadcast, which is about no host in particular. */
  alias: string;
  content: Program | FileContent | BroadcastContent | QueryContent;
  /** Name of the container, the tmux window or the file, host name otherwise. */
  title: string;
  status: PaneStatus;
  /** Scripts to type in the shell as soon as it is ready. */
  scripts: string[];
  /** Identifies the running shell. */
  shell: number | null;
  /** How many times Enter was pressed in it. */
  commands: number;
}

export interface Tab {
  id: number;
  layout: Layout;
  activePane: number;
  /** Background of its name, to tell it apart. */
  colour?: string;
}

/** Where a new terminal goes. */
export type Placement = "tab" | Axis;

/** Where a command runs: in the active shell, or in a new one. */
export type Target = "here" | Placement;

const state = reactive({
  tabs: [] as Tab[],
  panes: new Map<number, Pane>(),
  activeTab: null as number | null,
});

let lastId = 0;
const nextId = () => ++lastId;

export const tabs = computed(() => state.tabs);
export const panes = computed(() => [...state.panes.values()]);
export const activeTab = computed(() => state.tabs.find((tab) => tab.id === state.activeTab));
export const activePane = computed(() => {
  const tab = activeTab.value;
  return tab && state.panes.get(tab.activePane);
});

/** Whether a pane shows a program, which keeps its connection open. */
export function isTerminal({ content }: Pane): boolean {
  return content.type !== "file" && content.type !== "broadcast" && content.type !== "query";
}

/** The host of the active pane, or nothing when it is on this computer. */
export const activeHost = computed(() => {
  const alias = activePane.value?.alias;
  return alias === THIS_COMPUTER ? undefined : alias || undefined;
});

/** State of the connection of the active pane. */
export const activeStatus = computed<PaneStatus | undefined>(() => {
  const pane = activePane.value;
  if (!pane || isTerminal(pane)) return pane?.status;
  const connected = panes.value.some(
    (other) => other.alias === pane.alias && isTerminal(other) && other.status === "open",
  );
  return connected ? "open" : "ended";
});

export function paneOf(id: number): Pane | undefined {
  return state.panes.get(id);
}

export function openHost(alias: string, placement: Placement = "tab") {
  open({ alias, title: alias, content: { type: "loginShell" } }, placement);
}

export function openContainer(
  alias: string,
  container: Container,
  type: "containerLogs" | "containerShell",
  placement: Placement = "tab",
) {
  const content: Program = { type, container: container.id };
  open({ alias, title: container.name, content }, placement);
}

/** Opens a tmux window, or goes back to the terminal already showing it. */
export function openWindow(alias: string, at: WindowRef, title: string, placement?: Placement) {
  const { session, window } = at;
  const shown = panes.value.find(
    ({ alias: host, content, status }) =>
      host === alias &&
      content.type === "tmuxWindow" &&
      content.window === window &&
      status !== "ended",
  );
  if (shown && !placement) goTo(shown);
  else open({ alias, title, content: { type: "tmuxWindow", session, window } }, placement ?? "tab");
}

/** Shows a file, or goes back to the pane already showing it. */
export function openFile(alias: string, path: string, placement?: Placement) {
  const shown = panes.value.find(
    ({ alias: host, content }) =>
      host === alias && content.type === "file" && content.path === path,
  );
  if (shown && !placement) goTo(shown);
  else open({ alias, title: baseName(path), content: { type: "file", path } }, placement ?? "tab");
}

/** Opens a tab to query a database. */
export function openQuery(database: Database, sql = "", run = false, placement: Placement = "tab") {
  const content: QueryContent = { type: "query", database: database.id, sql, run };
  open({ alias: "", title: database.name, content }, placement);
}

/** Opens a tab to run a command on several hosts. */
export function openBroadcast(script = "") {
  open({ alias: "", title: "Broadcast", content: { type: "broadcast", script } }, "tab");
}

function goTo({ id }: Pane) {
  const tab = state.tabs.find(({ layout }) => panesOf(layout).includes(id))!;
  state.activeTab = tab.id;
  tab.activePane = id;
}

/** Types a script in the active shell, or in a new one. */
export function runScript(alias: string, script: string, target: Target) {
  const pane = activePane.value;
  if (target === "here" && pane?.alias === alias && acceptsScripts(pane)) {
    pane.scripts.push(script);
    return;
  }
  const placement = target === "here" ? (pane ? "column" : "tab") : target;
  open({ alias, title: alias, content: { type: "loginShell" } }, placement, [script]);
}

export function acceptsScripts(pane: Pane): boolean {
  return pane.content.type === "loginShell" && pane.status !== "ended";
}

/** Hands over the scripts waiting for a pane. */
export function takeScripts(pane: number): string[] {
  return state.panes.get(pane)?.scripts.splice(0) ?? [];
}

/** Opens another shell on the host of the active pane. */
export function duplicateActive(placement: Placement) {
  if (activePane.value?.alias) openHost(activePane.value.alias, placement);
}

function open(
  pane: Pick<Pane, "alias" | "title" | "content">,
  placement: Placement,
  scripts: string[] = [],
) {
  const id = nextId();
  state.panes.set(id, { ...pane, id, status: "connecting", scripts, shell: null, commands: 0 });
  const tab = activeTab.value;
  if (placement !== "tab" && tab) {
    tab.layout = splitPane(tab.layout, tab.activePane, placement, id, nextId());
    tab.activePane = id;
    return;
  }
  const added: Tab = { id: nextId(), layout: single(id), activePane: id };
  const position = state.tabs.findIndex((existing) => existing.id === state.activeTab);
  state.tabs.splice(position < 0 ? state.tabs.length : position + 1, 0, added);
  state.activeTab = added.id;
}

export function setStatus(pane: number, status: PaneStatus) {
  const target = state.panes.get(pane);
  if (target) target.status = status;
}

/** Makes a broadcast about one of its hosts, as the assistant is. */
export function setHost(pane: number, alias: string) {
  const target = state.panes.get(pane);
  if (target) target.alias = alias;
}

export function setShell(pane: number, shell: number | null) {
  const target = state.panes.get(pane);
  if (target) target.shell = shell;
}

/** Enter was pressed in a pane: its shell may be in another folder now. */
export function noticeCommand(pane: number) {
  const target = state.panes.get(pane);
  if (target) target.commands += 1;
}

export function activateTab(id: number) {
  state.activeTab = id;
}

export function activatePane(id: number) {
  const tab = activeTab.value;
  if (tab && panesOf(tab.layout).includes(id)) tab.activePane = id;
}

export function cycleTabs(step: 1 | -1) {
  const { tabs, activeTab } = state;
  if (tabs.length === 0) return;
  const index = tabs.findIndex((tab) => tab.id === activeTab);
  state.activeTab = tabs[(index + step + tabs.length) % tabs.length]!.id;
}

export function moveFocus(direction: Direction) {
  const tab = activeTab.value;
  const target = tab && neighbour(tab.layout, tab.activePane, direction);
  if (tab && target !== null && target !== undefined) tab.activePane = target;
}

export function colourTab(id: number, colour: string | undefined) {
  const tab = state.tabs.find((candidate) => candidate.id === id);
  if (tab) tab.colour = colour;
}

export function moveTab(id: number, position: number) {
  const from = state.tabs.findIndex((tab) => tab.id === id);
  if (from < 0 || from === position) return;
  const [tab] = state.tabs.splice(from, 1);
  state.tabs.splice(position, 0, tab!);
}

export function resize(tab: Tab, split: number, ratio: number) {
  tab.layout = resizeSplit(tab.layout, split, ratio);
}

export function closePane(id: number) {
  const tab = state.tabs.find((candidate) => panesOf(candidate.layout).includes(id));
  if (!tab) return;
  const order = panesOf(tab.layout);
  const layout = removePane(tab.layout, id);
  state.panes.delete(id);
  if (!layout) {
    dropTab(tab.id);
    return;
  }
  tab.layout = layout;
  if (tab.activePane === id) {
    const index = order.indexOf(id);
    tab.activePane = order[index - 1] ?? order[index + 1]!;
  }
}

export function closeTab(id: number) {
  const tab = state.tabs.find((candidate) => candidate.id === id);
  if (!tab) return;
  for (const pane of panesOf(tab.layout)) state.panes.delete(pane);
  dropTab(id);
}

function dropTab(id: number) {
  const index = state.tabs.findIndex((tab) => tab.id === id);
  state.tabs.splice(index, 1);
  if (state.activeTab === id) {
    state.activeTab = (state.tabs[index] ?? state.tabs[index - 1])?.id ?? null;
  }
}
