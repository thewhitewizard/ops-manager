<script setup lang="ts">
import { overlay } from "../state/interface";
import Dialog from "./Dialog.vue";

const props = defineProps<{ script: string; hosts: string[]; confirm: () => void }>();

function close() {
  overlay.dialog = null;
}

function submit() {
  close();
  props.confirm();
}
</script>

<template>
  <Dialog
    :title="hosts.length === 1 ? 'Run on 1 host?' : `Run on ${hosts.length} hosts?`"
    size="medium"
    @submit="submit"
    @close="close"
  >
    <pre>{{ script }}</pre>
    <ul>
      <li v-for="host in hosts" :key="host">{{ host }}</li>
    </ul>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">Cancel</button>
      <button type="submit" class="button primary">Run</button>
    </template>
  </Dialog>
</template>

<style scoped>
pre {
  max-height: 30vh;
  margin: 0;
  padding: 10px 12px;
  overflow: auto;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  font: 12px / 1.6 var(--font-mono);
  /* Every character as it will be run. */
  font-variant-ligatures: none;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

ul {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 14px;
  max-height: 20vh;
  margin-top: 12px;
  overflow-y: auto;
}
</style>
