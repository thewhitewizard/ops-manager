<script setup lang="ts">
import { computed, ref } from "vue";
import { restartWindow, toCommandError, type TmuxWindow } from "../ipc";
import {
  describeWindow,
  groupWindows,
  healthOf,
  titleOf,
  type SessionGroup,
} from "../model/sessions";
import { openMenu, overlay } from "../state/interface";
import { refreshWindows, windowsOf } from "../state/sessions";
import { openWindow, type PaneStatus, type Placement } from "../state/workspace";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";
import { usePolling } from "./polling";

const REFRESH_MS = 5000;

const props = defineProps<{ alias: string; status: PaneStatus }>();

const connected = computed(() => props.status === "open");
const list = computed(() => windowsOf(props.alias));
const groups = computed(() => groupWindows(list.value.value ?? []));
const missing = computed(() => list.value.value === null);
const usable = computed(() => connected.value && list.value.loaded && !missing.value);
const waiting = computed(
  () =>
    ({
      connecting: "Waiting for the connection…",
      open: "Reading sessions…",
      ended: `Not connected to ${props.alias}.`,
    })[props.status],
);

function refresh() {
  if (connected.value) void refreshWindows(props.alias);
}
usePolling(() => [props.alias, connected.value], refresh, REFRESH_MS);

function open(window: TmuxWindow, placement?: Placement) {
  openWindow(props.alias, window, titleOf(window), placement);
}

function create(session?: SessionGroup) {
  overlay.dialog = { type: "newWindow", alias: props.alias, session };
}

function close(window: TmuxWindow) {
  overlay.dialog = { type: "closeWindow", alias: props.alias, window };
}

function startClaude(folder?: string) {
  overlay.dialog = { type: "launchClaude", alias: props.alias, folder };
}

const failure = ref("");
async function restart({ session, window }: TmuxWindow) {
  failure.value = "";
  try {
    await restartWindow(props.alias, { session, window });
  } catch (error) {
    failure.value = toCommandError(error).message;
  }
}

function showMenu(event: MouseEvent, window: TmuxWindow) {
  openMenu(event, [
    { label: "Open", action: () => open(window) },
    { label: "Open in split right", action: () => open(window, "row") },
    { label: "Open in split down", action: () => open(window, "column") },
    { label: "Start Claude in this folder…", action: () => startClaude(window.folder) },
    ...(window.kind === "server" ? [{ label: "Restart", action: () => restart(window) }] : []),
    { label: "End…", action: () => close(window) },
  ]);
}
</script>

<template>
  <div class="sessions">
    <div class="toolbar">
      <span>{{ groups.length ? "They go on when you close their tab" : "" }}</span>
      <span class="buttons">
        <IconButton
          icon="claude"
          label="Start Claude"
          small
          :disabled="!usable"
          @click="startClaude()"
        />
        <IconButton icon="plus" label="New session" small :disabled="!usable" @click="create()" />
      </span>
    </div>

    <p v-if="failure" class="note bad">{{ failure }}</p>
    <p v-if="list.error && connected" class="note bad">{{ list.error }}</p>
    <p v-else-if="!list.loaded || (!connected && !groups.length)" class="note">{{ waiting }}</p>
    <div v-else-if="missing" class="note">
      <p>
        tmux is not installed on {{ alias }}. It keeps programs running on the host after you
        disconnect.
      </p>
      <p>On Debian, Ubuntu and Raspberry Pi OS, install it with:</p>
      <code>sudo apt install tmux</code>
    </div>
    <div v-else-if="!groups.length" class="note">
      <p>A session keeps its programs running on {{ alias }} after you disconnect.</p>
      <div class="buttons">
        <button type="button" class="button" @click="create()">New session</button>
        <button type="button" class="button" @click="startClaude()">Start Claude</button>
      </div>
    </div>

    <div class="groups" :class="{ stale: !connected || list.error }">
      <section v-for="group in groups" :key="group.id">
        <header>
          <h3 class="truncate">{{ group.name }}</h3>
          <IconButton
            icon="plus"
            :label="`New window in ${group.name}`"
            small
            :disabled="!connected"
            @click="create(group)"
          />
        </header>
        <ul>
          <PanelItem
            v-for="window in group.windows"
            :key="window.window"
            :name="window.name"
            :detail="describeWindow(window)"
            :light="healthOf(window)"
            @open="open(window)"
            @menu="showMenu($event, window)"
          >
            <template #actions>
              <IconButton
                icon="session"
                :label="`Open ${window.name}`"
                small
                @click="open(window)"
              />
              <IconButton icon="close" :label="`End ${window.name}`" small @click="close(window)" />
            </template>
          </PanelItem>
        </ul>
      </section>
    </div>
  </div>
</template>

<style scoped>
.sessions {
  display: contents;
}

.note {
  padding: 4px 14px 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
  user-select: text;
}

.buttons {
  display: flex;
  gap: 2px;
}

.note .buttons {
  gap: 8px;
}

.note p + p,
.note .buttons {
  margin-top: 12px;
}

.note .button {
  color: var(--text);
}

.note code {
  display: block;
  margin-top: 6px;
  padding: 8px 10px;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  color: var(--text);
  font: 12px var(--font-mono);
}

.bad {
  color: var(--bad);
}

.groups {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

.stale {
  opacity: 0.5;
}

section + section {
  margin-top: 12px;
}

header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 2px 0 8px;
}

h3 {
  color: var(--text-muted);
  font-size: 12px;
}
</style>
