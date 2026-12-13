<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { toCommandError, type ClaudeTask } from "../ipc";
import { shortFolder } from "../model/sessions";
import { overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import { claudeFolders, launchClaude } from "../state/sessions";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const TASKS: [ClaudeTask, string, string][] = [
  ["newConversation", "New conversation", "Starts from scratch in this folder."],
  ["continue", "Continue the last", "Goes on with the last conversation of this folder."],
  ["resume", "Resume…", "Lets you choose a past conversation of this folder in the terminal."],
  [
    "server",
    "Remote Control server",
    "Waits for conversations started from claude.ai or your phone. In a git repository, each one gets its own worktree.",
  ],
];

const props = defineProps<{ alias: string; folder?: string }>();
const folders = claudeFolders(props.alias);
const form = reactive({
  task: "newConversation" as ClaudeTask,
  folder: props.folder ?? "",
  name: "",
});
const error = ref("");
const busy = ref(false);
const hint = computed(() => TASKS.find(([task]) => task === form.task)![2]);
const ready = computed(() => !busy.value && form.folder.trim());

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (!ready.value) return;
  busy.value = true;
  error.value = "";
  try {
    await launchClaude(props.alias, { ...form, remoteControl: preferences.remoteControl });
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}
</script>

<template>
  <Dialog
    :title="`Claude on ${alias}`"
    size="medium"
    :error="error"
    @submit="submit"
    @close="close"
  >
    <FormField label="Start" :hint="hint">
      <div class="chips">
        <button
          v-for="[task, label] in TASKS"
          :key="task"
          type="button"
          class="chip"
          :aria-pressed="form.task === task"
          @click="form.task = task"
        >
          {{ label }}
        </button>
      </div>
    </FormField>
    <FormField label="Folder">
      <input
        v-model="form.folder"
        class="field"
        aria-label="Folder"
        placeholder="~/projects/my-app"
        autofocus
        spellcheck="false"
        autocomplete="off"
      />
      <div v-if="folders.length" class="chips">
        <button
          v-for="folder in folders"
          :key="folder"
          type="button"
          class="chip truncate"
          :title="folder"
          :aria-pressed="form.folder === folder"
          @click="form.folder = folder"
        >
          {{ shortFolder(folder) }}
        </button>
      </div>
    </FormField>
    <FormField label="Name (optional)" hint="The name of the folder if empty.">
      <input
        v-model="form.name"
        class="field"
        aria-label="Name"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <label v-if="form.task !== 'server'" class="remote">
      <input v-model="preferences.remoteControl" type="checkbox" />
      Also reachable from claude.ai and your phone
    </label>
    <template #footer>
      <button
        type="button"
        class="button project"
        @click="overlay.dialog = { type: 'newProject', alias }"
      >
        New project…
      </button>
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!ready">
        {{ busy ? "Starting…" : "Start" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.chip {
  max-width: 100%;
}

.project {
  margin-right: auto;
}

.remote {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 14px;
}

.remote input {
  accent-color: var(--accent);
}
</style>
