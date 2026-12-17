<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { ResultSet } from "../ipc";
import { cellText, columnWidths, numericColumns, toTsv } from "../model/databases";
import { openMenu } from "../state/interface";
import IconButton from "./IconButton.vue";

const props = defineProps<{ result: ResultSet; fontSize: number }>();

/** Rows drawn above and below what shows, for smooth scrolling. */
const SPARE = 12;

const scroller = ref<HTMLElement>();
/** Fifty characters, to measure one: `ch` is not always the width they take. */
const probe = ref<HTMLElement>();
const charWidth = ref(props.fontSize * 0.6);
const top = ref(0);
const height = ref(0);
const selected = ref<{ row: number; column: number } | null>(null);
const shown = ref<{ column: string; value: string | null } | null>(null);

const rowHeight = computed(() => Math.round(props.fontSize * 1.8));
const numberWidth = computed(() => String(props.result.rows.length).length + 1);
const widths = computed(() => columnWidths(props.result.columns, props.result.rows));
const numeric = computed(() => numericColumns(props.result.columns, props.result.rows));
const template = computed(() => {
  const px = (characters: number, padding: number) =>
    `${Math.ceil(characters * charWidth.value + padding)}px`;
  return [px(numberWidth.value, 16), ...widths.value.map((width) => px(width, 20))].join(" ");
});

async function measure() {
  await nextTick();
  if (probe.value) charWidth.value = probe.value.getBoundingClientRect().width / 50;
}
watch(() => props.fontSize, measure);
const range = computed(() => {
  const first = Math.max(0, Math.floor(top.value / rowHeight.value) - SPARE);
  const count = Math.ceil(height.value / rowHeight.value) + 2 * SPARE;
  return { first, last: Math.min(props.result.rows.length, first + count) };
});
const visible = computed(() =>
  props.result.rows
    .slice(range.value.first, range.value.last)
    .map((values, index) => ({ index: range.value.first + index, values })),
);

watch(
  () => props.result,
  () => {
    selected.value = null;
    shown.value = null;
    scroller.value?.scrollTo({ top: 0, left: 0 });
  },
);

let observer: ResizeObserver | undefined;
onMounted(() => {
  observer = new ResizeObserver(() => (height.value = scroller.value?.clientHeight ?? 0));
  observer.observe(scroller.value!);
  void measure();
  // The font may still be on its way.
  void document.fonts.ready.then(measure);
});
onBeforeUnmount(() => observer?.disconnect());

function select(row: number, column: number) {
  selected.value = { row, column };
  scroller.value?.focus({ preventScroll: true });
}

function show(row: number, column: number) {
  select(row, column);
  shown.value = { column: props.result.columns[column]!, value: props.result.rows[row]![column]! };
}

/** JSON is easier to read laid out. */
const shownText = computed(() => {
  const value = shown.value?.value;
  if (value === null || value === undefined) return "NULL";
  if (/^\s*[[{]/.test(value)) {
    try {
      return JSON.stringify(JSON.parse(value), null, 2);
    } catch {
      return value;
    }
  }
  return value;
});

function valueAt({ row, column }: { row: number; column: number }) {
  return props.result.rows[row]?.[column] ?? null;
}

const copyValue = (at: { row: number; column: number }) => writeText(valueAt(at) ?? "");
const copyRow = (row: number) => writeText(toTsv([], [props.result.rows[row]!]).slice(1));
const copyColumn = (column: number) =>
  writeText(props.result.rows.map((row) => row[column] ?? "").join("\n"));
const copyAll = () => writeText(toTsv(props.result.columns, props.result.rows));

function showMenu(event: MouseEvent, row: number, column: number) {
  select(row, column);
  openMenu(event, [
    { label: "Copy value", action: () => void copyValue({ row, column }) },
    { label: "Copy row", action: () => void copyRow(row) },
    {
      label: `Copy column “${props.result.columns[column]}”`,
      action: () => void copyColumn(column),
    },
    { label: "Copy all, with names", action: () => void copyAll(), separated: true },
    { label: "Show value", action: () => show(row, column), separated: true },
  ]);
}

/** Keeps the selected cell in sight, under the sticky header. */
function reveal({ row }: { row: number }) {
  const box = scroller.value;
  if (!box) return;
  const above = (row + 1) * rowHeight.value;
  const below = above + rowHeight.value;
  if (above - rowHeight.value < box.scrollTop) box.scrollTop = above - rowHeight.value;
  else if (below > box.scrollTop + box.clientHeight) box.scrollTop = below - box.clientHeight;
}

function handleKey(event: KeyboardEvent) {
  const at = selected.value;
  const primary = event.ctrlKey || event.metaKey;
  if (primary && event.key.toLowerCase() === "c") {
    if (at) void copyValue(at);
  } else if (at && event.key === "Enter") {
    show(at.row, at.column);
  } else if (event.key === "Escape" && shown.value) {
    shown.value = null;
  } else if (at && event.key.startsWith("Arrow")) {
    const step = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[
      event.key
    ] as [number, number] | undefined;
    if (!step) return;
    const row = Math.min(Math.max(at.row + step[0], 0), props.result.rows.length - 1);
    const column = Math.min(Math.max(at.column + step[1], 0), props.result.columns.length - 1);
    selected.value = { row, column };
    reveal(selected.value);
  } else return;
  event.preventDefault();
}
</script>

<template>
  <div class="result">
    <div
      ref="scroller"
      class="scroller"
      tabindex="0"
      :style="{ fontSize: `${fontSize}px`, '--row': `${rowHeight}px` }"
      @scroll="top = ($event.target as HTMLElement).scrollTop"
      @keydown="handleKey"
    >
      <span ref="probe" class="probe" aria-hidden="true">{{ "0".repeat(50) }}</span>
      <div class="sheet" :style="{ height: `${(result.rows.length + 1) * rowHeight}px` }">
        <div class="row head" :style="{ gridTemplateColumns: template }">
          <span class="number" />
          <span
            v-for="(name, column) in result.columns"
            :key="column"
            class="cell truncate"
            :class="{ numeric: numeric[column] }"
            :title="name"
            >{{ name }}</span
          >
        </div>
        <div
          v-for="{ index, values } in visible"
          :key="index"
          class="row"
          :style="{ gridTemplateColumns: template, top: `${(index + 1) * rowHeight}px` }"
        >
          <span class="number">{{ index + 1 }}</span>
          <span
            v-for="(value, column) in values"
            :key="column"
            class="cell truncate"
            :class="{
              null: value === null,
              numeric: numeric[column],
              selected: selected?.row === index && selected.column === column,
            }"
            @mousedown="select(index, column)"
            @dblclick="show(index, column)"
            @contextmenu="showMenu($event, index, column)"
            >{{ cellText(value) }}</span
          >
        </div>
      </div>
    </div>
    <aside v-if="shown" class="value" aria-label="Value">
      <header>
        <span class="truncate">{{ shown.column }}</span>
        <IconButton icon="copy" label="Copy value" small @click="writeText(shown.value ?? '')" />
        <IconButton icon="close" label="Close" small @click="shown = null" />
      </header>
      <pre :class="{ null: shown.value === null }">{{ shownText }}</pre>
    </aside>
  </div>
</template>

<style scoped>
.result {
  display: flex;
  flex: 1;
  min-height: 0;
}

.scroller {
  position: relative;
  flex: 1;
  min-width: 0;
  overflow: auto;
  outline: none;
  font-family: var(--font-mono);
  font-variant-ligatures: none;
}

.probe {
  position: absolute;
  visibility: hidden;
  white-space: pre;
}

.sheet {
  position: relative;
  min-width: max-content;
}

.row {
  position: absolute;
  left: 0;
  display: grid;
  min-width: 100%;
  height: var(--row);
  line-height: var(--row);
}

.head {
  position: sticky;
  z-index: 1;
  top: 0;
  border-bottom: 1px solid var(--line-strong);
  background: var(--surface-chrome);
  color: var(--text-muted);
  font-family: var(--font-ui);
  font-weight: 600;
}

.row:not(.head):hover {
  background: var(--hover);
}

.number {
  position: sticky;
  left: 0;
  padding: 0 8px;
  border-right: 1px solid var(--line);
  background: var(--surface-terminal);
  color: var(--text-faint);
  text-align: right;
}

.head .number {
  z-index: 1;
  background: var(--surface-chrome);
}

.cell {
  padding: 0 9px;
  border-right: 1px solid var(--line);
  cursor: default;
}

.numeric {
  text-align: right;
}

.null {
  color: var(--text-faint);
  font-style: italic;
}

.cell.selected {
  outline: 1.5px solid var(--accent);
  outline-offset: -1.5px;
  background: var(--selected);
}

.value {
  display: flex;
  flex: none;
  flex-direction: column;
  width: min(40%, 420px);
  border-left: 1px solid var(--line);
  background: var(--surface-chrome);
}

.value header {
  display: flex;
  align-items: center;
  gap: 4px;
  height: 30px;
  padding: 0 4px 0 12px;
  color: var(--text-muted);
  font-weight: 600;
}

.value header span {
  flex: 1;
}

.value pre {
  flex: 1;
  margin: 0;
  padding: 4px 12px 12px;
  overflow: auto;
  font: 12px / 1.5 var(--font-mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}
</style>
