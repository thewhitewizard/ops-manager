import { expect, it } from "vitest";
import type { Transfer } from "../ipc";
import { describeTransfer, shareOf, summarize } from "./transfers";

const copy = (more: Partial<Transfer> = {}): Transfer => ({
  id: 1,
  alias: "web",
  direction: "download",
  name: "a.log",
  done: 50,
  total: 200,
  skipped: 0,
  state: { type: "running" },
  ...more,
});
const failed = copy({ state: { type: "failed", message: "No" } });
const finished = copy({ done: 200, state: { type: "finished" } });

it("measures what is done", () => {
  expect(shareOf([copy(), copy({ done: 0, total: 0 })])).toBe(0.25);
  expect(shareOf([copy({ done: 300 })])).toBe(1);
  expect(shareOf([])).toBe(0);
});

it("describes a copy", () => {
  expect(describeTransfer(copy())).toBe("50 B of 200 B");
  expect(describeTransfer(copy({ total: 0 }))).toBe("Starting…");
  expect(describeTransfer(failed)).toBe("No");
  expect(describeTransfer({ ...finished, skipped: 2 })).toBe("200 B · 2 not copied");
});

it("tells what matters most first", () => {
  expect(summarize([])).toBe("");
  expect(summarize([finished])).toBe("a.log done");
  expect(summarize([finished, failed])).toBe("a.log failed");
  expect(summarize([finished, failed, copy()])).toBe("a.log 25%");
  expect(summarize([copy(), copy()])).toBe("2 copies 25%");
});
