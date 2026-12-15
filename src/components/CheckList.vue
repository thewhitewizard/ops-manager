<script setup lang="ts">
import { computed } from "vue";
import { enableCheck, type Check, type CheckStatus } from "../ipc";
import { describeCheck, healthOf, nameOf } from "../model/checks";
import { attempt, checkList, checkNow, newCheck, now } from "../state/checks";
import { openMenu, overlay } from "../state/interface";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";
import Sparkline from "./Sparkline.vue";

/** Grouped by where they leave from, this computer last. */
const groups = computed(() => {
  const groups = new Map<string, CheckStatus[]>();
  const sorted = [...checkList.checks].sort((a, b) => nameOf(a).localeCompare(nameOf(b)));
  for (const check of sorted) {
    const title = check.from ?? "";
    groups.set(title, [...(groups.get(title) ?? []), check]);
  }
  return [...groups]
    .sort(([a], [b]) => (!a ? 1 : !b ? -1 : a.localeCompare(b)))
    .map(([title, checks]) => ({ title: title || "This computer", checks }));
});

const passing = computed(() => {
  const counted = checkList.checks.filter(({ state }) => state !== "paused");
  const up = counted.filter(({ state }) => state === "up").length;
  return counted.length ? `${up} of ${counted.length} passing` : "";
});

function edit(check: Check) {
  overlay.dialog = { type: "editCheck", check };
}

function showMenu(event: MouseEvent, check: CheckStatus) {
  const { id, enabled } = check;
  openMenu(event, [
    { label: "Check now", action: () => checkNow(id) },
    { label: enabled ? "Pause" : "Resume", action: () => attempt(enableCheck(id, !enabled)) },
    { label: "Edit…", action: () => edit(check) },
  ]);
}
</script>

<template>
  <div class="toolbar">
    <span>{{ passing }}</span>
    <IconButton icon="plus" label="New check" small @click="edit(newCheck())" />
  </div>
  <p v-if="checkList.error" class="note bad">{{ checkList.error }}</p>
  <div v-if="checkList.loaded && !checkList.checks.length" class="note">
    <p>
      A check asks a web address, again and again, whether it answers as it should, and watches its
      certificate. It can leave from a host, to reach what only the host can reach.
    </p>
    <button type="button" class="button" @click="edit(newCheck())">New check</button>
  </div>
  <div class="groups">
    <section v-for="group in groups" :key="group.title">
      <h3>{{ group.title }}</h3>
      <ul>
        <PanelItem
          v-for="check in group.checks"
          :key="check.id"
          :name="nameOf(check)"
          :detail="describeCheck(check, now)"
          :light="healthOf(check, now)"
          @open="edit(check)"
          @menu="showMenu($event, check)"
        >
          <template #aside>
            <Sparkline v-if="check.history.length > 1" :values="check.history" />
          </template>
          <template #actions>
            <IconButton icon="edit" :label="`Edit ${nameOf(check)}`" small @click="edit(check)" />
            <IconButton
              icon="refresh"
              :label="`Check ${nameOf(check)} now`"
              small
              @click="checkNow(check.id)"
            />
          </template>
        </PanelItem>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.groups {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

section + section {
  margin-top: 12px;
}

h3 {
  padding: 4px 8px;
  color: var(--text-muted);
  font-size: 12px;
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
