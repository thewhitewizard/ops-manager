import { describe, expect, it } from "vitest";
import type { SshSession } from "../ipc";
import {
  describeClosing,
  describeSession,
  describeSpan,
  lockOf,
  olderThanADay,
  originOf,
} from "./connections";

const DAY = 86_400;

const session = (changes: Partial<SshSession> = {}): SshSession => ({
  process: 12,
  started: 3400,
  user: "deploy",
  address: null,
  age: 60,
  idle: null,
  terminals: [],
  files: false,
  commands: [],
  own: false,
  closable: true,
  ...changes,
});

describe("sessions", () => {
  it("say how long", () => {
    expect([8, 125, 5 * 3600, 30 * 3600, 94 * DAY].map(describeSpan)).toEqual([
      "8 s",
      "2 min",
      "5 h",
      "30 h",
      "94 days",
    ]);
  });

  it("say what runs in them", () => {
    expect(describeSession(session({ terminals: ["vim"], idle: 7200 }))).toBe(
      "Shell: vim · idle for 2 h",
    );
    expect(describeSession(session({ terminals: [""] }))).toBe("Shell");
    expect(describeSession(session({ files: true, commands: ["rsync"] }))).toBe(
      "Files · Command: rsync",
    );
    expect(describeSession(session())).toBe("No shell nor command");
  });

  it("leave an unknown address out", () => {
    expect(originOf(session())).toBe("deploy");
    expect(originOf(session({ address: "192.0.2.7" }))).toBe("deploy from 192.0.2.7");
  });

  it("are only chosen by age when they can be closed", () => {
    const old = session({ age: 2 * DAY });
    const own = session({ age: 2 * DAY, own: true, closable: false });
    const other = session({ age: 2 * DAY, closable: false });
    expect(olderThanADay([old, own, other, session({ age: DAY })])).toEqual([old]);
    expect(lockOf(own)).toContain("Ops Manager");
    expect(lockOf(other)).toContain("sudo");
  });

  it("tell what became of them", () => {
    expect(
      describeClosing([
        { process: 1, fate: "closed" },
        { process: 2, fate: "closed" },
        { process: 3, fate: "stayed" },
      ]),
    ).toBe("2 sessions closed. 1 session is still open.");
    expect(describeClosing([{ process: 1, fate: "gone" }])).toBe("1 session had already ended.");
  });
});
