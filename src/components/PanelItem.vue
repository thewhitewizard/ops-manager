<script setup lang="ts">
import type { Health } from "../model/containers";

defineProps<{
  name: string;
  detail: string;
  light?: Health;
  /** Whether the detail is code. */
  code?: boolean;
}>();
const emit = defineEmits<{ open: []; menu: [event: MouseEvent] }>();
</script>

<template>
  <li
    class="item"
    :title="`${name}\n${detail}`"
    tabindex="0"
    @dblclick="emit('open')"
    @keydown.enter.self="emit('open')"
    @contextmenu="emit('menu', $event)"
  >
    <span v-if="light" class="light" :class="light" />
    <div class="details">
      <span class="truncate">{{ name }}</span>
      <span class="detail truncate" :class="{ code }">{{ detail }}</span>
    </div>
    <slot name="aside" />
    <span class="actions" @dblclick.stop><slot name="actions" /></span>
  </li>
</template>

<style scoped>
.item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 8px;
  border-radius: var(--radius);
}

.item:hover,
.item:focus-within {
  background: var(--hover);
}

.details {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.detail {
  color: var(--text-faint);
  font-size: 11.5px;
}

.detail.code {
  font-family: var(--font-mono);
  font-size: 11px;
}

.actions {
  position: absolute;
  right: 6px;
  display: flex;
  gap: 2px;
  padding-left: 20px;
  background: linear-gradient(to right, transparent, var(--surface-raised) 16px);
  opacity: 0;
}

.item:hover .actions,
.actions:focus-within {
  opacity: 1;
}
</style>
