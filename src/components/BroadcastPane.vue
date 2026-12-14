<script setup lang="ts">
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { broadcast, stopBroadcast, toCommandError } from "../ipc";
import { excerptOf } from "../model/assistant";
import {
  groupReplies,
  hasFailed,
  listByHost,
  namesOf,
  summarizeReplies,
  type Group,
  type Reply,
} from "../model/broadcast";
import { describeDuration } from "../model/routines";
import { shortcutLabel } from "../shortcuts";
import { attachExcerpt } from "../state/assistant";
import { hostList } from "../state/hosts";
import { covered, openMenu, overlay } from "../state/interface";
import {
  activatePane,
  closePane,
  openHost,
  setHost,
  setStatus,
  type BroadcastContent,
  type Pane,
} from "../state/workspace";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const props = defineProps<{
  pane: Pane;
  content: BroadcastContent;
  active: boolean;
  /** Whether other panes share the tab. */
  titled: boolean;
}>();

const aliases = computed(() => hostList.hosts.map(({ alias }) => alias));
/** None at first: choosing where a command runs is up to the user. */
const chosen = ref<string[]>([]);
const hosts = computed(() => aliases.value.filter((alias) => chosen.value.includes(alias)));
const everywhere = computed(() => hosts.value.length === aliases.value.length);
const script = ref(props.content.script);

/** What was run last, which the fields above may not say any more. */
const ran = reactive({ id: 0, script: "", replies: [] as Reply[] });
const grouped = ref(true);
const groups = computed(() =>
  grouped.value ? groupReplies(ran.replies) : listByHost(ran.replies),
);
const busy = computed(() => ran.replies.some(({ state }) => state === "running"));
const ready = computed(() => Boolean(script.value.trim() && hosts.value.length) && !busy.value);

function toggle(alias: string) {
  chosen.value = chosen.value.includes(alias)
    ? chosen.value.filter((known) => known !== alias)
    : [...chosen.value, alias];
}

function submit() {
  if (!ready.value) return;
  const [command, places] = [script.value.trim(), [...hosts.value]];
  overlay.dialog = {
    type: "confirmBroadcast",
    script: command,
    hosts: places,
    confirm: () => start(command, places),
  };
}

function start(command: string, places: string[]) {
  ran.id = crypto.getRandomValues(new Uint32Array(1))[0]!;
  ran.script = command;
  ran.replies = places.map((host) => ({ host, state: "running", answer: null, message: "" }));
  for (const reply of ran.replies) void ask(reply);
}

async function ask(reply: Reply) {
  Object.assign(reply, { state: "running", answer: null, message: "" });
  try {
    const answer = await broadcast(ran.id, reply.host, ran.script);
    Object.assign(reply, { state: "answered", answer });
  } catch (error) {
    Object.assign(reply, { state: "unreachable", message: toCommandError(error).message });
  }
}

function stop() {
  if (busy.value) void stopBroadcast(ran.id);
}

function openShell(event: MouseEvent, { replies }: Group) {
  if (replies.length === 1) openHost(replies[0]!.host);
  else
    openMenu(
      event,
      replies.map(({ host }) => ({ label: host, action: () => openHost(host) })),
    );
}

function timeOf({ replies }: Group): string {
  const times = replies.flatMap(({ answer }) => answer?.seconds ?? []);
  return times.length ? describeDuration(Math.max(...times)) : "";
}

const results = ref<HTMLElement>();
const selected = ref(false);

/** What is selected in each output, with the hosts it comes from. */
function selection(): { group: Group; text: string }[] {
  const current = document.getSelection();
  if (!current || current.isCollapsed || !results.value?.contains(current.anchorNode)) return [];
  const range = current.getRangeAt(0);
  const outputs = [...results.value.querySelectorAll<HTMLElement>("pre[data-group]")];
  return outputs.flatMap((output) => {
    const group = groups.value.find(({ key }) => key === output.dataset.group);
    if (!group || !range.intersectsNode(output)) return [];
    const part = document.createRange();
    part.selectNodeContents(output);
    if (output.contains(range.startContainer))
      part.setStart(range.startContainer, range.startOffset);
    if (output.contains(range.endContainer)) part.setEnd(range.endContainer, range.endOffset);
    const text = part.toString();
    return text ? [{ group, text }] : [];
  });
}

/** Says who answered what, when there are several answers. */
function textOf(parts: { group: Group; text: string }[]): string {
  if (parts.length === 1) return parts[0]!.text;
  return parts.map(({ group, text }) => `# ${namesOf(group.replies)}\n${text}`).join("\n\n");
}

function watchSelection() {
  selected.value = selection().length > 0;
}

/** A conversation is about one host: the first one of the selection. */
function askClaude() {
  const parts = selection();
  const text = excerptOf(textOf(parts));
  if (!text) return;
  document.getSelection()?.removeAllRanges();
  const from = namesOf(parts.flatMap(({ group }) => group.replies));
  const host = parts[0]!.group.replies[0]!.host;
  setHost(props.pane.id, host);
  attachExcerpt(host, { text, origin: `the command “${ran.script}”, run on ${from}` });
}

function copy() {
  const text = textOf(selection());
  if (text) void writeText(text);
}

function handleKey(event: KeyboardEvent) {
  const primary = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (primary && key === "c") copy();
  else if (primary && key === "l" && (event.metaKey || event.shiftKey)) askClaude();
  else return;
  event.preventDefault();
}

const field = ref<HTMLTextAreaElement>();
function focus() {
  if (!covered.value) field.value?.focus();
}

/** Enter runs; Shift+Enter starts a line. */
function enter(event: KeyboardEvent) {
  // Enter also ends the composition of a character.
  if (event.isComposing) return;
  event.preventDefault();
  submit();
}

watch(busy, (running) => setStatus(props.pane.id, running ? "connecting" : "open"));
onMounted(() => {
  setStatus(props.pane.id, "open");
  document.addEventListener("selectionchange", watchSelection);
  if (props.active) focus();
});
onBeforeUnmount(() => {
  document.removeEventListener("selectionchange", watchSelection);
  stop();
});
watch(
  () => props.active && !covered.value,
  async (free) => {
    await nextTick();
    if (free) focus();
  },
);
</script>

<template>
  <section
    class="pane"
    :class="{ active, titled }"
    aria-label="Broadcast"
    @pointerdown="activatePane(pane.id)"
    @focusin="activatePane(pane.id)"
  >
    <form @submit.prevent="submit">
      <div class="hosts" role="group" aria-label="Hosts">
        <button
          v-for="alias in aliases"
          :key="alias"
          type="button"
          class="chip"
          :aria-pressed="chosen.includes(alias)"
          @click="toggle(alias)"
        >
          {{ alias }}
        </button>
        <button
          v-if="aliases.length > 1"
          type="button"
          class="all"
          @click="chosen = everywhere ? [] : [...aliases]"
        >
          {{ everywhere ? "None" : "All" }}
        </button>
        <IconButton
          v-if="titled"
          class="close"
          icon="close"
          label="Close pane"
          small
          tabindex="-1"
          @click="closePane(pane.id)"
        />
      </div>
      <div class="command">
        <textarea
          ref="field"
          v-model="script"
          class="field"
          rows="1"
          aria-label="Command"
          placeholder="Command to run on each host"
          spellcheck="false"
          @keydown.enter.exact="enter"
        />
        <button v-if="busy" type="button" class="button" @click="stop">Stop</button>
        <button v-else type="submit" class="button primary" :disabled="!ready">Run</button>
      </div>
    </form>

    <div v-if="!ran.replies.length" class="note">
      <p>Choose hosts and type a command. You see both again before it runs.</p>
      <p>Hosts that answer the same are shown together, for the others to stand out.</p>
      <p>
        It runs without a terminal: it cannot ask for a password, and the next one starts again from
        your home folder.
      </p>
    </div>
    <template v-else>
      <div class="toolbar">
        <code class="truncate" :title="ran.script">{{ ran.script }}</code>
        <span class="summary" role="status">{{ summarizeReplies(ran.replies) }}</span>
        <button type="button" class="chip" :aria-pressed="grouped" @click="grouped = true">
          Grouped
        </button>
        <button type="button" class="chip" :aria-pressed="!grouped" @click="grouped = false">
          By host
        </button>
      </div>
      <div
        ref="results"
        class="results"
        tabindex="0"
        @keydown="handleKey"
        @contextmenu.prevent="copy"
      >
        <details v-for="group in groups" :key="group.key" open :class="{ failed: group.failed }">
          <summary>
            <Icon class="arrow" name="right" />
            <span class="names">{{ namesOf(group.replies) }}</span>
            <span v-if="group.label" class="label">{{ group.label }}</span>
            <span class="time">{{ timeOf(group) }}</span>
            <button
              v-if="group.failed"
              type="button"
              class="action"
              @click.prevent="group.replies.filter(hasFailed).forEach(ask)"
            >
              Retry
            </button>
            <button type="button" class="action" @click.prevent="openShell($event, group)">
              Shell
            </button>
          </summary>
          <p v-if="group.replies[0]!.message" class="message">{{ group.replies[0]!.message }}</p>
          <template v-else-if="group.replies[0]!.answer">
            <p v-if="group.replies[0]!.answer.status === null" class="message">
              It may still be running on the host.
            </p>
            <pre v-if="group.replies[0]!.answer.output" :data-group="group.key">{{
              group.replies[0]!.answer.output
            }}</pre>
            <p v-else class="message">It printed nothing.</p>
          </template>
        </details>
      </div>
    </template>

    <button
      v-if="selected"
      type="button"
      class="ask-claude"
      :title="`Ask Claude about the selection (${shortcutLabel('L')})`"
      @mousedown.prevent
      @click="askClaude"
    >
      <Icon name="assistant" />
      Ask Claude
    </button>
  </section>
</template>

<style scoped>
.pane {
  display: flex;
  flex-direction: column;
  overflow: clip;
  background: var(--surface-terminal);
}

form {
  flex: none;
  padding: 12px 14px;
  border-bottom: 1px solid var(--line);
}

.hosts {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  max-height: 25vh;
  overflow-y: auto;
}

.all {
  padding: 4px 8px;
  color: var(--text-faint);
}

.all:hover {
  color: var(--text);
}

.close {
  margin-left: auto;
}

.command {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin-top: 10px;
}

.command .field {
  flex: 1;
  min-width: 0;
  min-height: 30px;
  max-height: 30vh;
  padding: 5px 10px;
  resize: none;
  font-variant-ligatures: none;
  field-sizing: content;
}

.toolbar {
  display: flex;
  align-items: center;
  flex: none;
  gap: 6px;
  padding: 8px 14px;
}

code {
  flex: 1;
  color: var(--text-muted);
  font: 12px / 1.6 var(--font-mono);
  font-variant-ligatures: none;
}

.summary {
  flex: none;
  margin-right: 8px;
  color: var(--text-muted);
}

.toolbar .chip {
  flex: none;
}

.results {
  flex: 1;
  min-height: 0;
  padding: 0 14px 14px;
  overflow-y: auto;
  outline: none;
}

.titled:not(.active) .results {
  opacity: var(--inactive);
}

details {
  border-top: 1px solid var(--line);
}

summary {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  padding: 6px 0;
  list-style: none;
}

.arrow {
  width: 12px;
  height: 12px;
  color: var(--text-faint);
}

details[open] .arrow {
  transform: rotate(90deg);
}

.names {
  min-width: 0;
  font-weight: 600;
  overflow-wrap: anywhere;
}

.label,
.time {
  flex: none;
  color: var(--text-faint);
}

.failed .label {
  color: var(--bad);
}

.time {
  margin-left: auto;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}

.action {
  flex: none;
  padding: 3px 8px;
  border-radius: var(--radius);
  color: var(--text-muted);
}

.action:hover {
  background: var(--hover);
  color: var(--text);
}

pre {
  max-height: 50vh;
  margin: 0;
  padding: 2px 0 12px 20px;
  overflow: auto;
  font: 12px / 1.6 var(--font-mono);
  font-variant-ligatures: none;
  user-select: text;
  cursor: text;
}

.message {
  padding: 0 0 10px 20px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
  user-select: text;
}

.note {
  display: grid;
  gap: 6px;
  max-width: 560px;
  padding: 14px;
  color: var(--text-muted);
}
</style>
