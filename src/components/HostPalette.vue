<script setup lang="ts">
import { computed, ref } from "vue";
import { isMac } from "../shortcuts";
import { matchComputer, matchHosts } from "../state/hosts";
import { activeTab, openHost } from "../state/workspace";
import Palette from "./Palette.vue";

const query = ref("");
const matches = computed(() => [...matchHosts(query.value), ...matchComputer(query.value)]);
const items = computed(() =>
  matches.value.map(({ alias, detail }) => ({ key: alias, name: alias, detail })),
);
</script>

<template>
  <Palette
    v-model="query"
    label="Connect to a host"
    placeholder="Connect to…"
    empty="No host matches."
    :items="items"
    @choose="(index, alternate) => openHost(matches[index]!.alias, alternate ? 'row' : 'tab')"
  >
    <template v-if="activeTab" #default>
      <span><kbd>Enter</kbd> new tab</span>
      <span
        ><kbd>{{ isMac ? "⌘" : "Ctrl+" }}Enter</kbd> split right</span
      >
    </template>
  </Palette>
</template>
