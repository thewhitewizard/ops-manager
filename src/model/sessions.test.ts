import { describe, expect, it } from "vitest";
import type { TmuxWindow } from "../ipc";
import { describeWindow, groupWindows, healthOf, titleOf } from "./sessions";

const window = (changes: Partial<TmuxWindow>): TmuxWindow => ({
  session: 0,
  window: 0,
  sessionName: "claude",
  name: "shop",
  command: "bash",
  folder: "/home/me/shop",
  dead: false,
  kind: "",
  ...changes,
});

describe("sessions", () => {
  it("groups windows by session", () => {
    const groups = groupWindows([
      window({ session: 1, window: 4, sessionName: "web" }),
      window({ window: 2 }),
      window({ window: 1 }),
    ]);
    expect(groups.map(({ name }) => name)).toEqual(["claude", "web"]);
    expect(groups[0]!.windows.map(({ window }) => window)).toEqual([2, 1]);
  });

  it("tells running programs from idle shells", () => {
    expect(healthOf(window({}))).toBe("off");
    expect(healthOf(window({ command: "cargo" }))).toBe("good");
    expect(healthOf(window({ dead: true }))).toBe("bad");
  });

  it("knows what Claude windows are up to", () => {
    expect(healthOf(window({ kind: "server" }))).toBe("good");
    expect(describeWindow(window({ kind: "conversation" }))).toBe("bash · ~/shop");
    expect(describeWindow(window({ kind: "conversation", command: "claude" }))).toBe(
      "Claude conversation · ~/shop",
    );
  });

  it("describes what runs where", () => {
    expect(describeWindow(window({}))).toBe("bash · ~/shop");
    expect(describeWindow(window({ command: "2.1.34", folder: "/root" }))).toBe("claude · ~");
    expect(describeWindow(window({ kind: "server", folder: "/srv" }))).toBe(
      "Claude Remote Control · /srv",
    );
  });

  it("titles windows without a name after their session", () => {
    expect(titleOf(window({}))).toBe("shop");
    expect(titleOf(window({ name: "bash" }))).toBe("claude");
  });
});
