<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { renderScript, THIS_COMPUTER, type ListedCommand } from "../ipc";
import { lastValue, rememberValues, suggestValues } from "../state/commands";
import { hostList } from "../state/hosts";
import { overlay } from "../state/interface";
import { newRoutine } from "../state/routines";
import {
  acceptsScripts,
  activeHost,
  activePane,
  openBroadcast,
  runScript,
  type Target,
} from "../state/workspace";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const MAX_SUGGESTIONS = 8;

const props = defineProps<{
  command: ListedCommand;
  purpose: Target | "schedule" | "broadcast";
}>();
const broadcasting = props.purpose === "broadcast";
// Neither runs on this computer.
const scheduling = props.purpose === "schedule" || broadcasting;
const current = scheduling && !activeHost.value ? undefined : activePane.value;
const alias = ref(current?.alias || hostList.hosts[0]?.alias || "");
const values = reactive<Record<string, string>>({});
const script = ref(props.command.script);

const complete = computed(
  () => alias.value && props.command.variables.every((name) => values[name]?.trim()),
);
const place = computed(() => {
  if (broadcasting) return "You choose the hosts next. They all get the same values.";
  if (scheduling || !current?.alias) return "";
  return props.purpose === "here" && acceptsScripts(current)
    ? `Runs in the active shell, on ${alias.value}.`
    : `Runs in a new shell, on ${alias.value}.`;
});

watch(
  alias,
  (host) => {
    for (const name of props.command.variables) values[name] = lastValue(host, name);
  },
  { immediate: true },
);
watch(
  [values, alias],
  async () => {
    const filled = Object.entries(values).filter(([, value]) => value.trim());
    script.value = await renderScript(
      alias.value,
      props.command.script,
      Object.fromEntries(filled),
    );
  },
  { immediate: true },
);

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (!complete.value) return;
  // The preview may be a keystroke late.
  const rendered = await renderScript(alias.value, props.command.script, { ...values });
  rememberValues(alias.value, values);
  close();
  if (props.purpose === "broadcast") {
    openBroadcast(rendered);
  } else if (props.purpose === "schedule") {
    const routine = newRoutine({
      name: props.command.name,
      script: rendered,
      hosts: [alias.value],
    });
    overlay.dialog = { type: "editRoutine", routine };
  } else {
    runScript(alias.value, rendered, props.purpose);
  }
}
</script>

<template>
  <Dialog :title="command.name" size="medium" @submit="submit" @close="close">
    <FormField v-if="!current?.alias && !broadcasting" label="Host">
      <select v-model="alias" class="field" aria-label="Host" @keydown.enter.prevent="submit">
        <option v-for="host in hostList.hosts" :key="host.alias">{{ host.alias }}</option>
        <option v-if="!scheduling">{{ THIS_COMPUTER }}</option>
      </select>
    </FormField>
    <FormField v-for="(name, index) in command.variables" :key="name" :label="name">
      <input
        v-model="values[name]"
        class="field"
        :aria-label="name"
        :autofocus="index === 0"
        spellcheck="false"
        autocomplete="off"
        @focus="($event.target as HTMLInputElement).select()"
      />
      <div v-if="suggestValues(alias, name).length" class="suggestions">
        <button
          v-for="value in suggestValues(alias, name).slice(0, MAX_SUGGESTIONS)"
          :key="value"
          type="button"
          class="chip truncate"
          :aria-pressed="values[name] === value"
          @click="values[name] = value"
        >
          {{ value }}
        </button>
      </div>
    </FormField>
    <pre class="preview">{{ script }}</pre>
    <p v-if="place" class="place">{{ place }}</p>
    <template #footer>
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!complete">
        {{ scheduling ? "Continue" : "Run" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.suggestions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.preview {
  max-height: 30vh;
  margin: 16px 0 0;
  padding: 10px 12px;
  overflow: auto;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  font: 12px / 1.6 var(--font-mono);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.place {
  margin-top: 8px;
  color: var(--text-faint);
  font-size: 12px;
}
</style>
