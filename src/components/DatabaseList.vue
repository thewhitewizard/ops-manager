<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { Database, DatabaseColumn, DatabaseObject, ObjectKind } from "../ipc";
import {
  describeEstimate,
  groupObjects,
  hasColumns,
  hasRows,
  KIND_NAMES,
  placeOf,
} from "../model/databases";
import { sizeOf } from "../model/files";
import {
  browse,
  databaseList,
  disconnect,
  explorerOf,
  loadSchemas,
  removeDatabase,
  showDefinition,
  toggleColumns,
  toggleExpanded,
  toggleExplorer,
  toggleSchema,
  type SchemaNode,
} from "../state/databases";
import { openMenu, overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import { activePane, openQuery } from "../state/workspace";
import DatabaseLogo from "./DatabaseLogo.vue";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const ICONS: Record<ObjectKind, InstanceType<typeof Icon>["$props"]["name"]> = {
  table: "table",
  foreignTable: "table",
  view: "view",
  materializedView: "view",
  sequence: "sequence",
  function: "function",
  procedure: "function",
  collection: "braces",
};

const blank = (): Database => ({
  id: 0,
  name: "",
  kind: "postgres",
  via: null,
  target: { type: "address", host: "localhost", port: 5432 },
  user: "",
  database: "",
  authDatabase: "",
  tls: "off",
  writable: false,
  passwordSaved: false,
});

function create() {
  overlay.dialog = { type: "editDatabase", database: blank() };
}

function edit(database: Database) {
  // A copy: the list stays as it is until the dialog saves.
  overlay.dialog = {
    type: "editDatabase",
    database: { ...database, target: { ...database.target } },
  };
}

function isCurrent(database: Database) {
  const content = activePane.value?.content;
  return content?.type === "query" && content.database === database.id;
}

function showMenu(event: MouseEvent, database: Database) {
  const tree = explorerOf(database.id);
  openMenu(event, [
    { label: "New query", action: () => openQuery(database) },
    { label: "New query in split right", action: () => openQuery(database, "", false, "row") },
    { label: "Refresh", action: () => void loadSchemas(database), separated: true },
    ...(tree?.session != null
      ? [{ label: "Disconnect", action: () => disconnect(database.id) }]
      : []),
    { label: "Edit…", action: () => edit(database), separated: true },
    { label: "Delete", action: () => void removeDatabase(database) },
  ]);
}

function showObjectMenu(event: MouseEvent, database: Database, object: DatabaseObject) {
  const mongo = database.kind === "mongo";
  openMenu(event, [
    ...(hasRows(object.kind)
      ? [
          {
            label: mongo ? "Find the first 100 documents" : "Select the first 100 rows",
            action: () => browse(database, object),
          },
        ]
      : []),
    {
      label: object.kind === "collection" ? "Show indexes" : "Show definition",
      action: () => void showDefinition(database, object),
    },
    { label: "Copy name", action: () => void writeText(object.qualified), separated: true },
  ]);
}

/** Double-click: rows of what has some, the code of the rest. */
function openObject(database: Database, object: DatabaseObject) {
  if (hasRows(object.kind)) browse(database, object);
  else void showDefinition(database, object);
}

function detailOf(object: DatabaseObject): string {
  const parts = [describeEstimate(object.rows), object.bytes === null ? "" : sizeOf(object.bytes)];
  return parts.filter(Boolean).join(" · ");
}

function groupKey(schema: SchemaNode, kind: string) {
  return `group ${schema.name} ${kind}`;
}

/** Tables and collections are what one looks for first. */
function isOpen(id: number, schema: SchemaNode, kind: ObjectKind) {
  const expanded = explorerOf(id)?.expanded.has(groupKey(schema, kind)) ?? false;
  return kind === "table" || kind === "collection" ? !expanded : expanded;
}

/** What a column says, or what an index of MongoDB is made of. */
function columnHint(database: Database, column: DatabaseColumn): string {
  const parts =
    database.kind === "mongo"
      ? [column.dataType, column.default ?? ""]
      : [
          column.dataType,
          column.nullable ? "" : "not null",
          column.default ? `default ${column.default}` : "",
        ];
  return parts.filter(Boolean).join(", ");
}

function lightOf(database: Database) {
  const tree = explorerOf(database.id);
  if (tree?.error) return { bad: true };
  if (tree?.connecting) return { busy: true };
  return { good: tree?.session != null };
}
</script>

<template>
  <section class="databases" :class="{ open: preferences.databasesOpen }" aria-label="Databases">
    <header>
      <button
        type="button"
        class="title"
        :aria-expanded="preferences.databasesOpen"
        @click="preferences.databasesOpen = !preferences.databasesOpen"
      >
        <Icon class="arrow" :class="{ open: preferences.databasesOpen }" name="right" />
        <h2>Databases</h2>
      </button>
      <IconButton icon="plus" label="Add a database" small @click="create" />
    </header>
    <div v-if="preferences.databasesOpen" class="tree">
      <p v-if="databaseList.error" class="note bad">{{ databaseList.error }}</p>
      <p v-else-if="databaseList.loaded && !databaseList.databases.length" class="note">
        Postgres or MongoDB, from this computer or through a host, also in a container.
        <button type="button" class="link" @click="create">Add one</button>
      </p>
      <ul>
        <li v-for="database in databaseList.databases" :key="database.id">
          <button
            type="button"
            class="row database"
            :class="{ current: isCurrent(database) }"
            :title="`${KIND_NAMES[database.kind]}, ${placeOf(database)}`"
            @click="toggleExplorer(database)"
            @dblclick="openQuery(database)"
            @keydown.enter.prevent="openQuery(database)"
            @contextmenu="showMenu($event, database)"
          >
            <Icon class="arrow" :class="{ open: explorerOf(database.id)?.open }" name="right" />
            <span class="logo">
              <DatabaseLogo :kind="database.kind" tinted />
              <span class="light" :class="lightOf(database)" />
            </span>
            <span class="names">
              <span class="truncate">{{ database.name }}</span>
              <span class="detail truncate">{{ placeOf(database) }}</span>
            </span>
          </button>
          <template v-for="tree in [explorerOf(database.id)]" :key="database.id">
            <div v-if="tree?.open" class="branch">
              <p v-if="tree.connecting && !tree.schemas" class="note">Connecting…</p>
              <p v-if="tree.error" class="note bad">
                {{ tree.error }}
                <button type="button" class="link" @click="loadSchemas(database)">Try again</button>
              </p>
              <ul v-if="tree.schemas">
                <li v-for="schema in tree.schemas" :key="schema.name">
                  <button
                    type="button"
                    class="row depth-1"
                    @click="toggleSchema(database.id, schema)"
                  >
                    <Icon class="arrow" :class="{ open: schema.open }" name="right" />
                    <span class="truncate">{{ schema.name }}</span>
                  </button>
                  <template v-if="schema.open">
                    <p v-if="schema.loading" class="note depth-2">Reading…</p>
                    <p v-else-if="schema.error" class="note bad depth-2">{{ schema.error }}</p>
                    <p v-else-if="schema.objects?.length === 0" class="note depth-2">Empty.</p>
                    <ul v-for="group in groupObjects(schema.objects ?? [])" :key="group.kind">
                      <li>
                        <button
                          type="button"
                          class="row depth-2 group"
                          @click="toggleExpanded(database.id, groupKey(schema, group.kind))"
                        >
                          <Icon
                            class="arrow"
                            :class="{ open: isOpen(database.id, schema, group.kind) }"
                            name="right"
                          />
                          <span class="truncate">{{ group.label }}</span>
                          <span class="count">{{ group.objects.length }}</span>
                        </button>
                        <ul v-if="isOpen(database.id, schema, group.kind)">
                          <li v-for="object in group.objects" :key="object.oid">
                            <button
                              type="button"
                              class="row depth-3"
                              :title="
                                [object.qualified, detailOf(object)].filter(Boolean).join('\n')
                              "
                              @click="hasColumns(object.kind) && toggleColumns(database.id, object)"
                              @dblclick="openObject(database, object)"
                              @keydown.enter.prevent="openObject(database, object)"
                              @contextmenu="showObjectMenu($event, database, object)"
                            >
                              <Icon
                                v-if="hasColumns(object.kind)"
                                class="arrow"
                                :class="{ open: tree.expanded.has(`object ${object.oid}`) }"
                                name="right"
                              />
                              <span v-else class="arrow" />
                              <Icon class="kind" :name="ICONS[object.kind]" />
                              <span class="truncate">{{ object.name }}</span>
                              <span v-if="object.arguments !== null" class="detail truncate"
                                >({{ object.arguments }})</span
                              >
                            </button>
                            <ul v-if="tree.expanded.has(`object ${object.oid}`)" class="columns">
                              <li
                                v-for="column in tree.columns.get(object.oid) ?? []"
                                :key="column.name"
                                class="row depth-4 column"
                                :title="columnHint(database, column)"
                              >
                                <Icon v-if="column.primary" class="kind key" name="key" />
                                <span v-else class="kind" />
                                <span class="truncate">{{ column.name }}</span>
                                <span class="detail truncate">{{ column.dataType }}</span>
                              </li>
                            </ul>
                          </li>
                        </ul>
                      </li>
                    </ul>
                  </template>
                </li>
              </ul>
            </div>
          </template>
        </li>
      </ul>
    </div>
  </section>
</template>

<style scoped>
.databases {
  display: flex;
  flex: none;
  flex-direction: column;
  min-height: 0;
  border-top: 1px solid var(--line);
}

.databases.open {
  flex: 1 1 0;
}

header {
  display: flex;
  align-items: center;
  flex: none;
  height: 34px;
  padding: 0 10px 0 6px;
}

.title {
  display: flex;
  align-items: center;
  flex: 1;
  gap: 4px;
  height: 26px;
  padding: 0 4px;
  border-radius: var(--radius);
  text-align: left;
}

.title:hover {
  background: var(--hover);
}

h2 {
  font-size: 13px;
  font-weight: 600;
}

.arrow {
  flex: none;
  width: 14px;
  height: 14px;
  color: var(--text-faint);
  transition: transform 0.12s;
}

.arrow.open {
  transform: rotate(90deg);
}

.tree {
  flex: 1;
  min-height: 0;
  padding: 0 8px 8px;
  overflow-y: auto;
}

.row {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  min-height: 24px;
  padding: 2px 6px;
  border-radius: var(--radius);
  text-align: left;
  font-size: 12.5px;
}

button.row:hover,
button.row:focus {
  background: var(--hover);
}

.row.current {
  background: var(--selected);
}

.database {
  gap: 8px;
  padding: 5px 6px;
  font-size: 13px;
}

/* The state of the connection sits on the corner of the logo. */
.logo {
  position: relative;
  display: flex;
  flex: none;
}

.logo .light {
  position: absolute;
  right: -2px;
  bottom: -1px;
  box-shadow: 0 0 0 2px var(--surface-chrome);
}

.logo .light:not(.good, .busy, .bad) {
  display: none;
}

.names {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.detail {
  min-width: 0;
  color: var(--text-faint);
  font-size: 11.5px;
}

.depth-1 {
  padding-left: 18px;
}

.depth-2 {
  padding-left: 30px;
}

.depth-3 {
  padding-left: 42px;
}

.depth-4 {
  padding-left: 62px;
}

/* Names matter more than what follows them. */
.row > .truncate:not(.detail) {
  flex: 0 1 auto;
  min-width: 2.5em;
}

.row > .detail {
  flex: 0 4 auto;
}

.group {
  color: var(--text-muted);
}

.count {
  margin-left: auto;
  color: var(--text-faint);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}

.kind {
  flex: none;
  width: 14px;
  height: 14px;
  color: var(--text-muted);
}

.key {
  color: var(--warn);
}

.column {
  cursor: default;
}

.column .detail {
  margin-left: auto;
  padding-left: 8px;
  font-family: var(--font-mono);
  font-size: 11px;
}

.note {
  padding: 4px 8px 6px;
  color: var(--text-muted);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.note.depth-2 {
  padding-left: 32px;
}

.bad {
  color: var(--bad);
}

.link {
  color: var(--text);
  text-decoration: underline;
  text-underline-offset: 2px;
}
</style>
