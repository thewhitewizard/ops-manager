import type { SessionClosing, SshSession } from "../ipc";

const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** Such as "8 s", "35 min", "5 h" or "94 days". */
export function describeSpan(seconds: number): string {
  if (seconds < MINUTE) return `${Math.floor(seconds)} s`;
  if (seconds < HOUR) return `${Math.floor(seconds / MINUTE)} min`;
  if (seconds < 2 * DAY) return `${Math.floor(seconds / HOUR)} h`;
  return `${Math.floor(seconds / DAY)} days`;
}

/** What a session is for, and for how long its terminals were not used. */
export function describeSession({ terminals, files, commands, idle }: SshSession): string {
  const named = (kind: string, names: string[]) => {
    const known = names.filter(Boolean);
    if (!names.length) return [];
    return [known.length ? `${kind}: ${known.join(", ")}` : kind];
  };
  const parts = [
    ...named(terminals.length > 1 ? "Shells" : "Shell", terminals),
    ...(files ? ["Files"] : []),
    ...named(commands.length > 1 ? "Commands" : "Command", commands),
  ];
  // Tunnels leave no program behind.
  if (!parts.length) parts.push("No shell nor command");
  if (idle !== null) parts.push(`idle for ${describeSpan(idle)}`);
  return parts.join(" · ");
}

export function originOf({ user, address }: SshSession): string {
  return address ? `${user} from ${address}` : user;
}

/** Why a session cannot be chosen, if it cannot. */
export function lockOf({ own, closable, user }: SshSession): string | undefined {
  if (own) return "Ops Manager uses this connection";
  return closable ? undefined : `Belongs to ${user}: closing it needs sudo without a password`;
}

export function olderThanADay(sessions: SshSession[]): SshSession[] {
  return sessions.filter((session) => session.age > DAY && !lockOf(session));
}

export function countSessions(count: number): string {
  return count === 1 ? "1 session" : `${count} sessions`;
}

/** What became of the sessions, in one sentence for each fate. */
export function describeClosing(closing: SessionClosing[]): string {
  const count = (fate: SessionClosing["fate"]) =>
    closing.filter((session) => session.fate === fate).length;
  const be = (count: number) => (count === 1 ? "is" : "are");
  const [closed, gone, stayed, denied] = [
    count("closed"),
    count("gone"),
    count("stayed"),
    count("denied"),
  ];
  return [
    closed && `${countSessions(closed)} closed.`,
    gone && `${countSessions(gone)} had already ended.`,
    stayed && `${countSessions(stayed)} ${be(stayed)} still open.`,
    denied && `${countSessions(denied)} could not be closed: this account may not.`,
  ]
    .filter(Boolean)
    .join(" ");
}
