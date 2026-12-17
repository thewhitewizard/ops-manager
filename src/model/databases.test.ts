import { describe, expect, it } from "vitest";
import type { DatabaseObject, ResultSet } from "../ipc";
import {
  cellText,
  columnWidths,
  describeEstimate,
  firstRows,
  groupObjects,
  lineAndColumn,
  numericColumns,
  offsetOf,
  placeOf,
  statementToRun,
  summarize,
  toTsv,
} from "./databases";

const set = (part: Partial<ResultSet>): ResultSet => ({
  columns: [],
  rows: [],
  count: 0,
  truncated: false,
  ...part,
});

const object = (name: string, kind: DatabaseObject["kind"]): DatabaseObject => ({
  oid: name.length,
  name,
  kind,
  qualified: `public.${name}`,
  arguments: null,
  rows: null,
  bytes: null,
});

describe("databases", () => {
  it("says where a database is", () => {
    const target = { type: "container", name: "shop-db-1", port: 5432 } as const;
    expect(placeOf({ via: "vps", target })).toBe("shop-db-1:5432 on vps");
    const local = { type: "address", host: "localhost", port: 5432 } as const;
    expect(placeOf({ via: null, target: local })).toBe("localhost:5432");
  });

  it("sums up what a statement gave", () => {
    expect(summarize(set({ columns: ["a"], count: 1, rows: [["1"]] }))).toBe("1 row");
    expect(summarize(set({ columns: ["a"], count: 12345 }))).toBe("12,345 rows");
    const cut = set({ columns: ["a"], rows: Array(10000).fill(["x"]), truncated: true });
    expect(summarize(cut)).toBe("First 10,000 rows");
    expect(summarize(set({ count: 3 }))).toBe("3 rows changed");
    expect(summarize(set({}))).toBe("Done");
  });

  it("counts documents of MongoDB", () => {
    expect(summarize(set({ columns: ["_id"], count: 2 }), "mongo")).toBe("2 documents");
    expect(summarize(set({ count: 1 }), "mongo")).toBe("1 document changed");
    expect(summarize(set({ columns: ["count"], count: 1 }), "mongo")).toBe("Count");
  });

  it("opens tables and collections on their first rows", () => {
    expect(firstRows("postgres", { qualified: "public.books" })).toBe(
      "SELECT *\nFROM public.books\nLIMIT 100;\n",
    );
    expect(firstRows("mongo", { qualified: "db.books" })).toBe("db.books.find({}).limit(100)\n");
  });

  it("rounds estimates", () => {
    expect(describeEstimate(null)).toBe("");
    expect(describeEstimate(1)).toBe("~1 row");
    expect(describeEstimate(1500)).toBe("~1.5k rows");
    expect(describeEstimate(25000)).toBe("~25k rows");
    expect(describeEstimate(3_000_000)).toBe("~3M rows");
  });

  it("groups objects by kind, in a fixed order", () => {
    const groups = groupObjects([
      object("total", "function"),
      object("orders", "table"),
      object("sales", "view"),
      object("books", "table"),
    ]);
    expect(groups.map(({ label, objects }) => [label, objects.map(({ name }) => name)])).toEqual([
      ["Tables", ["orders", "books"]],
      ["Views", ["sales"]],
      ["Functions", ["total"]],
    ]);
  });

  it("runs the selection, or everything", () => {
    const text = "select 1;\nselect 2;";
    expect(statementToRun(text, { from: 10, to: 19 })).toEqual({ sql: "select 2;", offset: 10 });
    expect(statementToRun(text, { from: 3, to: 3 })).toEqual({ sql: text, offset: 0 });
    expect(statementToRun(text, { from: 9, to: 10 })).toEqual({ sql: text, offset: 0 });
  });

  it("finds where an error is", () => {
    expect(offsetOf("select nope", 8)).toBe(7);
    // The emoji takes two places in JavaScript and one for Postgres.
    expect(offsetOf("select '😀', nope", 14)).toBe(14);
    expect(offsetOf("abc", 99)).toBe(3);
    expect(lineAndColumn("select 1;\nselect nope", 17)).toEqual({ line: 2, column: 8 });
  });

  it("copies values for a spreadsheet", () => {
    expect(
      toTsv(
        ["a", "b"],
        [
          ["1", null],
          ['say "hi"', "two\nlines"],
        ],
      ),
    ).toBe('a\tb\n1\t\n"say ""hi"""\t"two\nlines"');
  });

  it("sizes columns from their first values", () => {
    expect(
      columnWidths(
        ["id", "title"],
        [
          ["1", "A rather long title"],
          ["22", null],
        ],
      ),
    ).toEqual([4, 19]);
    expect(columnWidths(["x"], [["y".repeat(500)]])).toEqual([60]);
  });

  it("lines up numbers on the right", () => {
    const rows = [
      ["1", "a", null, "2.5"],
      ["-20", "b", null, "1e3"],
    ];
    expect(numericColumns(["n", "s", "empty", "f"], rows)).toEqual([true, false, false, true]);
  });

  it("shows one line of a value", () => {
    expect(cellText(null)).toBe("NULL");
    expect(cellText("one\ntwo")).toBe("one …");
    expect(cellText("plain")).toBe("plain");
  });
});
