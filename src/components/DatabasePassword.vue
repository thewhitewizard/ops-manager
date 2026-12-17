<script setup lang="ts">
import { onBeforeUnmount, ref } from "vue";
import type { Database } from "../ipc";
import { placeOf } from "../model/databases";
import { overlay } from "../state/interface";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const props = defineProps<{
  database: Database;
  /** Why the last one was refused. */
  problem: string;
  answer: (password: string | null) => void;
}>();
const password = ref("");
let answered = false;

function reply(value: string | null) {
  if (answered) return;
  answered = true;
  props.answer(value);
  overlay.dialog = null;
}

// Closed some other way: the connection waits for nothing.
onBeforeUnmount(() => reply(null));
</script>

<template>
  <Dialog
    :title="`Password for ${database.name}`"
    :error="problem"
    @submit="reply(password)"
    @close="reply(null)"
  >
    <p class="who">
      {{ database.user }} on {{ placeOf(database) }}. It is kept until Ops Manager closes; edit the
      database to save it in the keychain.
    </p>
    <FormField label="Password">
      <input
        v-model="password"
        class="field"
        type="password"
        aria-label="Password"
        autofocus
        autocomplete="off"
      />
    </FormField>
    <template #footer>
      <button type="button" class="button" @click="reply(null)">Cancel</button>
      <button type="submit" class="button primary">Connect</button>
    </template>
  </Dialog>
</template>

<style scoped>
.who {
  margin-bottom: 14px;
  color: var(--text-muted);
}
</style>
