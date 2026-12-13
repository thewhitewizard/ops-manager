import { describe, expect, it } from "vitest";
import type { Container } from "../ipc";
import { groupContainers, healthOf, publishedPorts } from "./containers";

function container(name: string, project: string, state = "running", status = "Up"): Container {
  return { id: name, name, project, state, status, image: "", ports: "", service: "" };
}

describe("containers", () => {
  it("groups by project with problems first and loose containers last", () => {
    const groups = groupContainers([
      container("loose", ""),
      container("web", "shop"),
      container("old", "shop", "exited"),
      container("api", "shop", "running", "Up 2 hours (unhealthy)"),
      container("grafana", "monitoring"),
    ]);
    expect(groups.map((group) => group.project)).toEqual(["monitoring", "shop", null]);
    expect(groups[1]!.containers.map((c) => c.name)).toEqual(["api", "web", "old"]);
  });

  it("reads health from the status", () => {
    expect(healthOf(container("a", "", "running", "Up (healthy)"))).toBe("good");
    expect(healthOf(container("a", "", "running", "Up (health: starting)"))).toBe("busy");
    expect(healthOf(container("a", "", "unheard-of"))).toBe("off");
  });

  it("lists published ports once", () => {
    const ports =
      "0.0.0.0:80->80/tcp, [::]:80->80/tcp, 127.0.0.1:8080->3000/tcp, 5432/tcp, 0.0.0.0:53->53/udp, :::9000-9001->9000-9001/tcp";
    expect(publishedPorts(ports)).toEqual([
      { label: "80", local: false },
      { label: "8080", local: true },
      { label: "53/udp", local: false },
      { label: "9000-9001", local: false },
    ]);
    expect(publishedPorts("")).toEqual([]);
  });
});
