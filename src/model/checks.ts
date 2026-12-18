import type { Check, CheckStatus } from "../ipc";
import type { Health } from "./containers";

const DAY = 24 * 60 * 60 * 1000;

/** Intervals offered, in seconds. */
export const INTERVALS = [30, 60, 300, 900, 3600];

/** Its name, or its address without the scheme. */
export function nameOf({ name, url }: Pick<Check, "name" | "url">): string {
  if (name.trim()) return name.trim();
  try {
    const { host, pathname, search } = new URL(url);
    const path = pathname === "/" ? "" : pathname;
    return `${host}${path}${search}`;
  } catch {
    return url;
  }
}

/** Such as "30 s", "5 min" or "1 h". */
export function describeInterval(seconds: number): string {
  if (seconds < 60) return `${seconds} s`;
  if (seconds < 3600) return `${Math.round(seconds / 60)} min`;
  return `${Math.round(seconds / 3600)} h`;
}

/** Whole days before the certificate ends, negative once it has. */
export function certificateDays(status: CheckStatus, now: number): number | undefined {
  if (!status.certificate) return undefined;
  return Math.floor((Date.parse(status.certificate) - now) / DAY);
}

export function describeCertificate(days: number, ending: CheckStatus["ending"]): string {
  if (days < 0) return "certificate expired";
  if (days === 0) return "certificate ends today";
  if (days === 1) return "certificate ends tomorrow";
  return ending ? `certificate ends in ${days} days` : `certificate ${days} days`;
}

/** How the certificate weighs on the health of a check. */
function certificateHealth({ ending }: CheckStatus): Health {
  if (!ending) return "good";
  return ending === "now" ? "bad" : "busy";
}

export function healthOf(status: CheckStatus): Health {
  switch (status.state) {
    case "down":
      return "bad";
    case "waiting":
    case "blocked":
      return "busy";
    case "up":
      return certificateHealth(status);
    default:
      return "off";
  }
}

/** The second line of a check in the list, which shows where it leaves from. */
export function describeCheck(status: CheckStatus, now: number): string {
  const days = certificateDays(status, now);
  const certificate = days === undefined ? [] : [describeCertificate(days, status.ending)];
  switch (status.state) {
    case "pending":
      return "Waiting for its first answer";
    case "paused":
      return "Paused";
    case "waiting":
      return status.problem ?? "Waiting";
    case "blocked":
      return status.problem ?? "Cannot be checked from this host";
    case "down":
      return [status.problem ?? "Down", ...certificate].join(" · ");
    case "up":
      return [`${status.code} · ${status.millis} ms`, ...certificate].join(" · ");
  }
}

/** What the status bar says, when something is wrong. */
export function summarize(
  statuses: CheckStatus[],
  now: number,
): { text: string; health: Health } | undefined {
  const down = statuses.filter(({ state }) => state === "down");
  if (down.length === 1) return { text: `${nameOf(down[0]!)} down`, health: "bad" };
  if (down.length) return { text: `${down.length} checks down`, health: "bad" };
  const ending = statuses
    .filter(({ state, ending }) => state === "up" && ending)
    .map((status) => ({ status, days: certificateDays(status, now) ?? 0 }))
    .sort((a, b) => a.days - b.days);
  const [first] = ending;
  if (!first) return undefined;
  const { status, days } = first;
  const text = `${nameOf(status)}: ${describeCertificate(days, status.ending)}`;
  return { text, health: certificateHealth(status) };
}

/** What the checks sent from a host say about it, if anything is wrong. */
export function hostAlert(
  statuses: CheckStatus[],
  alias: string,
  now: number,
): { text: string; health: Health } | undefined {
  return summarize(
    statuses.filter(({ from }) => from === alias),
    now,
  );
}
