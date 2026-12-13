<script setup lang="ts">
import { computed } from "vue";
import type { Container } from "../ipc";
import { overlay } from "../state/interface";
import Dialog from "./Dialog.vue";

const props = defineProps<{
  alias: string;
  action: "stop" | "restart";
  /** The container or the project. */
  name: string;
  containers: Container[];
  confirm: () => void;
}>();

const verb = computed(() => (props.action === "stop" ? "Stop" : "Restart"));
const several = computed(() => props.containers.length > 1);

function close() {
  overlay.dialog = null;
}

function submit() {
  close();
  props.confirm();
}
</script>

<template>
  <Dialog :title="`${verb} ${name}?`" @submit="submit" @close="close">
    <p class="text">
      <template v-if="action === 'stop'">
        {{ several ? "These containers" : "This container" }} will be stopped on {{ alias }} until
        you start {{ several ? "them" : "it" }} again.
      </template>
      <template v-else>
        {{ several ? "These containers" : "This container" }} will not answer for a moment on
        {{ alias }}.
      </template>
    </p>
    <ul v-if="several">
      <li v-for="container in containers" :key="container.id" class="truncate">
        {{ container.name }}
      </li>
    </ul>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">Cancel</button>
      <button type="submit" class="button" :class="{ stop: action === 'stop' }">
        {{ verb }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.text {
  color: var(--text-muted);
}

ul {
  max-height: 30vh;
  margin-top: 12px;
  overflow-y: auto;
}

li {
  padding: 2px 0;
}

.stop {
  color: var(--bad);
}
</style>
