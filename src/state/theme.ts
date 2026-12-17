import { computed, ref, watchEffect } from "vue";
import { schemeOf, type Theme } from "../model/appearance";
import { openMenu, overlay } from "./interface";
import { preferences, type Flavour, type Palette, type ThemeChoice } from "./preferences";

export { schemeOf, type Scheme, type Theme } from "../model/appearance";

export const THEME_CHOICES: [ThemeChoice, string][] = [
  ["dark", "Dark"],
  ["light", "Light"],
  ["system", "Same as the system"],
];

export const PALETTES: [Palette, string][] = [
  ["catppuccin", "Catppuccin"],
  ["classic", "Ops Manager"],
];

export const FLAVOURS: [Flavour, string][] = [
  ["frappe", "Frappé"],
  ["macchiato", "Macchiato"],
  ["mocha", "Mocha"],
];

const system = matchMedia("(prefers-color-scheme: light)");
const systemIsLight = ref(system.matches);
system.addEventListener("change", ({ matches }) => (systemIsLight.value = matches));

/** The theme on screen. */
export const theme = computed<Theme>(() => {
  if (preferences.theme !== "system") return preferences.theme;
  return systemIsLight.value ? "light" : "dark";
});

export const scheme = computed(() =>
  schemeOf(preferences.palette, theme.value, preferences.flavour),
);

/** Keeps the page in the chosen colours. They are in `base.css`. */
export function followTheme() {
  watchEffect(() => (document.documentElement.dataset.theme = scheme.value), { flush: "sync" });
}

export function switchTheme() {
  preferences.theme = theme.value === "light" ? "dark" : "light";
}

export function showAppearance() {
  overlay.dialog = { type: "appearance" };
}

export function chooseTheme(event: MouseEvent) {
  openMenu(event, [
    ...THEME_CHOICES.map(([choice, label]) => ({
      label,
      light: preferences.theme === choice ? ("good" as const) : ("off" as const),
      action: () => (preferences.theme = choice),
    })),
    { label: "Appearance…", separated: true, action: showAppearance },
  ]);
}
