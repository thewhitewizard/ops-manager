import { openUrl } from "@tauri-apps/plugin-opener";
import { computed, reactive, readonly } from "vue";
import {
  closeTunnel,
  deleteFavorite,
  listFavorites,
  listTunnels,
  openTunnel,
  saveFavorite,
  toCommandError,
  type Favorite,
  type Tunnel,
  type TunnelTarget,
} from "../ipc";
import { describeTarget, placesOf, schemeOf, type Endpoint, type Place } from "../model/tunnels";
import { showPanel } from "./preferences";

const state = reactive({
  tunnels: [] as Tunnel[],
  favorites: [] as Favorite[],
  loaded: false,
  error: "",
});

export const tunnelList = readonly(state) as Readonly<typeof state>;

/** What the list of the core does not know about a tunnel. */
type Service = Pick<Favorite, "name" | "scheme">;

const services = new Map<number, Service>();

export const places = computed(() => placesOf(state.favorites, state.tunnels, serviceOf));

function serviceOf({ id, target }: Tunnel): Service {
  return services.get(id) ?? { name: describeTarget(target), scheme: schemeOf(target.port) };
}

export async function refreshTunnels() {
  state.tunnels = await listTunnels();
}

async function refreshFavorites() {
  state.favorites = await listFavorites();
}

export async function loadTunnels() {
  await attempt(Promise.all([refreshTunnels(), refreshFavorites()]));
  state.loaded = true;
}

/** Waits for an action and shows its failure in the list, if any. */
export async function attempt(action: Promise<unknown>): Promise<boolean> {
  state.error = "";
  try {
    await action;
    return true;
  } catch (error) {
    state.error = toCommandError(error).message;
    return false;
  }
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

/** Opens a place in the browser, or shows where to reach it. */
async function visit({ alias, target, name, scheme }: Favorite) {
  const tunnel = await startTunnel(alias, target, { name, scheme });
  if (scheme) await openUrl(`${scheme}://${addressOf(tunnel)}`);
  else showPanel("tunnels");
}

export function visitPort(alias: string, container: string, endpoint: Endpoint) {
  const { port, scheme, target } = endpoint;
  return visit({ alias, target, name: `${container}:${port}`, scheme });
}

export async function visitPlace(place: Place) {
  // The list is where a failure shows.
  if (!(await attempt(visit(place)))) showPanel("tunnels");
}

export function addressOf(tunnel: Tunnel): string {
  return `localhost:${tunnel.localPort}`;
}

export async function endTunnel({ id }: Tunnel) {
  await closeTunnel(id);
  services.delete(id);
  await refreshTunnels();
}

export async function toggleFavorite(place: Place) {
  const { alias, target, name, scheme } = place;
  if (place.favorite) await deleteFavorite(place);
  else await saveFavorite({ alias, target, name, scheme });
  // An open tunnel keeps its name once it is not a favorite any more.
  if (place.tunnel) services.set(place.tunnel.id, { name, scheme });
  await refreshFavorites();
}
