<script setup lang="ts">
import { computed } from "vue";
import { preferences } from "../state/preferences";
import { activeHost, activePane, activeStatus } from "../state/workspace";
import CheckList from "./CheckList.vue";
import CommandList from "./CommandList.vue";
import ContainerList from "./ContainerList.vue";
import FileBrowser from "./FileBrowser.vue";
import IconButton from "./IconButton.vue";
import ResizeHandle from "./ResizeHandle.vue";
import RoutineList from "./RoutineList.vue";
import SessionList from "./SessionList.vue";
import TransferList from "./TransferList.vue";
import TunnelList from "./TunnelList.vue";

const VIEWS = [
  ["containers", "Containers", "containers"],
  ["files", "Files", "folder"],
  ["sessions", "Sessions", "session"],
  ["tunnels", "Tunnels", "tunnel"],
  ["commands", "Commands", "bookmark"],
  ["routines", "Routines", "clock"],
  ["checks", "Checks", "pulse"],
] as const;

const title = computed(() => VIEWS.find(([view]) => view === preferences.panel)?.[1]);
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
    <header>
      <h2>{{ title }}</h2>
      <nav aria-label="Side panel views">
        <IconButton
          v-for="[view, label, icon] in VIEWS"
          :key="view"
          :icon="icon"
          :label="label"
          :pressed="preferences.panel === view"
          @click="preferences.panel = view"
        />
      </nav>
    </header>
    <CommandList v-if="preferences.panel === 'commands'" />
    <RoutineList v-else-if="preferences.panel === 'routines'" />
    <TunnelList v-else-if="preferences.panel === 'tunnels'" />
    <CheckList v-else-if="preferences.panel === 'checks'" />
    <p v-else-if="!activePane?.alias" class="none">
      Open a shell to see the {{ preferences.panel }} of its host.
    </p>
    <p v-else-if="!activeHost" class="none">
      This shell runs on this computer. The {{ preferences.panel }} shown here are those of a host.
    </p>
    <SessionList
      v-else-if="preferences.panel === 'sessions'"
      :alias="activePane.alias"
      :status="activeStatus!"
    />
    <FileBrowser
      v-else-if="preferences.panel === 'files'"
      :alias="activePane.alias"
      :status="activeStatus!"
    />
    <ContainerList v-else :alias="activePane.alias" :status="activeStatus!" />
    <TransferList v-if="preferences.panel === 'files'" />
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

header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex: none;
  padding: 6px 8px 4px 14px;
}

h2 {
  font-weight: 600;
}

nav {
  display: flex;
  gap: 2px;
}

nav [aria-pressed="true"] {
  background: var(--selected);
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
