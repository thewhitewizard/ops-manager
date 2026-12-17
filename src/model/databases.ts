/** Wording and shaping of what database servers say. */

import type { Database, DatabaseKind, DatabaseObject, ObjectKind, ResultSet } from "../ipc";
import { describeTarget } from "./tunnels";

/** Where a database is, for the user. */
export function placeOf({ via, target }: Pick<Database, "via" | "target">): string {
  const place = describeTarget(target);
  return via ? `${place} on ${via}` : place;
}

const numbers = new Intl.NumberFormat("en-US");

export function formatCount(count: number): string {
  return numbers.format(count);
}

function plural(count: number, word: string): string {
  return `${formatCount(count)} ${word}${count === 1 ? "" : "s"}`;
}

/** What a statement gave, in a few words: rows of Postgres, documents of MongoDB. */
export function summarize(
  { columns, rows, count, truncated }: ResultSet,
  kind: DatabaseKind = "postgres",
): string {
  const unit = kind === "mongo" ? "document" : "row";
  if (kind === "mongo" && columns.length === 1 && columns[0] === "count") return "Count";
  if (columns.length) {
    return truncated ? `First ${plural(rows.length, unit)}` : plural(count, unit);
  }
  return count ? `${plural(count, unit)} changed` : "Done";
}

/** The planner's estimate, rounded: it is not a count. */
export function describeEstimate(rows: number | null): string {
  if (rows === null) return "";
  if (rows < 1000) return `~${plural(rows, "row")}`;
  const [value, unit] = rows < 1e6 ? [rows / 1e3, "k"] : [rows / 1e6, "M"];
  return `~${value < 10 ? value.toFixed(1).replace(/\.0$/, "") : Math.round(value)}${unit} rows`;
}

export const KIND_LABELS: Record<ObjectKind, string> = {
  table: "Tables",
  collection: "Collections",
  view: "Views",
  materializedView: "Materialized views",
  foreignTable: "Foreign tables",
  sequence: "Sequences",
  function: "Functions",
  procedure: "Procedures",
};

export interface ObjectGroup {
  kind: ObjectKind;
  label: string;
  objects: DatabaseObject[];
}

/** Objects by kind, in a fixed order, without empty groups. */
export function groupObjects(objects: readonly DatabaseObject[]): ObjectGroup[] {
  const kinds = Object.keys(KIND_LABELS) as ObjectKind[];
  return kinds.flatMap((kind) => {
    const found = objects.filter((object) => object.kind === kind);
    return found.length ? [{ kind, label: KIND_LABELS[kind], objects: found }] : [];
  });
}

/** Whether rows can be read from an object. */
export function hasRows(kind: ObjectKind): boolean {
  return kind !== "function" && kind !== "procedure";
}

/** Whether an object has columns worth listing: a sequence has its own, always the same. */
export function hasColumns(kind: ObjectKind): boolean {
  return hasRows(kind) && kind !== "sequence";
}

export function selectFrom({ qualified }: Pick<DatabaseObject, "qualified">, limit = 100): string {
  return `SELECT *\nFROM ${qualified}\nLIMIT ${limit};\n`;
}

/** What shows the first rows of a table, or the first documents of a collection. */
export function firstRows(
  kind: DatabaseKind,
  object: Pick<DatabaseObject, "qualified">,
  limit = 100,
): string {
  return kind === "mongo"
    ? `${object.qualified}.find({}).limit(${limit})\n`
    : selectFrom(object, limit);
}

/** The port servers of a kind listen on, unless told otherwise. */
export const DEFAULT_PORTS: Record<DatabaseKind, number> = { postgres: 5432, mongo: 27017 };

export const KIND_NAMES: Record<DatabaseKind, string> = {
  postgres: "Postgres",
  mongo: "MongoDB",
};

/** The selection when there is one, or everything; and where it starts. */
export function statementToRun(
  text: string,
  selection: { from: number; to: number },
): { sql: string; offset: number } {
  const { from, to } = selection;
  const chosen = text.slice(from, to);
  return chosen.trim() ? { sql: chosen, offset: from } : { sql: text, offset: 0 };
}

/**
 * Turns the position Postgres gives, in characters counted from 1, into an
 * offset in a JavaScript string, which counts some characters twice.
 */
export function offsetOf(sql: string, position: number): number {
  let offset = 0;
  let characters = 1;
  for (const character of sql) {
    if (characters === position) return offset;
    offset += character.length;
    characters += 1;
  }
  return Math.min(offset, sql.length);
}

/** Line and column of an offset, counted from 1. */
export function lineAndColumn(text: string, offset: number): { line: number; column: number } {
  const before = text.slice(0, offset);
  const line = before.split("\n").length;
  return { line, column: offset - before.lastIndexOf("\n") };
}

/** Values as a spreadsheet pastes them: tabs between, quotes when needed. */
export function toTsv(columns: readonly string[], rows: readonly (readonly (string | null)[])[]) {
  const cell = (value: string | null) => {
    if (value === null) return "";
    return /[\t\n\r"]/.test(value) ? `"${value.replaceAll('"', '""')}"` : value;
  };
  const lines = [columns, ...rows].map((row) => row.map(cell).join("\t"));
  return lines.join("\n");
}

/** Width of each column in characters, from its name and its first values. */
export function columnWidths(
  columns: readonly string[],
  rows: readonly (readonly (string | null)[])[],
  { sample = 200, min = 4, max = 60 } = {},
): number[] {
  return columns.map((name, index) => {
    let widest = name.length;
    for (const row of rows.slice(0, sample)) {
      const value = row[index];
      const length = value == null ? 4 : (value.split("\n", 1)[0] ?? "").length;
      if (length > widest) widest = length;
    }
    return Math.min(Math.max(widest, min), max);
  });
}

const NUMBER = /^-?\d+(\.\d+)?(e[+-]?\d+)?$/i;

/** Columns whose first values are all numbers, which line up on the right. */
export function numericColumns(
  columns: readonly string[],
  rows: readonly (readonly (string | null)[])[],
  sample = 200,
): boolean[] {
  return columns.map((_, index) => {
    const values = rows.slice(0, sample).flatMap((row) => row[index] ?? []);
    return values.length > 0 && values.every((value) => NUMBER.test(value));
  });
}

/** One line of a value, for a cell. */
export function cellText(value: string | null): string {
  if (value === null) return "NULL";
  const line = value.split("\n", 1)[0] ?? "";
  return line.length < value.length ? `${line} …` : line;
}
