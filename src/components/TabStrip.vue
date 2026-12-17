<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { inkOn } from "../model/colours";
import { panesOf } from "../model/layout";
import { databaseOf } from "../state/databases";
import { openMenu } from "../state/interface";
import {
  activateTab,
  activeTab,
  closeTab,
  colourTab,
  moveTab,
  paneOf,
  tabs,
  type Tab,
} from "../state/workspace";
import DatabaseLogo from "./DatabaseLogo.vue";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const ICONS = {
  loginShell: "shell",
  containerLogs: "logs",
  containerShell: "containers",
  tmuxWindow: "session",
  file: "file",
  broadcast: "broadcast",
  query: "database",
} as const;

const DRAG_THRESHOLD = 5;
const strip = ref<HTMLElement>();

/** Labels, numbered when several tabs show the same thing. */
const items = computed(() => {
  const seen = new Map<string, number>();
  return tabs.value.map((tab) => {
    const pane = paneOf(tab.activePane)!;
    const place = pane.content.type === "broadcast" ? "" : pane.alias;
    const key = `${place}/${pane.content.type}/${pane.title}`;
    const rank = (seen.get(key) ?? 0) + 1;
    seen.set(key, rank);
    return {
      tab,
      pane,
      label: rank > 1 ? `${pane.title} ${rank}` : pane.title,
      hint: !place || pane.title === place ? pane.title : `${pane.title} on ${place}`,
      others: panesOf(tab.layout).length - 1,
    };
  });
});

watch(activeTab, async () => {
  await nextTick();
  strip.value?.querySelector(".active")?.scrollIntoView({ inline: "nearest" });
});

/** Reorders tabs while dragging one past the middle of its neighbours. */
function press(event: PointerEvent, tab: Tab) {
  if (event.button !== 0) return;
  activateTab(tab.id);
  const element = event.currentTarget as HTMLElement;
  const origin = event.clientX;
  let dragging = false;
  const move = (next: PointerEvent) => {
    if (!dragging && Math.abs(next.clientX - origin) < DRAG_THRESHOLD) return;
    if (!dragging) element.setPointerCapture(next.pointerId);
    dragging = true;
    const others = [...strip.value!.querySelectorAll<HTMLElement>(".tab")].filter(
      (other) => other !== element,
    );
    const position = others.filter((other) => {
      const box = other.getBoundingClientRect();
      return box.left + box.width / 2 < next.clientX;
    }).length;
    moveTab(tab.id, position);
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", stop);
    window.removeEventListener("pointercancel", stop);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
  window.addEventListener("pointercancel", stop);
}

function showMenu(event: MouseEvent, tab: Tab) {
  openMenu(
    event,
    [
      ...(tab.colour
        ? [{ label: "Reset colour", action: () => colourTab(tab.id, undefined) }]
        : []),
      { label: "Close tab", action: () => closeTab(tab.id) },
    ],
    { current: tab.colour, choose: (colour) => colourTab(tab.id, colour) },
  );
}

function scroll(event: WheelEvent) {
  strip.value?.scrollBy({ left: event.deltaY || event.deltaX });
}
</script>

<template>
  <div v-if="items.length" ref="strip" class="strip" role="tablist" @wheel.passive="scroll">
    <div
      v-for="{ tab, pane, label, hint, others } in items"
      :key="tab.id"
      class="tab"
      :class="[pane.status, { active: tab.id === activeTab?.id, coloured: tab.colour }]"
      :style="tab.colour && { background: tab.colour, color: inkOn(tab.colour) }"
      role="tab"
      tabindex="0"
      :aria-selected="tab.id === activeTab?.id"
      :title="hint"
      @pointerdown="press($event, tab)"
      @keydown.enter="activateTab(tab.id)"
      @mousedown.prevent
      @auxclick.middle="closeTab(tab.id)"
      @contextmenu="showMenu($event, tab)"
    >
      <DatabaseLogo
        v-if="pane.content.type === 'query' && databaseOf(pane.content.database)"
        class="kind"
        :kind="databaseOf(pane.content.database)!.kind"
      />
      <Icon v-else class="kind" :name="ICONS[pane.content.type]" />
      <span class="truncate">{{ label }}</span>
      <span v-if="others" class="others">+{{ others }}</span>
      <IconButton
        class="close"
        icon="close"
        label="Close tab"
        small
        tabindex="-1"
        @pointerdown.stop
        @click.stop="closeTab(tab.id)"
      />
    </div>
  </div>
</template>

<style scoped>
.strip {
  display: flex;
  gap: 2px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}

.tab {
  display: flex;
  align-items: center;
  flex: 0 1 auto;
  gap: 7px;
  min-width: 110px;
  max-width: 220px;
  height: 28px;
  padding: 0 10px 0 9px;
  border-radius: var(--radius);
  color: var(--text-muted);
}

.tab:hover {
  background: var(--hover);
}

.tab.active {
  background: var(--selected);
  color: var(--text);
}

.kind {
  width: 14px;
  height: 14px;
  color: var(--text-faint);
}

.active .kind {
  color: var(--text-muted);
}

.connecting .kind {
  animation: breathe 1.2s ease-in-out infinite alternate;
}

.ended .kind {
  color: var(--bad);
}

.others {
  color: var(--text-faint);
  font-size: 11.5px;
}

.close {
  display: none;
  margin: 0 -6px 0 auto;
}

.tab:hover .close,
.tab.active .close {
  display: grid;
}

/* Its own colour says which tab it is; a ring says which one is active. */
.tab.coloured:not(.active) {
  opacity: 0.72;
}

.tab.coloured:hover {
  opacity: 1;
}

.tab.coloured.active {
  box-shadow: inset 0 0 0 1.5px currentColor;
}

.coloured .kind,
.coloured .others,
.coloured .close {
  color: inherit;
  opacity: 0.8;
}

.coloured.ended .kind {
  color: inherit;
  opacity: 0.4;
}

@keyframes breathe {
  to {
    opacity: 0.3;
  }
}
</style>
