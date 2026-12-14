import type { Disk, DockerUsage } from "../ipc";

const KIB = 1024;
const UNITS = ["KB", "MB", "GB", "TB", "PB"];

export type Part = "images" | "volumes" | "buildCache" | "containers" | "other";

export interface Segment {
  part: Part;
  size: number;
  /** What Docker could delete without touching a container. */
  unused: number;
  /** Share of the disk, from 0 to 1. */
  share: number;
}

const DOCKER_PARTS = ["images", "volumes", "buildCache", "containers"] as const;

/** Sizes as `df -h` gives them: in steps of 1024. */
export function formatSize(bytes: number): string {
  let value = bytes / KIB;
  let unit = 0;
  while (value >= 999.5 && unit < UNITS.length - 1) {
    value /= KIB;
    unit += 1;
  }
  const digits = value > 0 && value < 9.95 ? 1 : 0;
  return `${value.toFixed(digits)} ${UNITS[unit]}`;
}

/** Like `df`: space reserved to the administrator is not counted. */
export function usedShare(disk: Disk): number {
  const capacity = disk.used + disk.available;
  return capacity ? disk.used / capacity : 0;
}

/** The disk of the system first, as it is the one that matters most. */
export function mainDisk(disks: Disk[]): Disk | undefined {
  return disks.find((disk) => disk.mount === "/") ?? disks[0];
}

/** The disk holding a directory: the one mounted closest to it. */
export function diskOf(disks: Disk[], path: string): Disk | undefined {
  const holds = ({ mount }: Disk) =>
    path === mount || path.startsWith(mount.endsWith("/") ? mount : `${mount}/`);
  return disks
    .filter(holds)
    .reduce<Disk | undefined>(
      (best, disk) => (best && best.mount.length >= disk.mount.length ? best : disk),
      undefined,
    );
}

/** Splits the used space of a disk between Docker and the rest. */
export function segmentsOf(disk: Disk, docker?: DockerUsage): Segment[] {
  const capacity = disk.used + disk.available || 1;
  const parts = docker
    ? DOCKER_PARTS.map((part) => ({ part, ...docker[part] })).filter(({ size }) => size > 0)
    : [];
  const stored = parts.reduce((sum, { size }) => sum + size, 0);
  // Docker counts shared layers more than once: it may claim more than is used.
  const scale = Math.min(1, disk.used / (stored || 1));
  const segments: Segment[] = parts.map((part) => ({
    ...part,
    share: (part.size * scale) / capacity,
  }));
  const other = Math.max(0, disk.used - stored);
  if (other > 0) segments.push({ part: "other", size: other, unused: 0, share: other / capacity });
  return segments;
}

/** Never less than it is: 99.5% is as good as full. */
export function describeShare(share: number): string {
  return `${Math.ceil(share * 100)}%`;
}

export function fullness(share: number): "fine" | "high" | "critical" {
  if (share >= 0.9) return "critical";
  return share >= 0.8 ? "high" : "fine";
}
