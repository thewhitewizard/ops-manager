import { describe, expect, it } from "vitest";
import { suggest } from "./mongo";

const labels = (before: string, collections: string[] = []) =>
  suggest(before, collections)?.options.map(({ label }) => label) ?? [];

describe("mongo completion", () => {
  it("proposes collections and methods after db", () => {
    const found = suggest("db.bo", ["books", "order-items", "authors"]);
    expect(found?.from).toBe(3);
    expect(found?.options.map(({ label }) => label)).toContain("books");
    expect(found?.options.map(({ label }) => label)).not.toContain("order-items");
    expect(labels("db.")).toContain("getSiblingDB");
    expect(labels('db.getSiblingDB("shop").', ["books"])).toContain("books");
  });

  it("proposes methods of a collection, and of a cursor after find", () => {
    expect(labels("db.books.")).toContain("aggregate");
    expect(labels('db.getCollection("a-b").fi')).toContain("find");
    expect(suggest("db.books.fi", [])?.from).toBe(9);
    expect(labels("db.books.find({ year: 1 }).")).toContain("sort");
    expect(labels("db.books.find().limit(5).s")).toContain("skip");
    expect(labels("db.books.aggregate([]).")).toEqual([]);
  });

  it("proposes operators after a dollar", () => {
    const found = suggest("db.books.find({ year: { $g", []);
    expect(found?.from).toBe(24);
    expect(found?.options.map(({ label }) => label)).toContain("$gte");
    expect(labels("SELECT 1")).toEqual([]);
  });
});
