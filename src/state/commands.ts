import { reactive } from "vue";
import { listCommands, toCommandError, type ListedCommand, type SavedCommand } from "../ipc";
import { containersOf } from "./containers";
import { overlay } from "./interface";
import { activePane, runScript, type Target } from "./workspace";

const STORAGE_KEY = "values";
const REMEMBERED_VALUES = 5;

const state = reactive({ commands: [] as ListedCommand[], error: "", loaded: false });

export const commandList: Readonly<typeof state> = state;

export async function refreshCommands() {
  try {
    state.commands = await listCommands();
    state.error = "";
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

/** Commands whose name or script contains every word of the query. */
export function matchCommands(commands: readonly ListedCommand[], query: string): ListedCommand[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return commands.filter((command) => {
    const text = `${command.name} ${command.script}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}

/** Runs a command at once, or asks first for what it needs. */
export function runCommand(command: ListedCommand, target: Target) {
  const pane = activePane.value;
  if (pane?.alias && !command.variables.length) runScript(pane.alias, command.script, target);
  else overlay.dialog = { type: "prepareCommand", command, purpose: target };
}

export function newCommand(): SavedCommand {
  return { id: 0, name: "", script: "" };
}

/** Last values given to variables, by host and name, latest first. */
function remembered(): Record<string, string[]> {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}");
  } catch {
    return {};
  }
}

const keyOf = (alias: string, variable: string) => `${alias}/${variable}`;

export function rememberValues(alias: string, values: Record<string, string>) {
  const all = remembered();
  for (const [variable, value] of Object.entries(values)) {
    const key = keyOf(alias, variable);
    const others = (all[key] ?? []).filter((known) => known !== value);
    all[key] = [value, ...others].slice(0, REMEMBERED_VALUES);
  }
  localStorage.setItem(STORAGE_KEY, JSON.stringify(all));
}

/** The value to start from: never a guess, as the command may be destructive. */
export function lastValue(alias: string, variable: string): string {
  return remembered()[keyOf(alias, variable)]?.[0] ?? "";
}

/** Likely values of a variable: the last ones, then what runs on the host. */
export function suggestValues(alias: string, variable: string): string[] {
  const containers = containersOf(alias).value;
  const running: Record<string, string[]> = {
    project: containers.map((container) => container.project),
    service: containers.map((container) => container.service),
    container: containers.map((container) => container.name),
  };
  const last = remembered()[keyOf(alias, variable)] ?? [];
  return [...new Set([...last, ...(running[variable.toLowerCase()] ?? [])])].filter(Boolean);
}
