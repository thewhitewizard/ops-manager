<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { conversationOf, isReady, newConversation, sendDraft, stop } from "../state/assistant";
import { preferences } from "../state/preferences";
import { activeHost, activePane } from "../state/workspace";
import AssistantReply from "./AssistantReply.vue";
import IconButton from "./IconButton.vue";
import ResizeHandle from "./ResizeHandle.vue";
import SuggestedCommand from "./SuggestedCommand.vue";

/** How far from the end still counts as reading the end, in pixels. */
const NEAR_END = 60;

const alias = computed(() => activeHost.value ?? "");
const connected = computed(() => activePane.value?.status === "open");
const conversation = computed(() => conversationOf(alias.value));
const busy = computed(() => conversation.value.activity !== "none");
const thinking = computed(() => {
  const last = conversation.value.entries.at(-1);
  return conversation.value.activity === "replying" && last?.type === "reply" && !last.text;
});

const history = ref<HTMLElement>();
const field = ref<HTMLTextAreaElement>();
onMounted(() => field.value?.focus());
watch(
  () => conversation.value.excerpt,
  (excerpt) => excerpt && field.value?.focus(),
);

/** Follows what is written, unless the user went back to read something. */
watch(
  () => {
    const { entries, activity } = conversation.value;
    const last = entries.at(-1);
    const state = last?.type === "reply" ? last.suggestion?.state : "";
    return [alias.value, entries.length, last?.type === "reply" && last.text, activity, state];
  },
  async (now, before) => {
    const list = history.value;
    const moved = now[0] !== before[0] || now[1] !== before[1];
    const near = list && list.scrollHeight - list.scrollTop - list.clientHeight < NEAR_END;
    await nextTick();
    if (moved || near) history.value?.scrollTo({ top: history.value.scrollHeight });
  },
);

function submit(event: KeyboardEvent) {
  // Enter also ends the composition of a character.
  if (event.isComposing) return;
  event.preventDefault();
  void sendDraft(alias.value);
}

function restart() {
  newConversation(alias.value);
  field.value?.focus();
}
</script>

<template>
  <aside
    class="assistant"
    :style="{ width: `${preferences.assistantWidth}px` }"
    aria-label="Assistant"
  >
    <ResizeHandle
      v-model="preferences.assistantWidth"
      edge="left"
      :min="300"
      :max="720"
      label="Resize assistant"
    />
    <header>
      <h2 class="truncate">Assistant</h2>
      <span class="host truncate">{{ alias }}</span>
      <IconButton
        icon="plus"
        label="New conversation"
        small
        :disabled="!conversation.entries.length"
        @click="restart"
      />
    </header>

    <p v-if="!alias" class="note">Open a shell on a host to ask about it.</p>
    <template v-else>
      <div ref="history" class="history">
        <div v-if="!conversation.entries.length" class="note">
          <p>Describe a problem on {{ alias }}, or ask what you want to know.</p>
          <p>To ask about something in a terminal, select it and press Ask Claude.</p>
          <p>Claude suggests commands. None runs, and no output is sent, until you agree to it.</p>
        </div>
        <template v-for="(entry, index) in conversation.entries" :key="index">
          <div v-if="entry.type === 'question'" class="question">
            <p>{{ entry.text }}</p>
            <pre v-if="entry.excerpt">{{ entry.excerpt }}</pre>
          </div>
          <p v-else-if="entry.type === 'failure'" class="failure">{{ entry.text }}</p>
          <template v-else>
            <AssistantReply v-if="entry.text" :text="entry.text" />
            <SuggestedCommand
              v-if="entry.suggestion"
              :alias="alias"
              :suggestion="entry.suggestion"
              :connected="connected"
              :busy="busy"
            />
          </template>
        </template>
        <p v-if="thinking" class="thinking" role="status">Thinking…</p>
      </div>

      <section v-if="conversation.excerpt" class="excerpt" aria-label="Selection to send">
        <div class="origin">
          <span class="truncate">From {{ conversation.excerpt.origin }}</span>
          <IconButton
            icon="close"
            label="Remove the selection"
            small
            @click="conversation.excerpt = null"
          />
        </div>
        <textarea
          v-model="conversation.excerpt.text"
          spellcheck="false"
          aria-label="Selected text"
        />
        <p>Remove anything private before sending.</p>
      </section>
      <form :class="{ joined: conversation.excerpt }" @submit.prevent="sendDraft(alias)">
        <textarea
          ref="field"
          v-model="conversation.draft"
          class="field"
          rows="2"
          spellcheck="false"
          :aria-label="`Ask about ${alias}`"
          :placeholder="conversation.excerpt ? 'Explain this' : `Ask about ${alias}`"
          @keydown.enter.exact="submit"
        />
        <button v-if="busy" type="button" class="button" @click="stop(alias)">Stop</button>
        <button v-else type="submit" class="button" :disabled="!isReady(conversation)">Send</button>
      </form>
    </template>
  </aside>
</template>

<style scoped>
.assistant {
  position: relative;
  display: flex;
  flex: none;
  flex-direction: column;
  border-left: 1px solid var(--line);
  background: var(--surface-chrome);
}

header {
  display: flex;
  align-items: center;
  flex: none;
  gap: 8px;
  height: 36px;
  padding: 3px 8px 0 14px;
}

h2 {
  flex: none;
  font-weight: 600;
}

.host {
  flex: 1;
  color: var(--text-faint);
}

.note {
  color: var(--text-muted);
}

.assistant > .note {
  padding: 8px 14px;
}

.note p + p {
  margin-top: 8px;
}

.history {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
  padding: 8px 14px 14px;
  overflow-y: auto;
  user-select: text;
  overflow-wrap: anywhere;
}

.history > * {
  flex: none;
}

.question {
  align-self: flex-end;
  max-width: 88%;
  padding: 7px 11px;
  border-radius: var(--radius-large);
  background: var(--surface-raised);
  white-space: pre-wrap;
}

.question pre {
  max-height: 120px;
  margin: 7px 0 2px;
  overflow: auto;
  color: var(--text-muted);
  font: 11px / 1.5 var(--font-mono);
  white-space: pre-wrap;
}

.failure {
  color: var(--bad);
  white-space: pre-wrap;
}

.thinking {
  color: var(--text-faint);
}

.excerpt {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 6px;
  padding: 8px 12px 0;
  border-top: 1px solid var(--line);
  color: var(--text-faint);
  font-size: 12px;
}

.origin {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.excerpt textarea {
  width: 100%;
  max-height: 24vh;
  padding: 8px 10px;
  border: 0;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  color: var(--text-muted);
  font: 11px / 1.5 var(--font-mono);
  field-sizing: content;
  resize: none;
  word-break: break-all;
}

form.joined {
  border-top: 0;
}

form {
  display: flex;
  align-items: flex-end;
  flex: none;
  gap: 8px;
  padding: 10px 12px 12px;
  border-top: 1px solid var(--line);
}

form .button {
  margin-bottom: 3px;
}

textarea.field {
  flex: 1;
  min-height: 0;
  max-height: 30vh;
  resize: none;
  field-sizing: content;
  font: inherit;
}
</style>
