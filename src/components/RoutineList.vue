<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { enableRoutine, openResults, type Routine, type RoutineStatus } from "../ipc";
import { describeState, healthOf } from "../model/routines";
import { openMenu, overlay } from "../state/interface";
import { attempt, newRoutine, routineList, runNow } from "../state/routines";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";

const CLOCK_STEP_MS = 20_000;

const now = ref(Date.now());
let clock = 0;
onMounted(() => (clock = window.setInterval(() => (now.value = Date.now()), CLOCK_STEP_MS)));
onBeforeUnmount(() => clearInterval(clock));

function edit(routine: Routine) {
  overlay.dialog = { type: "editRoutine", routine };
}

function showResults(routine: Routine) {
  overlay.dialog = { type: "results", routine: routine.id };
}

function showMenu(event: MouseEvent, routine: RoutineStatus) {
  const { id, enabled } = routine;
  openMenu(event, [
    { label: "Show results", action: () => showResults(routine) },
    { label: "Open results folder", action: () => attempt(openResults(id)) },
    { label: "Run now", action: () => runNow(id) },
    { label: enabled ? "Pause" : "Resume", action: () => attempt(enableRoutine(id, !enabled)) },
    { label: "Edit…", action: () => edit(routine) },
  ]);
}
</script>

<template>
  <div class="toolbar">
    <span v-if="routineList.routines.length">Run while the app is open or in the tray</span>
    <span v-else />
    <IconButton icon="plus" label="New routine" small @click="edit(newRoutine())" />
  </div>
  <p v-if="routineList.error" class="note bad">{{ routineList.error }}</p>
  <div v-else-if="routineList.loaded && !routineList.routines.length" class="note">
    <p>A routine runs a command on a schedule and keeps its output in text files.</p>
    <button type="button" class="button" @click="edit(newRoutine())">New routine</button>
  </div>
  <ul>
    <PanelItem
      v-for="routine in routineList.routines"
      :key="routine.id"
      :name="routine.name"
      :detail="describeState(routine, now)"
      :light="healthOf(routine)"
      @open="showResults(routine)"
      @menu="showMenu($event, routine)"
    >
      <template #actions>
        <IconButton icon="edit" :label="`Edit ${routine.name}`" small @click="edit(routine)" />
        <IconButton
          icon="logs"
          :label="`Results of ${routine.name}`"
          small
          @click="showResults(routine)"
        />
        <IconButton
          icon="play"
          :label="`Run ${routine.name} now`"
          small
          :disabled="routine.running"
          @click="runNow(routine.id)"
        />
      </template>
    </PanelItem>
  </ul>
</template>

<style scoped>
ul {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

.note {
  padding: 4px 14px 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
}

.note .button {
  margin-top: 12px;
  color: var(--text);
}

.bad {
  color: var(--bad);
}
</style>
