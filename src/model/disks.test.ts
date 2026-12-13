import { describe, expect, it } from "vitest";
import type { Disk, DockerUsage } from "../ipc";
import { diskOf, formatSize, fullness, mainDisk, segmentsOf, usedShare } from "./disks";

const GB = 1024 ** 3;

const disk = (mount: string, used: number, available: number): Disk => ({
  device: `/dev${mount}`,
  mount,
  size: (used + available) * GB,
  used: used * GB,
  available: available * GB,
});

const docker = (images: number, volumes: number): DockerUsage => ({
  root: "/var/lib/docker",
  images: { size: images * GB, unused: GB },
  volumes: { size: volumes * GB, unused: 0 },
  containers: { size: 0, unused: 0 },
  buildCache: { size: 0, unused: 0 },
});

describe("disks", () => {
  it("formats sizes like df", () => {
    expect(formatSize(96 * GB)).toBe("96 GB");
    expect(formatSize(6.1 * 1024 ** 2)).toBe("6.1 MB");
    expect(formatSize(1000 * GB)).toBe("1.0 TB");
    expect(formatSize(0)).toBe("0 KB");
  });

  it("finds the disk of the system and the one of Docker", () => {
    const disks = [
      disk("/boot", 1, 1),
      disk("/", 1, 1),
      disk("/var/lib", 1, 1),
      disk("/var/li", 1, 1),
    ];
    expect(mainDisk(disks)?.mount).toBe("/");
    expect(diskOf(disks, "/var/lib/docker")?.mount).toBe("/var/lib");
    expect(diskOf(disks, "/data/docker")?.mount).toBe("/");
    expect(diskOf([], "/")).toBeUndefined();
  });

  it("shares the used space between Docker and the rest", () => {
    const segments = segmentsOf(disk("/", 40, 60), docker(15, 5));
    expect(segments.map(({ part, share }) => [part, share])).toEqual([
      ["images", 0.15],
      ["volumes", 0.05],
      ["other", 0.2],
    ]);
  });

  it("never fills more than what is used", () => {
    const segments = segmentsOf(disk("/", 10, 90), docker(15, 5));
    expect(segments.reduce((sum, { share }) => sum + share, 0)).toBeCloseTo(0.1);
    expect(segments.some(({ part }) => part === "other")).toBe(false);
  });

  it("warns before a disk is full", () => {
    expect(fullness(usedShare(disk("/", 44, 56)))).toBe("fine");
    expect(fullness(usedShare(disk("/", 85, 15)))).toBe("high");
    expect(fullness(usedShare(disk("/", 92, 8)))).toBe("critical");
  });
});
