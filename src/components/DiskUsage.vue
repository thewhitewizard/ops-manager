<script setup lang="ts">
import { computed } from "vue";
import {
  diskOf,
  formatSize,
  fullness,
  mainDisk,
  segmentsOf,
  usedShare,
  type Part,
} from "../model/disks";
import { canCleanUp } from "../model/cleanup";
import type { Disk } from "../ipc";
import { cleanupOf } from "../state/cleanup";
import { refreshStorage, storageOf } from "../state/disks";
import { overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import Icon from "./Icon.vue";
import UsageBar from "./UsageBar.vue";
import { usePolling } from "./polling";

const CHECK_MS = 5000;
const LABELS: Record<Part, string> = {
  images: "Docker images",
  volumes: "Docker volumes",
  buildCache: "Docker build cache",
  containers: "Docker containers",
  other: "Everything else",
};

const props = defineProps<{ alias: string; connected: boolean }>();

const storage = computed(() => storageOf(props.alias));
const disks = computed(() => storage.value?.disks ?? []);
const main = computed(() => mainDisk(disks.value));
const dockerDisk = computed(() => {
  const root = storage.value?.docker?.root;
  return root ? diskOf(disks.value, root) : undefined;
});
const cleanup = computed(() => cleanupOf(props.alias));
/** A clean-up can be followed, or its report read, when nothing is left. */
const cleaning = computed(() => {
  if (cleanup.value) return cleanup.value.running ? "Cleaning up…" : "What was cleaned up…";
  return props.connected && canCleanUp(storage.value?.docker) ? "Clean up…" : "";
});
/** The main disk, then the others: all of them, or those about to be full. */
const shown = computed(() => {
  const others = disks.value.filter((disk) => disk !== main.value);
  return [
    ...(main.value ? [main.value] : []),
    ...others.filter((disk) => preferences.diskDetails || fullness(usedShare(disk)) !== "fine"),
  ];
});

const partsOf = (disk: Disk) =>
  segmentsOf(disk, disk === dockerDisk.value ? storage.value?.docker : undefined);

function refresh() {
  if (props.connected) refreshStorage(props.alias);
}

usePolling(() => [props.alias, props.connected], refresh, CHECK_MS);
</script>

<template>
  <section
    v-if="main || storage?.error"
    class="usage"
    :class="{ stale: !connected }"
    aria-label="Disk space"
  >
    <button
      v-if="main"
      type="button"
      class="toggle"
      :aria-expanded="preferences.diskDetails"
      @mousedown.prevent
      @click="preferences.diskDetails = !preferences.diskDetails"
    >
      <span>Disk space</span>
      <Icon :name="preferences.diskDetails ? 'down' : 'up'" />
    </button>
    <p v-if="storage?.error && connected" class="error">{{ storage.error }}</p>
    <div class="disks">
      <div v-for="disk in shown" :key="disk.device">
        <UsageBar
          :label="disk.mount"
          :title="`${disk.device} on ${disk.mount}\n${formatSize(disk.used)} used`"
          :detail="`${formatSize(disk.available)} free of ${formatSize(disk.size)}`"
          :share="usedShare(disk)"
          :segments="partsOf(disk)"
        />
        <ul v-if="preferences.diskDetails && disk === dockerDisk">
          <li v-for="segment in partsOf(disk)" :key="segment.part">
            <span class="key" :class="segment.part" />
            <span class="part truncate">{{ LABELS[segment.part] }}</span>
            <span v-if="segment.unused" class="unused" title="Not used by any container">
              {{ formatSize(segment.unused) }} unused
            </span>
            <span class="size">{{ formatSize(segment.size) }}</span>
          </li>
        </ul>
        <button
          v-if="preferences.diskDetails && disk === dockerDisk && cleaning"
          type="button"
          class="chip"
          title="Delete images and build cache nothing uses"
          @click="overlay.dialog = { type: 'cleanUpDocker', alias }"
        >
          {{ cleaning }}
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.usage {
  flex: none;
  max-height: 55%;
  padding: 4px 14px 12px;
  overflow-y: auto;
  border-top: 1px solid var(--line);
}

.usage :deep(.images) {
  --part: var(--images);
}

.usage :deep(.volumes) {
  --part: var(--volumes);
}

.usage :deep(.buildCache) {
  --part: var(--build-cache);
}

.usage :deep(.containers) {
  --part: var(--containers);
}

.usage :deep(.other) {
  --part: var(--other);
}

.stale {
  opacity: 0.5;
}

.toggle {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  height: 28px;
  color: var(--text-muted);
  font-size: 12px;
}

.toggle:hover {
  color: var(--text);
}

.error {
  padding: 6px 0;
  color: var(--bad);
  font-size: 12px;
  overflow-wrap: anywhere;
  user-select: text;
}

.disks {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

ul {
  margin-top: 8px;
}

li {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 2px 0;
  font-size: 12px;
}

.chip {
  margin-top: 8px;
}

.key {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  background: var(--part);
}

.part {
  flex: 1;
  color: var(--text-muted);
}

.unused {
  flex: none;
  color: var(--text-faint);
  font-size: 11.5px;
}

.size {
  flex: none;
  min-width: 48px;
  font-variant-numeric: tabular-nums;
  text-align: right;
}
</style>
