import { reactive, readonly } from "vue";
import {
  describeComputer,
  listHosts,
  THIS_COMPUTER,
  toCommandError,
  type Computer,
  type Host,
} from "../ipc";

const state = reactive({
  hosts: [] as Host[],
  warnings: [] as string[],
  error: "",
  loaded: false,
});

export const hostList = readonly(state);

const thisComputer = reactive<Computer>({ shell: "", windowsBuild: null });

export const computer = readonly(thisComputer);

/** A place where a shell opens. */
export interface Destination {
  alias: string;
  detail: string;
}

/** Rereads the SSH configuration. Cheap enough to run on every window focus. */
export async function refreshHosts() {
  try {
    Object.assign(state, await listHosts(), { error: "" });
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

export async function loadComputer() {
  Object.assign(thisComputer, await describeComputer());
}

function addressOf(host: Host): string {
  const port = host.port === 22 ? "" : `:${host.port}`;
  return `${host.user}@${host.hostname}${port}`;
}

/** Hosts whose name or address contains every word of the query. */
export function matchHosts(query: string): Destination[] {
  const hosts = state.hosts.map((host) => ({ alias: host.alias, detail: addressOf(host) }));
  return hosts.filter((host) => matches(host, query));
}

/** This computer, unless the query is about something else. */
export function matchComputer(query: string): Destination[] {
  const destination = { alias: THIS_COMPUTER, detail: thisComputer.shell };
  return matches(destination, query) ? [destination] : [];
}

function matches({ alias, detail }: Destination, query: string): boolean {
  const text = `${alias} ${detail}`.toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}
