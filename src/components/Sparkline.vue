<script setup lang="ts">
import { computed } from "vue";

/** Recent response times, oldest first; null for a request that failed. */
const props = defineProps<{ values: (number | null)[] }>();

const SHOWN = 20;
const HEIGHT = 12;
const BAR = 2;
const GAP = 1;

const bars = computed(() => {
  const values = props.values.slice(-SHOWN);
  const highest = Math.max(1, ...values.map((value) => value ?? 0));
  return values.map((value, index) => {
    const height = value === null ? HEIGHT : Math.max(2, Math.round((value / highest) * HEIGHT));
    return { x: index * (BAR + GAP), y: HEIGHT - height, height, failed: value === null };
  });
});
const width = computed(() => SHOWN * (BAR + GAP) - GAP);
</script>

<template>
  <svg
    class="sparkline"
    :width="width"
    :height="HEIGHT"
    :viewBox="`0 0 ${width} ${HEIGHT}`"
    aria-hidden="true"
  >
    <rect
      v-for="(bar, index) in bars"
      :key="index"
      :x="bar.x"
      :y="bar.y"
      :width="BAR"
      :height="bar.height"
      rx="0.5"
      :class="{ failed: bar.failed }"
    />
  </svg>
</template>

<style scoped>
.sparkline {
  flex: none;
}

rect {
  fill: var(--gauge);
  opacity: 0.7;
}

rect.failed {
  fill: var(--bad);
  opacity: 1;
}
</style>
