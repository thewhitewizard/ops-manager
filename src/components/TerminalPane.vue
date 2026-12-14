<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { THIS_COMPUTER, type Exit } from "../ipc";
import { excerptOf, originOf } from "../model/assistant";
import { shortcutLabel } from "../shortcuts";
import { attachExcerpt } from "../state/assistant";
import { computer } from "../state/hosts";
import { covered, overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import {
  activatePane,
  closePane,
  runScript,
  setStatus,
  takeScripts,
  type Pane,
} from "../state/workspace";
import { TerminalSession } from "../terminal/session";
import FindBar from "./FindBar.vue";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const props = defineProps<{
  pane: Pane;
  visible: boolean;
  active: boolean;
  /** Whether to show a title bar, to tell split panes apart. */
  titled: boolean;
}>();

const screen = ref<HTMLElement>();
const reconnectButton = ref<HTMLButtonElement>();
/** Why the shell is gone, when the pane stays open to say it. */
const notice = ref("");
const selected = ref(false);

const local = props.pane.alias === THIS_COMPUTER;

const session = new TerminalSession(
  props.pane.alias,
  props.pane.program,
  {
    connected: () => setStatus(props.pane.id, "open"),
    exited,
    failed: (error) => (error.cancelled ? closePane(props.pane.id) : end(error.message)),
    selected: (some) => (selected.value = some),
    asked: askAboutSelection,
  },
  preferences.fontSize,
  local ? computer.windowsBuild : null,
);

function exited(exit: Exit) {
  if (exit.type === "lost") {
    end("Connection lost");
  } else if (props.pane.program.type === "loginShell" || exit.code === 0) {
    closePane(props.pane.id);
  } else {
    end(exit.code === null ? "Ended" : `Ended with code ${exit.code}`);
  }
}

async function end(reason: string) {
  notice.value = reason;
  setStatus(props.pane.id, "ended");
  await nextTick();
  if (props.active) reconnectButton.value?.focus();
}

/** The assistant is about hosts only. */
function askAboutSelection() {
  if (local || !selected.value) return;
  const text = excerptOf(session.takeSelection());
  const origin = originOf(props.pane.program, props.pane.title);
  if (text) attachExcerpt(props.pane.alias, { text, origin });
}

function reconnect() {
  notice.value = "";
  setStatus(props.pane.id, "connecting");
  void session.reconnect();
  session.focus();
}

function focus() {
  if (covered.value) return;
  if (notice.value) reconnectButton.value?.focus();
  else session.focus();
}

let frame = 0;
const observer = new ResizeObserver(() => {
  cancelAnimationFrame(frame);
  frame = requestAnimationFrame(() => session.fit());
});

onMounted(() => {
  session.mount(screen.value!);
  observer.observe(screen.value!);
  void session.connect();
  if (props.active) focus();
});

onBeforeUnmount(() => {
  observer.disconnect();
  cancelAnimationFrame(frame);
  session.dispose();
});

watch(
  () => [props.visible, props.active],
  async ([visible, active]) => {
    await nextTick();
    if (visible) session.show();
    if (active) focus();
  },
);
// Dialogs take the focus away; give it back once they are gone.
watch(covered, async (busy) => {
  await nextTick();
  if (!busy && props.active) focus();
});
watch(
  () => preferences.assistantVisible,
  async (visible) => {
    await nextTick();
    if (!visible && props.active) focus();
  },
);
watch(
  () => props.pane.scripts.length,
  () => {
    for (const script of takeScripts(props.pane.id)) {
      if (!session.run(script)) runScript(props.pane.alias, script, "column");
    }
  },
  { immediate: true },
);
watch(
  () => preferences.fontSize,
  (size) => session.setFontSize(size),
);
</script>

<template>
  <section
    class="pane"
    :class="{ active, titled }"
    :aria-label="pane.title"
    @pointerdown="activatePane(pane.id)"
    @focusin="activatePane(pane.id)"
  >
    <header v-if="titled">
      <span class="truncate">{{ pane.title }}</span>
      <span v-if="pane.title !== pane.alias" class="host truncate">{{ pane.alias }}</span>
      <IconButton
        class="close"
        icon="close"
        label="Close pane"
        small
        tabindex="-1"
        @click="closePane(pane.id)"
      />
    </header>
    <div ref="screen" class="screen" @contextmenu.prevent="session.copyOrPaste()" />
    <button
      v-if="selected && !local && overlay.searchingPane !== pane.id"
      type="button"
      class="ask"
      :title="`Ask Claude about the selection (${shortcutLabel('L')})`"
      @mousedown.prevent
      @click="askAboutSelection"
    >
      <Icon name="assistant" />
      Ask Claude
    </button>
    <FindBar v-if="overlay.searchingPane === pane.id" :session="session" />
    <p v-if="pane.status === 'connecting'" class="connecting" role="status">
      {{ local ? `Starting ${computer.shell}…` : `Connecting to ${pane.alias}…` }}
    </p>
    <div v-if="notice" class="notice" role="alert">
      <span class="reason">{{ notice }}</span>
      <button ref="reconnectButton" type="button" class="button" @click="reconnect">
        {{ pane.program.type === "loginShell" && !local ? "Reconnect" : "Run again" }}
      </button>
    </div>
  </section>
</template>

<style scoped>
.pane {
  display: flex;
  flex-direction: column;
  overflow: clip;
  background: var(--surface-terminal);
}

header {
  display: flex;
  align-items: center;
  flex: none;
  gap: 8px;
  height: 27px;
  padding: 0 4px 0 12px;
  color: var(--text-faint);
  font-size: 12px;
}

.active header {
  background: var(--hover);
  color: var(--text);
}

.host {
  flex: 1;
  color: var(--text-faint);
}

.close {
  margin-left: auto;
}

.screen {
  flex: 1;
  min-height: 0;
  margin: 8px 4px 6px 12px;
}

.titled:not(.active) .screen {
  opacity: 0.62;
}

.ask {
  position: absolute;
  /* Above the layers of the terminal. */
  z-index: 2;
  right: 20px;
  bottom: 12px;
  display: flex;
  align-items: center;
  gap: 7px;
  height: 30px;
  padding: 0 12px 0 9px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius);
  background: var(--surface-overlay);
  box-shadow: var(--shadow-overlay);
}

.ask:hover {
  background: var(--surface-raised);
}

.connecting {
  position: absolute;
  top: 50%;
  left: 0;
  right: 0;
  text-align: center;
  color: var(--text-muted);
  pointer-events: none;
  /* Fast connections should not flash a message. */
  animation: appear 0.2s 0.35s backwards;
}

@keyframes appear {
  from {
    opacity: 0;
  }
}

.notice {
  display: flex;
  align-items: center;
  flex: none;
  gap: 16px;
  padding: 8px 8px 8px 14px;
  border-top: 1px solid var(--line);
  background: var(--surface-chrome);
}

.reason {
  flex: 1;
  max-height: 120px;
  overflow: auto;
  overflow-wrap: anywhere;
  user-select: text;
}

.reason::before {
  content: "";
  display: inline-block;
  width: 7px;
  height: 7px;
  margin-right: 9px;
  border-radius: 50%;
  background: var(--bad);
}
</style>
