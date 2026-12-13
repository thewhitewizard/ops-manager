<script setup lang="ts">
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onBeforeUnmount, onMounted, ref } from "vue";

const appWindow = getCurrentWindow();
const maximized = ref(false);
let stopListening: (() => void) | undefined;

async function readState() {
  maximized.value = await appWindow.isMaximized();
}

onMounted(async () => {
  await readState();
  stopListening = await appWindow.onResized(readState);
});
onBeforeUnmount(() => stopListening?.());
</script>

<template>
  <div class="controls" @mousedown.prevent>
    <button type="button" aria-label="Minimize" tabindex="-1" @click="appWindow.minimize()">
      <svg viewBox="0 0 10 10"><path d="M0 5h10" /></svg>
    </button>
    <button
      type="button"
      :aria-label="maximized ? 'Restore' : 'Maximize'"
      tabindex="-1"
      @click="appWindow.toggleMaximize()"
    >
      <svg viewBox="0 0 10 10">
        <path v-if="maximized" d="M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2" />
        <path v-else d="M.5.5h9v9h-9z" />
      </svg>
    </button>
    <button type="button" class="close" aria-label="Close" tabindex="-1" @click="appWindow.close()">
      <svg viewBox="0 0 10 10"><path d="M.5.5l9 9M9.5.5l-9 9" /></svg>
    </button>
  </div>
</template>

<style scoped>
.controls {
  display: flex;
  align-self: stretch;
  margin-left: 6px;
}

button {
  display: grid;
  place-items: center;
  width: 44px;
  color: var(--text-muted);
}

button:hover {
  background: var(--selected);
  color: var(--text);
}

.close:hover {
  background: #c42b1c;
  color: #fff;
}

svg {
  width: 10px;
  height: 10px;
  fill: none;
  stroke: currentColor;
}
</style>
