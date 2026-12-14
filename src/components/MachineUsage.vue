<script setup lang="ts">
import { computed } from "vue";
import type { Space } from "../ipc";
import { formatSize } from "../model/disks";
import { takenShare } from "../model/usage";
import { preferences } from "../state/preferences";
import { usageOf } from "../state/usage";
import UsageBar from "./UsageBar.vue";

/** The status bar keeps the figures up to date. */
const props = defineProps<{ alias: string; connected: boolean }>();

const usage = computed(() => usageOf(props.alias));
const last = computed(() => usage.value?.last);
const processor = computed(() => {
  if (!last.value) return "";
  const { cores, load } = last.value;
  return `${cores === 1 ? "1 core" : `${cores} cores`} · load ${load.toFixed(1)}`;
});

const roomIn = ({ available, size }: Space) =>
  `${formatSize(available)} available of ${formatSize(size)}`;
const full = (share: number) => [{ part: "taken", share }];
</script>

<template>
  <section v-if="last" class="machine" :class="{ stale: !connected }" aria-label="CPU and memory">
    <UsageBar
      label="CPU"
      title="Average over the last seconds"
      :detail="processor"
      :share="usage?.processor"
      :segments="full(usage?.processor ?? 0)"
    />
    <UsageBar
      label="RAM"
      title="What Linux keeps for files, and gives back when needed, counts as available"
      :detail="roomIn(last.memory)"
      :share="takenShare(last.memory)"
      :segments="full(takenShare(last.memory))"
    />
    <UsageBar
      v-if="preferences.diskDetails && last.swap.size"
      label="Swap"
      title="Disk space used when memory runs out"
      :detail="roomIn(last.swap)"
      :share="takenShare(last.swap)"
      :segments="full(takenShare(last.swap))"
    />
  </section>
</template>

<style scoped>
.machine {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 10px;
  padding: 10px 14px 12px;
  border-top: 1px solid var(--line);
}

.machine :deep(.taken) {
  --part: var(--text-muted);
}

.stale {
  opacity: 0.5;
}
</style>
