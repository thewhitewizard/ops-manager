import type { ISearchDecorationOptions } from "@xterm/addon-search";
import type { ITheme } from "@xterm/xterm";

export const FONT_NAME = "JetBrains Mono Variable";
export const FONT_FAMILY = `"${FONT_NAME}", "Cascadia Mono", Menlo, monospace`;

export const THEME: ITheme = {
  background: "#1b1b1b",
  foreground: "#dcdbd7",
  cursor: "#dcdbd7",
  cursorAccent: "#1b1b1b",
  selectionBackground: "#4a5460",
  selectionInactiveBackground: "#3a3d40",
  overviewRulerBorder: "#1b1b1b",
  scrollbarSliderBackground: "#ffffff1f",
  scrollbarSliderHoverBackground: "#ffffff38",
  scrollbarSliderActiveBackground: "#ffffff4d",
  black: "#2b2b2a",
  red: "#e0796b",
  green: "#8fbf95",
  yellow: "#d9b56a",
  blue: "#82aad8",
  magenta: "#c195c9",
  cyan: "#7fbcb8",
  white: "#cfcec9",
  brightBlack: "#7c7b77",
  brightRed: "#ee9486",
  brightGreen: "#a8d3ad",
  brightYellow: "#e8ca88",
  brightBlue: "#9fc1e8",
  brightMagenta: "#d5aedc",
  brightCyan: "#9bd1cd",
  brightWhite: "#f3f2ee",
};

export const SEARCH_COLOURS: ISearchDecorationOptions = {
  matchBackground: "#5c4d28",
  matchOverviewRuler: "#d9b56a",
  activeMatchBackground: "#9a7a2e",
  activeMatchColorOverviewRuler: "#f3f2ee",
};
