<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { createProject, toCommandError, type ClaudeTask, type GitHub, type Project } from "../ipc";
import { shortFolder } from "../model/sessions";
import { overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import { launchClaude, projectParents, rememberParent } from "../state/sessions";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const VISIBILITIES: [GitHub, string][] = [
  ["none", "No repository"],
  ["private", "Private"],
  ["public", "Public"],
];
const TASKS: [ClaudeTask, string][] = [
  ["newConversation", "A conversation"],
  ["server", "A Remote Control server"],
];

const props = defineProps<{ alias: string }>();
const parents = projectParents(props.alias);
const form = reactive({ name: "", parent: parents[0] ?? "~/projects", github: "none" as GitHub });
const task = ref<ClaudeTask>("newConversation");
const error = ref("");
const busy = ref(false);
/** Set once created: from then on, only Claude is left to start. */
const project = ref<Project>();
const ready = computed(
  () => !busy.value && (project.value || (form.name.trim() && form.parent.trim())),
);
const action = computed(() => {
  if (busy.value) return project.value ? "Starting…" : "Creating…";
  return project.value ? "Start Claude" : "Create";
});

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (!ready.value) return;
  busy.value = true;
  error.value = "";
  try {
    if (!project.value) {
      project.value = await createProject(props.alias, { ...form });
      rememberParent(props.alias, form.parent);
      // Leaves time to read it.
      if (project.value.warning) return;
    }
    await launchClaude(props.alias, {
      task: task.value,
      folder: project.value.folder,
      name: form.name.trim(),
      remoteControl: preferences.remoteControl,
    });
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  } finally {
    busy.value = false;
  }
}
</script>

<template>
  <Dialog
    :title="`New project on ${alias}`"
    size="medium"
    :error="error"
    @submit="submit"
    @close="close"
  >
    <template v-if="project">
      <p class="created">Created {{ shortFolder(project.folder) }}.</p>
      <p v-if="project.warning" class="warning">{{ project.warning }}</p>
    </template>
    <template v-else>
      <FormField label="Name">
        <input
          v-model="form.name"
          class="field"
          aria-label="Name"
          placeholder="my-app"
          autofocus
          spellcheck="false"
          autocomplete="off"
        />
      </FormField>
      <FormField label="Create it in">
        <input
          v-model="form.parent"
          class="field"
          aria-label="Parent folder"
          spellcheck="false"
          autocomplete="off"
        />
        <div v-if="parents.length > 1" class="chips">
          <button
            v-for="parent in parents"
            :key="parent"
            type="button"
            class="chip truncate"
            :title="parent"
            :aria-pressed="form.parent === parent"
            @click="form.parent = parent"
          >
            {{ shortFolder(parent) }}
          </button>
        </div>
      </FormField>
      <FormField label="GitHub">
        <div class="chips">
          <button
            v-for="[visibility, label] in VISIBILITIES"
            :key="visibility"
            type="button"
            class="chip"
            :aria-pressed="form.github === visibility"
            @click="form.github = visibility"
          >
            {{ label }}
          </button>
        </div>
      </FormField>
    </template>
    <FormField label="Then start Claude with">
      <div class="chips">
        <button
          v-for="[choice, label] in TASKS"
          :key="choice"
          type="button"
          class="chip"
          :aria-pressed="task === choice"
          @click="task = choice"
        >
          {{ label }}
        </button>
      </div>
    </FormField>
    <template #footer>
      <button type="button" class="button" @click="close">
        {{ project ? "Close" : "Cancel" }}
      </button>
      <button type="submit" class="button primary" :disabled="!ready">{{ action }}</button>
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

.created,
.warning {
  margin-bottom: 14px;
  overflow-wrap: anywhere;
  user-select: text;
}

.warning {
  color: var(--warn);
}
</style>
