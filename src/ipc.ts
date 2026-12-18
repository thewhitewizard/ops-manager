/** Typed access to the commands exposed by the Rust side. */

import { Channel, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface Host {
  alias: string;
  hostname: string;
  port: number;
  user: string;
}

/** Stands for this computer where a host is expected: no alias has spaces. */
export const THIS_COMPUTER = "This computer";

export interface Computer {
  /** Name of the shell it opens. */
  shell: string;
  /** Null when it does not run Windows. */
  windowsBuild: number | null;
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

/** An SSH session open on a host. The process alone may be reused by a later one. */
export interface SshSessionRef {
  process: number;
  started: number;
}

export interface SshSession extends SshSessionRef {
  user: string;
  /** Null when the host does not tell. */
  address: string | null;
  /** Seconds since it was opened. */
  age: number;
  /** Seconds since its terminals were last used. */
  idle: number | null;
  /** What runs in the foreground of each terminal. */
  terminals: string[];
  files: boolean;
  /** What runs without a terminal. */
  commands: string[];
  /** Whether Ops Manager is connected through it. */
  own: boolean;
  closable: boolean;
}

export interface SshSessions {
  sessions: SshSession[];
  /** Whether the host is known to keep sessions whose client vanished. */
  keptForever: boolean;
}

export interface SessionClosing {
  process: number;
  /** `gone`: it had ended before. `denied`: it belongs to someone else. */
  fate: "closed" | "stayed" | "gone" | "denied";
}

export type ContainerAction = "start" | "stop" | "restart";

export type TunnelTarget =
  | { type: "address"; host: string; port: number }
  /** A port the container does not publish. */
  | { type: "container"; name: string; port: number };

export interface Tunnel {
  id: number;
  alias: string;
  target: TunnelTarget;
  /** Where it listens on this computer. */
  localPort: number;
  /** Why the last connection through it failed. */
  problem: string | null;
}

/** A tunnel to open again in one click. */
export interface Favorite {
  alias: string;
  target: TunnelTarget;
  name: string;
  /** How a browser opens it, or null when it is not for browsers. */
  scheme: "http" | "https" | null;
}

export type DatabaseKind = "postgres" | "mongo";

/** Encryption besides SSH: `required` accepts any certificate, as `sslmode=require`. */
export type DatabaseTls = "off" | "required" | "verified";

/** A database the user saved. */
export interface Database {
  /** Zero for one that was never saved. */
  id: number;
  name: string;
  kind: DatabaseKind;
  /** The host to go through, or null to connect from this computer. */
  via: string | null;
  target: TunnelTarget;
  /** May be empty for MongoDB. */
  user: string;
  /** Postgres: the name of the user when empty. MongoDB: what `db` is, `test` when empty. */
  database: string;
  /** MongoDB: where the user is defined, `admin` when empty. */
  authDatabase: string;
  tls: DatabaseTls;
  /** Whether statements may change something. */
  writable: boolean;
  passwordSaved: boolean;
}

export type DatabasePassword =
  | { type: "keep" }
  | { type: "save"; value: string }
  /** Asked for each time. */
  | { type: "forget" };

/** A container that looks like a database server. */
export interface DatabaseCandidate {
  container: Container;
  kind: DatabaseKind;
  port: number;
  user: string | null;
  database: string | null;
  authDatabase: string | null;
}

export interface OpenedDatabase {
  session: number;
  /** Such as "PostgreSQL 17.2" or "MongoDB 8.0.4". */
  server: string;
}

export interface ResultSet {
  /** Empty for statements that return no rows. */
  columns: string[];
  /** Values as the server writes them; null is NULL, or a field a document lacks. */
  rows: (string | null)[][];
  /** Rows returned or changed. */
  count: number;
  /** Whether rows were left out. */
  truncated: boolean;
}

export interface QueryError {
  message: string;
  detail: string | null;
  hint: string | null;
  /** Character where the error is, counted from 1 in the text sent. */
  position: number | null;
  code: string | null;
}

export interface QueryOutcome {
  results: ResultSet[];
  /** Why the statement after them failed. */
  error: QueryError | null;
  notices: string[];
  /** Whether it was stopped once enough rows were received. */
  cut: boolean;
  milliseconds: number;
}

export type ObjectKind =
  | "table"
  | "view"
  | "materializedView"
  | "foreignTable"
  | "sequence"
  | "function"
  | "procedure"
  /** Of MongoDB. */
  | "collection";

export interface DatabaseObject {
  /** For MongoDB, a number the session gave the collection. */
  oid: number;
  name: string;
  kind: ObjectKind;
  /** Schema and name, quoted where SQL needs it; for MongoDB, as the shell names it. */
  qualified: string;
  /** What a function takes. */
  arguments: string | null;
  /** Estimate of the planner, for tables. */
  rows: number | null;
  bytes: number | null;
}

/** A column, or for MongoDB an index: its keys in `dataType`, its options in `default`. */
export interface DatabaseColumn {
  name: string;
  dataType: string;
  nullable: boolean;
  default: string | null;
  primary: boolean;
}

/** Sizes in bytes. */
export interface Space {
  size: number;
  available: number;
}

export interface HostUsage {
  cores: number;
  /** Processor time since the host started: compare two readings. */
  busy: number;
  elapsed: number;
  load: number;
  memory: Space;
  /** Its size is zero when there is none. */
  swap: Space;
}

export interface Disk {
  device: string;
  mount: string;
  size: number;
  used: number;
  available: number;
}

/** `unused` is the part no container uses. */
export interface Stored {
  size: number;
  unused: number;
}

export interface DockerUsage {
  /** Directory where Docker keeps everything. */
  root: string;
  images: Stored;
  containers: Stored;
  volumes: Stored;
  buildCache: Stored;
}

/** Sizes do not add up: images share layers. */
export interface UnusedImage {
  reference: string;
  /** In Docker's words, such as "3 weeks ago". */
  created: string;
  size: number;
  /** The part it shares with no other image, when Docker knows. */
  own: number | null;
}

/** What Docker could delete. */
export interface Leftovers {
  buildCache: number;
  /** Images without a name. */
  unnamed: { count: number; size: number };
  /** Images with a name that no container uses. */
  images: UnusedImage[];
  /** For information: they are never deleted. */
  volumes: number;
}

export interface CleanupChoice {
  images: string[];
  unnamed: boolean;
  buildCache: boolean;
}

export interface Cleaned {
  item: { type: "image"; reference: string } | { type: "unnamed" } | { type: "buildCache" };
  /** `untagged`: the image has other names. `unknown`: no answer in time.
   * `skipped`: never asked for, as something went wrong before. */
  fate:
    | { type: "deleted"; freed: number | null }
    | { type: "refused"; reason: string }
    | { type: "untagged" }
    | { type: "unknown" }
    | { type: "skipped" };
}

export interface WindowRef {
  session: number;
  window: number;
}

/** A tmux window: it goes on when nobody looks at it. */
export interface TmuxWindow extends WindowRef {
  sessionName: string;
  name: string;
  /** Program in the foreground. */
  command: string;
  folder: string;
  /** Whether the program is over and its window kept. */
  dead: boolean;
  /** What `cproj` runs in it: "server", "conversation", or nothing. */
  kind: string;
}

export interface NewWindow {
  /** Null to create a session too. */
  session: number | null;
  name: string;
  folder: string;
}

export type ClaudeTask = "newConversation" | "continue" | "resume" | "server";

export interface ClaudeLaunch {
  task: ClaudeTask;
  folder: string;
  /** Named after the folder when empty. */
  name: string;
  /** Whether a conversation can also be reached through Remote Control. */
  remoteControl: boolean;
}

export type GitHub = "none" | "private" | "public";

export interface NewProject {
  /** Name of the folder and of the repository. */
  name: string;
  /** The folder to create it in. */
  parent: string;
  github: GitHub;
}

export interface Project {
  folder: string;
  /** What went wrong once the project was usable. */
  warning: string | null;
}

export interface FileEntry {
  name: string;
  /** "other" is a device, a socket, a link to nothing… */
  kind: "folder" | "file" | "other";
  /** Whether it is a link; the rest then describes what it leads to. */
  link: boolean;
  size: number;
}

export interface FolderContent {
  /** Absolute, without links. */
  path: string;
  entries: FileEntry[];
  /** How many more there are. */
  leftOut: number;
}

/** Which part of a long file to read. */
export type FilePart = "start" | "end";

export interface RemoteFile {
  size: number;
  /** In seconds since 1970. */
  modified: number | null;
  /** Null when the file is not text. */
  text: string | null;
  /** Whether `text` is only a part of the file. */
  partial: boolean;
}

export type Program =
  | { type: "loginShell" }
  | { type: "containerLogs"; container: string }
  | { type: "containerShell"; container: string }
  | ({ type: "tmuxWindow" } & WindowRef);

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

export interface SavedCommand {
  /** Zero for a command that is not saved yet. */
  id: number;
  name: string;
  script: string;
}

export interface ListedCommand extends SavedCommand {
  /** Names written `{like_this}` in the script. */
  variables: string[];
}

export type Schedule =
  | { type: "every"; minutes: number }
  /** `at` is a time of the day; day 1 is Monday. */
  | { type: "days"; at: string; days: number[] };

/** A web address asked again and again whether it is well. */
export interface Check {
  /** Zero for a check that is not saved yet. */
  id: number;
  /** Empty to name it after its address. */
  name: string;
  url: string;
  /** The host the request leaves from, or this computer. */
  from: string | null;
  /** The status code to expect; any below 400 will do otherwise. */
  expect: number | null;
  /** Text the answer has to contain, if any. */
  containing: string;
  /** Seconds between two requests. */
  every: number;
  enabled: boolean;
  /** Whether the user wants notifications about it. */
  notify: boolean;
}

/** A blocked check cannot leave from its host: nobody knows how the service is. */
export type CheckState = "pending" | "up" | "down" | "waiting" | "blocked" | "paused";

export interface CheckStatus extends Check {
  state: CheckState;
  /** Why it is down, waiting or blocked. */
  problem: string | null;
  code: number | null;
  millis: number | null;
  /** Recent response times, oldest first; null for a request that failed. */
  history: (number | null)[];
  /** When the certificate of the server expires. */
  certificate: string | null;
  /** Whether that is soon, or so soon that it needs renewing now. */
  ending: "soon" | "now" | null;
  checked: string | null;
}

export interface Routine {
  /** Zero for a routine that is not saved yet. */
  id: number;
  name: string;
  hosts: string[];
  script: string;
  schedule: Schedule;
  enabled: boolean;
  /** How many results to keep for each host. */
  keep: number;
}

export type Outcome = { type: "finished"; code: number } | { type: "failed"; message: string };

/** One run of a routine on one host. */
export interface Run {
  id: number;
  routine: number;
  host: string;
  started: string;
  seconds: number;
  outcome: Outcome;
  file: string | null;
}

export interface RoutineStatus extends Routine {
  next: string | null;
  running: boolean;
  /** The last run on each host. */
  last: Run[];
}

export interface CommandError {
  message: string;
  cancelled: boolean;
  /** Whether a database wants a password, or another one. */
  login?: boolean;
}

export interface Size {
  cols: number;
  rows: number;
}

/** How a command suggested by the assistant ended. */
export interface CommandOutcome {
  output: string;
  /** Null when the user stopped waiting for it. */
  status: number | null;
}

/** What a command printed on one of the hosts of a broadcast. */
export interface HostAnswer {
  output: string;
  /** Whether the middle of the output was left out. */
  cut: boolean;
  /** Null when the user stopped waiting for it. */
  status: number | null;
  seconds: number;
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

export function describeComputer(): Promise<Computer> {
  return invoke("describe_computer");
}

/** Opens a program on a host, or the shell of this computer. */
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
  if (alias === THIS_COMPUTER) return invoke("open_local_shell", { ...size, screen });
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

export function controlContainers(
  alias: string,
  action: ContainerAction,
  containers: string[],
): Promise<void> {
  return invoke("control_containers", { alias, action, containers });
}

export function listSshSessions(alias: string): Promise<SshSessions> {
  return invoke("list_sessions", { alias });
}

/** With `force`, they are not given the time to end properly. */
export function closeSshSessions(
  alias: string,
  sessions: SshSessionRef[],
  force: boolean,
): Promise<SessionClosing[]> {
  return invoke("close_sessions", { alias, sessions, force });
}

export function listTunnels(): Promise<Tunnel[]> {
  return invoke("list_tunnels");
}

/** Connects to the host if needed. */
export function openTunnel(alias: string, target: TunnelTarget): Promise<Tunnel> {
  return invoke("open_tunnel", { alias, target });
}

export function closeTunnel(id: number): Promise<void> {
  return invoke("close_tunnel", { id });
}

export function listDatabases(): Promise<Database[]> {
  return invoke("list_databases");
}

export function saveDatabase(database: Database, password: DatabasePassword): Promise<number> {
  return invoke("save_database", { database, password });
}

export function deleteDatabase(id: number): Promise<void> {
  return invoke("delete_database", { id });
}

/** Connects once and says which server answered. */
export function testDatabase(database: Database, password: string | null): Promise<string> {
  return invoke("test_database", { database, password });
}

export function findDatabases(alias: string): Promise<DatabaseCandidate[]> {
  return invoke("find_databases", { alias });
}

export function openDatabase(id: number, password: string | null): Promise<OpenedDatabase> {
  return invoke("open_database", { id, password });
}

export function closeDatabase(session: number): Promise<void> {
  return invoke("close_database", { session });
}

export function runSql(session: number, sql: string): Promise<QueryOutcome> {
  return invoke("run_sql", { session, sql });
}

export function cancelSql(session: number): Promise<void> {
  return invoke("cancel_sql", { session });
}

export function listSchemas(session: number): Promise<{ name: string }[]> {
  return invoke("list_schemas", { session });
}

/** A column of a table or view, for completion. */
export interface ColumnName {
  schema: string;
  relation: string;
  column: string;
}

export function listNames(session: number): Promise<ColumnName[]> {
  return invoke("list_names", { session });
}

export function listObjects(session: number, schema: string): Promise<DatabaseObject[]> {
  return invoke("list_objects", { session, schema });
}

export function listColumns(session: number, object: number): Promise<DatabaseColumn[]> {
  return invoke("list_columns", { session, object });
}

export function objectDefinition(
  session: number,
  object: number,
  kind: ObjectKind,
): Promise<string> {
  return invoke("object_definition", { session, object, kind });
}

export function listFavorites(): Promise<Favorite[]> {
  return invoke("list_favorites");
}

export function saveFavorite(favorite: Favorite): Promise<void> {
  return invoke("save_favorite", { favorite });
}

export function deleteFavorite({ alias, target }: Favorite): Promise<void> {
  return invoke("delete_favorite", { alias, target });
}

/** Milliseconds a connected host takes to answer. */
export function pingHost(alias: string): Promise<number> {
  return invoke("ping_host", { alias });
}

/** Null when the host does not run Linux. */
export function readUsage(alias: string): Promise<HostUsage | null> {
  return invoke("read_usage", { alias });
}

export function listDisks(alias: string): Promise<Disk[]> {
  return invoke("list_disks", { alias });
}

/** Slow on hosts with large volumes. */
export function dockerUsage(alias: string): Promise<DockerUsage> {
  return invoke("docker_usage", { alias });
}

/** As slow as `dockerUsage`. */
export function dockerLeftovers(alias: string): Promise<Leftovers> {
  return invoke("docker_leftovers", { alias });
}

/** Resolves once everything was tried, which can take minutes. */
export function cleanUpDocker(alias: string, choice: CleanupChoice): Promise<Cleaned[]> {
  return invoke("clean_up_docker", { alias, choice });
}

/** Resolves to null when tmux is not installed. */
export function listWindows(alias: string): Promise<TmuxWindow[] | null> {
  return invoke("list_windows", { alias });
}

export function createWindow(alias: string, window: NewWindow): Promise<WindowRef> {
  return invoke("create_window", { alias, window });
}

export function closeWindow(alias: string, at: WindowRef): Promise<void> {
  return invoke("close_window", { alias, at });
}

/** Stops what runs in a window and starts it again. */
export function restartWindow(alias: string, at: WindowRef): Promise<void> {
  return invoke("restart_window", { alias, at });
}

export function startClaude(
  alias: string,
  launch: ClaudeLaunch,
): Promise<WindowRef & { name: string }> {
  return invoke("launch_claude", { alias, launch });
}

export function createProject(alias: string, project: NewProject): Promise<Project> {
  return invoke("create_project", { alias, project });
}

/** Lists a folder of a connected host, or its home directory without a path. */
export function listFolder(alias: string, path: string): Promise<FolderContent> {
  return invoke("list_folder", { alias, path });
}

export function readFile(alias: string, path: string, part: FilePart): Promise<RemoteFile> {
  return invoke("read_file", { alias, path, part });
}

/** Where to put what is downloaded. */
export interface Destination {
  type: "folder" | "file";
  path: string;
}

/** A copy between a host and this computer. */
export interface Transfer {
  id: number;
  alias: string;
  direction: "download" | "upload";
  name: string;
  /** In bytes. */
  done: number;
  total: number;
  /** How many files and folders were left out. */
  skipped: number;
  state: { type: "waiting" | "running" | "finished" } | { type: "failed"; message: string };
}

/** Asks where to put a file, or a folder. Null when the user gives up. */
export function chooseDestination(name: string, folder: boolean): Promise<Destination | null> {
  return invoke("choose_destination", { name, folder });
}

/** Starts copying a file or a folder, to the usual folder without a destination. */
export function downloadFile(
  alias: string,
  path: string,
  destination: Destination | null,
): Promise<number> {
  return invoke("download", { alias, path, destination });
}

/** What sending files would do. */
export interface UploadPreview {
  files: number;
  bytes: number;
  /** How many files and folders cannot be sent. */
  skipped: number;
  /** Files of the host, by path. */
  replaced: string[];
}

/** Asks which files or folders of this computer to send. */
export function chooseSources(folders: boolean): Promise<string[]> {
  return invoke("choose_sources", { folders });
}

export function previewUpload(
  alias: string,
  sources: string[],
  folder: string,
): Promise<UploadPreview> {
  return invoke("preview_upload", { alias, sources, folder });
}

/** Starts sending files. Replaces nothing that is not in `approved`. */
export function uploadFiles(
  alias: string,
  sources: string[],
  folder: string,
  approved: string[],
): Promise<number> {
  return invoke("upload", { alias, sources, folder, approved });
}

export function listTransfers(): Promise<Transfer[]> {
  return invoke("list_transfers");
}

/** Stops a copy if needed, and forgets it. */
export function removeTransfer(id: number): Promise<void> {
  return invoke("remove_transfer", { id });
}

/** Shows what was downloaded in the file manager. */
export function revealTransfer(id: number): Promise<void> {
  return invoke("reveal_transfer", { id });
}

/** The folder a shell is in, or null when there is no telling. */
export function locateShell(id: number): Promise<string | null> {
  return invoke("locate_shell", { id });
}

export function answerQuestion(id: number, reply: Reply): Promise<void> {
  return invoke("answer_question", { id, reply });
}

export function onQuestion(handler: (id: number, question: Question) => void): Promise<UnlistenFn> {
  return listen<{ id: number; question: Question }>("question", ({ payload }) =>
    handler(payload.id, payload.question),
  );
}

export function listCommands(): Promise<ListedCommand[]> {
  return invoke("list_commands");
}

export function saveCommand(command: SavedCommand): Promise<number> {
  return invoke("save_command", { command });
}

export function deleteCommand(id: number): Promise<void> {
  return invoke("delete_command", { id });
}

export function scriptVariables(script: string): Promise<string[]> {
  return invoke("script_variables", { script });
}

/** Replaces variables, quoted for the shell of the host or of this computer. */
export function renderScript(
  alias: string,
  script: string,
  values: Record<string, string>,
): Promise<string> {
  return invoke("render_script", { script, values, local: alias === THIS_COMPUTER });
}

export function listChecks(): Promise<CheckStatus[]> {
  return invoke("list_checks");
}

export function saveCheck(check: Check): Promise<number> {
  return invoke("save_check", { check });
}

export function deleteCheck(id: number): Promise<void> {
  return invoke("delete_check", { id });
}

export function enableCheck(id: number, enabled: boolean): Promise<void> {
  return invoke("enable_check", { id, enabled });
}

/** Resolves once the answer is in. */
export function runCheck(id: number): Promise<void> {
  return invoke("run_check", { id });
}

export function onChecksChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("checks-changed", handler);
}

export function listRoutines(): Promise<RoutineStatus[]> {
  return invoke("list_routines");
}

export function saveRoutine(routine: Routine): Promise<number> {
  return invoke("save_routine", { routine });
}

export function deleteRoutine(id: number): Promise<void> {
  return invoke("delete_routine", { id });
}

export function enableRoutine(id: number, enabled: boolean): Promise<void> {
  return invoke("enable_routine", { id, enabled });
}

/** Resolves once the routine is over on every host. */
export function runRoutine(id: number): Promise<void> {
  return invoke("run_routine", { id });
}

export function listRuns(id: number): Promise<Run[]> {
  return invoke("list_runs", { id });
}

export function readOutput(run: number): Promise<string> {
  return invoke("read_output", { run });
}

/** Opens the folder of a routine in the file manager. */
export function openResults(id: number): Promise<void> {
  return invoke("open_results", { id });
}

export function onRoutinesChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("routines-changed", handler);
}

/** Resolves to the whole reply; `onText` gets it piece by piece. */
export function askAssistant(
  alias: string,
  message: string,
  fresh: boolean,
  onText: (text: string) => void,
): Promise<string> {
  const text = new Channel<string>(onText);
  return invoke("ask_assistant", { alias, message, fresh, text });
}

/** Runs a command the user approved. */
export function runSuggestion(alias: string, script: string): Promise<CommandOutcome> {
  return invoke("run_suggestion", { alias, script });
}

/** Runs a command on one host. `id`, shared by the hosts, stops them all. */
export function broadcast(id: number, alias: string, script: string): Promise<HostAnswer> {
  return invoke("broadcast", { id, alias, script });
}

export function stopBroadcast(id: number): Promise<void> {
  return invoke("stop_broadcast", { id });
}

/** Interrupts the reply or the command in progress. */
export function stopAssistant(alias: string): Promise<void> {
  return invoke("stop_assistant", { alias });
}

export function forgetAssistant(alias: string): Promise<void> {
  return invoke("forget_assistant", { alias });
}
