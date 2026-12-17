import { reactive } from "vue";
import { listFolder, locateShell, toCommandError } from "../ipc";
import { joinPath, type Listing } from "../model/files";
import { withRetry } from "../model/retry";

/** The tree of a host. */
export interface Browser {
  /** Folder at the top; empty until it is known. */
  root: string;
  /** Whether the top follows the shell. */
  following: boolean;
  /** Whether the last shell could be followed. */
  located: boolean;
  /** Why the host could not tell where the shell is, the last time it was asked. */
  unreachable: string;
  /** What went wrong when there is no folder to show. */
  error: string;
  /** By path. */
  listings: Map<string, Listing>;
  expanded: Set<string>;
}

const browsers = reactive(new Map<string, Browser>());

export function browserOf(alias: string): Browser {
  if (!browsers.has(alias)) {
    browsers.set(alias, {
      root: "",
      following: true,
      located: true,
      unreachable: "",
      error: "",
      listings: new Map(),
      expanded: new Set(),
    });
  }
  return browsers.get(alias)!;
}

export function toggleFolder(alias: string, path: string) {
  const { expanded } = browserOf(alias);
  if (expanded.delete(path)) return;
  expanded.add(path);
  void load(alias, path);
}

/** Goes to a folder, and stays there whatever the shell does. */
export function visitFolder(alias: string, path: string) {
  const browser = browserOf(alias);
  browser.following = false;
  browser.root = path;
  void refreshTree(alias);
}

/** Goes where the shell is, if the tree follows it. */
export async function followShell(alias: string, shell: number | null) {
  const browser = browserOf(alias);
  if (browser.following && shell !== null) {
    // Undefined when the host did not answer, which says nothing about the shell.
    const folder = await locateShell(shell).then(
      (folder) => {
        browser.unreachable = "";
        return folder;
      },
      (error) => {
        browser.unreachable = toCommandError(error).message;
        return undefined;
      },
    );
    if (folder !== undefined) browser.located = folder !== null;
    if (folder && browser.following && folder !== browser.root) {
      browser.root = folder;
      browser.error = "";
      return refreshTree(alias);
    }
  }
  if (!browser.root) await goHome(alias);
}

async function goHome(alias: string) {
  const browser = browserOf(alias);
  try {
    const { path } = await withRetry(() => listFolder(alias, ""));
    browser.error = "";
    if (browser.root) return;
    browser.root = path;
    await refreshTree(alias);
  } catch (error) {
    browser.error = toCommandError(error).message;
  }
}

/** Reads again every folder on screen. */
export async function refreshTree(alias: string) {
  const { root } = browserOf(alias);
  if (root) await loadShown(alias, root);
}

async function loadShown(alias: string, path: string) {
  await load(alias, path);
  const { listings, expanded } = browserOf(alias);
  const shown = (listings.get(path)?.entries ?? [])
    .filter(({ kind }) => kind === "folder")
    .map(({ name }) => joinPath(path, name))
    .filter((folder) => expanded.has(folder));
  await Promise.all(shown.map((folder) => loadShown(alias, folder)));
}

async function load(alias: string, path: string) {
  const { listings } = browserOf(alias);
  try {
    const { entries, leftOut } = await listFolder(alias, path);
    listings.set(path, { entries, leftOut, error: "" });
  } catch (error) {
    listings.set(path, { entries: [], leftOut: 0, error: toCommandError(error).message });
  }
}
