/** What the MongoDB editor proposes while typing, as the shell would. */

export interface Suggestion {
  label: string;
  /** Kind shown in the list: method, collection, operator. */
  type: string;
  detail?: string;
}

/** Methods of a collection that Ops Manager runs. */
export const COLLECTION_METHODS: Record<string, string> = {
  find: "(filter, projection)",
  findOne: "(filter, projection)",
  aggregate: "([stages])",
  countDocuments: "(filter)",
  estimatedDocumentCount: "()",
  distinct: "(field, filter)",
  getIndexes: "()",
  stats: "()",
  insertOne: "(document)",
  insertMany: "([documents])",
  updateOne: "(filter, changes, options)",
  updateMany: "(filter, changes, options)",
  replaceOne: "(filter, document, options)",
  deleteOne: "(filter)",
  deleteMany: "(filter)",
  createIndex: "(keys, options)",
  dropIndex: "(name)",
  drop: "()",
};

/** Calls after `find()`. */
export const CURSOR_METHODS: Record<string, string> = {
  sort: "({ field: 1 })",
  limit: "(count)",
  skip: "(count)",
  projection: "({ field: 1 })",
  hint: "(index)",
  maxTimeMS: "(milliseconds)",
};

export const DATABASE_METHODS: Record<string, string> = {
  getCollection: '("name")',
  getSiblingDB: '("name")',
  runCommand: "({ command: 1 })",
  adminCommand: "({ command: 1 })",
  getCollectionNames: "()",
  getCollectionInfos: "()",
  stats: "()",
  createCollection: '("name")',
};

const OPERATORS = [
  // Queries.
  "$eq",
  "$ne",
  "$gt",
  "$gte",
  "$lt",
  "$lte",
  "$in",
  "$nin",
  "$and",
  "$or",
  "$nor",
  "$not",
  "$exists",
  "$type",
  "$regex",
  "$options",
  "$expr",
  "$elemMatch",
  "$size",
  "$all",
  "$text",
  "$search",
  // Changes.
  "$set",
  "$unset",
  "$inc",
  "$mul",
  "$rename",
  "$min",
  "$max",
  "$push",
  "$pull",
  "$addToSet",
  "$pop",
  "$currentDate",
  "$setOnInsert",
  "$each",
  // Stages.
  "$match",
  "$project",
  "$group",
  "$sort",
  "$limit",
  "$skip",
  "$unwind",
  "$lookup",
  "$count",
  "$addFields",
  "$facet",
  "$bucket",
  "$sortByCount",
  "$replaceRoot",
  "$sample",
  "$out",
  "$merge",
  "$unionWith",
  // Expressions.
  "$sum",
  "$avg",
  "$first",
  "$last",
  "$push",
  "$concat",
  "$toLower",
  "$toUpper",
  "$dateToString",
  "$cond",
  "$ifNull",
  "$add",
  "$subtract",
  "$multiply",
  "$divide",
  "$arrayElemAt",
  "$filter",
  "$map",
  "$year",
  "$month",
  "$dayOfMonth",
];

const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;

function methods(list: Record<string, string>, type = "method"): Suggestion[] {
  return Object.entries(list).map(([label, detail]) => ({ label, type, detail }));
}

/**
 * What to propose at the end of \`before\`, the text of the line up to the
 * cursor, and where the word being typed starts in it.
 */
export function suggest(
  before: string,
  collections: readonly string[],
): { from: number; options: Suggestion[] } | null {
  const operator = /\$\w*$/.exec(before);
  if (operator) {
    const options = [...new Set(OPERATORS)].map((label) => ({ label, type: "keyword" }));
    return { from: operator.index, options };
  }
  const afterCursor = /\)\s*\.\s*(\w*)$/.exec(before);
  if (afterCursor && /\.find\([^]*\)\s*(\.\s*\w+\([^]*\)\s*)*\.\s*\w*$/.test(before)) {
    return { from: before.length - afterCursor[1]!.length, options: methods(CURSOR_METHODS) };
  }
  const ofCollection =
    /\bdb\s*\.\s*(?:getSiblingDB\([^)]*\)\s*\.\s*)?(?:getCollection\([^)]*\)|[A-Za-z_]\w*)\s*\.\s*(\w*)$/.exec(
      before,
    );
  if (ofCollection) {
    return { from: before.length - ofCollection[1]!.length, options: methods(COLLECTION_METHODS) };
  }
  const ofDatabase = /\bdb\s*\.\s*(?:getSiblingDB\([^)]*\)\s*\.\s*)?(\w*)$/.exec(before);
  if (ofDatabase) {
    const named = collections
      .filter((name) => IDENTIFIER.test(name))
      .map((label) => ({ label, type: "collection" }));
    return {
      from: before.length - ofDatabase[1]!.length,
      options: [...named, ...methods(DATABASE_METHODS)],
    };
  }
  return null;
}
