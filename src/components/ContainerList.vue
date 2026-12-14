<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { toCommandError, type Container, type ContainerAction } from "../ipc";
import {
  groupContainers,
  healthOf,
  publishedPorts,
  shortStatus,
  type ContainerGroup,
} from "../model/containers";
import { endpointsOf, type Endpoint } from "../model/tunnels";
import { containersOf, control, progressOf, refreshContainers } from "../state/containers";
import { refreshStorage } from "../state/disks";
import { openMenu, overlay, type MenuItem } from "../state/interface";
import { visitPort } from "../state/tunnels";
import { openContainer, type PaneStatus } from "../state/workspace";
import DiskUsage from "./DiskUsage.vue";
import IconButton from "./IconButton.vue";
import MachineUsage from "./MachineUsage.vue";
import { usePolling } from "./polling";

const REFRESH_MS = 5000;
/** More ports than this get a menu of their own. */
const MAX_INLINE_PORTS = 3;

const props = defineProps<{ alias: string; status: PaneStatus }>();

const connected = computed(() => props.status === "open");
const list = computed(() => containersOf(props.alias));
const groups = computed(() => groupContainers(list.value.value));
const waiting = computed(
  () =>
    ({
      connecting: "Waiting for the connection…",
      open: "Reading containers…",
      ended: `Not connected to ${props.alias}.`,
    })[props.status],
);
const running = computed(
  () => list.value.value.filter((container) => container.state === "running").length,
);

function refresh() {
  if (connected.value) void refreshContainers(props.alias);
}

function refreshAll() {
  refresh();
  if (connected.value) refreshStorage(props.alias, true);
}

usePolling(() => [props.alias, connected.value], refresh, REFRESH_MS);

const failure = ref("");
watch(
  () => props.alias,
  () => (failure.value = ""),
);

async function run(action: ContainerAction, containers: Container[]) {
  const { alias } = props;
  failure.value = "";
  const message = await control(alias, action, containers);
  if (alias === props.alias) failure.value = message;
}

function ask(action: "stop" | "restart", name: string, containers: Container[]) {
  const confirm = () => void run(action, containers);
  overlay.dialog = {
    type: "controlContainers",
    alias: props.alias,
    action,
    name,
    containers,
    confirm,
  };
}

async function openPort(container: Container, endpoint: Endpoint) {
  failure.value = "";
  try {
    await visitPort(props.alias, container.name, endpoint);
  } catch (error) {
    failure.value = toCommandError(error).message;
  }
}

function portItems(container: Container): MenuItem[] {
  return endpointsOf(container).map((endpoint) => ({
    label: endpoint.scheme
      ? `Open port ${endpoint.port} in the browser`
      : `Open a tunnel to port ${endpoint.port}`,
    action: () => openPort(container, endpoint),
  }));
}

function openPorts(event: MouseEvent, container: Container) {
  const items = portItems(container);
  if (items.length === 1) items[0]!.action();
  else openMenu(event, items);
}

/** What is up, restarts included, as opposed to what has ended. */
function isUp({ state }: Container) {
  return state === "running" || state === "restarting" || state === "paused";
}

function showProjectMenu(event: MouseEvent, { project, containers }: ContainerGroup) {
  if (!project || !connected.value) return;
  // One-off containers, such as migrations, are left alone.
  const up = containers.filter(isUp);
  openMenu(
    event,
    up.length
      ? [
          { label: "Restart project…", action: () => ask("restart", project, up) },
          { label: "Stop project…", action: () => ask("stop", project, up) },
        ]
      : [{ label: "Start project", action: () => run("start", containers) }],
  );
}

function controlItems(container: Container): MenuItem[] {
  if (!connected.value || progressOf(container)) return [];
  const { name } = container;
  return isUp(container)
    ? [
        {
          label: "Restart…",
          separated: true,
          action: () => ask("restart", name, [container]),
        },
        { label: "Stop…", action: () => ask("stop", name, [container]) },
      ]
    : [{ label: "Start", separated: true, action: () => run("start", [container]) }];
}

function showMenu(event: MouseEvent, container: Container) {
  const { alias } = props;
  const ports = container.state === "running" ? portItems(container) : [];
  if (ports[0]) ports[0].separated = true;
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
    ...(ports.length > MAX_INLINE_PORTS
      ? [
          {
            label: "Open a port…",
            separated: true,
            // Once this menu is gone.
            action: () => void nextTick(() => openMenu(event, portItems(container))),
          },
        ]
      : ports),
    ...controlItems(container),
  ]);
}
</script>

<template>
  <div class="containers">
    <div class="toolbar">
      <span>
        <template v-if="list.value.length">
          {{ running }} of {{ list.value.length }} running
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

    <p v-if="failure" class="note bad">{{ failure }}</p>
    <p v-if="list.error && connected" class="note bad">{{ list.error }}</p>
    <p v-else-if="!list.loaded" class="note">
      {{ waiting }}
    </p>
    <p v-else-if="!list.value.length" class="note">No containers on {{ alias }}.</p>

    <div class="groups" :class="{ stale: !connected || list.error }">
      <section v-for="group in groups" :key="group.project ?? ''">
        <header @contextmenu="showProjectMenu($event, group)">
          <h3 class="truncate">{{ group.project ?? "No project" }}</h3>
          <IconButton
            v-if="group.project && connected"
            icon="more"
            :label="`Actions on ${group.project}`"
            small
            @click="showProjectMenu($event, group)"
          />
        </header>
        <ul>
          <li
            v-for="container in group.containers"
            :key="container.id"
            class="container"
            :title="`${container.name}\n${container.image}`"
            @dblclick="openContainer(alias, container, 'containerLogs')"
            @contextmenu="showMenu($event, container)"
          >
            <span class="light" :class="progressOf(container) ? 'busy' : healthOf(container)" />
            <div class="details">
              <span class="name truncate">{{ container.name }}</span>
              <span class="status truncate">{{
                progressOf(container) ?? shortStatus(container.status)
              }}</span>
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
            <span class="actions" @dblclick.stop>
              <IconButton
                v-if="container.state === 'running' && endpointsOf(container).length"
                icon="external"
                :label="`Open a port of ${container.name}`"
                small
                @click="openPorts($event, container)"
              />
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
    <MachineUsage :alias="alias" :connected="connected" />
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

header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  min-height: 25px;
  padding: 0 6px 0 8px;
}

header .icon-button {
  opacity: 0;
}

header:hover .icon-button,
header .icon-button:focus-visible {
  opacity: 1;
}

h3 {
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
