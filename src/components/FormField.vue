<script setup lang="ts">
defineProps<{ label: string; hint?: string }>();
</script>

<template>
  <div class="form-field" role="group" :aria-label="label">
    <span class="label">{{ label }}</span>
    <slot />
    <span v-if="hint" class="hint">{{ hint }}</span>
  </div>
</template>

<style scoped>
.form-field {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.form-field + .form-field {
  margin-top: 14px;
}

.label {
  color: var(--text-muted);
  font-size: 12px;
}

.hint {
  color: var(--text-faint);
  font-size: 12px;
}
</style>
