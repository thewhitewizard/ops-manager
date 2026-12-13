<script setup lang="ts">
import { preferences } from "../state/preferences";
import { activePane } from "../state/workspace";
import CommandList from "./CommandList.vue";
import ContainerList from "./ContainerList.vue";
import ResizeHandle from "./ResizeHandle.vue";
import RoutineList from "./RoutineList.vue";
import SessionList from "./SessionList.vue";

const VIEWS = [
  ["containers", "Containers"],
  ["sessions", "Sessions"],
  ["commands", "Commands"],
  ["routines", "Routines"],
] as const;
</script>

<template>
  <aside class="panel" :style="{ width: `${preferences.panelWidth}px` }" aria-label="Side panel">
    <ResizeHandle
      v-model="preferences.panelWidth"
      edge="left"
      :min="280"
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
    <p v-else-if="!activePane" class="none">
      Open a shell to see the {{ preferences.panel }} of its host.
    </p>
    <SessionList
      v-else-if="preferences.panel === 'sessions'"
      :alias="activePane.alias"
      :status="activePane.status"
    />
    <ContainerList v-else :alias="activePane.alias" :status="activePane.status" />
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
  padding: 7px 9px 3px;
}

nav button {
  height: 26px;
  padding: 0 5px;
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
