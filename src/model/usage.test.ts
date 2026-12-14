import { expect, it } from "vitest";
import type { HostUsage } from "../ipc";
import { afterFailure, afterReading, busyShare, describeTaken, takenShare } from "./usage";

const GB = 1024 ** 3;
const space = (size: number, available: number) => ({ size: size * GB, available: available * GB });
const reading = (busy: number, elapsed: number): HostUsage => ({
  cores: 4,
  busy,
  elapsed,
  load: 0.5,
  memory: space(8, 3),
  swap: space(0, 0),
});

it("compares two readings of the processor", () => {
  expect(busyShare(reading(100, 1000), reading(150, 1200))).toBe(0.25);
  expect(busyShare(reading(100, 1000), reading(100, 1000))).toBeUndefined();
  // The host restarted in between.
  expect(busyShare(reading(100, 1000), reading(5, 1200))).toBeUndefined();
});

it("keeps the figures when a reading fails, until they are too old", () => {
  const first = afterReading({ readAt: 0 }, reading(100, 1000), 100_000);
  expect(first.processor).toBeUndefined();
  const second = afterReading(first, reading(150, 1200), 105_000);
  expect(second.processor).toBe(0.25);
  expect(afterFailure(second, 110_000)).toEqual(second);
  expect(afterFailure(second, 165_000).last).toBeUndefined();
  // What happened since is not "now" any more.
  expect(afterReading(second, reading(900, 9000), 200_000).processor).toBeUndefined();
});

it("describes memory", () => {
  expect(takenShare(space(8, 2))).toBe(0.75);
  expect(takenShare(space(0, 0))).toBe(0);
  expect(describeTaken(space(7.8, 2.7))).toBe("5.1 / 7.8 GB");
  expect(describeTaken(space(2, 1.5))).toBe("512 MB / 2.0 GB");
});
