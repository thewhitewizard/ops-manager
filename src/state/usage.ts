import { reactive } from "vue";
import { readUsage } from "../ipc";
import { withRetry } from "../model/retry";
import { afterFailure, afterReading, type Known } from "../model/usage";

/** The processor needs two readings: the second one comes soon. */
const SECOND_MS = 1000;
/** Before asking again a host that does not run Linux. */
const PAUSE_MS = 60_000;

interface Watched extends Known {
  due: number;
}

const usages = reactive(new Map<string, Watched>());

export function usageOf(alias: string): Known | undefined {
  return usages.get(alias);
}

/** Reads a host again, unless it is being read or does not tell. */
export async function refreshUsage(alias: string) {
  if (!usages.has(alias)) usages.set(alias, { readAt: 0, due: 0 });
  const known = usages.get(alias)!;
  if (Date.now() < known.due) return;
  known.due = Infinity;
  const usage = await withRetry(() => readUsage(alias)).catch(() => undefined);
  const now = Date.now();
  if (usage) {
    Object.assign(known, afterReading(known, usage, now));
    if (known.processor === undefined) setTimeout(() => void refreshUsage(alias), SECOND_MS);
  } else {
    Object.assign(known, afterFailure(known, now));
  }
  known.due = usage === null && !known.last ? now + PAUSE_MS : 0;
}
