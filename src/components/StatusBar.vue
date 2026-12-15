<script setup lang="ts">
import { getVersion } from "@tauri-apps/api/app";
import { computed, onMounted, ref, watch } from "vue";
import { pingHost, THIS_COMPUTER, type RoutineStatus } from "../ipc";
import { summarize as summarizeChecks } from "../model/checks";
import { describeShare, fullness, usedShare } from "../model/disks";
import { failuresOf } from "../model/routines";
import { isActive, summarize } from "../model/transfers";
import { healthOf } from "../model/tunnels";
import { describeTaken, takenShare } from "../model/usage";
import { openPalette } from "../shortcuts";
import { refreshDisks, storageOf } from "../state/disks";
import { checkList, now } from "../state/checks";
import { computer } from "../state/hosts";
import { openMenu } from "../state/interface";
import { preferences, showPanel } from "../state/preferences";
import { routineList } from "../state/routines";
import { chooseTheme, switchTheme, theme } from "../state/theme";
import { transferList } from "../state/transfers";
import { loadTunnels, places, refreshTunnels, visitPlace } from "../state/tunnels";
import { refreshUsage, usageOf } from "../state/usage";
import { activeHost, activePane, activeStatus } from "../state/workspace";
import Icon from "./Icon.vue";
import { usePolling } from "./polling";

const REFRESH_MS = 5000;
const MAX_PLACES = 10;

const version = ref("");
onMounted(async () => {
  void loadTunnels();
  version.value = await getVersion();
});

const alias = computed(() => activePane.value?.alias);
/** Whether the shell is on a host we can ask about. */
const connected = computed(() => !!activeHost.value && activeStatus.value === "open");

/** Milliseconds, or "silent" when the host stopped answering. */
const latency = ref<number | "silent">();
watch([alias, connected], () => (latency.value = undefined));

let measuring = "";
async function measure(host: string) {
  if (measuring === host) return;
  measuring = host;
  const answer = await pingHost(host).catch(() => "silent" as const);
  if (measuring === host) measuring = "";
  if (host === alias.value && connected.value) latency.value = answer;
}

function refresh() {
  if (places.value.some(({ tunnel }) => tunnel)) void refreshTunnels().catch(() => {});
  if (!alias.value || !connected.value) return;
  void measure(alias.value);
  void refreshUsage(alias.value);
  refreshDisks(alias.value);
}
usePolling(() => [alias.value, connected.value], refresh, REFRESH_MS);

const host = computed(() => {
  const status = activeStatus.value;
  if (status === "connecting")
    return { light: "busy", detail: activeHost.value ? "connecting…" : "starting…" };
  if (status === "ended") return { light: "bad", detail: "not connected" };
  if (alias.value === THIS_COMPUTER) return { light: "good", detail: computer.shell };
  if (latency.value === "silent") return { light: "busy", detail: "not answering" };
  const detail = latency.value === undefined ? "" : `${Math.max(1, Math.round(latency.value))} ms`;
  return { light: "good", detail };
});

const machine = computed(() => {
  const usage = alias.value && connected.value ? usageOf(alias.value) : undefined;
  if (!usage?.last) return undefined;
  const { memory } = usage.last;
  return {
    processor: usage.processor === undefined ? "…" : describeShare(usage.processor),
    processorLevel: fullness(usage.processor ?? 0),
    memory: describeTaken(memory),
    memoryLevel: fullness(takenShare(memory)),
  };
});

const otherTheme = computed(() => (theme.value === "light" ? "dark" : "light"));

/** The fullest disk, when it is about to be full. */
const disk = computed(() => {
  const disks = (alias.value && connected.value && storageOf(alias.value)?.disks) || [];
  const [fullest] = [...disks].sort((a, b) => usedShare(b) - usedShare(a));
  if (!fullest) return undefined;
  const share = usedShare(fullest);
  const level = fullness(share);
  if (level === "fine") return undefined;
  return { level, text: `${fullest.mount} ${Math.round(share * 100)}% full` };
});

function showDisks() {
  preferences.diskDetails = true;
  showPanel("containers");
}

function name(routines: RoutineStatus[], state: string) {
  const [first] = routines;
  if (!first) return "";
  return `${routines.length === 1 ? first.name : `${routines.length} routines`} ${state}`;
}

const runningRoutines = computed(() =>
  name(
    routineList.routines.filter(({ running }) => running),
    "running",
  ),
);
const failedRoutines = computed(() =>
  name(
    routineList.routines.filter((routine) => !routine.running && failuresOf(routine).length),
    "failed",
  ),
);

const checks = computed(() => summarizeChecks(checkList.checks, now.value));

const transfers = computed(() => {
  const { transfers } = transferList;
  const failed =
    !transfers.some(isActive) && transfers.some(({ state }) => state.type === "failed");
  const shown = transfers.find(isActive) ?? transfers.at(-1);
  return { text: summarize(transfers), failed, icon: shown?.direction ?? "download" } as const;
});

const tunnels = computed(() => places.value.flatMap(({ tunnel }) => tunnel ?? []));
const tunnelText = computed(() => {
  const count = tunnels.value.length;
  if (!count) return "Tunnels";
  return count === 1 ? "1 tunnel" : `${count} tunnels`;
});

function showTunnels(event: MouseEvent) {
  openMenu(event, [
    ...places.value.slice(0, MAX_PLACES).map((place) => ({
      label: `${place.name} · ${place.alias}`,
      light: healthOf(place),
      action: () => void visitPlace(place),
    })),
    { label: "Show tunnels", separated: true, action: () => showPanel("tunnels") },
  ]);
  void refreshTunnels().catch(() => {});
}
</script>

<template>
  <footer class="status" aria-label="Status bar">
    <button
      v-if="alias"
      type="button"
      title="Connect to a host"
      @mousedown.prevent
      @click="openPalette"
    >
      <span class="light" :class="host.light" />
      <span class="truncate">{{ alias }}</span>
      <span v-if="host.detail" class="detail">{{ host.detail }}</span>
    </button>
    <button
      v-if="machine"
      type="button"
      title="Show the CPU and memory"
      @mousedown.prevent
      @click="showPanel('containers')"
    >
      <span :class="machine.processorLevel">CPU {{ machine.processor }}</span>
      <span class="truncate" :class="machine.memoryLevel">RAM {{ machine.memory }}</span>
    </button>
    <button
      v-if="disk"
      type="button"
      :class="disk.level"
      title="Show the disks"
      @mousedown.prevent
      @click="showDisks"
    >
      <span class="truncate">{{ disk.text }}</span>
    </button>
    <span class="space" />
    <button
      v-if="transfers.text"
      type="button"
      :class="{ critical: transfers.failed }"
      title="Show the copies"
      @mousedown.prevent
      @click="showPanel('files')"
    >
      <Icon :name="transfers.icon" />
      <span class="truncate">{{ transfers.text }}</span>
    </button>
    <button
      v-if="runningRoutines"
      type="button"
      title="Show the routines"
      @mousedown.prevent
      @click="showPanel('routines')"
    >
      <Icon name="clock" />
      <span class="truncate">{{ runningRoutines }}</span>
    </button>
    <button
      v-if="failedRoutines"
      type="button"
      class="critical"
      title="Show the routines"
      @mousedown.prevent
      @click="showPanel('routines')"
    >
      <Icon name="clock" />
      <span class="truncate">{{ failedRoutines }}</span>
    </button>
    <button
      v-if="checks"
      type="button"
      :class="checks.health === 'bad' ? 'critical' : 'high'"
      title="Show the checks"
      @mousedown.prevent
      @click="showPanel('checks')"
    >
      <Icon name="pulse" />
      <span class="truncate">{{ checks.text }}</span>
    </button>
    <button
      v-if="places.length"
      type="button"
      :class="{ critical: tunnels.some(({ problem }) => problem) }"
      title="Tunnels"
      @mousedown.prevent
      @click="showTunnels"
    >
      <Icon name="tunnel" />
      <span>{{ tunnelText }}</span>
    </button>
    <button
      type="button"
      class="theme"
      :title="`Switch to the ${otherTheme} theme\nRight-click to follow the system`"
      :aria-label="`Switch to the ${otherTheme} theme`"
      @mousedown.prevent
      @click="switchTheme"
      @contextmenu="chooseTheme"
    >
      <Icon :name="otherTheme === 'light' ? 'sun' : 'moon'" />
    </button>
    <span v-if="version" class="version">{{ version }}</span>
  </footer>
</template>

<style scoped>
.status {
  display: flex;
  align-items: center;
  flex: none;
  gap: 2px;
  height: 24px;
  padding: 0 6px;
  border-top: 1px solid var(--line);
  background: var(--surface-chrome);
  color: var(--text-muted);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
}

button {
  display: flex;
  align-items: center;
  flex: 0 1 auto;
  gap: 6px;
  min-width: 0;
  height: 20px;
  padding: 0 8px;
  border-radius: 4px;
  white-space: nowrap;
}

button:hover {
  background: var(--selected);
  color: var(--text);
}

button svg {
  width: 13px;
  height: 13px;
}

.detail {
  color: var(--text-faint);
}

.high {
  color: var(--warn);
}

.critical {
  color: var(--bad);
}

.space {
  flex: 1;
}

.theme {
  flex: none;
}

.version {
  flex: none;
  padding: 0 8px;
  color: var(--text-faint);
  user-select: text;
}
</style>
