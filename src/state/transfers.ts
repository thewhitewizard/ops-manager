import { reactive, readonly } from "vue";
import {
  chooseDestination,
  chooseSources,
  downloadFile,
  listTransfers,
  removeTransfer,
  toCommandError,
  uploadFiles,
  type Transfer,
} from "../ipc";
import { baseName } from "../model/files";
import { isActive } from "../model/transfers";
import { refreshTree } from "./files";
import { overlay } from "./interface";

const REFRESH_MS = 400;

const state = reactive({ transfers: [] as Transfer[], error: "" });

export const transferList = readonly(state) as Readonly<typeof state>;

let timer = 0;

/** Follows the copies for as long as one is not over. */
async function refresh() {
  clearTimeout(timer);
  const over = new Set(state.transfers.filter((it) => !isActive(it)).map(({ id }) => id));
  state.transfers = await listTransfers().catch(() => state.transfers);
  // What was sent shows in the tree.
  const sent = state.transfers.filter(
    (it) => it.direction === "upload" && !isActive(it) && !over.has(it.id),
  );
  for (const alias of new Set(sent.map((it) => it.alias))) void refreshTree(alias);
  clearTimeout(timer);
  if (state.transfers.some(isActive)) timer = window.setTimeout(refresh, REFRESH_MS);
}

async function attempt(action: () => Promise<unknown>) {
  state.error = "";
  try {
    await action();
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  await refresh();
}

/** Copies a file or a folder to the downloads of this computer. */
export function download(alias: string, path: string) {
  return attempt(() => downloadFile(alias, path, null));
}

/** Same, where the user wants it. */
export function downloadTo(alias: string, path: string, folder: boolean) {
  return attempt(async () => {
    const destination = await chooseDestination(baseName(path), folder);
    if (destination) await downloadFile(alias, path, destination);
  });
}

/** Shows what sending files to a folder would do, before doing it. */
export function confirmUpload(alias: string, folder: string, sources: string[]) {
  overlay.dialog = { type: "sendFiles", alias, folder, sources };
}

export async function chooseUpload(alias: string, folder: string, folders: boolean) {
  const sources = await chooseSources(folders);
  if (sources.length) confirmUpload(alias, folder, sources);
}

export function upload(alias: string, sources: string[], folder: string, approved: string[]) {
  return attempt(() => uploadFiles(alias, sources, folder, approved));
}

/** Stops a copy, or takes it off the list when it is over. */
export function dismiss({ id }: Transfer) {
  return attempt(() => removeTransfer(id));
}

export function dismissOver() {
  const over = state.transfers.filter((transfer) => !isActive(transfer));
  return attempt(() => Promise.all(over.map(({ id }) => removeTransfer(id))));
}
