import type { Flavour, Palette } from "../state/preferences";

/** Whether the screen is dark or light, whatever its colours. */
export type Theme = "dark" | "light";
/** The colours on screen: Ops Manager's own, or a Catppuccin flavour. */
export type Scheme = Theme | "latte" | Flavour;

/** What `palette` looks like in `theme`. */
export function schemeOf(palette: Palette, theme: Theme, flavour: Flavour): Scheme {
  if (palette === "classic") return theme;
  return theme === "light" ? "latte" : flavour;
}
