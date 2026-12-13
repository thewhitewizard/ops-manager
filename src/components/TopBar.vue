<script setup lang="ts">
import { isMac, openPalette, shortcutLabel } from "../shortcuts";
import { preferences } from "../state/preferences";
import { activePane, duplicateActive } from "../state/workspace";
import IconButton from "./IconButton.vue";
import TabStrip from "./TabStrip.vue";
import WindowControls from "./WindowControls.vue";
</script>

<template>
  <header class="bar" :class="{ mac: isMac && !preferences.sidebarVisible }" data-tauri-drag-region>
    <IconButton
      icon="sidebar"
      :label="`Toggle hosts (${shortcutLabel('B')})`"
      :pressed="preferences.sidebarVisible"
      @click="preferences.sidebarVisible = !preferences.sidebarVisible"
    />
    <TabStrip />
    <IconButton
      icon="plus"
      :label="`Connect to a host (${shortcutLabel('P')})`"
      @click="openPalette"
    />
    <div class="space" data-tauri-drag-region />
    <IconButton
      icon="splitRight"
      :label="`Split right (${shortcutLabel('D')})`"
      :disabled="!activePane"
      @click="duplicateActive('row')"
    />
    <IconButton
      icon="splitDown"
      :label="`Split down (${shortcutLabel('E')})`"
      :disabled="!activePane"
      @click="duplicateActive('column')"
    />
    <IconButton
      icon="containers"
      :label="`Toggle containers (${shortcutLabel('J')})`"
      :pressed="preferences.containersVisible"
      @click="preferences.containersVisible = !preferences.containersVisible"
    />
    <WindowControls v-if="!isMac" />
  </header>
</template>

<style scoped>
.bar {
  display: flex;
  align-items: center;
  flex: none;
  gap: 4px;
  height: var(--bar-height);
  padding-left: 8px;
  border-bottom: 1px solid var(--line);
  background: var(--surface-chrome);
}

.bar.mac {
  padding-left: 80px;
}

.space {
  flex: 1;
  align-self: stretch;
  min-width: 24px;
}
</style>
