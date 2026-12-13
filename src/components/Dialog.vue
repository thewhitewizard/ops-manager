<script setup lang="ts">
import { onMounted, ref } from "vue";

defineProps<{ title: string; size?: "small" | "medium" | "large"; error?: string }>();
const emit = defineEmits<{ submit: []; close: [] }>();
const dialog = ref<HTMLDialogElement>();

onMounted(() => dialog.value?.showModal());
</script>

<template>
  <dialog
    ref="dialog"
    :class="size ?? 'small'"
    aria-labelledby="dialog-title"
    @cancel.prevent="emit('close')"
  >
    <form @submit.prevent="emit('submit')">
      <h2 id="dialog-title" class="truncate">{{ title }}</h2>
      <slot />
      <p v-if="error" class="error" role="alert">{{ error }}</p>
      <footer><slot name="footer" /></footer>
    </form>
  </dialog>
</template>

<style scoped>
dialog {
  max-height: calc(100vh - 48px);
  padding: 20px;
  border: 1px solid var(--line-strong);
  border-radius: 12px;
  background: var(--surface-overlay);
  color: var(--text);
  box-shadow: var(--shadow-overlay);
}

dialog::backdrop {
  background: rgb(0 0 0 / 35%);
}

.small {
  width: min(440px, calc(100vw - 48px));
}

.medium {
  width: min(540px, calc(100vw - 48px));
}

.large {
  width: min(1040px, calc(100vw - 48px));
}

h2 {
  margin-bottom: 12px;
  font-size: 15px;
  font-weight: 600;
}

.error {
  margin-top: 12px;
  color: var(--bad);
  overflow-wrap: anywhere;
  user-select: text;
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 18px;
}
</style>
