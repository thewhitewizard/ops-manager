import { expect, it } from "vitest";
import { groupReplies, listByHost, summarizeReplies, type Reply } from "./broadcast";

const said = (host: string, output: string, status: number | null = 0, cut = false): Reply => ({
  host,
  state: "answered",
  answer: { output, status, cut, seconds: 1 },
  message: "",
});
const silent = (host: string, state: "running" | "unreachable"): Reply => ({
  host,
  state,
  answer: null,
  message: state === "unreachable" ? "Cannot reach it" : "",
});
const shape = (replies: Reply[]) =>
  groupReplies(replies).map(({ replies, label }) => [replies.map((it) => it.host).join(), label]);

it("groups hosts that answer the same, failures last", () => {
  const replies = [
    said("pi", "not found", 127),
    said("old", "v1"),
    silent("slow", "running"),
    said("a", "v2"),
    silent("gone", "unreachable"),
    said("b", "v2"),
    said("c", "v2"),
  ];
  expect(shape(replies)).toEqual([
    ["a,b,c", "Same output"],
    ["old", "Different"],
    ["pi", "Failed (127)"],
    ["gone", "Did not run"],
    ["slow", "Running…"],
  ]);
  expect(listByHost(replies).map(({ key }) => key)).toEqual(replies.map(({ host }) => host));
  expect(summarizeReplies(replies)).toBe("4 done · 2 failed · 1 running");
});

it("claims nothing it cannot know", () => {
  // The same output with another status, or without its middle.
  expect(shape([said("a", "x"), said("b", "x", 1)])).toEqual([
    ["a", ""],
    ["b", "Failed (1)"],
  ]);
  expect(shape([said("a", "x", 0, true), said("b", "x", 0, true)])).toEqual([
    ["a", ""],
    ["b", ""],
  ]);
  expect(shape([said("a", "x", null)])).toEqual([["a", "Stopped waiting"]]);
  expect(summarizeReplies([said("a", "x", null)])).toBe("1 stopped");
});
