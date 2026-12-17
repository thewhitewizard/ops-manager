import type { ISearchDecorationOptions } from "@xterm/addon-search";
import type { ITheme } from "@xterm/xterm";
import type { Scheme } from "../state/theme";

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

/** Catppuccin's terminal colours, as Orca's port sets them (MIT). */
const LATTE: ITheme = {
  background: "#eff1f5",
  foreground: "#4c4f69",
  cursor: "#dc8a78",
  cursorAccent: "#eff1f5",
  selectionBackground: "#d2d5dd",
  selectionInactiveBackground: "#ccd0da",
  overviewRulerBorder: "#eff1f5",
  scrollbarSliderBackground: "#4c4f693d",
  scrollbarSliderHoverBackground: "#4c4f6966",
  scrollbarSliderActiveBackground: "#4c4f6980",
  black: "#5c5f77",
  red: "#d20f39",
  green: "#40a02b",
  yellow: "#df8e1d",
  blue: "#1e66f5",
  magenta: "#ea76cb",
  cyan: "#179299",
  white: "#acb0be",
  brightBlack: "#6c6f85",
  brightRed: "#de293e",
  brightGreen: "#49af3d",
  brightYellow: "#eea02d",
  brightBlue: "#456eff",
  brightMagenta: "#fe85d8",
  brightCyan: "#2d9fa8",
  brightWhite: "#bcc0cc",
};

const LATTE_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#e9cea9",
  matchOverviewRuler: "#df8e1d",
  activeMatchBackground: "#e5b169",
  activeMatchColorOverviewRuler: "#4c4f69",
};

const FRAPPE: ITheme = {
  background: "#303446",
  foreground: "#c6d0f5",
  cursor: "#f2d5cf",
  cursorAccent: "#303446",
  selectionBackground: "#494e63",
  selectionInactiveBackground: "#414559",
  overviewRulerBorder: "#303446",
  scrollbarSliderBackground: "#c6d0f529",
  scrollbarSliderHoverBackground: "#c6d0f547",
  scrollbarSliderActiveBackground: "#c6d0f55c",
  black: "#51576d",
  red: "#e78284",
  green: "#a6d189",
  yellow: "#e5c890",
  blue: "#8caaee",
  magenta: "#f4b8e4",
  cyan: "#81c8be",
  white: "#a5adce",
  brightBlack: "#626880",
  brightRed: "#e67172",
  brightGreen: "#8ec772",
  brightYellow: "#d9ba73",
  brightBlue: "#7b9ef0",
  brightMagenta: "#f2a4db",
  brightCyan: "#5abfb5",
  brightWhite: "#b5bfe2",
};

const FRAPPE_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#66605c",
  matchOverviewRuler: "#e5c890",
  activeMatchBackground: "#9d8d72",
  activeMatchColorOverviewRuler: "#c6d0f5",
};

const MACCHIATO: ITheme = {
  background: "#24273a",
  foreground: "#cad3f5",
  cursor: "#f4dbd6",
  cursorAccent: "#24273a",
  selectionBackground: "#404459",
  selectionInactiveBackground: "#363a4f",
  overviewRulerBorder: "#24273a",
  scrollbarSliderBackground: "#cad3f529",
  scrollbarSliderHoverBackground: "#cad3f547",
  scrollbarSliderActiveBackground: "#cad3f55c",
  black: "#494d64",
  red: "#ed8796",
  green: "#a6da95",
  yellow: "#eed49f",
  blue: "#8aadf4",
  magenta: "#f5bde6",
  cyan: "#8bd5ca",
  white: "#a5adcb",
  brightBlack: "#5b6078",
  brightRed: "#ec7486",
  brightGreen: "#8ccf7f",
  brightYellow: "#e1c682",
  brightBlue: "#78a1f6",
  brightMagenta: "#f2a9dd",
  brightCyan: "#63cbc0",
  brightWhite: "#b8c0e0",
};

const MACCHIATO_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#615b58",
  matchOverviewRuler: "#eed49f",
  activeMatchBackground: "#9d8f77",
  activeMatchColorOverviewRuler: "#cad3f5",
};

const MOCHA: ITheme = {
  background: "#1e1e2e",
  foreground: "#cdd6f4",
  cursor: "#f5e0dc",
  cursorAccent: "#1e1e2e",
  selectionBackground: "#3b3d4f",
  selectionInactiveBackground: "#313244",
  overviewRulerBorder: "#1e1e2e",
  scrollbarSliderBackground: "#cdd6f429",
  scrollbarSliderHoverBackground: "#cdd6f447",
  scrollbarSliderActiveBackground: "#cdd6f45c",
  black: "#45475a",
  red: "#f38ba8",
  green: "#a6e3a1",
  yellow: "#f9e2af",
  blue: "#89b4fa",
  magenta: "#f5c2e7",
  cyan: "#94e2d5",
  white: "#a6adc8",
  brightBlack: "#585b70",
  brightRed: "#f37799",
  brightGreen: "#89d88b",
  brightYellow: "#ebd391",
  brightBlue: "#74a8fc",
  brightMagenta: "#f2aede",
  brightCyan: "#6bd7ca",
  brightWhite: "#bac2de",
};

const MOCHA_SEARCH: ISearchDecorationOptions = {
  matchBackground: "#605955",
  matchOverviewRuler: "#f9e2af",
  activeMatchBackground: "#a1947b",
  activeMatchColorOverviewRuler: "#cdd6f4",
};

export const THEMES: Record<Scheme, ITheme> = {
  dark: DARK,
  light: LIGHT,
  latte: LATTE,
  frappe: FRAPPE,
  macchiato: MACCHIATO,
  mocha: MOCHA,
};
export const SEARCH_COLOURS: Record<Scheme, ISearchDecorationOptions> = {
  dark: DARK_SEARCH,
  light: LIGHT_SEARCH,
  latte: LATTE_SEARCH,
  frappe: FRAPPE_SEARCH,
  macchiato: MACCHIATO_SEARCH,
  mocha: MOCHA_SEARCH,
};
