<script setup lang="ts">
import { computed, ref } from "vue";
import { isMac } from "../shortcuts";
import { addressOf, hostList, matchHosts } from "../state/hosts";
import { activeTab, openHost } from "../state/workspace";
import Palette from "./Palette.vue";

const query = ref("");
const matches = computed(() => matchHosts(hostList.hosts, query.value));
const items = computed(() =>
  matches.value.map((host) => ({ key: host.alias, name: host.alias, detail: addressOf(host) })),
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
