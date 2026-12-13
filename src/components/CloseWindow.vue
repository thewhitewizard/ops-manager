<script setup lang="ts">
import { ref } from "vue";
import { toCommandError, type TmuxWindow } from "../ipc";
import { overlay } from "../state/interface";
import { endWindow } from "../state/sessions";
import Dialog from "./Dialog.vue";

const props = defineProps<{ alias: string; window: TmuxWindow }>();
const error = ref("");
const busy = ref(false);

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (busy.value) return;
  busy.value = true;
  try {
    await endWindow(props.alias, props.window);
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}
</script>

<template>
  <Dialog :title="`End ${window.name}?`" :error="error" @submit="submit" @close="close">
    <p class="text">
      What runs in this window of {{ window.sessionName }}, on {{ alias }}, will be stopped. To
      leave it running, close its tab instead.
    </p>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">Cancel</button>
      <button type="submit" class="button end" :disabled="busy">End window</button>
    </template>
  </Dialog>
</template>

<style scoped>
.text {
  color: var(--text-muted);
}

.end {
  color: var(--bad);
}
</style>
