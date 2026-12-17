import { reactive, readonly } from "vue";
import {
  closeDatabase,
  deleteDatabase,
  listColumns,
  listDatabases,
  listObjects,
  listSchemas,
  objectDefinition,
  openDatabase,
  toCommandError,
  type Database,
  type DatabaseColumn,
  type DatabaseObject,
  type OpenedDatabase,
} from "../ipc";
import { firstRows, hasRows } from "../model/databases";
import { overlay } from "./interface";
import { openQuery } from "./workspace";

const state = reactive({
  databases: [] as Database[],
  loaded: false,
  error: "",
});

export const databaseList = readonly(state) as Readonly<typeof state>;

export async function refreshDatabases() {
  try {
    state.databases = await listDatabases();
    state.error = "";
  } catch (error) {
    state.error = toCommandError(error).message;
  }
  state.loaded = true;
  // A database that changed is opened again with its new settings.
  for (const id of explorers.keys()) {
    if (!state.databases.some((database) => database.id === id)) disconnect(id);
  }
}

export function databaseOf(id: number): Database | undefined {
  return state.databases.find((database) => database.id === id);
}

export async function removeDatabase(database: Database) {
  disconnect(database.id);
  passwords.delete(database.id);
  await deleteDatabase(database.id);
  await refreshDatabases();
}

/** Passwords typed for databases that do not keep theirs, until the app ends. */
const passwords = new Map<number, string>();

/** Questions on screen: a tree and a pane connecting together ask once. */
const asking = new Map<number, Promise<string | null>>();

/** Asks for a password, or returns null when the user gives up. */
function askPassword(database: Database, problem: string): Promise<string | null> {
  const pending = asking.get(database.id);
  if (pending) return pending;
  const question = new Promise<string | null>((resolve) => {
    overlay.dialog = { type: "databasePassword", database, problem, answer: resolve };
  }).finally(() => asking.delete(database.id));
  asking.set(database.id, question);
  return question;
}

export class Cancelled extends Error {}

/**
 * Opens a session, asking for the password when the server wants one: first
 * without, as some servers trust their clients.
 */
export async function connect(database: Database): Promise<OpenedDatabase> {
  let password = passwords.get(database.id) ?? null;
  for (;;) {
    try {
      const opened = await openDatabase(database.id, password);
      if (password !== null && !database.passwordSaved) passwords.set(database.id, password);
      return opened;
    } catch (error) {
      const failure = toCommandError(error);
      if (!failure.login) throw error;
      passwords.delete(database.id);
      password = await askPassword(database, password === null ? "" : failure.message);
      if (password === null) throw new Cancelled();
    }
  }
}

export interface SchemaNode {
  name: string;
  open: boolean;
  /** Null until they are read. */
  objects: DatabaseObject[] | null;
  loading: boolean;
  error: string;
}

/** The tree of a database in the sidebar, and the session that reads it. */
export interface Explorer {
  open: boolean;
  session: number | null;
  connecting: boolean;
  server: string;
  error: string;
  schemas: SchemaNode[] | null;
  /** Keys of the groups and objects that are open. */
  expanded: Set<string>;
  columns: Map<number, DatabaseColumn[]>;
}

const explorers = reactive(new Map<number, Explorer>());

export function explorerOf(id: number): Explorer | undefined {
  return explorers.get(id);
}

function explorer(id: number): Explorer {
  if (!explorers.has(id)) {
    explorers.set(id, {
      open: false,
      session: null,
      connecting: false,
      server: "",
      error: "",
      schemas: null,
      expanded: new Set(),
      columns: new Map(),
    });
  }
  return explorers.get(id)!;
}

/** Opens or closes the tree of a database, connecting the first time. */
export async function toggleExplorer(database: Database) {
  const tree = explorer(database.id);
  tree.open = !tree.open;
  if (tree.open && tree.schemas === null && !tree.connecting) await loadSchemas(database);
}

export async function loadSchemas(database: Database) {
  const tree = explorer(database.id);
  tree.open = true;
  tree.error = "";
  tree.connecting = true;
  try {
    if (tree.session === null) {
      const opened = await connect(database);
      tree.session = opened.session;
      tree.server = opened.server;
    }
    const schemas = await listSchemas(tree.session);
    const before = new Map((tree.schemas ?? []).map((schema) => [schema.name, schema]));
    tree.schemas = schemas.map(({ name }) => ({
      name,
      open:
        before.get(name)?.open ??
        (schemas.length === 1 || name === "public" || name === database.database),
      objects: null,
      loading: false,
      error: "",
    }));
    tree.columns.clear();
    await Promise.all(tree.schemas.filter(({ open }) => open).map((s) => loadObjects(tree, s)));
  } catch (error) {
    if (error instanceof Cancelled) tree.open = false;
    else tree.error = toCommandError(error).message;
  }
  tree.connecting = false;
}

async function loadObjects(tree: Explorer, schema: SchemaNode) {
  if (tree.session === null) return;
  schema.loading = true;
  schema.error = "";
  try {
    schema.objects = await listObjects(tree.session, schema.name);
  } catch (error) {
    schema.error = toCommandError(error).message;
  }
  schema.loading = false;
}

export async function toggleSchema(id: number, schema: SchemaNode) {
  schema.open = !schema.open;
  const tree = explorer(id);
  if (schema.open && schema.objects === null) await loadObjects(tree, schema);
}

export function toggleExpanded(id: number, key: string) {
  const { expanded } = explorer(id);
  if (expanded.has(key)) expanded.delete(key);
  else expanded.add(key);
}

/** Shows the columns of a table or view under it. */
export async function toggleColumns(id: number, object: DatabaseObject) {
  const tree = explorer(id);
  const key = `object ${object.oid}`;
  toggleExpanded(id, key);
  if (!tree.expanded.has(key) || tree.columns.has(object.oid) || tree.session === null) return;
  try {
    tree.columns.set(object.oid, await listColumns(tree.session, object.oid));
  } catch (error) {
    tree.error = toCommandError(error).message;
  }
}

export function disconnect(id: number) {
  const tree = explorers.get(id);
  if (tree?.session != null) void closeDatabase(tree.session);
  explorers.delete(id);
}

/** Opens a query pane on the first rows of a table or view, or documents of a collection. */
export function browse(database: Database, object: DatabaseObject) {
  if (hasRows(object.kind)) openQuery(database, firstRows(database.kind, object), true);
}

/** Opens a query pane holding the statement that creates an object, or the indexes of a collection. */
export async function showDefinition(database: Database, object: DatabaseObject) {
  const tree = explorer(database.id);
  if (tree.session === null) return;
  try {
    const sql = await objectDefinition(tree.session, object.oid, object.kind);
    openQuery(database, sql, false);
  } catch (error) {
    tree.error = toCommandError(error).message;
  }
}
