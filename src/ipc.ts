/** Typed access to the commands exposed by the Rust side. */

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Host {
  alias: string;
  hostname: string;
  port: number;
  user: string;
}

export interface Container {
  id: string;
  name: string;
  image: string;
  state: string;
  status: string;
  ports: string;
  project: string;
  service: string;
}

export type Program =
  | { type: "loginShell" }
  | { type: "containerLogs"; container: string }
  | { type: "containerShell"; container: string };

export type Exit = { type: "finished"; code: number | null } | { type: "lost" };

export type Question =
  | { type: "hostKey"; host: string; algorithm: string; fingerprint: string }
  | {
      type: "secret";
      host: string;
      kind: "passphrase" | "password" | "challenge";
      subject: string;
      echo: boolean;
      /** Whether the previous answer was wrong. */
      retry: boolean;
    };

export type Reply = { type: "trust" } | { type: "secret"; value: string } | { type: "cancel" };

export interface CommandError {
  message: string;
  cancelled: boolean;
}

export interface Size {
  cols: number;
  rows: number;
}

export function toCommandError(error: unknown): CommandError {
  if (typeof error === "object" && error && "message" in error) {
    return { cancelled: false, ...(error as { message: string }) };
  }
  return { message: String(error), cancelled: false };
}

export function listHosts(): Promise<{ hosts: Host[]; warnings: string[] }> {
  return invoke("list_hosts");
}

export function openShell(
  alias: string,
  program: Program,
  size: Size,
  on: { output: (bytes: Uint8Array) => void; exit: (exit: Exit) => void },
): Promise<number> {
  const screen = new Channel<ArrayBuffer | Exit>((message) => {
    if (message instanceof ArrayBuffer) on.output(new Uint8Array(message));
    else on.exit(message);
  });
  return invoke("open_shell", { alias, program, ...size, screen });
}

export function writeShell(id: number, data: string): Promise<void> {
  return invoke("write_shell", { id, data });
}

export function resizeShell(id: number, size: Size): Promise<void> {
  return invoke("resize_shell", { id, ...size });
}

export function acknowledgeOutput(id: number, bytes: number): Promise<void> {
  return invoke("acknowledge_output", { id, bytes });
}

export function closeShell(id: number): Promise<void> {
  return invoke("close_shell", { id });
}

export function listContainers(alias: string): Promise<Container[]> {
  return invoke("list_containers", { alias });
}

export function answerQuestion(id: number, reply: Reply): Promise<void> {
  return invoke("answer_question", { id, reply });
}

export function onQuestion(handler: (id: number, question: Question) => void): Promise<UnlistenFn> {
  return listen<{ id: number; question: Question }>("question", ({ payload }) =>
    handler(payload.id, payload.question),
  );
}
