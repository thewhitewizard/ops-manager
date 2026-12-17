<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { readFile, toCommandError, type FilePart, type RemoteFile } from "../ipc";
import { excerptOf } from "../model/assistant";
import { countLines, findAll, sizeOf } from "../model/files";
import { shortcutLabel } from "../shortcuts";
import { attachExcerpt } from "../state/assistant";
import { covered, overlay } from "../state/interface";
import { preferences, showPanel } from "../state/preferences";
import { download } from "../state/transfers";
import {
  activatePane,
  closePane,
  setStatus,
  type FileContent,
  type Pane,
} from "../state/workspace";
import FindBar from "./FindBar.vue";
import FileIcon from "./FileIcon.vue";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const MAX_MATCHES = 2000;
/** Space kept around the match the find bar goes to, in pixels. */
const MARGIN = 40;

const props = defineProps<{
  pane: Pane;
  file: FileContent;
  active: boolean;
  /** Whether other panes share the tab. */
  titled: boolean;
}>();

const body = ref<HTMLElement>();
const content = ref<HTMLElement>();
const read = ref<RemoteFile>();
const part = ref<FilePart>("start");
const error = ref("");
const loading = ref(false);

const text = computed(() => read.value?.text?.replace(/\r\n?/g, "\n") ?? "");
const numbers = computed(() => {
  // Nobody counted the lines before the end of a long file.
  if (!text.value || (read.value?.partial && part.value === "end")) return "";
  return Array.from({ length: countLines(text.value) }, (_, index) => index + 1).join("\n");
});
const details = computed(() => {
  if (!read.value) return "";
  const { size, modified } = read.value;
  const when =
    modified &&
    new Date(modified * 1000).toLocaleString("en-GB", { dateStyle: "medium", timeStyle: "short" });
  return [sizeOf(size), when].filter(Boolean).join(" · ");
});

async function load(wanted = part.value) {
  if (loading.value) return;
  loading.value = true;
  try {
    const next = await readFile(props.pane.alias, props.file.path, wanted);
    const moved = wanted !== part.value;
    part.value = wanted;
    read.value = next;
    error.value = "";
    setStatus(props.pane.id, "open");
    await nextTick();
    if (moved) body.value?.scrollTo({ top: wanted === "end" ? body.value.scrollHeight : 0 });
  } catch (failure) {
    error.value = toCommandError(failure).message;
    setStatus(props.pane.id, "ended");
  }
  loading.value = false;
}

function downloadThis() {
  // Where the copy can be followed.
  showPanel("files");
  void download(props.pane.alias, props.file.path);
}

function focus() {
  if (!covered.value && overlay.searchingPane !== props.pane.id) body.value?.focus();
}

const selected = ref(false);

/** What is selected in this file, and not elsewhere. */
function selection(): Selection | null {
  const current = document.getSelection();
  const here = current && !current.isCollapsed && content.value?.contains(current.anchorNode);
  return here ? current : null;
}

function watchSelection() {
  selected.value = selection() !== null;
}

function ask() {
  const current = selection();
  const excerpt = excerptOf(current?.toString() ?? "");
  if (!excerpt) return;
  current?.removeAllRanges();
  attachExcerpt(props.pane.alias, { text: excerpt, origin: `the file ${props.file.path}` });
}

function copy() {
  const copied = selection()?.toString();
  if (copied) void writeText(copied);
}

function handleKey(event: KeyboardEvent) {
  const primary = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (primary && key === "a" && content.value) {
    document.getSelection()?.selectAllChildren(content.value);
  } else if (primary && key === "c") {
    copy();
  } else if (primary && key === "l" && (event.metaKey || event.shiftKey)) {
    ask();
  } else {
    return;
  }
  event.preventDefault();
}

const search = { text: "", matches: [] as Range[], current: -1 };

/** What the find bar drives. */
const searchable = {
  find(query: string, direction: "next" | "previous" = "next", incremental = false) {
    if (query !== search.text) {
      search.text = query;
      search.matches = locate(query);
      search.current = -1;
    }
    const count = search.matches.length;
    if (!count) search.current = -1;
    else if (search.current < 0) search.current = direction === "next" ? 0 : count - 1;
    else if (!incremental) {
      search.current = (search.current + (direction === "next" ? 1 : -1) + count) % count;
    }
    highlight();
    reveal();
  },
  endSearch() {
    forgetMatches();
    focus();
  },
};

function locate(query: string): Range[] {
  const node = content.value?.firstChild;
  if (!node) return [];
  return findAll(text.value, query, MAX_MATCHES).map((start) => {
    const range = document.createRange();
    range.setStart(node, start);
    range.setEnd(node, start + query.length);
    return range;
  });
}

function forgetMatches() {
  Object.assign(search, { text: "", matches: [], current: -1 });
  highlight();
}
// They are places in the former text.
watch(text, forgetMatches);

function highlight() {
  // Older web views cannot: the current match is still brought into view.
  if (!("highlights" in CSS)) return;
  const { matches, current } = search;
  CSS.highlights.set("found", new Highlight(...matches));
  const chosen = new Highlight(...(matches[current] ? [matches[current]] : []));
  chosen.priority = 1;
  CSS.highlights.set("found-current", chosen);
}

function reveal() {
  const place = search.matches[search.current]?.getBoundingClientRect();
  const view = body.value?.getBoundingClientRect();
  if (!place || !view) return;
  if (place.top < view.top + MARGIN || place.bottom > view.bottom - MARGIN) {
    body.value!.scrollBy({ top: place.top - view.top - view.height / 3 });
  }
  if (place.left < view.left + MARGIN || place.right > view.right - MARGIN) {
    body.value!.scrollBy({ left: place.left - view.left - view.width / 2 });
  }
}

onMounted(() => {
  document.addEventListener("selectionchange", watchSelection);
  void load();
  if (props.active) focus();
});
onBeforeUnmount(() => document.removeEventListener("selectionchange", watchSelection));
watch(
  () => props.active && !covered.value,
  async (free) => {
    await nextTick();
    if (free) focus();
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
      <FileIcon :name="pane.title" kind="file" />
      <span class="path truncate" :title="file.path">
        <bdi>{{ file.path }}</bdi>
      </span>
      <span class="details">{{ details }}</span>
      <IconButton icon="download" label="Download" small @click="downloadThis" />
      <IconButton icon="refresh" label="Read again" small :disabled="loading" @click="load()" />
      <IconButton
        v-if="titled"
        icon="close"
        label="Close pane"
        small
        tabindex="-1"
        @click="closePane(pane.id)"
      />
    </header>
    <div v-if="read?.partial && read.text !== null" class="banner">
      <span>
        Only the {{ part }} is shown: {{ sizeOf(text.length) }} of {{ sizeOf(read.size) }}
      </span>
      <button
        type="button"
        class="button"
        :disabled="loading"
        @click="load(part === 'start' ? 'end' : 'start')"
      >
        Show the {{ part === "start" ? "end" : "start" }}
      </button>
    </div>
    <div v-if="error" class="banner bad" role="alert">
      <span>{{ error }}</span>
      <button type="button" class="button" :disabled="loading" @click="load()">Try again</button>
    </div>

    <div
      ref="body"
      class="body"
      tabindex="0"
      :style="{ fontSize: `${preferences.fontSize}px` }"
      @keydown="handleKey"
      @contextmenu.prevent="copy"
    >
      <p v-if="read?.text === null" class="note">This file is not text.</p>
      <p v-else-if="read && !text" class="note">This file is empty.</p>
      <template v-else-if="read">
        <pre v-if="numbers" class="numbers" aria-hidden="true">{{ numbers }}</pre>
        <pre ref="content" class="content">{{ text }}</pre>
      </template>
      <p v-else-if="loading" class="note">Reading the file…</p>
    </div>

    <button
      v-if="selected && overlay.searchingPane !== pane.id"
      type="button"
      class="ask-claude"
      :title="`Ask Claude about the selection (${shortcutLabel('L')})`"
      @mousedown.prevent
      @click="ask"
    >
      <Icon name="assistant" />
      Ask Claude
    </button>
    <FindBar v-if="overlay.searchingPane === pane.id" :session="searchable" forward />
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
  gap: 8px;
  height: 27px;
  padding: 0 4px 0 14px;
  color: var(--text-muted);
  font-size: 12px;
}

.titled.active header {
  background: var(--hover);
  color: var(--text);
}

/* Cut at the start: the name of the file matters most. */
.path {
  flex: 1;
  direction: rtl;
  text-align: left;
}

.details {
  flex: none;
  color: var(--text-faint);
}

.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  gap: 16px;
  padding: 6px 8px 6px 14px;
  border-block: 1px solid var(--line);
  background: var(--surface-chrome);
  color: var(--text-muted);
}

.banner .button {
  flex: none;
  height: 26px;
  color: var(--text);
}

.banner.bad {
  color: var(--bad);
}

.body {
  display: flex;
  flex: 1;
  min-height: 0;
  padding: 6px 0;
  overflow: auto;
  outline: none;
}

.titled:not(.active) .body {
  opacity: var(--inactive);
}

.note {
  padding: 4px 14px;
  color: var(--text-muted);
  font-size: 13px;
}

pre {
  height: max-content;
  margin: 0;
  font-family: var(--font-mono);
  /* Every character as it is in the file. */
  font-variant-ligatures: none;
  line-height: 1.5;
  tab-size: 4;
}

.numbers {
  position: sticky;
  left: 0;
  flex: none;
  padding: 0 14px;
  background: var(--surface-terminal);
  color: var(--text-faint);
  text-align: right;
}

.content {
  flex: 1 0 auto;
  padding-right: 16px;
  user-select: text;
  cursor: text;
}

.content:first-child {
  padding-left: 14px;
}
</style>
