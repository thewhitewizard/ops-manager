<script setup lang="ts">
import CommandPalette from "./components/CommandPalette.vue";
import ContainerPanel from "./components/ContainerPanel.vue";
import ContextMenu from "./components/ContextMenu.vue";
import HostSidebar from "./components/HostSidebar.vue";
import PaneArea from "./components/PaneArea.vue";
import QuestionDialog from "./components/QuestionDialog.vue";
import TopBar from "./components/TopBar.vue";
import WelcomeView from "./components/WelcomeView.vue";
import { overlay } from "./state/interface";
import { preferences } from "./state/preferences";
import { currentQuestion } from "./state/questions";
import { activePane, tabs } from "./state/workspace";
</script>

<template>
  <div class="window">
    <HostSidebar v-if="preferences.sidebarVisible" />
    <div class="main">
      <TopBar />
      <div class="content">
        <main class="stage">
          <PaneArea v-for="tab in tabs" :key="tab.id" :tab="tab" />
          <WelcomeView v-if="tabs.length === 0" />
        </main>
        <ContainerPanel
          v-if="preferences.containersVisible && activePane"
          :alias="activePane.alias"
          :status="activePane.status"
        />
      </div>
    </div>
    <CommandPalette v-if="overlay.palette" />
    <ContextMenu v-if="overlay.menu" v-bind="overlay.menu" />
    <QuestionDialog
      v-if="currentQuestion"
      :key="currentQuestion.id"
      :question="currentQuestion.question"
    />
  </div>
</template>

<style scoped>
.window {
  display: flex;
  height: 100%;
}

.main {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.content {
  display: flex;
  flex: 1;
  min-height: 0;
}

.stage {
  position: relative;
  flex: 1;
  min-width: 0;
}
</style>
