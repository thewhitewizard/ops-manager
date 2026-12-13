<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import {
  deleteCommand,
  saveCommand,
  scriptVariables,
  toCommandError,
  type SavedCommand,
} from "../ipc";
import { refreshCommands } from "../state/commands";
import { overlay } from "../state/interface";
import DeleteButton from "./DeleteButton.vue";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const props = defineProps<{ command: SavedCommand }>();
const draft = reactive<SavedCommand>({
  id: props.command.id,
  name: props.command.name,
  script: props.command.script,
});
const variables = ref<string[]>([]);
const error = ref("");

const hint = computed(() =>
  variables.value.length
    ? `Asks for ${variables.value.join(", ")} before running.`
    : "Write {project} where you want to be asked for a value.",
);

watch(
  () => draft.script,
  async (script) => {
    const found = await scriptVariables(script);
    if (script === draft.script) variables.value = found;
  },
  { immediate: true },
);

function close() {
  overlay.dialog = null;
}

async function apply(change: Promise<unknown>) {
  try {
    await change;
    await refreshCommands();
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
}
</script>

<template>
  <Dialog
    :title="draft.id ? 'Edit command' : 'New command'"
    size="medium"
    :error="error"
    @submit="apply(saveCommand(draft))"
    @close="close"
  >
    <FormField label="Name">
      <input
        v-model="draft.name"
        class="field"
        aria-label="Name"
        placeholder="Project status"
        autofocus
      />
    </FormField>
    <FormField label="Command" :hint="hint">
      <textarea
        v-model="draft.script"
        class="field"
        aria-label="Command"
        placeholder="cd /opt/{project} && docker compose ps"
        spellcheck="false"
      />
    </FormField>
    <template #footer>
      <DeleteButton v-if="draft.id" @delete="apply(deleteCommand(draft.id))" />
      <button type="button" class="button" @click="close">Cancel</button>
      <button
        type="submit"
        class="button primary"
        :disabled="!draft.name.trim() || !draft.script.trim()"
      >
        Save
      </button>
    </template>
  </Dialog>
</template>
