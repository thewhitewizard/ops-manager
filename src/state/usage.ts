import { reactive } from "vue";
import { readUsage, type HostUsage } from "../ipc";
import { busyShare } from "../model/usage";

/** The processor needs two readings: the second one comes soon. */
const SECOND_MS = 1000;
/** An average over more than this says nothing about now. */
const MAX_GAP_MS = 20_000;
/** When a host does not run Linux, or did not answer. */
const PAUSE_MS = 60_000;

interface Known {
  last?: HostUsage;
  /** From 0 to 1, once it was measured. */
  processor?: number;
  readAt: number;
  due: number;
}

const usages = reactive(new Map<string, Known>());

export function usageOf(alias: string): Known | undefined {
  return usages.get(alias);
}

/** Reads a host again, unless it is being read or does not tell. */
export async function refreshUsage(alias: string) {
  if (!usages.has(alias)) usages.set(alias, { readAt: 0, due: 0 });
  const known = usages.get(alias)!;
  if (Date.now() < known.due) return;
  known.due = Infinity;
  const usage = await readUsage(alias).catch(() => undefined);
  const now = Date.now();
  // Former figures would pass for the current ones.
  if (!usage) {
    Object.assign(known, { last: undefined, processor: undefined });
    known.due = usage === null ? now + PAUSE_MS : 0;
    return;
  }
  const recent = known.last && now - known.readAt < MAX_GAP_MS;
  known.processor = recent ? busyShare(known.last!, usage) : undefined;
  Object.assign(known, { last: usage, readAt: now, due: 0 });
  if (!recent) setTimeout(() => void refreshUsage(alias), SECOND_MS);
}
