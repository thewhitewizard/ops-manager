<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import {
  diskOf,
  formatSize,
  fullness,
  mainDisk,
  segmentsOf,
  usedShare,
  type Part,
} from "../model/disks";
import type { Disk } from "../ipc";
import { refreshStorage, storageOf } from "../state/disks";
import { preferences } from "../state/preferences";
import DiskBar from "./DiskBar.vue";
import Icon from "./Icon.vue";

const REFRESH_MS = 60_000;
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
  if (props.connected && document.visibilityState === "visible") void refreshStorage(props.alias);
}

let timer = 0;
onMounted(() => {
  timer = window.setInterval(refresh, REFRESH_MS);
  document.addEventListener("visibilitychange", refresh);
});
onBeforeUnmount(() => {
  clearInterval(timer);
  document.removeEventListener("visibilitychange", refresh);
});
watch(() => [props.alias, props.connected], refresh, { immediate: true });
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
        <DiskBar :disk="disk" :label="disk.mount" :segments="partsOf(disk)" />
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

  --images: #82aad8;
  --volumes: #b59ad6;
  --build-cache: #d0966b;
  --containers: #6fb3ae;
  --other: #8d8c87;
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
