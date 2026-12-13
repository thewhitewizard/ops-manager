<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { toCommandError } from "../ipc";
import type { SessionGroup } from "../model/sessions";
import { overlay } from "../state/interface";
import { startWindow } from "../state/sessions";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const props = defineProps<{ alias: string; session?: SessionGroup }>();
const form = reactive({ name: "", folder: "" });
const error = ref("");
const busy = ref(false);
const ready = computed(() => !busy.value && (props.session || form.name.trim()));

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (!ready.value) return;
  busy.value = true;
  error.value = "";
  const title = form.name.trim() || props.session!.name;
  try {
    await startWindow(props.alias, { session: props.session?.id ?? null, ...form }, title);
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}
</script>

<template>
  <Dialog
    :title="session ? `New window in ${session.name}` : `New session on ${alias}`"
    :error="error"
    @submit="submit"
    @close="close"
  >
    <FormField :label="session ? 'Name (optional)' : 'Name'">
      <input
        v-model="form.name"
        class="field"
        aria-label="Name"
        autofocus
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <FormField label="Folder (optional)" hint="Where its shell starts. Your home folder if empty.">
      <input
        v-model="form.folder"
        class="field"
        aria-label="Folder"
        placeholder="~"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <template #footer>
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!ready">Create</button>
    </template>
  </Dialog>
</template>
