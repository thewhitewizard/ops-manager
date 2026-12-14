<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { computed } from "vue";
import type { Tunnel } from "../ipc";
import { healthOf, type Place } from "../model/tunnels";
import { openMenu, overlay } from "../state/interface";
import {
  addressOf,
  attempt,
  endTunnel,
  places,
  toggleFavorite,
  tunnelList,
  visitPlace,
} from "../state/tunnels";
import IconButton from "./IconButton.vue";
import PanelItem from "./PanelItem.vue";

const groups = computed(() => {
  const favorites = places.value.filter(({ favorite }) => favorite);
  const others = places.value.filter(({ favorite }) => !favorite);
  return [
    { title: "Favorites", places: favorites },
    { title: favorites.length ? "Others" : "", places: others },
  ].filter((group) => group.places.length);
});

function create() {
  overlay.dialog = { type: "newTunnel" };
}

function copy(tunnel: Tunnel) {
  void attempt(writeText(addressOf(tunnel)));
}

function describe({ alias, tunnel }: Place): string {
  if (!tunnel) return alias;
  return tunnel.problem ?? `${addressOf(tunnel)} · ${alias}`;
}

const openLabel = ({ scheme }: Place) => (scheme ? "Open in the browser" : "Open tunnel");
const favoriteLabel = ({ favorite }: Place) =>
  favorite ? "Remove from favorites" : "Add to favorites";

function showMenu(event: MouseEvent, place: Place) {
  const { tunnel } = place;
  openMenu(event, [
    ...(place.scheme || !tunnel
      ? [{ label: openLabel(place), action: () => visitPlace(place) }]
      : []),
    ...(tunnel ? [{ label: "Copy address", action: () => copy(tunnel) }] : []),
    { label: favoriteLabel(place), action: () => attempt(toggleFavorite(place)) },
    ...(tunnel ? [{ label: "Close tunnel", action: () => attempt(endTunnel(tunnel)) }] : []),
  ]);
}
</script>

<template>
  <div class="toolbar">
    <span>{{ places.length ? "Only this computer can use them" : "" }}</span>
    <IconButton icon="plus" label="New tunnel" small @click="create" />
  </div>
  <p v-if="tunnelList.error" class="note bad">{{ tunnelList.error }}</p>
  <div v-if="tunnelList.loaded && !places.length" class="note">
    <p>
      A tunnel brings a port of a host to this computer, without publishing it on the network. Open
      one from a container, or for any port. Those you star stay here.
    </p>
    <button type="button" class="button" @click="create">New tunnel</button>
  </div>
  <div class="groups">
    <section v-for="group in groups" :key="group.title">
      <h3 v-if="group.title">{{ group.title }}</h3>
      <ul>
        <PanelItem
          v-for="place in group.places"
          :key="place.key"
          :name="place.name"
          :detail="describe(place)"
          :light="healthOf(place)"
          @open="place.tunnel && !place.scheme ? copy(place.tunnel) : visitPlace(place)"
          @menu="showMenu($event, place)"
        >
          <template #actions>
            <IconButton
              :icon="place.favorite ? 'starred' : 'star'"
              :label="`${favoriteLabel(place)}: ${place.name}`"
              small
              @click="attempt(toggleFavorite(place))"
            />
            <IconButton
              v-if="place.scheme || !place.tunnel"
              :icon="place.scheme ? 'external' : 'tunnel'"
              :label="`${openLabel(place)}: ${place.name}`"
              small
              @click="visitPlace(place)"
            />
            <template v-if="place.tunnel">
              <IconButton
                icon="copy"
                :label="`Copy ${addressOf(place.tunnel)}`"
                small
                @click="copy(place.tunnel)"
              />
              <IconButton
                icon="close"
                :label="`Close the tunnel to ${place.name}`"
                small
                @click="attempt(endTunnel(place.tunnel))"
              />
            </template>
          </template>
        </PanelItem>
      </ul>
    </section>
  </div>
</template>

<style scoped>
.groups {
  flex: 1;
  min-height: 0;
  padding: 0 6px 12px;
  overflow-y: auto;
}

section + section {
  margin-top: 12px;
}

h3 {
  padding: 4px 8px;
  color: var(--text-muted);
  font-size: 12px;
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
