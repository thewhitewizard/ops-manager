/** What several hosts answer to the same command. */

import type { HostAnswer } from "../ipc";

/** Where a host stands. */
export interface Reply {
  host: string;
  state: "running" | "answered" | "unreachable";
  /** Once it answered. */
  answer: HostAnswer | null;
  /** Why it did not run the command. */
  message: string;
}

export interface Group {
  /** Stays the same while more hosts join the group. */
  key: string;
  replies: Reply[];
  /** What to say about it, such as "Same output". */
  label: string;
  failed: boolean;
}

/** Whether there is a reason to try again. */
export function hasFailed({ state, answer }: Reply): boolean {
  return state === "unreachable" || (answer !== null && answer.status !== 0);
}

/** One group for each host, in the order they were chosen. */
export function listByHost(replies: readonly Reply[]): Group[] {
  return replies.map((reply) => ({
    key: reply.host,
    replies: [reply],
    label: describeEnd(reply),
    failed: hasFailed(reply),
  }));
}

/**
 * Puts together the hosts that answered exactly the same. The largest group
 * comes first, for the others to stand out; failures come last, then the hosts
 * still running.
 */
export function groupReplies(replies: readonly Reply[]): Group[] {
  const groups = new Map<string, Reply[]>();
  for (const reply of replies) {
    const key = sameness(reply);
    groups.set(key, [...(groups.get(key) ?? []), reply]);
  }
  const sorted = [...groups.values()].sort(
    ([a, ...others], [b, ...rest]) => rank(a!) - rank(b!) || rest.length - others.length,
  );
  const shared = sorted.some((group) => group.length > 1 && rank(group[0]!) === 0);
  return sorted.map((group) => {
    const first = group[0]!;
    let label = describeEnd(first);
    if (!label && group.length > 1) label = "Same output";
    else if (!label && shared) label = "Different";
    return { key: first.host, replies: group, label, failed: hasFailed(first) };
  });
}

function sameness({ host, state, answer, message }: Reply): string {
  if (state === "running") return "running";
  if (state === "unreachable") return `unreachable ${message}`;
  // What was left out may differ.
  if (answer!.cut) return `cut ${host}`;
  return `${answer!.status} ${answer!.output}`;
}

function rank(reply: Reply): number {
  if (reply.state === "running") return 2;
  return hasFailed(reply) ? 1 : 0;
}

/** How it ended, unless it went well. */
function describeEnd({ state, answer }: Reply): string {
  if (state === "running") return "Running…";
  if (state === "unreachable") return "Did not run";
  if (answer!.status === null) return "Stopped waiting";
  return answer!.status === 0 ? "" : `Failed (${answer!.status})`;
}

/** Such as "3 done · 1 failed". */
export function summarizeReplies(replies: readonly Reply[]): string {
  const running = replies.filter(({ state }) => state === "running").length;
  const stopped = replies.filter(({ answer }) => answer?.status === null).length;
  const failed = replies.filter(hasFailed).length - stopped;
  const done = replies.length - running - failed - stopped;
  return [
    done && `${done} done`,
    failed && `${failed} failed`,
    stopped && `${stopped} stopped`,
    running && `${running} running`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function namesOf(replies: readonly Reply[]): string {
  return replies.map(({ host }) => host).join(", ");
}
