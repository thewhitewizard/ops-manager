import type { HostUsage, Space } from "../ipc";
import { formatSize } from "./disks";

/** Figures older than this would pass for the current ones. */
const KEPT_MS = 60_000;

/** What is known of a host. */
export interface Known {
  last?: HostUsage;
  /** From 0 to 1, once it was measured. */
  processor?: number;
  readAt: number;
}

export function afterReading(known: Known, usage: HostUsage, now: number): Known {
  const { last } = afterFailure(known, now);
  return { last: usage, processor: last && busyShare(last, usage), readAt: now };
}

/** A slow host misses a reading now and then: its figures stay for a while. */
export function afterFailure(known: Known, now: number): Known {
  if (now - known.readAt < KEPT_MS) return known;
  return { last: undefined, processor: undefined, readAt: known.readAt };
}

/**
 * How busy the processor was between two readings, from 0 to 1. Nothing when
 * they cannot be compared, as after a restart of the host.
 */
export function busyShare(before: HostUsage, after: HostUsage): number | undefined {
  const elapsed = after.elapsed - before.elapsed;
  const busy = after.busy - before.busy;
  if (elapsed <= 0 || busy < 0) return undefined;
  return Math.min(1, busy / elapsed);
}

export function takenShare({ size, available }: Space): number {
  return size ? (size - available) / size : 0;
}

/** Such as "5.1 / 7.8 GB". */
export function describeTaken({ size, available }: Space): string {
  const [taken, total] = [formatSize(size - available), formatSize(size)];
  const unit = total.slice(total.indexOf(" "));
  return `${taken.endsWith(unit) ? taken.slice(0, -unit.length) : taken} / ${total}`;
}
