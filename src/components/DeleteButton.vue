<script setup lang="ts">
import { ref } from "vue";

/** Asks for a second click instead of opening another dialog. */
const emit = defineEmits<{ delete: [] }>();
const armed = ref(false);
</script>

<template>
  <button
    type="button"
    class="button delete"
    :class="{ armed }"
    @click="armed ? emit('delete') : (armed = true)"
    @blur="armed = false"
  >
    {{ armed ? "Confirm deletion" : "Delete" }}
  </button>
</template>

<style scoped>
.delete {
  margin-right: auto;
}

.armed {
  color: var(--bad);
}
</style>
