import { expect, it } from "vitest";
import type { FileEntry } from "../ipc";
import {
  ancestorsOf,
  baseName,
  countLines,
  findAll,
  joinPath,
  localName,
  parentOf,
  rowsOf,
  sizeOf,
  type Listing,
} from "./files";

const entry = (name: string, kind: FileEntry["kind"] = "file"): FileEntry => ({
  name,
  kind,
  link: false,
  size: 0,
});
const listing = (entries: FileEntry[], more: Partial<Listing> = {}): Listing => ({
  entries,
  leftOut: 0,
  error: "",
  ...more,
});

it("handles paths up to the root", () => {
  expect(joinPath("/", "opt")).toBe("/opt");
  expect(joinPath("/opt", "app")).toBe("/opt/app");
  expect([parentOf("/opt/app"), parentOf("/opt"), parentOf("/")]).toEqual(["/opt", "/", "/"]);
  expect([baseName("/opt/app"), baseName("/")]).toEqual(["app", "/"]);
  expect(["C:\\my files\\a.txt", "/home/me/site/"].map(localName)).toEqual(["a.txt", "site"]);
  expect(ancestorsOf("/").map(({ path }) => path)).toEqual(["/"]);
  expect(ancestorsOf("/opt/my app").map(({ path }) => path)).toEqual(["/", "/opt", "/opt/my app"]);
});

it("lays out expanded folders under their name", () => {
  const listings: Record<string, Listing> = {
    "/srv": listing([entry("api", "folder"), entry("shut", "folder"), entry("a.txt")]),
    "/srv/api": listing([entry("deep", "folder"), entry("main.py")], { leftOut: 3 }),
    "/srv/api/deep": listing([]),
    "/srv/shut": listing([], { error: "No" }),
  };
  const expanded = new Set(["/srv/api", "/srv/api/deep", "/srv/shut", "/srv/a.txt"]);
  const rows = rowsOf(
    "/srv",
    (path) => listings[path],
    (path) => expanded.has(path),
  );
  const lines = rows.map((row) => [row.depth, row.type === "note" ? row.text : row.entry.name]);
  expect(lines).toEqual([
    [0, "api"],
    [1, "deep"],
    [2, "Empty"],
    [1, "main.py"],
    [1, "3 more not shown"],
    [0, "shut"],
    [1, "No"],
    [0, "a.txt"],
  ]);
});

it("finds text as typed, whatever the case", () => {
  expect(findAll("a.b A.B axb", "a.b", 10)).toEqual([0, 4]);
  expect(findAll("aaaa", "a", 2)).toEqual([0, 1]);
  expect(findAll("a", "", 2)).toEqual([]);
});

it("gives small sizes in bytes", () => {
  expect([0, 999, 2048].map(sizeOf)).toEqual(["0 B", "999 B", "2.0 KB"]);
});

it("counts lines like an editor", () => {
  expect(["a", "a\n", "a\nb", "\n\n"].map(countLines)).toEqual([1, 1, 2, 2]);
});
