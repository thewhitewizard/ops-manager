<script setup lang="ts">
import AppearanceDialog from "./components/AppearanceDialog.vue";
import AssistantPanel from "./components/AssistantPanel.vue";
import CheckEditor from "./components/CheckEditor.vue";
import CommandEditor from "./components/CommandEditor.vue";
import CommandPalette from "./components/CommandPalette.vue";
import ContextMenu from "./components/ContextMenu.vue";
import HostConnections from "./components/HostConnections.vue";
import HostPalette from "./components/HostPalette.vue";
import HostSidebar from "./components/HostSidebar.vue";
import PaneArea from "./components/PaneArea.vue";
import PrepareCommand from "./components/PrepareCommand.vue";
import QuestionDialog from "./components/QuestionDialog.vue";
import RoutineEditor from "./components/RoutineEditor.vue";
import CleanUpDocker from "./components/CleanUpDocker.vue";
import CloseWindow from "./components/CloseWindow.vue";
import ConfirmBroadcast from "./components/ConfirmBroadcast.vue";
import ControlContainers from "./components/ControlContainers.vue";
import DatabaseEditor from "./components/DatabaseEditor.vue";
import DatabasePassword from "./components/DatabasePassword.vue";
import LaunchClaude from "./components/LaunchClaude.vue";
import NewProject from "./components/NewProject.vue";
import NewTunnel from "./components/NewTunnel.vue";
import NewWindow from "./components/NewWindow.vue";
import RoutineResults from "./components/RoutineResults.vue";
import SendFiles from "./components/SendFiles.vue";
import SidePanel from "./components/SidePanel.vue";
import StatusBar from "./components/StatusBar.vue";
import TopBar from "./components/TopBar.vue";
import WelcomeView from "./components/WelcomeView.vue";
import { overlay } from "./state/interface";
import { preferences } from "./state/preferences";
import { currentQuestion } from "./state/questions";
import { tabs } from "./state/workspace";
</script>

<template>
  <div class="window">
    <div class="body">
      <HostSidebar v-if="preferences.sidebarVisible" />
      <div class="main">
        <TopBar />
        <div class="content">
          <main class="stage">
            <PaneArea v-for="tab in tabs" :key="tab.id" :tab="tab" />
            <WelcomeView v-if="tabs.length === 0" />
          </main>
          <AssistantPanel v-if="preferences.assistantVisible" />
          <SidePanel v-else-if="preferences.panelVisible" />
        </div>
      </div>
    </div>
    <StatusBar />
    <HostPalette v-if="overlay.palette === 'hosts'" />
    <CommandPalette v-if="overlay.palette === 'commands'" />
    <template v-if="overlay.dialog">
      <CommandEditor
        v-if="overlay.dialog.type === 'editCommand'"
        :command="overlay.dialog.command"
      />
      <PrepareCommand
        v-else-if="overlay.dialog.type === 'prepareCommand'"
        :command="overlay.dialog.command"
        :purpose="overlay.dialog.purpose"
      />
      <RoutineEditor
        v-else-if="overlay.dialog.type === 'editRoutine'"
        :routine="overlay.dialog.routine"
      />
      <NewWindow
        v-else-if="overlay.dialog.type === 'newWindow'"
        :alias="overlay.dialog.alias"
        :session="overlay.dialog.session"
      />
      <LaunchClaude
        v-else-if="overlay.dialog.type === 'launchClaude'"
        :alias="overlay.dialog.alias"
        :folder="overlay.dialog.folder"
      />
      <NewProject v-else-if="overlay.dialog.type === 'newProject'" :alias="overlay.dialog.alias" />
      <HostConnections
        v-else-if="overlay.dialog.type === 'hostConnections'"
        :key="overlay.dialog.alias"
        :alias="overlay.dialog.alias"
      />
      <CleanUpDocker
        v-else-if="overlay.dialog.type === 'cleanUpDocker'"
        :key="overlay.dialog.alias"
        :alias="overlay.dialog.alias"
      />
      <NewTunnel v-else-if="overlay.dialog.type === 'newTunnel'" />
      <DatabaseEditor
        v-else-if="overlay.dialog.type === 'editDatabase'"
        :database="overlay.dialog.database"
      />
      <DatabasePassword
        v-else-if="overlay.dialog.type === 'databasePassword'"
        :key="overlay.dialog.database.id"
        :database="overlay.dialog.database"
        :problem="overlay.dialog.problem"
        :answer="overlay.dialog.answer"
      />
      <CheckEditor v-else-if="overlay.dialog.type === 'editCheck'" :check="overlay.dialog.check" />
      <AppearanceDialog v-else-if="overlay.dialog.type === 'appearance'" />
      <ControlContainers
        v-else-if="overlay.dialog.type === 'controlContainers'"
        :alias="overlay.dialog.alias"
        :action="overlay.dialog.action"
        :name="overlay.dialog.name"
        :containers="overlay.dialog.containers"
        :confirm="overlay.dialog.confirm"
      />
      <SendFiles
        v-else-if="overlay.dialog.type === 'sendFiles'"
        :alias="overlay.dialog.alias"
        :folder="overlay.dialog.folder"
        :sources="overlay.dialog.sources"
      />
      <ConfirmBroadcast
        v-else-if="overlay.dialog.type === 'confirmBroadcast'"
        :script="overlay.dialog.script"
        :hosts="overlay.dialog.hosts"
        :confirm="overlay.dialog.confirm"
      />
      <CloseWindow
        v-else-if="overlay.dialog.type === 'closeWindow'"
        :alias="overlay.dialog.alias"
        :window="overlay.dialog.window"
      />
      <RoutineResults v-else :routine="overlay.dialog.routine" />
    </template>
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
  flex-direction: column;
  height: 100%;
}

.body {
  display: flex;
  flex: 1;
  min-height: 0;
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
