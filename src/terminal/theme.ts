import type { ISearchDecorationOptions } from "@xterm/addon-search";
import type { ITheme } from "@xterm/xterm";
import type { Theme } from "../state/theme";

export const FONT_NAME = "JetBrains Mono Variable";
export const FONT_FAMILY = `"${FONT_NAME}", "Cascadia Mono", Menlo, monospace`;

const DARK: ITheme = {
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

const DARK_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#5c4d28",
  matchOverviewRuler: "#d9b56a",
  activeMatchBackground: "#9a7a2e",
  activeMatchColorOverviewRuler: "#f3f2ee",
};

/**
 * Programs write in `white` as often as they paint with it. It stays pale, for
 * backgrounds; text too close to what is behind it is darkened by xterm.
 */
const LIGHT: ITheme = {
  background: "#f4f1ea",
  foreground: "#35332e",
  cursor: "#35332e",
  cursorAccent: "#f4f1ea",
  selectionBackground: "#c9d8e6",
  selectionInactiveBackground: "#dcdcd6",
  overviewRulerBorder: "#f4f1ea",
  scrollbarSliderBackground: "#463c2833",
  scrollbarSliderHoverBackground: "#463c2859",
  scrollbarSliderActiveBackground: "#463c2873",
  black: "#35332e",
  red: "#a93f32",
  green: "#3a6b45",
  yellow: "#7c560d",
  blue: "#386593",
  magenta: "#7f4a88",
  cyan: "#256a68",
  white: "#d5d0c4",
  brightBlack: "#68655d",
  brightRed: "#bd4a3b",
  brightGreen: "#447a50",
  brightYellow: "#8c6314",
  brightBlue: "#4273a6",
  brightMagenta: "#90589a",
  brightCyan: "#2f7a77",
  brightWhite: "#fbf9f5",
};

const LIGHT_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#efdda6",
  matchOverviewRuler: "#b98a2b",
  activeMatchBackground: "#e2b95f",
  activeMatchColorOverviewRuler: "#35332e",
};

export const THEMES: Record<Theme, ITheme> = { dark: DARK, light: LIGHT };
export const SEARCH_COLOURS: Record<Theme, ISearchDecorationOptions> = {
  dark: DARK_SEARCH,
  light: LIGHT_SEARCH,
};
