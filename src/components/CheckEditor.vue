<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { deleteCheck, saveCheck, toCommandError, type Check } from "../ipc";
import { INTERVALS, describeInterval } from "../model/checks";
import { hostList } from "../state/hosts";
import { overlay } from "../state/interface";
import DeleteButton from "./DeleteButton.vue";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

/** Stands for this computer in the list of places to leave from. */
const HERE = "";

const props = defineProps<{ check: Check }>();
const { id, enabled } = props.check;
const draft = reactive({
  url: props.check.url,
  from: props.check.from ?? HERE,
  expect: props.check.expect?.toString() ?? "",
  containing: props.check.containing,
  every: props.check.every,
  name: props.check.name,
  notify: props.check.notify,
});
const error = ref("");

// A host gone from the SSH configuration stays visible, to be changed.
const aliases = computed(() => [
  ...new Set([
    ...hostList.hosts.map((host) => host.alias),
    ...(props.check.from ? [props.check.from] : []),
  ]),
]);
const intervals = computed(() => [...new Set([...INTERVALS, draft.every])].sort((a, b) => a - b));
const expected = computed(() => {
  const text = draft.expect.trim();
  return /^\d{3}$/.test(text) ? Number(text) : null;
});
const complete = computed(
  () => /^https?:\/\/[^/\s]/.test(draft.url.trim()) && (!draft.expect.trim() || expected.value),
);
const localHint = computed(() =>
  draft.from === HERE
    ? "Sent by this computer, as a browser would."
    : `Sent by ${draft.from} through its SSH connection: localhost is ${draft.from} itself.`,
);

function close() {
  overlay.dialog = null;
}

async function apply(change: Promise<unknown>) {
  try {
    await change;
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
}

function save() {
  if (!complete.value) return;
  return apply(
    saveCheck({
      id,
      enabled,
      name: draft.name,
      url: draft.url.trim(),
      from: draft.from || null,
      expect: expected.value,
      containing: draft.containing,
      every: draft.every,
      notify: draft.notify,
    }),
  );
}
</script>

<template>
  <Dialog :title="id ? 'Edit check' : 'New check'" :error="error" @submit="save" @close="close">
    <FormField label="Address">
      <input
        v-model="draft.url"
        class="field"
        aria-label="Address"
        autofocus
        placeholder="http://localhost:8080/health"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <FormField label="Sent from" :hint="localHint">
      <select v-model="draft.from" class="field" aria-label="Sent from">
        <option :value="HERE">This computer</option>
        <option v-for="alias in aliases" :key="alias" :value="alias">{{ alias }}</option>
      </select>
    </FormField>
    <div class="row">
      <FormField label="Expect">
        <input
          v-model="draft.expect"
          class="field"
          aria-label="Expected status code"
          inputmode="numeric"
          maxlength="3"
          placeholder="Below 400"
          autocomplete="off"
        />
      </FormField>
      <FormField label="Containing">
        <input
          v-model="draft.containing"
          class="field"
          aria-label="Text the answer contains"
          placeholder="Optional"
          spellcheck="false"
          autocomplete="off"
        />
      </FormField>
      <FormField label="Every">
        <select v-model="draft.every" class="field" aria-label="Interval">
          <option v-for="seconds in intervals" :key="seconds" :value="seconds">
            {{ describeInterval(seconds) }}
          </option>
        </select>
      </FormField>
    </div>
    <FormField label="Name (optional)">
      <input
        v-model="draft.name"
        class="field"
        aria-label="Name"
        placeholder="The address, without http://"
        autocomplete="off"
      />
    </FormField>
    <label class="notify">
      <input v-model="draft.notify" type="checkbox" />
      Notify me when it goes down or its certificate is about to end
    </label>
    <template #footer>
      <DeleteButton v-if="id" @delete="apply(deleteCheck(id))" />
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!complete">
        {{ id ? "Save" : "Add check" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.row {
  display: grid;
  grid-template-columns: 1fr 1.4fr 1fr;
  gap: 10px;
  margin-top: 14px;
}

.row .form-field + .form-field {
  margin-top: 0;
}

.row + .form-field {
  margin-top: 14px;
}
.notify {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 14px;
}

.notify input {
  accent-color: var(--accent);
}
</style>
