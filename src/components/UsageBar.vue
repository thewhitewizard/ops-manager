<script setup lang="ts">
import { computed } from "vue";
import { describeShare, fullness } from "../model/disks";

const props = defineProps<{
  label: string;
  title: string;
  /** What is left, or anything that helps to read the share. */
  detail: string;
  /** From 0 to 1, or nothing while it is not known. */
  share: number | undefined;
  segments: { part: string; share: number }[];
}>();

const percent = computed(() => (props.share === undefined ? "…" : describeShare(props.share)));
</script>

<template>
  <div>
    <div class="line">
      <span class="name truncate" :title="title">{{ label }}</span>
      <span class="detail">{{ detail }}</span>
      <span class="percent" :class="fullness(share ?? 0)">{{ percent }}</span>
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

.detail {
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
