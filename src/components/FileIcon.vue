<script setup lang="ts">
import { computed } from "vue";
import { fileIconOf, fileIconUrl } from "../model/fileIcons";
import { preferences } from "../state/preferences";
import { theme } from "../state/theme";
import Icon from "./Icon.vue";

const props = defineProps<{ name: string; kind: "file" | "folder"; open?: boolean }>();

const url = computed(() => {
  if (preferences.fileIcons !== "material") return undefined;
  const light = theme.value === "light";
  return fileIconUrl(fileIconOf(props.name, props.kind, { open: props.open, light }));
});
</script>

<template>
  <img v-if="url" class="file-icon" :src="url" alt="" draggable="false" />
  <Icon v-else :name="kind" :class="kind" />
</template>

<style scoped>
.file-icon {
  flex: none;
  width: 16px;
  height: 16px;
}

.folder {
  color: var(--accent);
}
</style>
