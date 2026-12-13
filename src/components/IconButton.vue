<script setup lang="ts">
import Icon from "./Icon.vue";

defineProps<{
  icon: InstanceType<typeof Icon>["$props"]["name"];
  label: string;
  pressed?: boolean;
  small?: boolean;
}>();
</script>

<template>
  <button
    type="button"
    class="icon-button"
    :class="{ small }"
    :title="label"
    :aria-label="label"
    :aria-pressed="pressed"
    @mousedown.prevent
  >
    <Icon :name="icon" />
  </button>
</template>

<style scoped>
.icon-button {
  display: grid;
  place-items: center;
  flex: none;
  width: 28px;
  height: 28px;
  border-radius: var(--radius);
  color: var(--text-muted);
}

.icon-button.small {
  width: 22px;
  height: 22px;
}

.icon-button:hover {
  background: var(--selected);
  color: var(--text);
}

.icon-button[aria-pressed="true"] {
  color: var(--text);
}

.icon-button:disabled {
  opacity: 0.35;
  pointer-events: none;
}
</style>
