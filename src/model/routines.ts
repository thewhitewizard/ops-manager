import type { Outcome, RoutineStatus, Run, Schedule } from "../ipc";
import type { Health } from "./containers";

export const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAYS = "1,2,3,4,5";
const WEEKEND = "6,7";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

export function describeInterval(minutes: number): string {
  if (minutes === 1) return "Every minute";
  if (minutes % 60) return `Every ${minutes} minutes`;
  const hours = minutes / 60;
  return hours === 1 ? "Every hour" : `Every ${hours} hours`;
}

export function describeSchedule(schedule: Schedule): string {
  if (schedule.type === "every") return describeInterval(schedule.minutes);
  const days = [...schedule.days].sort();
  const at = schedule.at.slice(0, 5);
  if (days.length === 7) return `Every day at ${at}`;
  if (days.join() === WEEKDAYS) return `Weekdays at ${at}`;
  if (days.join() === WEEKEND) return `Weekends at ${at}`;
  return `${days.map((day) => DAYS[day - 1]).join(", ")} at ${at}`;
}

/** Time left before a moment, such as "in 3 h". */
export function describeWait(moment: string, now: number): string {
  const left = Date.parse(moment) - now;
  if (left < MINUTE) return "now";
  if (left < HOUR) return `in ${Math.round(left / MINUTE)} min`;
  if (left < 2 * DAY) return `in ${Math.round(left / HOUR)} h`;
  return `in ${Math.round(left / DAY)} days`;
}

export function describeMoment(moment: string, now: number): string {
  const date = new Date(moment);
  const time = date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const midnight = new Date(now).setHours(0, 0, 0, 0);
  if (date.getTime() >= midnight) return `Today ${time}`;
  if (date.getTime() >= midnight - DAY) return `Yesterday ${time}`;
  const day = date.toLocaleDateString("en-GB", { day: "numeric", month: "short" });
  return `${day} ${time}`;
}

export function describeDuration(seconds: number): string {
  if (seconds < 1) return `${Math.max(1, Math.round(seconds * 1000))} ms`;
  if (seconds < 60) return `${seconds.toFixed(1)} s`;
  return `${Math.floor(seconds / 60)} min ${Math.round(seconds % 60)} s`;
}

export function succeeded(outcome: Outcome): boolean {
  return outcome.type === "finished" && outcome.code === 0;
}

export function describeOutcome(outcome: Outcome): string {
  if (outcome.type === "failed") return outcome.message;
  return outcome.code === 0 ? "Succeeded" : `Ended with code ${outcome.code}`;
}

export function failuresOf(routine: RoutineStatus): Run[] {
  return routine.last.filter((run) => !succeeded(run.outcome));
}

export function healthOf(routine: RoutineStatus): Health {
  if (routine.running) return "busy";
  if (failuresOf(routine).length) return "bad";
  return routine.enabled && routine.last.length ? "good" : "off";
}

export function describeState(routine: RoutineStatus, now: number): string {
  if (routine.running) return "Running…";
  const schedule = describeSchedule(routine.schedule);
  if (!routine.enabled) return `Paused · ${schedule}`;
  if (!routine.next) return schedule;
  // First, as the rest may be cut.
  const wait = describeWait(routine.next, now);
  return `${wait[0]!.toUpperCase()}${wait.slice(1)} · ${schedule}`;
}
