import type { Container, Favorite, Tunnel, TunnelTarget } from "../ipc";
import type { Health } from "./containers";

export type Scheme = "http" | "https";

/** A port of a container that a tunnel can lead to. */
export interface Endpoint {
  /** The port people know it by: the published one, if any. */
  port: number;
  target: TunnelTarget;
  /** How a browser opens it, or null when it is not for browsers. */
  scheme: Scheme | null;
}

const HTTPS = new Set([443, 6443, 8443, 9443]);

/** Well-known ports no browser can talk to: databases, queues, mail, SSH… */
const NOT_WEB = new Set([
  21, 22, 25, 53, 110, 143, 389, 465, 587, 636, 993, 995, 1433, 1521, 1883, 2181, 2379, 2380, 3306,
  4222, 4369, 5432, 5671, 5672, 6379, 6380, 8883, 9042, 9092, 11211, 25672, 26257, 27017, 33060,
]);

const ANY_ADDRESS = new Set(["0.0.0.0", "::", ""]);

export function schemeOf(port: number): Scheme | null {
  if (NOT_WEB.has(port)) return null;
  return HTTPS.has(port) ? "https" : "http";
}

/** The TCP ports of a container, those published on its host first. */
export function endpointsOf(container: Pick<Container, "name" | "ports">): Endpoint[] {
  const published = new Map<number, Endpoint>();
  const inside = new Map<number, Endpoint>();
  for (const mapping of container.ports.split(", ")) {
    const match = /^(?:(.*):([\d-]+)->)?([\d-]+)\/tcp$/.exec(mapping);
    if (!match) continue;
    const [, address, outer, inner] = match;
    const innerPorts = expand(inner!);
    if (outer === undefined) {
      for (const port of innerPorts) {
        const target: TunnelTarget = { type: "container", name: container.name, port };
        inside.set(port, { port, target, scheme: schemeOf(port) });
      }
      continue;
    }
    const bare = address!.replace(/^\[|\]$/g, "");
    const host = ANY_ADDRESS.has(bare) ? "127.0.0.1" : bare;
    expand(outer).forEach((port, index) => {
      if (published.has(port)) return;
      const target: TunnelTarget = { type: "address", host, port };
      published.set(port, { port, target, scheme: schemeOf(innerPorts[index] ?? port) });
    });
  }
  return [...published.values(), ...inside.values()];
}

/** Docker writes neighbouring ports as a range, such as `9000-9001`. */
function expand(range: string): number[] {
  const [first, last = first] = range.split("-").map(Number) as [number, number?];
  return Array.from({ length: last! - first + 1 }, (_, index) => first + index);
}

export function describeTarget(target: TunnelTarget): string {
  return target.type === "container"
    ? `${target.name}:${target.port}`
    : `${target.host}:${target.port}`;
}

/** A place a tunnel leads to, or could: a favorite stays when it is closed. */
export interface Place extends Favorite {
  key: string;
  favorite: boolean;
  tunnel?: Tunnel;
}

export function keyOf(alias: string, target: TunnelTarget): string {
  return `${alias} ${target.type} ${describeTarget(target)}`;
}

/** Favorites, open or not, then the other open tunnels. */
export function placesOf(
  favorites: Favorite[],
  tunnels: Tunnel[],
  describe: (tunnel: Tunnel) => Pick<Favorite, "name" | "scheme">,
): Place[] {
  const open = new Map(tunnels.map((tunnel) => [keyOf(tunnel.alias, tunnel.target), tunnel]));
  const places: Place[] = favorites.map((favorite) => {
    const key = keyOf(favorite.alias, favorite.target);
    const tunnel = open.get(key);
    open.delete(key);
    return { ...favorite, key, favorite: true, tunnel };
  });
  for (const [key, tunnel] of open) {
    const { alias, target } = tunnel;
    places.push({ alias, target, ...describe(tunnel), key, favorite: false, tunnel });
  }
  return places;
}

export function healthOf({ tunnel }: Place): Health {
  if (!tunnel) return "off";
  return tunnel.problem ? "bad" : "good";
}
