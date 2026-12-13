/**
 * Split layout of a tab, as an immutable binary tree.
 *
 * Panes are drawn from the rectangles computed here rather than from nested
 * elements, so reshaping the tree never recreates a terminal.
 */

export type Axis = "row" | "column";
export type Direction = "left" | "right" | "up" | "down";

export type Layout = PaneNode | SplitNode;

interface PaneNode {
  kind: "pane";
  pane: number;
}

interface SplitNode {
  kind: "split";
  id: number;
  axis: Axis;
  /** Share of the first child, between 0 and 1. */
  ratio: number;
  first: Layout;
  second: Layout;
}

/** Fractions of the tab area. */
export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Divider {
  split: number;
  axis: Axis;
  /** Area shared by the two children. */
  area: Rect;
  ratio: number;
}

const MIN_RATIO = 0.1;

export function single(pane: number): Layout {
  return { kind: "pane", pane };
}

export function panesOf(layout: Layout): number[] {
  return layout.kind === "pane"
    ? [layout.pane]
    : [...panesOf(layout.first), ...panesOf(layout.second)];
}

/** Puts `added` after `pane` along `axis`. `split` identifies the new divider. */
export function splitPane(
  layout: Layout,
  pane: number,
  axis: Axis,
  added: number,
  split: number,
): Layout {
  if (layout.kind === "pane") {
    if (layout.pane !== pane) return layout;
    return { kind: "split", id: split, axis, ratio: 0.5, first: layout, second: single(added) };
  }
  return {
    ...layout,
    first: splitPane(layout.first, pane, axis, added, split),
    second: splitPane(layout.second, pane, axis, added, split),
  };
}

/** Removes a pane, giving its room to its sibling. Null when nothing is left. */
export function removePane(layout: Layout, pane: number): Layout | null {
  if (layout.kind === "pane") return layout.pane === pane ? null : layout;
  const first = removePane(layout.first, pane);
  const second = removePane(layout.second, pane);
  if (!first) return second;
  if (!second) return first;
  return { ...layout, first, second };
}

export function resizeSplit(layout: Layout, split: number, ratio: number): Layout {
  if (layout.kind === "pane") return layout;
  if (layout.id === split) {
    return { ...layout, ratio: Math.min(1 - MIN_RATIO, Math.max(MIN_RATIO, ratio)) };
  }
  return {
    ...layout,
    first: resizeSplit(layout.first, split, ratio),
    second: resizeSplit(layout.second, split, ratio),
  };
}

export function measure(layout: Layout): { panes: Map<number, Rect>; dividers: Divider[] } {
  const panes = new Map<number, Rect>();
  const dividers: Divider[] = [];
  const visit = (node: Layout, area: Rect) => {
    if (node.kind === "pane") {
      panes.set(node.pane, area);
      return;
    }
    const { axis, ratio } = node;
    dividers.push({ split: node.id, axis, area, ratio });
    if (axis === "row") {
      const width = area.width * ratio;
      visit(node.first, { ...area, width });
      visit(node.second, { ...area, x: area.x + width, width: area.width - width });
    } else {
      const height = area.height * ratio;
      visit(node.first, { ...area, height });
      visit(node.second, { ...area, y: area.y + height, height: area.height - height });
    }
  };
  visit(layout, { x: 0, y: 0, width: 1, height: 1 });
  return { panes, dividers };
}

/** The closest pane in a direction, preferring the one facing the middle. */
export function neighbour(layout: Layout, pane: number, direction: Direction): number | null {
  const { panes } = measure(layout);
  const from = panes.get(pane);
  if (!from) return null;
  const horizontal = direction === "left" || direction === "right";
  const centre = horizontal ? from.y + from.height / 2 : from.x + from.width / 2;

  let best: { pane: number; gap: number; offset: number } | null = null;
  for (const [candidate, rect] of panes) {
    if (candidate === pane) continue;
    const gap = {
      left: from.x - (rect.x + rect.width),
      right: rect.x - (from.x + from.width),
      up: from.y - (rect.y + rect.height),
      down: rect.y - (from.y + from.height),
    }[direction];
    if (gap < -1e-6) continue;
    const [start, size] = horizontal ? [rect.y, rect.height] : [rect.x, rect.width];
    const offset = Math.max(start - centre, centre - (start + size), 0);
    if (
      !best ||
      offset < best.offset - 1e-6 ||
      (Math.abs(offset - best.offset) < 1e-6 && gap < best.gap)
    ) {
      best = { pane: candidate, gap, offset };
    }
  }
  return best?.pane ?? null;
}
