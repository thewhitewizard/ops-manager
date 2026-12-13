<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { listRuns, openResults, readOutput, toCommandError, type Run } from "../ipc";
import { describeDuration, describeMoment, describeOutcome, succeeded } from "../model/routines";
import { overlay } from "../state/interface";
import { attempt, routineList, runNow } from "../state/routines";
import Dialog from "./Dialog.vue";

const props = defineProps<{ routine: number }>();

const runs = ref<Run[]>([]);
const selected = ref<number>();
const output = ref("");
const error = ref("");

const routine = computed(() => routineList.routines.find(({ id }) => id === props.routine));
const run = computed(() => runs.value.find(({ id }) => id === selected.value));

// The list is replaced each time a routine starts, ends or changes.
watch(
  () => routineList.routines,
  async () => {
    const newest = runs.value[0]?.id;
    try {
      runs.value = await listRuns(props.routine);
    } catch (failure) {
      error.value = toCommandError(failure).message;
    }
    // Follow new results, unless an older one is being read.
    if (!run.value || selected.value === newest) selected.value = runs.value[0]?.id;
  },
  { immediate: true },
);
watch(selected, async (id) => {
  if (id === undefined) return;
  let text: string;
  try {
    text = await readOutput(id);
    error.value = "";
  } catch {
    text = "";
    error.value = "The file of this result is gone.";
  }
  if (id === selected.value) output.value = text;
});

function close() {
  overlay.dialog = null;
}

function move(event: KeyboardEvent, step: number) {
  const index = runs.value.findIndex(({ id }) => id === selected.value) + step;
  const next = runs.value[index];
  if (!next) return;
  selected.value = next.id;
  const buttons = (event.currentTarget as HTMLElement).querySelectorAll("button");
  buttons[index]?.focus();
}
</script>

<template>
  <Dialog :title="routine?.name ?? 'Routine'" size="large" :error="error" @close="close">
    <div v-if="runs.length" class="results">
      <ul @keydown.up.prevent="move($event, -1)" @keydown.down.prevent="move($event, 1)">
        <li v-for="item in runs" :key="item.id">
          <button
            type="button"
            class="run"
            :class="{ selected: item.id === selected }"
            :aria-pressed="item.id === selected"
            @click="selected = item.id"
          >
            <span class="light" :class="succeeded(item.outcome) ? 'good' : 'bad'" />
            <span class="names">
              <span>{{ describeMoment(item.started, Date.now()) }}</span>
              <span class="host truncate">{{ item.host }}</span>
            </span>
          </button>
        </li>
      </ul>
      <section v-if="run">
        <p class="outcome" :class="{ bad: !succeeded(run.outcome) }">
          {{ describeOutcome(run.outcome) }}
          <span class="duration">{{ describeDuration(run.seconds) }}</span>
        </p>
        <pre v-if="output" tabindex="0">{{ output }}</pre>
        <p v-else class="empty">Nothing was printed.</p>
      </section>
    </div>
    <p v-else class="none">
      {{ routine?.running ? "Running…" : "No results yet." }}
    </p>
    <template #footer>
      <button type="button" class="button folder" @click="attempt(openResults(props.routine))">
        Open folder
      </button>
      <button
        type="button"
        class="button"
        :disabled="!routine || routine.running"
        @click="runNow(props.routine)"
      >
        {{ routine?.running ? "Running…" : "Run now" }}
      </button>
      <button type="button" class="button primary" autofocus @click="close">Close</button>
    </template>
  </Dialog>
</template>

<style scoped>
.results {
  display: flex;
  gap: 14px;
  height: min(560px, calc(100vh - 190px));
}

ul {
  flex: none;
  width: 200px;
  overflow-y: auto;
}

.run {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--radius);
  text-align: left;
}

.run:hover {
  background: var(--hover);
}

.run.selected {
  background: var(--selected);
}

.names {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.host {
  color: var(--text-faint);
  font-size: 11.5px;
}

section {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.outcome {
  flex: none;
  margin-bottom: 8px;
  overflow-wrap: anywhere;
  user-select: text;
}

.outcome.bad {
  color: var(--bad);
}

.duration {
  margin-left: 6px;
  color: var(--text-faint);
}

pre,
.empty {
  flex: 1;
  min-height: 0;
  margin: 0;
  padding: 12px 14px;
  overflow: auto;
  border-radius: var(--radius);
  background: var(--surface-terminal);
}

pre {
  font: 12px / 1.55 var(--font-mono);
  user-select: text;
}

.empty,
.none {
  color: var(--text-faint);
}

.folder {
  margin-right: auto;
}
</style>
