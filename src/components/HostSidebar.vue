<script setup lang="ts">
import { computed, ref } from "vue";
import { THIS_COMPUTER } from "../ipc";
import { hostAlert } from "../model/checks";
import { isMac } from "../shortcuts";
import { checkList, now } from "../state/checks";
import { hostList, matchComputer, matchHosts, type Destination } from "../state/hosts";
import { openMenu, overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import { tunnelList } from "../state/tunnels";
import { activePane, isTerminal, openBroadcast, openHost, panes } from "../state/workspace";
import AppLogo from "./AppLogo.vue";
import DatabaseList from "./DatabaseList.vue";
import IconButton from "./IconButton.vue";
import ResizeHandle from "./ResizeHandle.vue";

const query = ref("");

const hosts = computed(() => matchHosts(query.value));
const here = computed(() => matchComputer(query.value));
const groups = computed(() => [here.value, hosts.value].filter(({ length }) => length));
const openShells = computed(() => {
  const counts = new Map<string, number>();
  for (const pane of panes.value) {
    if (pane.status !== "open" || !isTerminal(pane)) continue;
    counts.set(pane.alias, (counts.get(pane.alias) ?? 0) + 1);
  }
  return counts;
});

/** What checks sent from each host say, when something is wrong. */
const alerts = computed(() => {
  const alerts = new Map<string, NonNullable<ReturnType<typeof hostAlert>>>();
  const aliases = new Set(checkList.checks.flatMap(({ from }) => (from ? [from] : [])));
  for (const alias of aliases) {
    const alert = hostAlert(checkList.checks, alias, now.value);
    if (alert) alerts.set(alias, alert);
  }
  return alerts;
});

function openFirst() {
  const host = hosts.value[0] ?? here.value[0];
  if (!host) return;
  query.value = "";
  openHost(host.alias);
}

/** A connection lasts as long as something uses it. */
function isConnected(alias: string): boolean {
  return openShells.value.has(alias) || tunnelList.tunnels.some((tunnel) => tunnel.alias === alias);
}

function showMenu(event: MouseEvent, { alias }: Destination) {
  openMenu(event, [
    { label: "Open in new tab", action: () => openHost(alias) },
    { label: "Open in split right", action: () => openHost(alias, "row") },
    { label: "Open in split down", action: () => openHost(alias, "column") },
    ...(alias === THIS_COMPUTER ? [] : [connectionsItem(alias)]),
  ]);
}

/** Looking at the connections of a host must not open one. */
function connectionsItem(alias: string) {
  return {
    label: "Connections…",
    separated: true,
    disabled: isConnected(alias) ? undefined : "Open a shell on this host first",
    action: () => (overlay.dialog = { type: "hostConnections", alias }),
  };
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
      <IconButton
        v-if="hostList.hosts.length"
        icon="broadcast"
        label="Run on several hosts"
        small
        @click="openBroadcast()"
      />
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
    <div class="hosts" @keydown.up.prevent="moveSelection" @keydown.down.prevent="moveSelection">
      <ul v-for="group in groups" :key="group[0]!.alias">
        <li v-for="host in group" :key="host.alias">
          <button
            type="button"
            class="host"
            :class="{ current: activePane?.alias === host.alias }"
            :title="host.detail"
            @dblclick="openHost(host.alias)"
            @keydown.enter.prevent="openHost(host.alias)"
            @contextmenu="showMenu($event, host)"
          >
            <span
              class="light"
              :class="alerts.get(host.alias)?.health ?? { good: openShells.has(host.alias) }"
            />
            <span class="names">
              <span class="alias truncate">{{ host.alias }}</span>
              <span
                v-if="alerts.has(host.alias)"
                class="address truncate"
                :class="alerts.get(host.alias)!.health"
                >{{ alerts.get(host.alias)!.text }}</span
              >
              <span v-else class="address truncate">{{ host.detail }}</span>
            </span>
            <span v-if="(openShells.get(host.alias) ?? 0) > 1" class="count">
              {{ openShells.get(host.alias) }}
            </span>
          </button>
        </li>
      </ul>
    </div>
    <p v-if="hostList.error" class="note bad">{{ hostList.error }}</p>
    <p v-else-if="query && !groups.length" class="note">No host matches “{{ query }}”.</p>
    <p v-for="warning in hostList.warnings" :key="warning" class="note">{{ warning }}</p>
    <DatabaseList />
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
  padding: 0 10px 0 14px;
}

/* Room for the window buttons macOS draws over the page. */
header.mac {
  padding-left: 80px;
}

h1 {
  flex: 1;
  font-weight: 600;
}

.filter {
  padding: 2px 10px 8px;
}

.hosts {
  flex: 0 1 auto;
  min-height: 64px;
  padding: 0 8px 8px;
  overflow-y: auto;
}

ul + ul {
  margin-top: 8px;
  padding-top: 8px;
  border-top: 1px solid var(--line);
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

.note {
  padding: 8px 16px 12px;
  color: var(--text-muted);
  font-size: 12px;
  overflow-wrap: anywhere;
}

.bad {
  color: var(--bad);
}

.address.busy {
  color: var(--warn);
}
</style>
