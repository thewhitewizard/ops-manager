<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { deleteRoutine, saveRoutine, toCommandError, type Routine, type Schedule } from "../ipc";
import { DAYS, describeInterval } from "../model/routines";
import { hostList } from "../state/hosts";
import { overlay } from "../state/interface";
import DeleteButton from "./DeleteButton.vue";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const INTERVALS = [5, 15, 30, 60, 180, 360, 720, 1440];

const props = defineProps<{ routine: Routine }>();
const { id, enabled, schedule } = props.routine;
const draft = reactive({
  name: props.routine.name,
  hosts: [...props.routine.hosts],
  script: props.routine.script,
  keep: props.routine.keep,
});
const kind = ref<Schedule["type"]>(schedule.type);
const minutes = ref(schedule.type === "every" ? schedule.minutes : 60);
const at = ref(schedule.type === "days" ? schedule.at.slice(0, 5) : "08:00");
const days = ref(schedule.type === "days" ? [...schedule.days] : [1, 2, 3, 4, 5, 6, 7]);
const error = ref("");

// Hosts gone from the SSH configuration stay visible, to be unselected.
const aliases = computed(() => [
  ...new Set([...hostList.hosts.map((host) => host.alias), ...props.routine.hosts]),
]);
const intervals = computed(() => [...new Set([...INTERVALS, minutes.value])].sort((a, b) => a - b));
const complete = computed(
  () =>
    draft.name.trim() &&
    draft.script.trim() &&
    draft.hosts.length > 0 &&
    draft.keep >= 1 &&
    (kind.value === "every" || (at.value && days.value.length > 0)),
);

function toggle<T>(list: T[], value: T): T[] {
  return list.includes(value) ? list.filter((known) => known !== value) : [...list, value];
}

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
  const schedule: Schedule =
    kind.value === "every"
      ? { type: "every", minutes: minutes.value }
      : { type: "days", at: at.value, days: [...days.value].sort() };
  return apply(saveRoutine({ id, enabled, schedule, ...draft, keep: Math.round(draft.keep) }));
}
</script>

<template>
  <Dialog
    :title="id ? 'Edit routine' : 'New routine'"
    size="medium"
    :error="error"
    @submit="save"
    @close="close"
  >
    <FormField label="Name">
      <input
        v-model="draft.name"
        class="field"
        aria-label="Name"
        placeholder="Disk space"
        autofocus
      />
    </FormField>
    <FormField label="Command" hint="Runs without a terminal: it cannot ask for anything.">
      <textarea
        v-model="draft.script"
        class="field"
        aria-label="Command"
        placeholder="df -h /"
        spellcheck="false"
      />
    </FormField>
    <FormField label="Hosts">
      <div class="chips">
        <button
          v-for="alias in aliases"
          :key="alias"
          type="button"
          class="chip"
          :aria-pressed="draft.hosts.includes(alias)"
          @click="draft.hosts = toggle(draft.hosts, alias)"
        >
          {{ alias }}
        </button>
      </div>
    </FormField>
    <FormField label="When">
      <div class="when">
        <select v-model="kind" class="field" aria-label="Repeat">
          <option value="days">At a set time</option>
          <option value="every">At intervals</option>
        </select>
        <input v-if="kind === 'days'" v-model="at" class="field" type="time" aria-label="Time" />
        <select v-else v-model="minutes" class="field" aria-label="Interval">
          <option v-for="choice in intervals" :key="choice" :value="choice">
            {{ describeInterval(choice) }}
          </option>
        </select>
      </div>
      <div v-if="kind === 'days'" class="chips">
        <button
          v-for="(day, index) in DAYS"
          :key="day"
          type="button"
          class="chip"
          :aria-pressed="days.includes(index + 1)"
          @click="days = toggle(days, index + 1)"
        >
          {{ day }}
        </button>
      </div>
    </FormField>
    <FormField label="Results to keep for each host" hint="Older files are deleted.">
      <input
        v-model.number="draft.keep"
        class="field keep"
        type="number"
        min="1"
        max="1000"
        aria-label="Results to keep"
      />
    </FormField>
    <template #footer>
      <DeleteButton v-if="id" @delete="apply(deleteRoutine(id))" />
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!complete">Save</button>
    </template>
  </Dialog>
</template>

<style scoped>
.chips {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.when {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.keep {
  width: 110px;
}
</style>
