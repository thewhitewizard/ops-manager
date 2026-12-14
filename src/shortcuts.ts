import { covered, overlay } from "./state/interface";
import { changeFontSize, preferences, toggleAssistant, togglePanel } from "./state/preferences";
import {
  activateTab,
  activePane,
  closePane,
  cycleTabs,
  duplicateActive,
  moveFocus,
  tabs,
} from "./state/workspace";

export const isMac = navigator.userAgent.includes("Mac");

type Action = () => void;

/**
 * Application shortcuts use Ctrl+Shift (Cmd on macOS): everything else belongs
 * to the program running in the terminal.
 */
const actions: Record<string, Action> = {
  t: () => (activePane.value?.alias ? duplicateActive("tab") : openPalette()),
  p: openPalette,
  k: openCommands,
  d: () => duplicateActive("row"),
  e: () => duplicateActive("column"),
  w: () => activePane.value && closePane(activePane.value.id),
  f: () => (overlay.searchingPane = activePane.value?.id ?? null),
  b: () => (preferences.sidebarVisible = !preferences.sidebarVisible),
  j: togglePanel,
  i: toggleAssistant,
  arrowleft: () => moveFocus("left"),
  arrowright: () => moveFocus("right"),
  arrowup: () => moveFocus("up"),
  arrowdown: () => moveFocus("down"),
};

export function openPalette() {
  overlay.palette = "hosts";
}

export function openCommands() {
  overlay.palette = "commands";
}

export function shortcutLabel(key: string): string {
  return isMac ? `⌘${key}` : `Ctrl+Shift+${key}`;
}

function actionFor(event: KeyboardEvent): Action | undefined {
  if (event.altKey) return undefined;
  if (event.ctrlKey && event.key === "Tab") return () => cycleTabs(event.shiftKey ? -1 : 1);

  const primary = isMac ? event.metaKey : event.ctrlKey;
  if (!primary) return undefined;
  if (event.key === "+" || event.key === "=") return () => changeFontSize(1);
  if (!event.shiftKey && event.key === "-") return () => changeFontSize(-1);
  // By position: digits need Shift on some layouts, such as AZERTY.
  const digit = /^Digit(\d)$/.exec(event.code)?.[1];
  if (digit && !event.shiftKey) {
    if (digit === "0") return () => changeFontSize(0);
    const tab = tabs.value[Number(digit) - 1];
    return tab && (() => activateTab(tab.id));
  }
  return isMac || event.shiftKey ? actions[event.key.toLowerCase()] : undefined;
}

export function installShortcuts() {
  // Capturing, so the terminal never sees these keys.
  window.addEventListener(
    "keydown",
    (event) => {
      const action = covered.value ? undefined : actionFor(event);
      if (action) {
        event.preventDefault();
        event.stopPropagation();
        action();
      } else if (event.key === "F5" || (event.ctrlKey && event.key === "r")) {
        // The terminal may use these; the web view must not reload.
        event.preventDefault();
      }
    },
    { capture: true },
  );
  window.addEventListener("contextmenu", (event) => event.preventDefault());
}
