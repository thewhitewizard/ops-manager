<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, watch } from "vue";
import type { Container } from "../ipc";
import { groupContainers, healthOf, publishedPorts, shortStatus } from "../model/containers";
import { containersOf, refreshContainers } from "../state/containers";
import { refreshStorage } from "../state/disks";
import { openMenu } from "../state/interface";
import { openContainer, type PaneStatus } from "../state/workspace";
import DiskUsage from "./DiskUsage.vue";
import IconButton from "./IconButton.vue";

const REFRESH_MS = 5000;

const props = defineProps<{ alias: string; status: PaneStatus }>();

const connected = computed(() => props.status === "open");
const list = computed(() => containersOf(props.alias));
const groups = computed(() => groupContainers(list.value.containers));
const waiting = computed(
  () =>
    ({
      connecting: "Waiting for the connection…",
      open: "Reading containers…",
      ended: `Not connected to ${props.alias}.`,
    })[props.status],
);
const running = computed(
  () => list.value.containers.filter((container) => container.state === "running").length,
);

function refresh() {
  if (connected.value && document.visibilityState === "visible")
    void refreshContainers(props.alias);
}

function refreshAll() {
  refresh();
  if (connected.value) void refreshStorage(props.alias, true);
}

let timer = 0;
onMounted(() => {
  timer = window.setInterval(refresh, REFRESH_MS);
  document.addEventListener("visibilitychange", refresh);
});
onBeforeUnmount(() => {
  clearInterval(timer);
  document.removeEventListener("visibilitychange", refresh);
});
watch(() => [props.alias, connected.value], refresh, { immediate: true });

function showMenu(event: MouseEvent, container: Container) {
  const { alias } = props;
  openMenu(event, [
    { label: "Follow logs", action: () => openContainer(alias, container, "containerLogs") },
    {
      label: "Follow logs in split down",
      action: () => openContainer(alias, container, "containerLogs", "column"),
    },
    ...(container.state === "running"
      ? [
          { label: "Open shell", action: () => openContainer(alias, container, "containerShell") },
          {
            label: "Open shell in split down",
            action: () => openContainer(alias, container, "containerShell", "column"),
          },
        ]
      : []),
  ]);
}
</script>

<template>
  <div class="containers">
    <div class="toolbar">
      <span>
        <template v-if="list.containers.length">
          {{ running }} of {{ list.containers.length }} running
        </template>
      </span>
      <IconButton
        icon="refresh"
        label="Refresh"
        small
        :disabled="!connected || list.loading"
        @click="refreshAll"
      />
    </div>

    <p v-if="list.error && connected" class="note bad">{{ list.error }}</p>
    <p v-else-if="!list.loaded" class="note">
      {{ waiting }}
    </p>
    <p v-else-if="!list.containers.length" class="note">No containers on {{ alias }}.</p>

    <div class="groups" :class="{ stale: !connected || list.error }">
      <section v-for="group in groups" :key="group.project ?? ''">
        <h3 class="truncate">{{ group.project ?? "No project" }}</h3>
        <ul>
          <li
            v-for="container in group.containers"
            :key="container.id"
            class="container"
            :title="`${container.name}\n${container.image}`"
            @dblclick="openContainer(alias, container, 'containerLogs')"
            @contextmenu="showMenu($event, container)"
          >
            <span class="light" :class="healthOf(container)" />
            <div class="details">
              <span class="name truncate">{{ container.name }}</span>
              <span class="status truncate">{{ shortStatus(container.status) }}</span>
            </div>
            <span class="ports">
              <span
                v-for="port in publishedPorts(container.ports)"
                :key="port.label"
                :class="{ local: port.local }"
                :title="port.local ? 'Only from the server itself' : 'Published on the network'"
                >{{ port.label }}</span
              >
            </span>
            <span class="actions">
              <IconButton
                icon="logs"
                :label="`Follow logs of ${container.name}`"
                small
                @click="openContainer(alias, container, 'containerLogs')"
              />
              <IconButton
                v-if="container.state === 'running'"
                icon="shell"
                :label="`Open a shell in ${container.name}`"
                small
                @click="openContainer(alias, container, 'containerShell')"
              />
            </span>
          </li>
        </ul>
      </section>
    </div>
    <DiskUsage :alias="alias" :connected="connected" />
  </div>
</template>

<style scoped>
.containers {
  display: contents;
}

.note {
  padding: 4px 14px 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
  user-select: text;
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

h3 {
  padding: 4px 8px;
  color: var(--text-muted);
  font-size: 12px;
}

.container {
  position: relative;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 5px 8px;
  border-radius: var(--radius);
}

.container:hover,
.container:focus-within {
  background: var(--hover);
}

.details {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.light.off + .details .name {
  color: var(--text-muted);
}

.status {
  color: var(--text-faint);
  font-size: 11.5px;
}

.ports {
  display: flex;
  flex: none;
  gap: 6px;
  font: 11.5px var(--font-mono);
}

.ports .local {
  color: var(--text-faint);
}

.actions {
  position: absolute;
  right: 6px;
  display: flex;
  gap: 2px;
  padding-left: 20px;
  background: linear-gradient(to right, transparent, var(--surface-raised) 16px);
  opacity: 0;
}

.container:hover .actions,
.actions:focus-within {
  opacity: 1;
}
</style>
