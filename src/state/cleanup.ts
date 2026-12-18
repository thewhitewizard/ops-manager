import { reactive } from "vue";
import { cleanUpDocker, toCommandError, type CleanupChoice } from "../ipc";
import { reportOf, type CleanupReport } from "../model/cleanup";
import { refreshStorage } from "./disks";

interface Cleanup {
  running: boolean;
  report?: CleanupReport;
  error: string;
}

/** The clean-up of each host, kept until its report was read: it can take
 * minutes, and goes on when the dialog is closed. */
const cleanups = reactive(new Map<string, Cleanup>());

export function cleanupOf(alias: string): Cleanup | undefined {
  return cleanups.get(alias);
}

export async function cleanUp(alias: string, choice: CleanupChoice) {
  if (cleanups.get(alias)?.running) return;
  cleanups.set(alias, { running: true, error: "" });
  const cleanup = cleanups.get(alias)!;
  try {
    cleanup.report = reportOf(await cleanUpDocker(alias, choice));
  } catch (error) {
    cleanup.error = toCommandError(error).message;
  }
  cleanup.running = false;
  refreshStorage(alias, true);
}

/** Forgets a clean-up whose report was read. */
export function dismissCleanup(alias: string) {
  if (!cleanups.get(alias)?.running) cleanups.delete(alias);
}
