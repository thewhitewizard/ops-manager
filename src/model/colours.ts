/** A colour to tell a tab apart. */
export interface TabColour {
  name: string;
  value: string;
}

/**
 * The hues Windows Terminal offers, softened a little: a row of tabs in pure
 * lime, yellow and magenta would hurt the eyes.
 */
export const TAB_COLOURS: readonly TabColour[] = [
  { name: "Red", value: "#c4434f" },
  { name: "Steel blue", value: "#4a77a5" },
  { name: "Sea green", value: "#44a370" },
  { name: "Orange", value: "#e48a2f" },
  { name: "Raspberry", value: "#b94b8b" },
  { name: "Blue", value: "#3b8ae0" },
  { name: "Green", value: "#5cae4b" },
  { name: "Yellow", value: "#e5cb45" },
  { name: "Violet", value: "#8b58c8" },
  { name: "Slate", value: "#6e68c2" },
  { name: "Lime", value: "#93d152" },
  { name: "Tan", value: "#c9ab85" },
  { name: "Magenta", value: "#cc5fcc" },
  { name: "Cyan", value: "#43c4c4" },
  { name: "Sky", value: "#88bfe5" },
  { name: "Grey", value: "#9b9b9b" },
];

const DARK_INK = "#1b1b1b";
const LIGHT_INK = "#ffffff";

/** Relative luminance of a colour written #rrggbb, as WCAG defines it. */
export function luminance(colour: string): number {
  const [red, green, blue] = [1, 3, 5].map((start) => {
    const channel = parseInt(colour.slice(start, start + 2), 16) / 255;
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red! + 0.7152 * green! + 0.0722 * blue!;
}

export function contrast(first: string, second: string): number {
  const [light, dark] = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (light! + 0.05) / (dark! + 0.05);
}

/** The text colour that reads best on a background. */
export function inkOn(background: string): string {
  return contrast(background, DARK_INK) >= contrast(background, LIGHT_INK) ? DARK_INK : LIGHT_INK;
}
