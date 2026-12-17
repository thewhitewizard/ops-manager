import { reactive, watch } from "vue";

const STORAGE_KEY = "preferences";
const FONT_SIZES = { min: 9, max: 24, initial: 13 };

export type ThemeChoice = "dark" | "light" | "system";
export type Palette = "catppuccin" | "classic";
/** Catppuccin's dark flavours; its light one is Latte. */
export type Flavour = "frappe" | "macchiato" | "mocha";
export type FileIcons = "material" | "simple";

const defaults = {
  theme: "dark" as ThemeChoice,
  palette: "catppuccin" as Palette,
  flavour: "mocha" as Flavour,
  fileIcons: "material" as FileIcons,
  sidebarVisible: true,
  sidebarWidth: 228,
  panelVisible: true,
  panelWidth: 300,
  /** Takes the place of the side panel. */
  assistantVisible: false,
  assistantWidth: 380,
  diskDetails: false,
  /** Whether the list of databases is unfolded in the sidebar. */
  databasesOpen: true,
  remoteControl: true,
  panel: "containers" as
    "containers" | "files" | "sessions" | "tunnels" | "commands" | "routines" | "checks",
  fontSize: FONT_SIZES.initial,
};

function stored(): Partial<typeof defaults> {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}");
  } catch {
    return {};
  }
}

export const preferences = reactive({ ...defaults, ...stored() });

watch(preferences, (value) => localStorage.setItem(STORAGE_KEY, JSON.stringify(value)));

export function showPanel(view: typeof preferences.panel) {
  preferences.panel = view;
  preferences.panelVisible = true;
  preferences.assistantVisible = false;
}

export function togglePanel() {
  preferences.panelVisible = preferences.assistantVisible || !preferences.panelVisible;
  preferences.assistantVisible = false;
}

export function toggleAssistant() {
  preferences.assistantVisible = !preferences.assistantVisible;
}

export function changeFontSize(step: 1 | -1 | 0) {
  const size = step === 0 ? FONT_SIZES.initial : preferences.fontSize + step;
  preferences.fontSize = Math.min(FONT_SIZES.max, Math.max(FONT_SIZES.min, size));
}
