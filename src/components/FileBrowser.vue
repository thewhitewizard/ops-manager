<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { renderScript } from "../ipc";
import { ancestorsOf, baseName, parentOf, rowsOf, sizeOf, type Row } from "../model/files";
import { browserOf, followShell, refreshTree, toggleFolder, visitFolder } from "../state/files";
import { openMenu, type MenuItem } from "../state/interface";
import { chooseUpload, confirmUpload, download, downloadTo } from "../state/transfers";
import {
  activePane,
  openFile,
  runScript,
  type PaneStatus,
  type Placement,
} from "../state/workspace";
import FileIcon from "./FileIcon.vue";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";
import { useDropping } from "./dropping";
import { usePolling } from "./polling";

const FOLLOW_MS = 5000;
const REFRESH_MS = 15_000;
/** Time for a command such as `cd` to act. */
const SETTLE_MS = 250;

type EntryRow = Row & { type: "entry" };

const props = defineProps<{ alias: string; status: PaneStatus }>();

const connected = computed(() => props.status === "open");
const browser = computed(() => browserOf(props.alias));
/** The shell to follow. None while a file is active: the tree then stays. */
const shell = computed(() => activePane.value?.shell ?? null);
const folders = computed(() => (browser.value.root ? ancestorsOf(browser.value.root) : []));
const rows = computed(() => {
  const { root, listings, expanded } = browser.value;
  return rowsOf(
    root,
    (path) => listings.get(path),
    (path) => expanded.has(path),
  );
});
const loading = computed(
  () => connected.value && !browser.value.error && !browser.value.listings.has(browser.value.root),
);
const hint = computed(() => {
  if (!browser.value.following) return "";
  if (browser.value.unreachable)
    return `Cannot tell where the shell is: ${browser.value.unreachable}`;
  return browser.value.located ? "Follows the shell" : "This shell cannot be followed";
});

function follow() {
  if (connected.value) void followShell(props.alias, shell.value);
}
function refresh() {
  if (connected.value) void refreshTree(props.alias);
}
usePolling(() => [props.alias, connected.value, shell.value], follow, FOLLOW_MS);
usePolling(() => [props.alias, connected.value], refresh, REFRESH_MS);

let settling = 0;
watch(
  () => activePane.value?.commands,
  () => {
    clearTimeout(settling);
    settling = window.setTimeout(() => {
      follow();
      refresh();
    }, SETTLE_MS);
  },
);
onBeforeUnmount(() => clearTimeout(settling));

function toggleFollowing() {
  browser.value.following = !browser.value.following;
  follow();
}

function open({ entry, path }: EntryRow, placement?: Placement) {
  if (entry.kind === "folder") toggleFolder(props.alias, path);
  else if (entry.kind === "file") openFile(props.alias, path, placement);
}

async function goInShell(folder: string) {
  runScript(props.alias, await renderScript(props.alias, "cd {folder}", { folder }), "here");
}

function showMenu(event: MouseEvent, row: EntryRow) {
  const { entry, path } = row;
  const items: MenuItem[] = [{ label: "Copy path", action: () => void writeText(path) }];
  if (entry.kind === "folder") {
    items.unshift(
      { label: "Show only this folder", action: () => visitFolder(props.alias, path) },
      { label: "Go there in the shell", action: () => void goInShell(path) },
    );
  } else if (entry.kind === "file") {
    items.unshift(
      { label: "Open", action: () => open(row) },
      { label: "Open in split right", action: () => open(row, "row") },
      { label: "Open in split down", action: () => open(row, "column") },
    );
  }
  if (entry.kind !== "other") {
    const folder = entry.kind === "folder";
    items.push(
      { label: "Download", separated: true, action: () => void download(props.alias, path) },
      {
        label: folder ? "Download to…" : "Download as…",
        action: () => void downloadTo(props.alias, path, folder),
      },
    );
  }
  if (entry.kind === "folder") items.push(...sendingItems(path));
  openMenu(event, items);
}

function sendingItems(folder: string): MenuItem[] {
  return [
    {
      label: "Send files here…",
      separated: true,
      action: () => void chooseUpload(props.alias, folder, false),
    },
    { label: "Send folders here…", action: () => void chooseUpload(props.alias, folder, true) },
  ];
}

function showSending(event: MouseEvent) {
  openMenu(
    event,
    sendingItems(browser.value.root).map((item) => ({ ...item, separated: false })),
  );
}

/** Files are dropped on a folder, on what it holds, or around the tree. */
const dropTarget = useDropping(
  (element) => {
    if (!connected.value || !root.value?.contains(element)) return undefined;
    return element.closest<HTMLElement>("[data-folder]")?.dataset.folder || browser.value.root;
  },
  (folder, paths) => confirmUpload(props.alias, folder, paths),
);

function folderOf(row: Row): string {
  if (row.type === "note") return row.path;
  return row.entry.kind === "folder" ? row.path : parentOf(row.path);
}

const root = ref<HTMLElement>();
const tree = ref<HTMLElement>();

function move(event: KeyboardEvent) {
  const buttons = [...tree.value!.querySelectorAll<HTMLElement>(".entry")];
  const index = buttons.indexOf(document.activeElement as HTMLElement);
  buttons[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
}

/** Like the arrow keys in any tree: right opens a folder, left closes it. */
function fold(row: EntryRow, expand: boolean) {
  if (row.entry.kind === "folder" && row.expanded !== expand) toggleFolder(props.alias, row.path);
}
</script>

<template>
  <div ref="root" class="files" :class="{ receiving: dropTarget }">
    <div class="toolbar">
      <span class="truncate" :class="{ unreachable: browser.unreachable }" :title="hint">
        {{ dropTarget ? `Send to ${baseName(dropTarget)}` : hint }}
      </span>
      <span class="buttons">
        <IconButton
          class="follow"
          icon="follow"
          label="Follow the folder of the shell"
          small
          :pressed="browser.following"
          @click="toggleFollowing"
        />
        <IconButton
          icon="up"
          label="Parent folder"
          small
          :disabled="!browser.root || browser.root === '/'"
          @click="visitFolder(alias, parentOf(browser.root))"
        />
        <IconButton
          icon="upload"
          label="Send files to this folder"
          small
          :disabled="!connected || !browser.root"
          @click="showSending"
        />
        <IconButton icon="refresh" label="Refresh" small :disabled="!connected" @click="refresh" />
      </span>
    </div>

    <p v-if="browser.error" class="note bad">{{ browser.error }}</p>
    <p v-else-if="!connected && !browser.root" class="note">
      {{ status === "connecting" ? "Waiting for the connection…" : `Not connected to ${alias}.` }}
    </p>
    <nav v-if="folders.length" class="path" aria-label="Folder">
      <template v-for="({ name, path }, index) in folders" :key="path">
        <button type="button" :title="path" @click="visitFolder(alias, path)">{{ name }}</button>
        <span v-if="index && index < folders.length - 1">/</span>
      </template>
    </nav>
    <p v-if="loading" class="note">Reading the folder…</p>

    <ul
      ref="tree"
      class="tree"
      :class="{ stale: !connected }"
      @keydown.up.prevent="move"
      @keydown.down.prevent="move"
    >
      <li
        v-for="row in rows"
        :key="`${row.type} ${row.path}`"
        :style="{ '--depth': row.depth }"
        :data-folder="folderOf(row)"
        :class="{ target: dropTarget === folderOf(row) }"
      >
        <p v-if="row.type === 'note'" class="remark" :class="{ bad: row.bad }">{{ row.text }}</p>
        <button
          v-else
          type="button"
          class="entry"
          :class="[row.entry.kind, { hidden: row.entry.name.startsWith('.') }]"
          :title="row.entry.link ? `${row.path}\nLink` : row.path"
          :aria-expanded="row.entry.kind === 'folder' ? row.expanded : undefined"
          @click="open(row)"
          @keydown.right.prevent="fold(row, true)"
          @keydown.left.prevent="fold(row, false)"
          @contextmenu="showMenu($event, row)"
        >
          <span class="chevron" :class="{ expanded: row.expanded }">
            <Icon v-if="row.entry.kind === 'folder'" name="right" />
          </span>
          <FileIcon
            class="kind"
            :name="row.entry.name"
            :kind="row.entry.kind === 'folder' ? 'folder' : 'file'"
            :open="row.expanded"
          />
          <span class="truncate">{{ row.entry.name }}</span>
          <Icon v-if="row.entry.link" class="link" name="external" />
          <span v-if="row.entry.kind === 'file'" class="size">
            {{ sizeOf(row.entry.size) }}
          </span>
        </button>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.files {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.receiving {
  background: color-mix(in srgb, var(--accent) 7%, transparent);
}

.target {
  background: color-mix(in srgb, var(--accent) 16%, transparent);
}

.buttons {
  display: flex;
  gap: 2px;
}

.follow[aria-pressed="true"] {
  color: var(--accent);
}

.note {
  padding: 4px 14px 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
  user-select: text;
}

.path {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  align-items: center;
  padding: 0 10px 6px;
  color: var(--text-faint);
  font: 12px / 1.6 var(--font-mono);
}

.path button {
  max-width: 100%;
  padding: 0 4px;
  border-radius: 4px;
  text-align: left;
  overflow-wrap: anywhere;
}

.path button:hover {
  background: var(--selected);
}

.path button:last-child {
  color: var(--text);
}

.tree {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

.stale {
  opacity: 0.5;
}

/* Folders can hold thousands of entries. */
li {
  content-visibility: auto;
  contain-intrinsic-height: auto 26px;
}

.entry {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 100%;
  height: 26px;
  padding: 0 8px 0 calc(2px + var(--depth) * 14px);
  border-radius: var(--radius);
  text-align: left;
}

.entry:hover {
  background: var(--hover);
}

.chevron {
  flex: none;
  width: 14px;
  height: 14px;
}

.chevron.expanded {
  transform: rotate(90deg);
}

.entry svg {
  width: 14px;
  height: 14px;
  color: var(--text-faint);
}

.unreachable {
  color: var(--warn);
}

.folder .kind {
  color: var(--accent);
}

.hidden,
.other {
  color: var(--text-muted);
}

.entry .link {
  width: 11px;
  height: 11px;
}

.size {
  flex: none;
  margin-left: auto;
  color: var(--text-faint);
  font-size: 11.5px;
}

.remark {
  padding: 4px 8px 4px calc(22px + var(--depth) * 14px);
  color: var(--text-faint);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.bad {
  color: var(--bad);
}
</style>
