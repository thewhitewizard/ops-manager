import { reactive } from "vue";

export interface MenuItem {
  label: string;
  action: () => void;
}

/** Transient interface state: what is open on top of the workspace. */
export const overlay = reactive({
  palette: false,
  menu: null as { x: number; y: number; items: MenuItem[] } | null,
  /** Pane whose find bar is open. */
  searchingPane: null as number | null,
});

export function openMenu(event: MouseEvent, items: MenuItem[]) {
  event.preventDefault();
  overlay.menu = { x: event.clientX, y: event.clientY, items };
}
