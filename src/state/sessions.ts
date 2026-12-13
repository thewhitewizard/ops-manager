import { closeWindow, createWindow, listWindows, type NewWindow, type TmuxWindow } from "../ipc";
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

export async function endWindow(alias: string, window: TmuxWindow) {
  await closeWindow(alias, { session: window.session, window: window.window });
  const list = windowsOf(alias);
  list.value = list.value?.filter((other) => other.window !== window.window) ?? null;
}
