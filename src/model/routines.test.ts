import { describe, expect, it } from "vitest";
import type { RoutineStatus, Run } from "../ipc";
import {
  describeDuration,
  describeMoment,
  describeSchedule,
  describeState,
  describeWait,
  healthOf,
} from "./routines";

const now = new Date(2026, 11, 13, 12, 0).getTime();
const at = (day: number, hour: number) => new Date(2026, 11, day, hour, 5).toISOString();

const run = (code: number): Run => ({
  id: 1,
  routine: 1,
  host: "web",
  started: at(13, 8),
  seconds: 1,
  outcome: { type: "finished", code },
  file: null,
});

const routine = (changes: Partial<RoutineStatus> = {}): RoutineStatus => ({
  id: 1,
  name: "Disk",
  hosts: ["web"],
  script: "df -h",
  schedule: { type: "every", minutes: 60 },
  enabled: true,
  keep: 10,
  next: at(13, 15),
  running: false,
  last: [],
  ...changes,
});

describe("schedules", () => {
  it("reads naturally", () => {
    const days = (...days: number[]) => describeSchedule({ type: "days", at: "08:00:00", days });
    expect(days(1, 2, 3, 4, 5, 6, 7)).toBe("Every day at 08:00");
    expect(days(5, 1, 2, 3, 4)).toBe("Weekdays at 08:00");
    expect(days(3, 1)).toBe("Mon, Wed at 08:00");
    expect(describeSchedule({ type: "every", minutes: 15 })).toBe("Every 15 minutes");
    expect(describeSchedule({ type: "every", minutes: 360 })).toBe("Every 6 hours");
  });
});

describe("moments", () => {
  it("are relative to now", () => {
    expect(describeWait(at(13, 15), now)).toBe("in 3 h");
    expect(describeWait(at(13, 11), now)).toBe("now");
    expect(describeMoment(at(13, 8), now)).toBe("Today 08:05");
    expect(describeMoment(at(12, 8), now)).toBe("Yesterday 08:05");
    expect(describeMoment(at(2, 8), now)).toBe("2 Dec 08:05");
  });

  it("gives durations a fitting unit", () => {
    expect(describeDuration(0.042)).toBe("42 ms");
    expect(describeDuration(3.21)).toBe("3.2 s");
    expect(describeDuration(125)).toBe("2 min 5 s");
  });
});

describe("state of a routine", () => {
  it("shows the worst of its hosts", () => {
    expect(healthOf(routine())).toBe("off");
    expect(healthOf(routine({ last: [run(0)] }))).toBe("good");
    expect(healthOf(routine({ last: [run(0), run(1)] }))).toBe("bad");
    expect(healthOf(routine({ last: [run(1)], running: true }))).toBe("busy");
  });

  it("says when it runs", () => {
    expect(describeState(routine(), now)).toBe("In 3 h · Every hour");
    expect(describeState(routine({ enabled: false, next: null }), now)).toBe("Paused · Every hour");
  });
});
