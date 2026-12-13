<script setup lang="ts">
import { nextTick, onMounted, ref, watch } from "vue";
import { overlay } from "../state/interface";

const props = defineProps<{
  label: string;
  placeholder: string;
  empty: string;
  items: { key: string | number; name: string; detail: string }[];
  /** Whether the detail is code. */
  code?: boolean;
}>();
const emit = defineEmits<{
  /** `alternate` when Ctrl, or Cmd on macOS, was held. */
  choose: [index: number, alternate: boolean];
}>();
const query = defineModel<string>({ required: true });

const position = ref(0);
const input = ref<HTMLInputElement>();
const results = ref<HTMLElement>();

watch(query, () => (position.value = 0));
onMounted(() => input.value?.focus());

async function move(step: number) {
  const count = props.items.length;
  if (!count) return;
  position.value = (position.value + step + count) % count;
  await nextTick();
  results.value?.querySelector(".selected")?.scrollIntoView({ block: "nearest" });
}

function close() {
  overlay.palette = null;
}

function choose(index: number, event: KeyboardEvent | MouseEvent) {
  if (!props.items[index]) return;
  close();
  emit("choose", index, event.ctrlKey || event.metaKey);
}
</script>

<template>
  <div class="backdrop" @pointerdown.self="close">
    <div
      class="palette"
      role="dialog"
      aria-modal="true"
      :aria-label="label"
      @keydown.esc.prevent.stop="close"
      @keydown.up.prevent="move(-1)"
      @keydown.down.prevent="move(1)"
      @keydown.tab.prevent="move($event.shiftKey ? -1 : 1)"
      @keydown.enter.prevent="choose(position, $event)"
    >
      <input
        ref="input"
        v-model="query"
        :placeholder="placeholder"
        :aria-label="label"
        spellcheck="false"
      />
      <ul v-if="items.length" ref="results">
        <li
          v-for="(item, index) in items"
          :key="item.key"
          :class="{ selected: index === position }"
          @pointermove="position = index"
          @click="choose(index, $event)"
        >
          <span class="truncate">{{ item.name }}</span>
          <span class="detail truncate" :class="{ code }">{{ item.detail }}</span>
        </li>
      </ul>
      <p v-else>{{ empty }}</p>
      <footer v-if="$slots.default"><slot /></footer>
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

li > :first-child {
  flex: none;
  max-width: 60%;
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

.detail {
  max-width: 60%;
  color: var(--text-faint);
  font-size: 12px;
}

.detail.code {
  font: 11.5px var(--font-mono);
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

:slotted(kbd) {
  margin-right: 3px;
  color: var(--text-muted);
  font: inherit;
}
</style>
