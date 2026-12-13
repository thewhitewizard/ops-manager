<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { ref } from "vue";
import { toCommandError, type Tunnel } from "../ipc";
import { openMenu, overlay } from "../state/interface";
import {
  addressOf,
  browse,
  endTunnel,
  refreshTunnels,
  serviceOf,
  tunnelList,
} from "../state/tunnels";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";
import { usePolling } from "./polling";

const REFRESH_MS = 3000;

usePolling(() => null, refreshTunnels, REFRESH_MS);

const failure = ref("");
async function attempt(action: Promise<unknown>) {
  failure.value = "";
  try {
    await action;
  } catch (error) {
    failure.value = toCommandError(error).message;
  }
}

function create() {
  overlay.dialog = { type: "newTunnel" };
}

function copy(tunnel: Tunnel) {
  void attempt(writeText(addressOf(tunnel)));
}

function open(tunnel: Tunnel) {
  if (serviceOf(tunnel).scheme) void attempt(browse(tunnel));
  else copy(tunnel);
}

function describe(tunnel: Tunnel): string {
  return tunnel.problem ?? `${serviceOf(tunnel).name} · ${tunnel.alias}`;
}

function showMenu(event: MouseEvent, tunnel: Tunnel) {
  openMenu(event, [
    { label: "Open in the browser", action: () => attempt(browse(tunnel)) },
    { label: "Copy address", action: () => copy(tunnel) },
    { label: "Close tunnel", action: () => attempt(endTunnel(tunnel)) },
  ]);
}
</script>

<template>
  <div class="toolbar">
    <span>{{ tunnelList.tunnels.length ? "Only this computer can use them" : "" }}</span>
    <IconButton icon="plus" label="New tunnel" small @click="create" />
  </div>
  <p v-if="failure || tunnelList.error" class="note bad">{{ failure || tunnelList.error }}</p>
  <div v-if="tunnelList.loaded && !tunnelList.tunnels.length" class="note">
    <p>
      A tunnel brings a port of a host to this computer, without publishing it on the network. Open
      one from a container, or for any port.
    </p>
    <button type="button" class="button" @click="create">New tunnel</button>
  </div>
  <ul>
    <PanelItem
      v-for="tunnel in tunnelList.tunnels"
      :key="tunnel.id"
      :name="addressOf(tunnel)"
      :detail="describe(tunnel)"
      :light="tunnel.problem ? 'bad' : 'good'"
      @open="open(tunnel)"
      @menu="showMenu($event, tunnel)"
    >
      <template #actions>
        <IconButton
          v-if="serviceOf(tunnel).scheme"
          icon="external"
          :label="`Open ${addressOf(tunnel)} in the browser`"
          small
          @click="attempt(browse(tunnel))"
        />
        <IconButton icon="copy" :label="`Copy ${addressOf(tunnel)}`" small @click="copy(tunnel)" />
        <IconButton
          icon="close"
          :label="`Close the tunnel on ${addressOf(tunnel)}`"
          small
          @click="attempt(endTunnel(tunnel))"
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
  overflow-wrap: anywhere;
}

.note .button {
  margin-top: 12px;
  color: var(--text);
}

.bad {
  color: var(--bad);
}
</style>
