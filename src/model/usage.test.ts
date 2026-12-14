import { expect, it } from "vitest";
import type { HostUsage } from "../ipc";
import { busyShare, describeTaken, takenShare } from "./usage";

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

it("describes memory", () => {
  expect(takenShare(space(8, 2))).toBe(0.75);
  expect(takenShare(space(0, 0))).toBe(0);
  expect(describeTaken(space(7.8, 2.7))).toBe("5.1 / 7.8 GB");
  expect(describeTaken(space(2, 1.5))).toBe("512 MB / 2.0 GB");
});
