import { expect, it } from "vitest";
import css from "./base.css?raw";

function coloursOf(block: string): Record<string, string> {
  return Object.fromEntries(
    [...block.matchAll(/--([\w-]+): (#[0-9a-f]{6});/g)].map((found) => [found[1], found[2]]),
  );
}

function luminance(colour: string): number {
  const [red, green, blue] = [1, 3, 5].map((start) => {
    const value = parseInt(colour.slice(start, start + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)];
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** Each theme's colours, over those of the dark one it starts from. */
function themes(): Record<string, Record<string, string>> {
  const found: Record<string, Record<string, string>> = {};
  for (const [, name, block] of css.matchAll(/:root(?:\[data-theme="(\w+)"\])? \{([^}]*)\}/g)) {
    found[name ?? "dark"] = { ...found.dark, ...coloursOf(block!) };
  }
  return found;
}

it("has every theme", () => {
  expect(Object.keys(themes())).toEqual(["dark", "light", "latte", "frappe", "macchiato", "mocha"]);
});

it("keeps text readable in every theme", () => {
  for (const [name, theme] of Object.entries(themes())) {
    for (const surface of ["terminal", "chrome", "overlay"]) {
      for (const text of ["text", "text-muted", "text-faint", "accent", "good", "warn", "bad"]) {
        const ratio = contrast(theme[text]!, theme[`surface-${surface}`]!);
        expect(ratio, `${name}: ${text} on ${surface}`).toBeGreaterThan(4);
      }
    }
  }
  // Softer than black on white, which is 21.
  const { light, latte } = themes();
  for (const theme of [light!, latte!]) {
    expect(contrast(theme.text!, theme["surface-terminal"]!)).toBeLessThan(12);
  }
});
