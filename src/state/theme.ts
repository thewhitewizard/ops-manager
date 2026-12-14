import { computed, ref, watchEffect } from "vue";
import { openMenu } from "./interface";
import { preferences, type ThemeChoice } from "./preferences";

export type Theme = "dark" | "light";

const CHOICES: [ThemeChoice, string][] = [
  ["dark", "Dark"],
  ["light", "Light"],
  ["system", "Same as the system"],
];

const system = matchMedia("(prefers-color-scheme: light)");
const systemIsLight = ref(system.matches);
system.addEventListener("change", ({ matches }) => (systemIsLight.value = matches));

/** The theme on screen. */
export const theme = computed<Theme>(() => {
  if (preferences.theme !== "system") return preferences.theme;
  return systemIsLight.value ? "light" : "dark";
});

/** Keeps the page in the chosen theme. The colours are in `base.css`. */
export function followTheme() {
  watchEffect(() => (document.documentElement.dataset.theme = theme.value), { flush: "sync" });
}

export function switchTheme() {
  preferences.theme = theme.value === "light" ? "dark" : "light";
}

export function chooseTheme(event: MouseEvent) {
  openMenu(
    event,
    CHOICES.map(([choice, label]) => ({
      label,
      light: preferences.theme === choice ? "good" : "off",
      action: () => (preferences.theme = choice),
    })),
  );
}
