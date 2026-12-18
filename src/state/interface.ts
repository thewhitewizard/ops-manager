import { computed, reactive } from "vue";
import type {
  Check,
  Container,
  Database,
  ListedCommand,
  Routine,
  SavedCommand,
  TmuxWindow,
} from "../ipc";
import type { Health } from "../model/containers";
import type { SessionGroup } from "../model/sessions";
import { currentQuestion } from "./questions";
import type { Target } from "./workspace";

export interface MenuItem {
  label: string;
  action: () => void;
  /** Whether a line separates it from the items above. */
  separated?: boolean;
  /** Why it cannot be chosen, if it cannot. */
  disabled?: string;
  light?: Health;
}

export type Dialog =
  | { type: "editCommand"; command: SavedCommand }
  /** Asks for what a command needs before running or scheduling it. */
  | { type: "prepareCommand"; command: ListedCommand; purpose: Target | "schedule" | "broadcast" }
  | { type: "editRoutine"; routine: Routine }
  | { type: "results"; routine: number }
  /** Creates a session too, unless one is given. */
  | { type: "newWindow"; alias: string; session?: SessionGroup }
  | { type: "launchClaude"; alias: string; folder?: string }
  | { type: "newProject"; alias: string }
  | { type: "hostConnections"; alias: string }
  | { type: "cleanUpDocker"; alias: string }
  | { type: "newTunnel" }
  | { type: "editDatabase"; database: Database }
  /** `problem` says why the last one was refused. */
  | {
      type: "databasePassword";
      database: Database;
      problem: string;
      answer: (password: string | null) => void;
    }
  | { type: "editCheck"; check: Check }
  | { type: "appearance" }
  | {
      type: "controlContainers";
      alias: string;
      action: "stop" | "restart";
      name: string;
      containers: Container[];
      confirm: () => void;
    }
  | { type: "sendFiles"; alias: string; folder: string; sources: string[] }
  | { type: "confirmBroadcast"; script: string; hosts: string[]; confirm: () => void }
  | { type: "closeWindow"; alias: string; window: TmuxWindow };

/** Colours offered above the items of a menu. */
export interface MenuColours {
  current?: string;
  choose: (colour: string) => void;
}

/** Transient interface state: what is open on top of the workspace. */
export const overlay = reactive({
  palette: null as "hosts" | "commands" | null,
  dialog: null as Dialog | null,
  menu: null as { x: number; y: number; items: MenuItem[]; colours?: MenuColours } | null,
  /** Pane whose find bar is open. */
  searchingPane: null as number | null,
});

/** Whether something has the keyboard instead of the terminals. */
export const covered = computed(
  () => overlay.palette !== null || overlay.dialog !== null || currentQuestion.value !== undefined,
);

export function openMenu(event: MouseEvent, items: MenuItem[], colours?: MenuColours) {
  event.preventDefault();
  overlay.menu = { x: event.clientX, y: event.clientY, items, colours };
}
