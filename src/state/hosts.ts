import { reactive, readonly } from "vue";
import { listHosts, toCommandError, type Host } from "../ipc";

const state = reactive({
  hosts: [] as Host[],
  warnings: [] as string[],
  error: "",
  loaded: false,
});

export const hostList = readonly(state);

/** Rereads the SSH configuration. Cheap enough to run on every window focus. */
export async function refreshHosts() {
  try {
    Object.assign(state, await listHosts(), { error: "" });
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

export function addressOf(host: Host): string {
  const port = host.port === 22 ? "" : `:${host.port}`;
  return `${host.user}@${host.hostname}${port}`;
}

/** Hosts whose name or address contains every word of the query. */
export function matchHosts(hosts: readonly Host[], query: string): Host[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return hosts.filter((host) => {
    const text = `${host.alias} ${addressOf(host)}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
}
