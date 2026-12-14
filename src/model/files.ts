import type { FileEntry } from "../ipc";
import { formatSize } from "./disks";

/** A line of the tree. */
export type Row =
  | { type: "entry"; path: string; depth: number; entry: FileEntry; expanded: boolean }
  | { type: "note"; path: string; depth: number; text: string; bad: boolean };

/** What is known of a folder. */
export interface Listing {
  entries: FileEntry[];
  leftOut: number;
  error: string;
}

export function joinPath(folder: string, name: string): string {
  return folder.endsWith("/") ? folder + name : `${folder}/${name}`;
}

export function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1) || "/";
}

/** The name of a file of this computer, whatever its system. */
export function localName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export function parentOf(path: string): string {
  return path.slice(0, path.lastIndexOf("/")) || "/";
}

/** The folders leading to a path, itself included: `/`, `/opt`, `/opt/app`. */
export function ancestorsOf(path: string): { name: string; path: string }[] {
  const names = path.split("/").filter(Boolean);
  return [
    { name: "/", path: "/" },
    ...names.map((name, index) => ({ name, path: `/${names.slice(0, index + 1).join("/")}` })),
  ];
}

/** The tree as lines, with what the expanded folders hold. */
export function rowsOf(
  root: string,
  listingOf: (path: string) => Listing | undefined,
  isExpanded: (path: string) => boolean,
): Row[] {
  const rows: Row[] = [];
  function add(folder: string, depth: number) {
    const listing = listingOf(folder);
    if (!listing) return;
    const note = (text: string, bad = false) =>
      rows.push({ type: "note", path: folder, depth, text, bad });
    if (listing.error) note(listing.error, true);
    else if (!listing.entries.length) note("Empty");
    for (const entry of listing.entries) {
      const path = joinPath(folder, entry.name);
      const expanded = entry.kind === "folder" && isExpanded(path);
      rows.push({ type: "entry", path, depth, entry, expanded });
      if (expanded) add(path, depth + 1);
    }
    if (listing.leftOut) note(`${listing.leftOut} more not shown`);
  }
  add(root, 0);
  return rows;
}

/** Small files are counted in bytes. */
export function sizeOf(bytes: number): string {
  return bytes < 1000 ? `${bytes} B` : formatSize(bytes);
}

/** Where `query` is in `text`, whatever the case. */
export function findAll(text: string, query: string, limit: number): number[] {
  if (!query) return [];
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "gi");
  const places: number[] = [];
  for (const match of text.matchAll(pattern)) {
    if (places.length === limit) break;
    places.push(match.index);
  }
  return places;
}

/** Like an editor: the end of the last line does not start another one. */
export function countLines(text: string): number {
  const lines = text.split("\n").length;
  return text.endsWith("\n") ? lines - 1 : lines;
}
