import { describe, expect, it } from "vitest";
import type { Cleaned, Leftovers } from "../ipc";
import { canCleanUp, describeChoice, initialChoice, reportOf, sizeOfChoice } from "./cleanup";

const MB = 1024 ** 2;

const leftovers = (changes: Partial<Leftovers> = {}): Leftovers => ({
  buildCache: 500 * MB,
  unnamed: { count: 2, size: 200 * MB },
  images: [
    { reference: "app:1", created: "2 weeks ago", size: 90 * MB, own: 10 * MB },
    { reference: "redis:7", created: "3 weeks ago", size: 40 * MB, own: null },
  ],
  volumes: 0,
  ...changes,
});

const image = (reference: string, fate: Cleaned["fate"]): Cleaned => ({
  item: { type: "image", reference },
  fate,
});
const cache = (fate: Cleaned["fate"]): Cleaned => ({ item: { type: "buildCache" }, fate });

describe("what is offered", () => {
  const stored = (unused: number) => ({ size: 10, unused });
  const usage = (images: number, buildCache: number) => ({
    root: "/var/lib/docker",
    images: stored(images),
    buildCache: stored(buildCache),
    containers: stored(5),
    volumes: stored(5),
  });

  it("needs images or cache to delete, not volumes", () => {
    expect(canCleanUp(undefined)).toBe(false);
    expect(canCleanUp(usage(0, 0))).toBe(false);
    expect(canCleanUp(usage(1, 0))).toBe(true);
    expect(canCleanUp(usage(0, 1))).toBe(true);
  });
});

describe("what is chosen", () => {
  it("never holds a named image in advance", () => {
    expect(initialChoice(leftovers())).toEqual({ images: [], unnamed: true, buildCache: true });
    const none = leftovers({ buildCache: 0, unnamed: { count: 0, size: 0 } });
    expect(initialChoice(none)).toEqual({ images: [], unnamed: false, buildCache: false });
  });

  it("is told with its size", () => {
    const list = leftovers();
    const choice = initialChoice(list);
    expect(describeChoice(list, choice)).toBe("Delete 2 images and the build cache");
    expect(sizeOfChoice(list, choice)).toBe(700 * MB);

    const one = { images: ["app:1"], unnamed: false, buildCache: false };
    expect(describeChoice(list, one)).toBe("Delete 1 image");
    expect(sizeOfChoice(list, one)).toBe(90 * MB);
    expect(describeChoice(list, { ...one, unnamed: true })).toBe("Delete 3 images");

    expect(describeChoice(list, { images: [], unnamed: false, buildCache: false })).toBe("");
  });
});

describe("the report", () => {
  it("gives the figures of Docker", () => {
    const unnamed: Cleaned = {
      item: { type: "unnamed" },
      fate: { type: "deleted", freed: 100 * MB },
    };
    const all = [
      image("app:1", { type: "deleted", freed: null }),
      unnamed,
      cache({ type: "deleted", freed: 500 * MB }),
    ];
    expect(reportOf(all)).toEqual({
      done:
        "Deleted 1 image, the images without a name and the build cache. " +
        "Docker says it freed 600 MB, without counting the named image.",
      problems: [],
    });
    expect(reportOf(all.slice(2)).done).toBe(
      "Deleted the build cache. Docker says it freed 500 MB.",
    );
    expect(reportOf(all.slice(0, 1)).done).toBe(
      "Deleted 1 image. Docker does not say how much space the named image took.",
    );
  });

  it("tells what was not deleted, and what is not known", () => {
    const { done, problems } = reportOf([
      image("app:1", { type: "refused", reason: "conflict" }),
      image("redis:7", { type: "untagged" }),
      image("nginx:1", { type: "unknown" }),
      cache({ type: "skipped" }),
    ]);
    expect(done).toBe("Nothing was deleted.");
    expect(problems.map(({ what }) => what)).toEqual([
      "app:1",
      "redis:7",
      "nginx:1",
      "Build cache",
    ]);
    expect(problems[0]!.why).toContain("conflict");
    expect(problems[2]!.why).toContain("may be deleted");
  });
});
