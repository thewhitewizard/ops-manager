<script setup lang="ts">
import { preferences } from "../state/preferences";
import { activePane } from "../state/workspace";
import CommandList from "./CommandList.vue";
import ContainerList from "./ContainerList.vue";
import ResizeHandle from "./ResizeHandle.vue";
import RoutineList from "./RoutineList.vue";

const VIEWS = [
  ["containers", "Containers"],
  ["commands", "Commands"],
  ["routines", "Routines"],
] as const;
</script>

<template>
  <aside class="panel" :style="{ width: `${preferences.panelWidth}px` }" aria-label="Side panel">
    <ResizeHandle
      v-model="preferences.panelWidth"
      edge="left"
      :min="260"
      :max="560"
      label="Resize side panel"
    />
    <nav>
      <button
        v-for="[view, label] in VIEWS"
        :key="view"
        type="button"
        :aria-pressed="preferences.panel === view"
        @mousedown.prevent
        @click="preferences.panel = view"
      >
        {{ label }}
      </button>
    </nav>
    <CommandList v-if="preferences.panel === 'commands'" />
    <RoutineList v-else-if="preferences.panel === 'routines'" />
    <ContainerList v-else-if="activePane" :alias="activePane.alias" :status="activePane.status" />
    <p v-else class="none">Open a shell to see the containers of its host.</p>
  </aside>
</template>

<style scoped>
.panel {
  position: relative;
  display: flex;
  flex: none;
  flex-direction: column;
  border-left: 1px solid var(--line);
  background: var(--surface-chrome);
}

nav {
  display: flex;
  flex: none;
  gap: 2px;
  padding: 7px 6px 3px;
}

nav button {
  height: 26px;
  padding: 0 8px;
  border-radius: var(--radius);
  color: var(--text-faint);
}

nav button:hover {
  color: var(--text);
}

nav button[aria-pressed="true"] {
  color: var(--text);
  font-weight: 600;
}

.none {
  padding: 8px 14px;
  color: var(--text-muted);
}

/* Shared by the views of the panel. */
.panel :deep(.toolbar) {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  height: 28px;
  margin-bottom: 4px;
  padding: 0 8px 0 14px;
  color: var(--text-faint);
  font-size: 12px;
}
</style>
