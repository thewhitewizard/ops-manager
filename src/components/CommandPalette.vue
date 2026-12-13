<script setup lang="ts">
import { computed, ref } from "vue";
import { isMac } from "../shortcuts";
import { commandList, matchCommands, runCommand } from "../state/commands";
import { activeTab } from "../state/workspace";
import Palette from "./Palette.vue";

const query = ref("");
const matches = computed(() => matchCommands(commandList.commands, query.value));
const items = computed(() =>
  matches.value.map(({ id, name, script }) => ({
    key: id,
    name,
    detail: script.replaceAll("\n", " ↵ "),
  })),
);
const empty = computed(() =>
  commandList.commands.length
    ? "No command matches."
    : "No commands yet. Add one from the side panel.",
);
</script>

<template>
  <Palette
    v-model="query"
    label="Run a command"
    placeholder="Run…"
    :empty="empty"
    :items="items"
    code
    @choose="(index, alternate) => runCommand(matches[index]!, alternate ? 'column' : 'here')"
  >
    <template v-if="activeTab && items.length" #default>
      <span><kbd>Enter</kbd> active shell</span>
      <span
        ><kbd>{{ isMac ? "⌘" : "Ctrl+" }}Enter</kbd> split down</span
      >
    </template>
  </Palette>
</template>
