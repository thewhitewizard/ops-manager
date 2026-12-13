import {
  closeWindow,
  createWindow,
  listWindows,
  startClaude,
  type ClaudeLaunch,
  type NewWindow,
  type TmuxWindow,
} from "../ipc";
import { shortFolder } from "../model/sessions";
import { rememberValues, suggestValues } from "./commands";
import { remoteState } from "./remote";
import { openWindow } from "./workspace";

/** The tmux windows of each host, or null where tmux is not installed. */
export const { of: windowsOf, refresh: refreshWindows } = remoteState<TmuxWindow[] | null>(
  () => [],
  listWindows,
);

export async function startWindow(alias: string, window: NewWindow, title: string) {
  const at = await createWindow(alias, window);
  openWindow(alias, at, title);
  void refreshWindows(alias);
}

const FOLDER = "claude folder";
const PARENT = "project parent";
const MAX_FOLDERS = 8;

export async function launchClaude(alias: string, launch: ClaudeLaunch) {
  const { name, ...at } = await startClaude(alias, launch);
  rememberValues(alias, { [FOLDER]: launch.folder.trim() });
  openWindow(alias, at, name);
  void refreshWindows(alias);
}

/** Folders used lately for Claude, then those of the windows. */
export function claudeFolders(alias: string): string[] {
  return distinctFolders([...suggestValues(alias, FOLDER), ...windowFolders(alias)]);
}

/** Folders that received projects lately, then those around the windows. */
export function projectParents(alias: string): string[] {
  const around = windowFolders(alias)
    .filter((folder) => shortFolder(folder) !== "~")
    .map((folder) => folder.replace(/\/[^/]+$/, ""));
  return distinctFolders([...suggestValues(alias, PARENT), ...around]);
}

export function rememberParent(alias: string, folder: string) {
  rememberValues(alias, { [PARENT]: folder.trim() });
}

function windowFolders(alias: string): string[] {
  return windowsOf(alias).value?.map(({ folder }) => folder) ?? [];
}

/** Without the home folder, nor folders written in two ways. */
function distinctFolders(candidates: string[]): string[] {
  const folders = new Map<string, string>();
  for (const folder of candidates) {
    const short = shortFolder(folder);
    if (short && short !== "~" && !folders.has(short)) folders.set(short, folder);
  }
  return [...folders.values()].slice(0, MAX_FOLDERS);
}

export async function endWindow(alias: string, window: TmuxWindow) {
  await closeWindow(alias, { session: window.session, window: window.window });
  const list = windowsOf(alias);
  list.value = list.value?.filter((other) => other.window !== window.window) ?? null;
}
