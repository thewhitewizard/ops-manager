import { describe, expect, it } from "vitest";
import { measure, neighbour, panesOf, removePane, resizeSplit, single, splitPane } from "./layout";

/** 1 on the left; 2 above 3 on the right. */
const threePanes = splitPane(splitPane(single(1), 1, "row", 2, 10), 2, "column", 3, 11);

describe("layout", () => {
  it("splits a pane in place", () => {
    expect(panesOf(threePanes)).toEqual([1, 2, 3]);
    const { panes, dividers } = measure(threePanes);
    expect(panes.get(1)).toEqual({ x: 0, y: 0, width: 0.5, height: 1 });
    expect(panes.get(3)).toEqual({ x: 0.5, y: 0.5, width: 0.5, height: 0.5 });
    expect(dividers.map((divider) => divider.split)).toEqual([10, 11]);
  });

  it("gives the room of a removed pane to its sibling", () => {
    const without = removePane(threePanes, 2)!;
    expect(measure(without).panes.get(3)).toEqual({ x: 0.5, y: 0, width: 0.5, height: 1 });
    expect(removePane(single(1), 1)).toBeNull();
    expect(removePane(single(1), 9)).toEqual(single(1));
  });

  it("keeps both sides of a split usable", () => {
    const { panes } = measure(resizeSplit(threePanes, 10, 0));
    expect(panes.get(1)!.width).toBeCloseTo(0.1);
    expect(measure(resizeSplit(threePanes, 11, 0.25)).panes.get(2)!.height).toBe(0.25);
  });

  it("moves between panes", () => {
    expect(neighbour(threePanes, 1, "right")).toBe(2);
    expect(neighbour(threePanes, 3, "left")).toBe(1);
    expect(neighbour(threePanes, 3, "up")).toBe(2);
    expect(neighbour(threePanes, 1, "left")).toBeNull();
    expect(neighbour(threePanes, 2, "up")).toBeNull();
  });
});
