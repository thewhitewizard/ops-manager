import { expect, it } from "vitest";
import { TAB_COLOURS, contrast, inkOn } from "./colours";

it("offers sixteen distinct colours", () => {
  expect(TAB_COLOURS).toHaveLength(16);
  expect(new Set(TAB_COLOURS.map(({ value }) => value)).size).toBe(16);
});

it("writes dark text on bright colours and light text on deep ones", () => {
  expect(inkOn("#e5cb45")).toBe("#1b1b1b");
  expect(inkOn("#1e2a6e")).toBe("#ffffff");
});

it("keeps tab names readable on every colour", () => {
  for (const { value } of TAB_COLOURS) {
    expect(contrast(value, inkOn(value))).toBeGreaterThanOrEqual(4.5);
  }
});
