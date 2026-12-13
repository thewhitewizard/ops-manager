<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { isMac } from "../shortcuts";
import { addressOf, hostList, matchHosts } from "../state/hosts";
import { overlay } from "../state/interface";
import { activeTab, openHost, type Placement } from "../state/workspace";

const query = ref("");
const position = ref(0);
const input = ref<HTMLInputElement>();
const results = ref<HTMLElement>();
const matches = computed(() => matchHosts(hostList.hosts, query.value));

watch(query, () => (position.value = 0));
onMounted(() => input.value?.focus());

async function move(step: number) {
  const count = matches.value.length;
  if (!count) return;
  position.value = (position.value + step + count) % count;
  await nextTick();
  results.value?.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
}

function close() {
  overlay.palette = false;
}

function choose(index: number, placement: Placement) {
  const host = matches.value[index];
  if (!host) return;
  close();
  openHost(host.alias, placement);
}

function placementFor(event: KeyboardEvent | MouseEvent): Placement {
  return event.ctrlKey || event.metaKey ? "row" : "tab";
}
</script>

<template>
  <div class="backdrop" @pointerdown.self="close">
    <div
      class="palette"
      role="dialog"
      aria-modal="true"
      aria-label="Connect to a host"
      @keydown.esc.prevent.stop="close"
      @keydown.up.prevent="move(-1)"
      @keydown.down.prevent="move(1)"
      @keydown.tab.prevent="move($event.shiftKey ? -1 : 1)"
      @keydown.enter.prevent="choose(position, placementFor($event))"
    >
      <input
        ref="input"
        v-model="query"
        placeholder="Connect to…"
        aria-label="Host"
        spellcheck="false"
      />
      <ul v-if="matches.length" ref="results">
        <li
          v-for="(host, index) in matches"
          :key="host.alias"
          :class="{ selected: index === position }"
          @pointermove="position = index"
          @click="choose(index, placementFor($event))"
        >
          <span class="truncate">{{ host.alias }}</span>
          <span class="address truncate">{{ addressOf(host) }}</span>
        </li>
      </ul>
      <p v-else>No host matches.</p>
      <footer v-if="activeTab">
        <span><kbd>Enter</kbd> new tab</span>
        <span
          ><kbd>{{ isMac ? "⌘" : "Ctrl+" }}Enter</kbd> split right</span
        >
      </footer>
    </div>
  </div>
</template>

<style scoped>
.backdrop {
  position: fixed;
  z-index: 10;
  inset: 0;
  padding-top: 14vh;
}

.palette {
  width: min(480px, calc(100vw - 48px));
  margin: 0 auto;
  overflow: hidden;
  border: 1px solid var(--line-strong);
  border-radius: 12px;
  background: var(--surface-overlay);
  box-shadow: var(--shadow-overlay);
}

input {
  width: 100%;
  height: 46px;
  padding: 0 16px;
  border: 0;
  border-bottom: 1px solid var(--line);
  outline: none;
  background: none;
  font-size: 15px;
}

input::placeholder {
  color: var(--text-faint);
}

ul {
  max-height: 320px;
  padding: 6px;
  overflow-y: auto;
}

li {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 16px;
  padding: 7px 10px;
  border-radius: var(--radius);
}

li.selected {
  background: var(--selected);
}

.address {
  color: var(--text-faint);
  font-size: 12px;
}

p {
  padding: 14px 16px;
  color: var(--text-muted);
}

footer {
  display: flex;
  gap: 16px;
  padding: 8px 16px;
  border-top: 1px solid var(--line);
  color: var(--text-faint);
  font-size: 12px;
}

kbd {
  margin-right: 3px;
  color: var(--text-muted);
  font: inherit;
}
</style>
