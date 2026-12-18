<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import {
  closeSshSessions,
  listSshSessions,
  toCommandError,
  type SshSession,
  type SshSessions,
} from "../ipc";
import {
  countSessions,
  describeClosing,
  describeSession,
  describeSpan,
  lockOf,
  olderThanADay,
  originOf,
} from "../model/connections";
import { describeMoment } from "../model/routines";
import { overlay } from "../state/interface";
import Dialog from "./Dialog.vue";

const props = defineProps<{ alias: string }>();

const list = ref<SshSessions>();
const readAt = ref(0);
const chosen = ref<number[]>([]);
const step = ref<"choose" | "confirm">("choose");
/** Sessions that did not end when asked to, by process. */
const stayed = ref<number[]>([]);
/** Whether the confirmation is about ending those at once. */
const force = ref(false);
const outcome = ref("");
const error = ref("");
const busy = ref(false);

const sessions = computed(() => list.value?.sessions ?? []);
const old = computed(() => olderThanADay(sessions.value));
const targets = computed(() => {
  const processes = force.value ? stayed.value : chosen.value;
  return sessions.value.filter(({ process }) => processes.includes(process));
});
const title = computed(() => {
  if (step.value === "choose") return `Connections to ${props.alias}`;
  const what = countSessions(targets.value.length);
  return force.value ? `Force ${what} to close?` : `Close ${what}?`;
});

onMounted(refresh);

async function refresh() {
  busy.value = true;
  error.value = "";
  try {
    list.value = await listSshSessions(props.alias);
    readAt.value = Date.now();
    const left = new Set(sessions.value.map(({ process }) => process));
    chosen.value = chosen.value.filter((process) => left.has(process));
    stayed.value = stayed.value.filter((process) => left.has(process));
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}

function close() {
  overlay.dialog = null;
}

function confirm(forced: boolean) {
  force.value = forced;
  if (!targets.value.length) return;
  step.value = "confirm";
}

async function end() {
  const asked = targets.value.map(({ process, started }) => ({ process, started }));
  step.value = "choose";
  busy.value = true;
  outcome.value = "";
  let failure = "";
  try {
    const closing = await closeSshSessions(props.alias, asked, force.value);
    outcome.value = describeClosing(closing);
    stayed.value = closing.filter(({ fate }) => fate === "stayed").map(({ process }) => process);
    chosen.value = [];
  } catch (reason) {
    failure = toCommandError(reason).message;
  }
  await refresh();
  if (failure) error.value = failure;
}

function since({ age }: SshSession): string {
  return describeMoment(new Date(readAt.value - age * 1000).toISOString(), readAt.value);
}
</script>

<template>
  <!-- A dialog of its own for each step, so that the focus starts in the right place. -->
  <Dialog
    v-if="step === 'choose'"
    key="choose"
    :title="title"
    size="medium"
    :error="error"
    @submit="confirm(false)"
    @close="close"
  >
    <p v-if="!list && !error" class="text">Reading the sessions…</p>
    <template v-if="list">
      <div class="tools">
        <span class="text">{{ countSessions(sessions.length) }}, the oldest first</span>
        <button
          type="button"
          class="chip"
          :disabled="busy || !old.length"
          @click="chosen = old.map(({ process }) => process)"
        >
          Select older than a day
        </button>
        <button type="button" class="chip" :disabled="busy" @click="refresh">Refresh</button>
      </div>
      <ul class="sessions">
        <li v-for="session in sessions" :key="session.process">
          <label :class="{ locked: lockOf(session) }" :title="lockOf(session)">
            <input
              v-model="chosen"
              type="checkbox"
              :value="session.process"
              :disabled="busy || !!lockOf(session)"
            />
            <span class="what">
              <span class="origin">
                <span class="truncate">{{ originOf(session) }}</span>
                <span v-if="session.own" class="mark own">This connection</span>
                <span v-else-if="!session.closable" class="mark">Needs sudo to close</span>
              </span>
              <span class="detail truncate" :title="describeSession(session)">
                {{ describeSession(session) }}
              </span>
            </span>
            <span class="when">
              <span>{{ describeSpan(session.age) }}</span>
              <span class="detail">{{ since(session) }}</span>
            </span>
          </label>
        </li>
      </ul>
      <p v-if="outcome" class="text note" role="status">
        {{ outcome }}
        <button
          v-if="stayed.length"
          type="button"
          class="force"
          :disabled="busy"
          @click="confirm(true)"
        >
          Force to close…
        </button>
      </p>
      <p v-if="list.keptForever" class="text note">
        This host does not check that clients are still there, so a session whose client vanished
        may stay open forever. <code>ClientAliveInterval</code> in its
        <code>sshd_config</code> changes that.
      </p>
    </template>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">Done</button>
      <button type="submit" class="button" :disabled="busy || !chosen.length">
        {{ busy && list ? "Wait…" : chosen.length ? `Close ${chosen.length}…` : "Close…" }}
      </button>
    </template>
  </Dialog>
  <Dialog v-else key="confirm" :title="title" size="medium" @submit="end" @close="step = 'choose'">
    <p class="text">
      On {{ alias }}. What runs in their terminals ends with them. Programs started with
      <code>tmux</code> or <code>nohup</code> go on, and commands without a terminal may too.
      <template v-if="force"> They will not get the time to end properly.</template>
    </p>
    <ul class="targets">
      <li v-for="session in targets" :key="session.process">
        <span>{{ originOf(session) }}, open for {{ describeSpan(session.age) }}</span>
        <span class="detail">{{ describeSession(session) }}</span>
      </li>
    </ul>
    <template #footer>
      <button type="button" class="button" autofocus @click="step = 'choose'">Cancel</button>
      <button type="submit" class="button danger">
        {{ force ? "Force to close" : "Close" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.text {
  color: var(--text-muted);
}

.tools {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 8px;
}

.tools .text {
  flex: 1;
}

.chip:disabled {
  opacity: 0.45;
}

.sessions,
.targets {
  max-height: 46vh;
  overflow-y: auto;
}

.sessions {
  margin: 0 -8px;
}

label {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 6px 8px;
  border-radius: var(--radius);
}

label:not(.locked):hover {
  background: var(--hover);
}

input {
  flex: none;
  margin: 0;
  accent-color: var(--accent);
}

.what,
.when,
.targets li {
  display: flex;
  flex-direction: column;
}

.what {
  flex: 1;
  min-width: 0;
}

.locked .origin > .truncate,
.locked .when > :first-child {
  color: var(--text-muted);
}

.origin {
  display: flex;
  gap: 8px;
  align-items: baseline;
}

.mark {
  flex: none;
  color: var(--text-faint);
  font-size: 11.5px;
}

.mark.own {
  color: var(--good);
}

.when {
  flex: none;
  text-align: right;
  font-variant-numeric: tabular-nums;
}

.detail {
  color: var(--text-faint);
  font-size: 11.5px;
}

.note,
.targets {
  margin-top: 12px;
}

.targets li {
  padding: 4px 0;
  overflow-wrap: anywhere;
}

code {
  font: 12px var(--font-mono);
}

.force,
.danger {
  color: var(--bad);
}

.force:hover {
  text-decoration: underline;
}
</style>
