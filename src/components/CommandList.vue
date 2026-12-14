<script setup lang="ts">
import type { ListedCommand } from "../ipc";
import { commandList, newCommand, runCommand } from "../state/commands";
import { openMenu, overlay } from "../state/interface";
import { newRoutine } from "../state/routines";
import { openBroadcast } from "../state/workspace";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";

function edit(command: { id: number; name: string; script: string }) {
  overlay.dialog = { type: "editCommand", command };
}

function schedule(command: ListedCommand) {
  if (command.variables.length) {
    overlay.dialog = { type: "prepareCommand", command, purpose: "schedule" };
  } else {
    const routine = newRoutine({ name: command.name, script: command.script });
    overlay.dialog = { type: "editRoutine", routine };
  }
}

function broadcast(command: ListedCommand) {
  if (command.variables.length) {
    overlay.dialog = { type: "prepareCommand", command, purpose: "broadcast" };
  } else {
    openBroadcast(command.script);
  }
}

function showMenu(event: MouseEvent, command: ListedCommand) {
  openMenu(event, [
    { label: "Run in active shell", action: () => runCommand(command, "here") },
    { label: "Run in split right", action: () => runCommand(command, "row") },
    { label: "Run in split down", action: () => runCommand(command, "column") },
    { label: "Run in new tab", action: () => runCommand(command, "tab") },
    { label: "Run on several hosts…", action: () => broadcast(command) },
    { label: "Schedule…", action: () => schedule(command) },
    { label: "Edit…", action: () => edit(command) },
  ]);
}
</script>

<template>
  <div class="toolbar">
    <span v-if="commandList.commands.length">{{ commandList.commands.length }} saved</span>
    <span v-else />
    <IconButton icon="plus" label="New command" small @click="edit(newCommand())" />
  </div>
  <p v-if="commandList.error" class="note bad">{{ commandList.error }}</p>
  <div v-else-if="commandList.loaded && !commandList.commands.length" class="note">
    <p>Save the commands you type often, then run them with a double-click.</p>
    <button type="button" class="button" @click="edit(newCommand())">New command</button>
  </div>
  <ul>
    <PanelItem
      v-for="command in commandList.commands"
      :key="command.id"
      :name="command.name"
      :detail="command.script.replaceAll('\n', ' ↵ ')"
      code
      @open="runCommand(command, 'here')"
      @menu="showMenu($event, command)"
    >
      <template #actions>
        <IconButton icon="edit" :label="`Edit ${command.name}`" small @click="edit(command)" />
        <IconButton
          icon="play"
          :label="`Run ${command.name}`"
          small
          @click="runCommand(command, 'here')"
        />
      </template>
    </PanelItem>
  </ul>
</template>

<style scoped>
ul {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

.note {
  padding: 4px 14px 12px;
  color: var(--text-muted);
}

.note .button {
  margin-top: 12px;
  color: var(--text);
}

.bad {
  color: var(--bad);
}
</style>
