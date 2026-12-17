<script setup lang="ts">
import type { SQLNamespace } from "@codemirror/lang-sql";
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  shallowRef,
  watch,
} from "vue";
import {
  cancelSql,
  closeDatabase,
  listNames,
  runSql,
  toCommandError,
  type QueryOutcome,
} from "../ipc";
import {
  formatCount,
  lineAndColumn,
  offsetOf,
  placeOf,
  statementToRun,
  summarize,
} from "../model/databases";
import { Cancelled, connect, databaseList, databaseOf } from "../state/databases";
import { covered, overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import {
  activatePane,
  closePane,
  setStatus,
  type Pane,
  type QueryContent,
} from "../state/workspace";
import DatabaseLogo from "./DatabaseLogo.vue";
import IconButton from "./IconButton.vue";
import QueryEditor from "./QueryEditor.vue";
import ResultGrid from "./ResultGrid.vue";

const props = defineProps<{
  pane: Pane;
  content: QueryContent;
  active: boolean;
  /** Whether other panes share the tab. */
  titled: boolean;
}>();

const database = computed(() => databaseOf(props.content.database));
const editor = ref<InstanceType<typeof QueryEditor>>();
const kind = computed(() => database.value?.kind ?? "postgres");
const session = reactive({ id: null as number | null, server: "", connecting: false, error: "" });
const names = shallowRef<SQLNamespace>({});
const collections = shallowRef<string[]>([]);
const running = ref(false);
const outcome = shallowRef<QueryOutcome | null>(null);
/** Where the text that ran starts in the editor. */
let ranFrom = 0;
let ranText = "";
const shownResult = ref(0);
const failure = ref("");
/** Share of the height taken by the editor. */
const split = ref(0.42);

const result = computed(() => outcome.value?.results[shownResult.value]);
/** Rows kept from the statement that was stopped. */
const cutAt = computed(
  () => outcome.value?.results.find(({ truncated }) => truncated)?.rows.length ?? 0,
);
const errorPlace = computed(() => {
  const position = outcome.value?.error?.position;
  if (!position) return null;
  const at = ranFrom + offsetOf(ranText, position);
  return { at, ...lineAndColumn(editor.value?.text() ?? "", at) };
});

async function open() {
  const target = database.value;
  if (!target || session.connecting) return;
  session.connecting = true;
  session.error = "";
  setStatus(props.pane.id, "connecting");
  try {
    const opened = await connect(target);
    session.id = opened.session;
    session.server = opened.server;
    setStatus(props.pane.id, "open");
    void loadNames(opened.session);
    if (props.content.run) await run();
  } catch (error) {
    session.error = error instanceof Cancelled ? "Not connected." : toCommandError(error).message;
    setStatus(props.pane.id, "ended");
  }
  session.connecting = false;
}

/**
 * Tables and columns for completion: \`{ schema: { table: [columns] } }\`;
 * collections for MongoDB.
 */
async function loadNames(id: number) {
  try {
    const found = await listNames(id);
    if (kind.value === "mongo") {
      collections.value = found.map(({ relation }) => relation);
      return;
    }
    const namespace: Record<string, Record<string, string[]>> = {};
    for (const { schema, relation, column } of found) {
      ((namespace[schema] ??= {})[relation] ??= []).push(column);
    }
    names.value = namespace;
  } catch {
    // Completion is a help: SQL works without it.
  }
}

async function run() {
  if (session.id === null || running.value || !editor.value) return;
  const text = editor.value.text();
  const { sql, offset } = statementToRun(text, editor.value.selection());
  if (!sql.trim()) return;
  ranFrom = offset;
  ranText = sql;
  running.value = true;
  failure.value = "";
  editor.value.showError(null);
  setStatus(props.pane.id, "connecting");
  try {
    outcome.value = await runSql(session.id, sql);
    const results = outcome.value.results;
    // The last rows are what was asked for, usually.
    const withRows = results.findLastIndex(({ columns }) => columns.length > 0);
    shownResult.value = withRows >= 0 ? withRows : Math.max(results.length - 1, 0);
    await nextTick();
    if (errorPlace.value) editor.value.showError(errorPlace.value.at);
  } catch (error) {
    failure.value = toCommandError(error).message;
  }
  running.value = false;
  setStatus(props.pane.id, "open");
}

function stop() {
  if (session.id !== null && running.value) void cancelSql(session.id);
}

function showError() {
  if (errorPlace.value) editor.value?.showError(errorPlace.value.at);
  editor.value?.focus();
}

/** Drags the line between the editor and the results. */
function drag(event: PointerEvent) {
  const handle = event.currentTarget as HTMLElement;
  const box = handle.parentElement!.getBoundingClientRect();
  const move = (next: PointerEvent) => {
    split.value = Math.min(0.85, Math.max(0.12, (next.clientY - box.top) / box.height));
  };
  handle.setPointerCapture(event.pointerId);
  handle.addEventListener("pointermove", move);
  handle.addEventListener(
    "lostpointercapture",
    () => handle.removeEventListener("pointermove", move),
    {
      once: true,
    },
  );
}

function describeResult(index: number): string {
  const set = outcome.value!.results[index]!;
  return `${index + 1} · ${summarize(set, kind.value)}`;
}

onMounted(() => {
  void open();
  if (props.active) editor.value?.focus();
});
onBeforeUnmount(() => {
  stop();
  if (session.id !== null) void closeDatabase(session.id);
});
watch(
  () => props.active && !covered.value,
  async (free) => {
    await nextTick();
    if (free && !overlay.menu) editor.value?.focus();
  },
);
</script>

<template>
  <section
    class="pane"
    :class="{ active, titled }"
    :aria-label="pane.title"
    @pointerdown="activatePane(pane.id)"
    @focusin="activatePane(pane.id)"
  >
    <header>
      <template v-if="database">
        <DatabaseLogo :kind="database.kind" tinted />
        <span class="name truncate">{{ database.name }}</span>
        <span class="place truncate">{{ placeOf(database) }}</span>
        <span v-if="session.server" class="server">{{ session.server }}</span>
        <span
          class="mode"
          :class="{ writable: database.writable }"
          :title="
            database.writable
              ? 'Statements may change data: edit the database to make it read only'
              : database.kind === 'mongo'
                ? 'Methods that write are refused: edit the database to allow writes'
                : 'Every transaction is read only: edit the database to allow writes'
          "
          >{{ database.writable ? "Writes allowed" : "Read only" }}</span
        >
      </template>
      <span v-else class="name">{{ pane.title }}</span>
      <span class="spacer" />
      <button v-if="running" type="button" class="button run" @click="stop">Stop</button>
      <button
        v-else
        type="button"
        class="button primary run"
        :disabled="session.id === null"
        title="Run the selection, or everything (Ctrl+Enter)"
        @click="run"
      >
        Run
      </button>
      <IconButton
        v-if="titled"
        icon="close"
        label="Close pane"
        small
        tabindex="-1"
        @click="closePane(pane.id)"
      />
    </header>

    <div v-if="!database && databaseList.loaded" class="banner bad" role="alert">
      <span>This database is not saved any more.</span>
    </div>
    <div v-else-if="session.error" class="banner bad" role="alert">
      <span>{{ session.error }}</span>
      <button type="button" class="button" :disabled="session.connecting" @click="open">
        Connect
      </button>
    </div>

    <div class="body">
      <div class="editor" :style="{ flexBasis: `${split * 100}%` }">
        <QueryEditor
          ref="editor"
          :kind="kind"
          :initial="content.sql"
          :names="names"
          :collections="collections"
          :font-size="preferences.fontSize"
          @run="run"
        />
      </div>
      <div class="handle" @pointerdown.prevent="drag" @dblclick="split = 0.42" />
      <div class="results">
        <p v-if="session.connecting" class="note">Connecting…</p>
        <p v-else-if="running && !outcome" class="note">Running…</p>
        <p v-else-if="failure" class="note bad">{{ failure }}</p>
        <template v-else-if="outcome">
          <div class="toolbar">
            <template v-if="outcome.results.length > 1">
              <button
                v-for="(_, index) in outcome.results"
                :key="index"
                type="button"
                class="chip"
                :aria-pressed="shownResult === index"
                @click="shownResult = index"
              >
                {{ describeResult(index) }}
              </button>
            </template>
            <span v-else-if="result" class="summary">
              {{ summarize(result, kind) }}
            </span>
            <span class="spacer" />
            <span v-if="running" class="time">Running…</span>
            <span v-else class="time">{{ formatCount(outcome.milliseconds) }} ms</span>
          </div>
          <div v-if="outcome.error" class="error" role="alert">
            <p class="message">
              {{ outcome.error.message }}
              <button v-if="errorPlace" type="button" class="place-link" @click="showError">
                Line {{ errorPlace.line }}, column {{ errorPlace.column }}
              </button>
            </p>
            <p v-if="outcome.error.detail" class="more">{{ outcome.error.detail }}</p>
            <p v-if="outcome.error.hint" class="more">Hint: {{ outcome.error.hint }}</p>
            <p v-if="outcome.results.length" class="more">
              The statements before it ran: their results are above.
            </p>
          </div>
          <p v-if="outcome.cut && kind === 'mongo'" class="note">
            Stopped after {{ formatCount(cutAt) }} documents. Add <code>.limit()</code>, or a
            filter, to see others.
          </p>
          <p v-else-if="outcome.cut" class="note">
            Stopped after {{ formatCount(cutAt) }} rows. Add a <code>LIMIT</code>, or a condition,
            to see others.
          </p>
          <ul v-if="outcome.notices.length" class="notices">
            <li v-for="(notice, index) in outcome.notices" :key="index">{{ notice }}</li>
          </ul>
          <ResultGrid
            v-if="result && result.columns.length"
            :result="result"
            :font-size="Math.max(preferences.fontSize - 1, 9)"
          />
        </template>
        <p v-else-if="session.id !== null && kind === 'mongo'" class="note">
          Ctrl+Enter runs the selection, or everything, written as in mongosh:
          <code>db.books.find({ year: { $gt: 2000 } }).sort({ year: -1 })</code>. Each statement
          shows its documents here, up to 10,000.
        </p>
        <p v-else-if="session.id !== null" class="note">
          Ctrl+Enter runs the selection, or everything. Each statement shows its rows here, up to
          10,000.
        </p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.pane {
  display: flex;
  flex-direction: column;
  overflow: clip;
  background: var(--surface-terminal);
}

header {
  display: flex;
  align-items: center;
  flex: none;
  gap: 10px;
  height: 36px;
  padding: 0 6px 0 14px;
  border-bottom: 1px solid var(--line);
  color: var(--text-muted);
  font-size: 12px;
}

.titled.active header {
  background: var(--hover);
}

.name {
  flex: none;
  max-width: 30%;
  color: var(--text);
  font-weight: 600;
}

.place,
.server {
  min-width: 0;
  color: var(--text-faint);
}

.server {
  flex: none;
}

.mode {
  flex: none;
  padding: 1px 7px;
  border: 1px solid var(--line);
  border-radius: var(--radius);
  color: var(--text-muted);
}

.mode.writable {
  border-color: color-mix(in srgb, var(--warn) 45%, transparent);
  color: var(--warn);
}

.spacer {
  flex: 1;
}

.run {
  height: 26px;
  padding: 0 14px;
}

.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  gap: 16px;
  padding: 6px 8px 6px 14px;
  border-bottom: 1px solid var(--line);
  background: var(--surface-chrome);
  overflow-wrap: anywhere;
}

.banner .button {
  flex: none;
  height: 26px;
}

.banner.bad,
.note.bad {
  color: var(--bad);
}

.body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.editor {
  flex: 0 0 auto;
  min-height: 0;
}

.titled:not(.active) .body {
  opacity: var(--inactive);
}

.handle {
  position: relative;
  flex: none;
  height: 9px;
  margin: -4px 0;
  z-index: 1;
  cursor: row-resize;
}

.handle::after {
  content: "";
  position: absolute;
  inset: 4px 0;
  background: var(--line-strong);
}

.handle:hover::after,
.handle:active::after {
  background: var(--divider-hover);
}

.results {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.toolbar {
  display: flex;
  align-items: center;
  flex: none;
  flex-wrap: wrap;
  gap: 6px;
  padding: 7px 14px;
  color: var(--text-muted);
  font-size: 12px;
}

.toolbar .chip {
  height: 24px;
  font-size: 12px;
}

.time {
  color: var(--text-faint);
  font-variant-numeric: tabular-nums;
}

.note {
  padding: 8px 14px;
  color: var(--text-muted);
}

.note code {
  font: 12px var(--font-mono);
}

.error {
  flex: none;
  margin: 0 14px 8px;
  padding: 8px 12px;
  border: 1px solid color-mix(in srgb, var(--bad) 40%, transparent);
  border-radius: var(--radius);
  background: color-mix(in srgb, var(--bad) 8%, transparent);
  user-select: text;
}

.message {
  color: var(--bad);
}

.more {
  margin-top: 4px;
  color: var(--text-muted);
}

.place-link {
  margin-left: 8px;
  color: var(--text-muted);
  text-decoration: underline;
  text-underline-offset: 2px;
}

.place-link:hover {
  color: var(--text);
}

.notices {
  flex: none;
  max-height: 25%;
  margin: 0 14px 8px;
  padding: 6px 10px;
  border-left: 2px solid var(--line-strong);
  overflow: auto;
  color: var(--text-muted);
  font: 12px / 1.5 var(--font-mono);
  list-style: none;
  user-select: text;
}
</style>
