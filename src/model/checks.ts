import type { Check, CheckStatus } from "../ipc";
import type { Health } from "./containers";

const DAY = 24 * 60 * 60 * 1000;
/** A certificate that ends sooner deserves a look. */
export const CERTIFICATE_WARNING_DAYS = 21;
/** A certificate that ends sooner needs renewing now. */
export const CERTIFICATE_ALERT_DAYS = 7;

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

export function describeCertificate(days: number): string {
  if (days < 0) return "certificate expired";
  if (days === 0) return "certificate ends today";
  if (days === 1) return "certificate ends tomorrow";
  if (days < CERTIFICATE_WARNING_DAYS) return `certificate ends in ${days} days`;
  return `certificate ${days} days`;
}

/** How the certificate weighs on the health of a check. */
function certificateHealth(days: number | undefined): Health {
  if (days === undefined || days >= CERTIFICATE_WARNING_DAYS) return "good";
  return days < CERTIFICATE_ALERT_DAYS ? "bad" : "busy";
}

export function healthOf(status: CheckStatus, now: number): Health {
  switch (status.state) {
    case "down":
      return "bad";
    case "waiting":
      return "busy";
    case "up":
      return certificateHealth(certificateDays(status, now));
    default:
      return "off";
  }
}

/** The second line of a check in the list, which shows where it leaves from. */
export function describeCheck(status: CheckStatus, now: number): string {
  const days = certificateDays(status, now);
  const certificate = days === undefined ? [] : [describeCertificate(days)];
  switch (status.state) {
    case "pending":
      return "Waiting for its first answer";
    case "paused":
      return "Paused";
    case "waiting":
      return status.problem ?? "Waiting";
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
    .filter(({ state }) => state === "up")
    .map((status) => ({ status, days: certificateDays(status, now) }))
    .filter(({ days }) => days !== undefined && days < CERTIFICATE_WARNING_DAYS)
    .sort((a, b) => a.days! - b.days!);
  const [first] = ending;
  if (!first) return undefined;
  const text = `${nameOf(first.status)}: ${describeCertificate(first.days!)}`;
  return { text, health: certificateHealth(first.days) };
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
