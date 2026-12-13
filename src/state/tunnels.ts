import { openUrl } from "@tauri-apps/plugin-opener";
import { reactive, readonly } from "vue";
import {
  closeTunnel,
  listTunnels,
  openTunnel,
  toCommandError,
  type Tunnel,
  type TunnelTarget,
} from "../ipc";
import { describeTarget, schemeOf, type Endpoint, type Scheme } from "../model/tunnels";
import { preferences } from "./preferences";

const state = reactive({ tunnels: [] as Tunnel[], loaded: false, error: "" });

export const tunnelList = readonly(state) as Readonly<typeof state>;

/** What the list of the core does not know about a tunnel. */
interface Service {
  name: string;
  scheme: Scheme | null;
}

const services = new Map<number, Service>();

export function serviceOf({ id, target }: Tunnel): Service {
  return services.get(id) ?? { name: describeTarget(target), scheme: schemeOf(target.port) };
}

export async function refreshTunnels() {
  try {
    state.tunnels = await listTunnels();
    state.error = "";
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
}

export async function startTunnel(
  alias: string,
  target: TunnelTarget,
  service?: Service,
): Promise<Tunnel> {
  const tunnel = await openTunnel(alias, target);
  if (service) services.set(tunnel.id, service);
  await refreshTunnels();
  return tunnel;
}

/** Opens a port of a container in the browser, or shows where to reach it. */
export async function visit(alias: string, container: string, endpoint: Endpoint) {
  const { port, scheme, target } = endpoint;
  const tunnel = await startTunnel(alias, target, { name: `${container}:${port}`, scheme });
  if (scheme) await browse(tunnel);
  else preferences.panel = "tunnels";
}

export function addressOf(tunnel: Tunnel): string {
  return `localhost:${tunnel.localPort}`;
}

export function browse(tunnel: Tunnel): Promise<void> {
  return openUrl(`${serviceOf(tunnel).scheme ?? "http"}://${addressOf(tunnel)}`);
}

export async function endTunnel({ id }: Tunnel) {
  await closeTunnel(id);
  services.delete(id);
  await refreshTunnels();
}
