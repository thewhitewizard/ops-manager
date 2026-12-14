<script setup lang="ts">
import { getVersion } from "@tauri-apps/api/app";
import { computed, onMounted, ref } from "vue";
import type { Host } from "../ipc";
import { isMac } from "../shortcuts";
import { addressOf, hostList, matchHosts } from "../state/hosts";
import { openMenu } from "../state/interface";
import { preferences } from "../state/preferences";
import { activePane, openHost, panes } from "../state/workspace";
import AppLogo from "./AppLogo.vue";
import ResizeHandle from "./ResizeHandle.vue";

const query = ref("");
const version = ref("");
onMounted(async () => (version.value = await getVersion()));

const visible = computed(() => matchHosts(hostList.hosts, query.value));
const openShells = computed(() => {
  const counts = new Map<string, number>();
  for (const pane of panes.value) {
    if (pane.status === "open") counts.set(pane.alias, (counts.get(pane.alias) ?? 0) + 1);
  }
  return counts;
});

function openFirst() {
  const host = visible.value[0];
  if (!host) return;
  query.value = "";
  openHost(host.alias);
}

function showMenu(event: MouseEvent, host: Host) {
  openMenu(event, [
    { label: "Open in new tab", action: () => openHost(host.alias) },
    { label: "Open in split right", action: () => openHost(host.alias, "row") },
    { label: "Open in split down", action: () => openHost(host.alias, "column") },
  ]);
}

function moveSelection(event: KeyboardEvent) {
  const rows = (event.currentTarget as HTMLElement).querySelectorAll<HTMLElement>(".host");
  const index = [...rows].indexOf(document.activeElement as HTMLElement);
  rows[index + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
}
</script>

<template>
  <aside class="sidebar" :style="{ width: `${preferences.sidebarWidth}px` }" aria-label="Hosts">
    <header data-tauri-drag-region :class="{ mac: isMac }">
      <AppLogo v-if="!isMac" />
      <h1 data-tauri-drag-region>Hosts</h1>
    </header>
    <div class="filter">
      <input
        v-model="query"
        class="field"
        type="search"
        placeholder="Filter"
        aria-label="Filter hosts"
        spellcheck="false"
        @keydown.enter="openFirst"
        @keydown.esc="query = ''"
      />
    </div>
    <ul class="hosts" @keydown.up.prevent="moveSelection" @keydown.down.prevent="moveSelection">
      <li v-for="host in visible" :key="host.alias">
        <button
          type="button"
          class="host"
          :class="{ current: activePane?.alias === host.alias }"
          :title="addressOf(host)"
          @dblclick="openHost(host.alias)"
          @keydown.enter.prevent="openHost(host.alias)"
          @contextmenu="showMenu($event, host)"
        >
          <span class="light" :class="{ good: openShells.has(host.alias) }" />
          <span class="names">
            <span class="alias truncate">{{ host.alias }}</span>
            <span class="address truncate">{{ addressOf(host) }}</span>
          </span>
          <span v-if="(openShells.get(host.alias) ?? 0) > 1" class="count">
            {{ openShells.get(host.alias) }}
          </span>
        </button>
      </li>
    </ul>
    <p v-if="hostList.error" class="note bad">{{ hostList.error }}</p>
    <p v-else-if="query && visible.length === 0" class="note">No host matches “{{ query }}”.</p>
    <p v-for="warning in hostList.warnings" :key="warning" class="note">{{ warning }}</p>
    <footer v-if="version">Version {{ version }}</footer>
    <ResizeHandle
      v-model="preferences.sidebarWidth"
      edge="right"
      :min="170"
      :max="380"
      label="Resize hosts"
    />
  </aside>
</template>

<style scoped>
.sidebar {
  position: relative;
  display: flex;
  flex: none;
  flex-direction: column;
  border-right: 1px solid var(--line);
  background: var(--surface-chrome);
}

header {
  display: flex;
  align-items: center;
  flex: none;
  gap: 9px;
  height: var(--bar-height);
  padding: 0 14px;
}

/* Room for the window buttons macOS draws over the page. */
header.mac {
  padding-left: 80px;
}

h1 {
  font-weight: 600;
}

.filter {
  padding: 2px 10px 8px;
}

.hosts {
  flex: 1;
  min-height: 0;
  padding: 0 8px 8px;
  overflow-y: auto;
}

.host {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 6px 8px;
  border-radius: var(--radius);
  text-align: left;
}

.host:hover,
.host:focus {
  background: var(--hover);
}

.host.current {
  background: var(--selected);
}

.names {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.address {
  color: var(--text-faint);
  font-size: 11.5px;
}

.count {
  color: var(--text-muted);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}

footer {
  flex: none;
  padding: 6px 16px 10px;
  color: var(--text-faint);
  font-size: 11.5px;
  user-select: text;
}

.note {
  padding: 8px 16px 12px;
  color: var(--text-muted);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.bad {
  color: var(--bad);
}
</style>
