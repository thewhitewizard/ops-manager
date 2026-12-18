import { expect, it } from "vitest";
import type { CheckStatus } from "../ipc";
import { describeCheck, describeInterval, healthOf, hostAlert, nameOf, summarize } from "./checks";

const NOW = Date.parse("2026-12-15T12:00:00Z");
const inDays = (days: number) => new Date(NOW + days * 86_400_000 + 3_600_000).toISOString();

function status(change: Partial<CheckStatus> = {}): CheckStatus {
  return {
    id: 1,
    name: "",
    url: "http://localhost:8080/health",
    from: "bookshop-prod",
    expect: null,
    containing: "",
    every: 60,
    enabled: true,
    notify: true,
    state: "up",
    problem: null,
    code: 200,
    millis: 12,
    history: [12],
    certificate: null,
    ending: null,
    checked: null,
    ...change,
  };
}

it("names checks after their address unless told otherwise", () => {
  expect(nameOf(status())).toBe("localhost:8080/health");
  expect(nameOf(status({ url: "https://shop.example.com/" }))).toBe("shop.example.com");
  expect(nameOf(status({ name: " API " }))).toBe("API");
});

it("says how a check is doing", () => {
  expect(describeCheck(status(), NOW)).toBe("200 · 12 ms");
  const secure = status({ from: null, certificate: inDays(64) });
  expect(describeCheck(secure, NOW)).toBe("200 · 12 ms · certificate 64 days");
  const down = status({ state: "down", problem: "Answered 503" });
  expect(describeCheck(down, NOW)).toBe("Answered 503");
  expect(describeCheck(status({ state: "paused" }), NOW)).toBe("Paused");
  const problem = "This server does not allow tunnels";
  const blocked = status({ state: "blocked", problem });
  expect(describeCheck(blocked, NOW)).toBe(problem);
  expect(healthOf(blocked)).toBe("busy");
  expect(summarize([blocked], NOW)).toBeUndefined();
});

it("warns before a certificate ends", () => {
  expect(healthOf(status({ certificate: inDays(64) }))).toBe("good");
  expect(healthOf(status({ certificate: inDays(12), ending: "soon" }))).toBe("busy");
  expect(healthOf(status({ certificate: inDays(3), ending: "now" }))).toBe("bad");
  expect(healthOf(status({ state: "down" }))).toBe("bad");
  expect(healthOf(status({ state: "paused" }))).toBe("off");
  expect(describeCheck(status({ certificate: inDays(-2) }), NOW)).toContain("certificate expired");
});

it("sums up what is wrong", () => {
  expect(summarize([status()], NOW)).toBeUndefined();
  const down = status({ state: "down" });
  expect(summarize([status(), down], NOW)).toEqual({
    text: "localhost:8080/health down",
    health: "bad",
  });
  expect(summarize([down, down], NOW)?.text).toBe("2 checks down");
  const ending = status({
    url: "https://grafana.example.com",
    certificate: inDays(12),
    ending: "soon",
  });
  expect(summarize([status(), ending], NOW)).toEqual({
    text: "grafana.example.com: certificate ends in 12 days",
    health: "busy",
  });
  expect(hostAlert([down], "pi-garage", NOW)).toBeUndefined();
  expect(hostAlert([down], "bookshop-prod", NOW)?.health).toBe("bad");
});

it("writes intervals briefly", () => {
  expect([30, 60, 300, 3600].map(describeInterval)).toEqual(["30 s", "1 min", "5 min", "1 h"]);
});
