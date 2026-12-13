<script setup lang="ts">
const width = defineModel<number>({ required: true });
const props = defineProps<{
  /** Edge of the panel the handle sits on. */
  edge: "left" | "right";
  min: number;
  max: number;
  label: string;
}>();

function clamp(value: number) {
  return Math.round(Math.min(props.max, Math.max(props.min, value)));
}

function start(event: PointerEvent) {
  const handle = event.currentTarget as HTMLElement;
  const origin = event.clientX;
  const initial = width.value;
  const sign = props.edge === "right" ? 1 : -1;
  const move = (next: PointerEvent) => {
    width.value = clamp(initial + sign * (next.clientX - origin));
  };
  handle.setPointerCapture(event.pointerId);
  handle.addEventListener("pointermove", move);
  handle.addEventListener(
    "lostpointercapture",
    () => handle.removeEventListener("pointermove", move),
    { once: true },
  );
}

function nudge(step: number) {
  width.value = clamp(width.value + (props.edge === "right" ? step : -step));
}
</script>

<template>
  <div
    class="handle"
    :class="edge"
    role="separator"
    aria-orientation="vertical"
    tabindex="0"
    :aria-label="label"
    :aria-valuenow="width"
    :aria-valuemin="min"
    :aria-valuemax="max"
    @pointerdown.prevent="start"
    @keydown.left="nudge(-16)"
    @keydown.right="nudge(16)"
  />
</template>

<style scoped>
.handle {
  position: absolute;
  z-index: 2;
  top: 0;
  bottom: 0;
  width: 7px;
  cursor: col-resize;
}

.left {
  left: -4px;
}

.right {
  right: -4px;
}

.handle::after {
  content: "";
  position: absolute;
  inset: 0 3px;
  transition: background 0.12s;
}

.handle:hover::after,
.handle:active::after {
  background: var(--line-strong);
}
</style>
