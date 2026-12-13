import { computed, reactive } from "vue";
import type { ListedCommand, Routine, SavedCommand } from "../ipc";
import { currentQuestion } from "./questions";
import type { Target } from "./workspace";

export interface MenuItem {
  label: string;
  action: () => void;
}

export type Dialog =
  | { type: "editCommand"; command: SavedCommand }
  /** Asks for what a command needs before running or scheduling it. */
  | { type: "prepareCommand"; command: ListedCommand; purpose: Target | "schedule" }
  | { type: "editRoutine"; routine: Routine }
  | { type: "results"; routine: number };

/** Transient interface state: what is open on top of the workspace. */
export const overlay = reactive({
  palette: null as "hosts" | "commands" | null,
  dialog: null as Dialog | null,
  menu: null as { x: number; y: number; items: MenuItem[] } | null,
  /** Pane whose find bar is open. */
  searchingPane: null as number | null,
});

/** Whether something has the keyboard instead of the terminals. */
export const covered = computed(
  () => overlay.palette !== null || overlay.dialog !== null || currentQuestion.value !== undefined,
);

export function openMenu(event: MouseEvent, items: MenuItem[]) {
  event.preventDefault();
  overlay.menu = { x: event.clientX, y: event.clientY, items };
}
