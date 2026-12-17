<script setup lang="ts">
import { computed, ref } from "vue";
import { measure, type Divider, type Rect } from "../model/layout";
import { activeTab, paneOf, resize, type Tab } from "../state/workspace";
import BroadcastPane from "./BroadcastPane.vue";
import FilePane from "./FilePane.vue";
import QueryPane from "./QueryPane.vue";
import TerminalPane from "./TerminalPane.vue";

const props = defineProps<{ tab: Tab }>();
const area = ref<HTMLElement>();

const visible = computed(() => activeTab.value?.id === props.tab.id);
const measured = computed(() => measure(props.tab.layout));
const tiles = computed(() =>
  [...measured.value.panes]
    // A stable order keeps terminals in place when the layout changes.
    .sort(([a], [b]) => a - b)
    .map(([id, rect]) => ({ pane: paneOf(id)!, style: place(rect) })),
);

const percent = (value: number) => `${value * 100}%`;

function place({ x, y, width, height }: Rect) {
  return {
    left: percent(x),
    top: percent(y),
    width: percent(width),
    height: percent(height),
  };
}

function placeDivider({ axis, area, ratio }: Divider) {
  return axis === "row"
    ? {
        left: percent(area.x + area.width * ratio),
        top: percent(area.y),
        height: percent(area.height),
      }
    : {
        top: percent(area.y + area.height * ratio),
        left: percent(area.x),
        width: percent(area.width),
      };
}

function drag(event: PointerEvent, { split, axis, area: shared }: Divider) {
  const box = area.value!.getBoundingClientRect();
  const handle = event.currentTarget as HTMLElement;
  const move = (next: PointerEvent) => {
    const position =
      axis === "row"
        ? ((next.clientX - box.left) / box.width - shared.x) / shared.width
        : ((next.clientY - box.top) / box.height - shared.y) / shared.height;
    resize(props.tab, split, position);
  };
  handle.setPointerCapture(event.pointerId);
  handle.addEventListener("pointermove", move);
  handle.addEventListener(
    "lostpointercapture",
    () => handle.removeEventListener("pointermove", move),
    { once: true },
  );
}
</script>

<template>
  <div v-show="visible" ref="area" class="area">
    <template v-for="{ pane, style } in tiles" :key="pane.id">
      <FilePane
        v-if="pane.content.type === 'file'"
        class="tile"
        :style="style"
        :pane="pane"
        :file="pane.content"
        :active="visible && pane.id === tab.activePane"
        :titled="tiles.length > 1"
      />
      <BroadcastPane
        v-else-if="pane.content.type === 'broadcast'"
        class="tile"
        :style="style"
        :pane="pane"
        :content="pane.content"
        :active="visible && pane.id === tab.activePane"
        :titled="tiles.length > 1"
      />
      <QueryPane
        v-else-if="pane.content.type === 'query'"
        class="tile"
        :style="style"
        :pane="pane"
        :content="pane.content"
        :active="visible && pane.id === tab.activePane"
        :titled="tiles.length > 1"
      />
      <TerminalPane
        v-else
        class="tile"
        :style="style"
        :pane="pane"
        :program="pane.content"
        :visible="visible"
        :active="visible && pane.id === tab.activePane"
        :titled="tiles.length > 1"
      />
    </template>
    <div
      v-for="divider in measured.dividers"
      :key="divider.split"
      class="divider"
      :class="divider.axis"
      :style="placeDivider(divider)"
      @pointerdown.prevent="drag($event, divider)"
      @dblclick="resize(tab, divider.split, 0.5)"
    />
  </div>
</template>

<style scoped>
.area {
  position: absolute;
  inset: 0;
}

.tile {
  position: absolute;
}

.divider {
  position: absolute;
  z-index: 1;
}

.divider::after {
  content: "";
  position: absolute;
  background: var(--line-strong);
}

.divider:hover::after,
.divider:active::after {
  background: var(--divider-hover);
}

.divider.row {
  width: 9px;
  margin-left: -4px;
  cursor: col-resize;
}

.divider.row::after {
  inset: 0 4px;
}

.divider.column {
  height: 9px;
  margin-top: -4px;
  cursor: row-resize;
}

.divider.column::after {
  inset: 4px 0;
}
</style>
