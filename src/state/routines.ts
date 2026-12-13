import { reactive } from "vue";
import {
  listRoutines,
  onRoutinesChanged,
  runRoutine,
  toCommandError,
  type Routine,
  type RoutineStatus,
} from "../ipc";
import { activePane } from "./workspace";

const DEFAULT_KEPT_RESULTS = 100;

const state = reactive({ routines: [] as RoutineStatus[], error: "", loaded: false });

export const routineList: Readonly<typeof state> = state;

async function refresh() {
  try {
    state.routines = await listRoutines();
    state.error = "";
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

export async function followRoutines() {
  await onRoutinesChanged(() => void refresh());
  await refresh();
}

/** Applies a change and shows its failure in the list, if any. */
export async function attempt(change: Promise<void>) {
  try {
    await change;
  } catch (error) {
    state.error = toCommandError(error).message;
  }
}

export function runNow(id: number) {
  return attempt(runRoutine(id));
}

export function newRoutine(from: Partial<Routine> = {}): Routine {
  const alias = activePane.value?.alias;
  return {
    id: 0,
    name: "",
    hosts: alias ? [alias] : [],
    script: "",
    schedule: { type: "days", at: "08:00", days: [1, 2, 3, 4, 5, 6, 7] },
    enabled: true,
    keep: DEFAULT_KEPT_RESULTS,
    ...from,
  };
}
