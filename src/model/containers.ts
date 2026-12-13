import type { Container } from "../ipc";

export type Health = "good" | "busy" | "bad" | "off";

export interface ContainerGroup {
  /** Compose project, or null for containers started by hand. */
  project: string | null;
  containers: Container[];
}

export interface PublishedPort {
  label: string;
  /** Only reachable from the server itself. */
  local: boolean;
}

const STATES: Record<string, Health> = {
  running: "good",
  restarting: "busy",
  created: "busy",
  removing: "busy",
  paused: "busy",
  dead: "bad",
  exited: "off",
};

const HEALTH_ORDER: Health[] = ["bad", "busy", "good", "off"];

export function healthOf(container: Container): Health {
  if (container.status.includes("(unhealthy)")) return "bad";
  if (container.status.includes("(health: starting)")) return "busy";
  return STATES[container.state] ?? "off";
}

/** Groups by project, by name, with loose containers last and problems first. */
export function groupContainers(containers: Container[]): ContainerGroup[] {
  const groups = new Map<string, Container[]>();
  for (const container of containers) {
    const group = groups.get(container.project);
    if (group) group.push(container);
    else groups.set(container.project, [container]);
  }
  const rank = (container: Container) => HEALTH_ORDER.indexOf(healthOf(container));
  return [...groups]
    .sort(([a], [b]) => Number(!a) - Number(!b) || a.localeCompare(b))
    .map(([project, members]) => ({
      project: project || null,
      containers: members.sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name)),
    }));
}

/** Ports published on the host, without the IPv4/IPv6 duplicates. */
export function publishedPorts(ports: string): PublishedPort[] {
  const published = new Map<string, PublishedPort>();
  for (const mapping of ports.split(", ")) {
    const match = /^(.*):([\d-]+)->[\d-]+\/(\w+)$/.exec(mapping);
    if (!match) continue;
    const [, address, port, protocol] = match;
    const label = protocol === "tcp" ? port! : `${port}/${protocol}`;
    const local = address === "127.0.0.1" || address === "[::1]" || address === "::1";
    const known = published.get(label);
    published.set(label, { label, local: local && (known?.local ?? true) });
  }
  return [...published.values()];
}

/** Docker's status without what the status dot already says. */
export function shortStatus(status: string): string {
  return status.replace(" (healthy)", "").replace("(unhealthy)", "· unhealthy");
}
