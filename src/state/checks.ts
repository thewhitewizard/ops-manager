import { computed, reactive, ref } from "vue";
import {
  listChecks,
  onChecksChanged,
  runCheck,
  toCommandError,
  type Check,
  type CheckStatus,
} from "../ipc";
import { activeHost } from "./workspace";

const CLOCK_STEP_MS = 60_000;

const state = reactive({ checks: [] as CheckStatus[], error: "", loaded: false });

export const checkList: Readonly<typeof state> = state;

/** The time, a minute at a time: enough for the days left on a certificate. */
const clock = ref(Date.now());
export const now = computed(() => clock.value);

async function refresh() {
  try {
    state.checks = await listChecks();
    state.error = "";
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

export async function followChecks() {
  window.setInterval(() => (clock.value = Date.now()), CLOCK_STEP_MS);
  await onChecksChanged(() => void refresh());
  await refresh();
}

/** Applies a change and shows its failure in the list, if any. */
export async function attempt(change: Promise<unknown>) {
  try {
    await change;
  } catch (error) {
    state.error = toCommandError(error).message;
  }
}

export function checkNow(id: number) {
  return attempt(runCheck(id));
}

export function newCheck(): Check {
  const alias = activeHost.value;
  return {
    id: 0,
    name: "",
    url: alias ? "http://localhost:8080/health" : "https://",
    from: alias ?? null,
    expect: null,
    containing: "",
    every: 60,
    enabled: true,
    notify: true,
  };
}
