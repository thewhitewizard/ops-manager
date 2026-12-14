import type { Transfer } from "../ipc";
import { sizeOf } from "./files";

export function isActive({ state }: Transfer): boolean {
  return state.type === "waiting" || state.type === "running";
}

/** How much is done, from 0 to 1. */
export function shareOf(transfers: Transfer[]): number {
  const sum = (key: "done" | "total") => transfers.reduce((all, it) => all + it[key], 0);
  const total = sum("total");
  // A log can grow while it is copied.
  return total ? Math.min(1, sum("done") / total) : 0;
}

export function describeTransfer(transfer: Transfer): string {
  const { state, done, total, skipped } = transfer;
  if (state.type === "failed") return state.message;
  if (state.type === "waiting") return "Waiting for its turn";
  if (state.type === "running") return total ? `${sizeOf(done)} of ${sizeOf(total)}` : "Starting…";
  return skipped ? `${sizeOf(done)} · ${skipped} not copied` : sizeOf(done);
}

/** The copies in a few words, for the status bar. */
export function summarize(transfers: Transfer[]): string {
  const name = (some: Transfer[]) => (some.length === 1 ? some[0]!.name : `${some.length} copies`);
  const active = transfers.filter(isActive);
  if (active.length) return `${name(active)} ${Math.floor(shareOf(active) * 100)}%`;
  const failed = transfers.filter(({ state }) => state.type === "failed");
  if (failed.length) return `${name(failed)} failed`;
  return transfers.length ? `${name(transfers)} done` : "";
}
