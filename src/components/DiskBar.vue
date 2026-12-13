<script setup lang="ts">
import { computed } from "vue";
import { formatSize, fullness, usedShare, type Segment } from "../model/disks";
import type { Disk } from "../ipc";

const props = defineProps<{ disk: Disk; label: string; segments: Segment[] }>();

const share = computed(() => usedShare(props.disk));
const percent = computed(() => `${Math.ceil(share.value * 100)}%`);
</script>

<template>
  <div class="disk">
    <div class="line">
      <span
        class="name truncate"
        :title="`${disk.device} on ${disk.mount}\n${formatSize(disk.used)} used`"
        >{{ label }}</span
      >
      <span class="sizes">
        {{ formatSize(disk.available) }} free of {{ formatSize(disk.size) }}
      </span>
      <span class="percent" :class="fullness(share)">{{ percent }}</span>
    </div>
    <div class="bar" role="img" :aria-label="`${label}: ${percent} used`">
      <span
        v-for="segment in segments"
        :key="segment.part"
        :class="segment.part"
        :style="{ width: `${segment.share * 100}%` }"
      />
    </div>
  </div>
</template>

<style scoped>
.line {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

.name {
  flex: 1;
}

.sizes {
  flex: none;
  color: var(--text-faint);
  font-size: 12px;
}

.percent {
  flex: none;
  min-width: 30px;
  font-variant-numeric: tabular-nums;
  text-align: right;
}

.percent.high {
  color: var(--warn);
}

.percent.critical {
  color: var(--bad);
}

.bar {
  display: flex;
  gap: 1px;
  height: 5px;
  margin-top: 6px;
  overflow: hidden;
  border-radius: 3px;
  background: var(--line);
}

.bar span {
  flex: none;
  /* Small parts stay visible. */
  min-width: 2px;
  background: var(--part);
}
</style>
