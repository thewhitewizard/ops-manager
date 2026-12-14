import { describe, expect, it } from "vitest";
import type { Tunnel, TunnelTarget } from "../ipc";
import { endpointsOf, placesOf, schemeOf } from "./tunnels";

const portsOf = (ports: string) => endpointsOf({ name: "web", ports });

describe("tunnels", () => {
  it("goes through the published port, as the host sees it", () => {
    expect(portsOf("0.0.0.0:80->8000/tcp, [::]:80->8000/tcp")).toEqual([
      { port: 80, target: { type: "address", host: "127.0.0.1", port: 80 }, scheme: "http" },
    ]);
    const hosts = portsOf("10.0.0.5:81->81/tcp, [::1]:82->82/tcp, :::83->83/tcp");
    expect(hosts.map(({ target }) => target)).toEqual([
      { type: "address", host: "10.0.0.5", port: 81 },
      { type: "address", host: "::1", port: 82 },
      { type: "address", host: "127.0.0.1", port: 83 },
    ]);
  });

  it("goes to the container when nothing is published", () => {
    expect(portsOf("8443/tcp, 127.0.0.1:5433->5432/tcp, 53/udp")).toEqual([
      { port: 5433, target: { type: "address", host: "127.0.0.1", port: 5433 }, scheme: null },
      { port: 8443, target: { type: "container", name: "web", port: 8443 }, scheme: "https" },
    ]);
    expect(portsOf("")).toEqual([]);
  });

  it("expands ranges", () => {
    const ports = portsOf("0.0.0.0:9000-9001->5671-5672/tcp, 15671-15672/tcp");
    expect(ports.map(({ port }) => port)).toEqual([9000, 9001, 15671, 15672]);
    expect(ports.map(({ scheme }) => scheme)).toEqual([null, null, "http", "http"]);
  });

  it("keeps closed favorites and lists other tunnels after them", () => {
    const target = (port: number): TunnelTarget => ({ type: "address", host: "127.0.0.1", port });
    const tunnel = (id: number, alias: string, port: number): Tunnel => ({
      id,
      alias,
      target: target(port),
      localPort: port,
      problem: null,
    });
    const favorite = (alias: string) =>
      ({ alias, target: target(3000), name: "grafana", scheme: "http" }) as const;
    const places = placesOf(
      [favorite("pi"), favorite("vps")],
      [tunnel(1, "pi", 5432), tunnel(2, "vps", 3000)],
      () => ({ name: "db", scheme: null }),
    );
    expect(
      places.map(({ alias, name, favorite, tunnel }) => [alias, name, favorite, tunnel?.id]),
    ).toEqual([
      ["pi", "grafana", true, undefined],
      ["vps", "grafana", true, 2],
      ["pi", "db", false, 1],
    ]);
  });

  it("knows what a browser can open", () => {
    expect([3000, 443, 5432].map(schemeOf)).toEqual(["http", "https", null]);
  });
});
