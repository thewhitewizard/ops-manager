<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import { overlay } from "../state/interface";
import type { TerminalSession } from "../terminal/session";
import IconButton from "./IconButton.vue";

const props = defineProps<{ session: TerminalSession }>();
const text = ref("");
const input = ref<HTMLInputElement>();

watch(text, (value) => props.session.find(value, "previous", true));
onMounted(() => input.value?.focus());
onBeforeUnmount(() => props.session.endSearch());

function close() {
  overlay.searchingPane = null;
}
</script>

<template>
  <form class="find" role="search" @submit.prevent @keydown.esc.prevent="close">
    <input
      ref="input"
      v-model="text"
      class="field"
      placeholder="Find"
      aria-label="Find in terminal"
      spellcheck="false"
      @keydown.enter="session.find(text, $event.shiftKey ? 'next' : 'previous')"
    />
    <IconButton icon="up" label="Previous match (Enter)" @click="session.find(text, 'previous')" />
    <IconButton icon="down" label="Next match (Shift+Enter)" @click="session.find(text, 'next')" />
    <IconButton icon="close" label="Close (Esc)" @click="close" />
  </form>
</template>

<style scoped>
.find {
  position: absolute;
  z-index: 2;
  top: 8px;
  right: 16px;
  display: flex;
  align-items: center;
  gap: 2px;
  width: min(300px, calc(100% - 32px));
  padding: 4px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-large);
  background: var(--surface-overlay);
  box-shadow: var(--shadow-overlay);
}

.field {
  height: 28px;
  margin-right: 2px;
}
</style>
