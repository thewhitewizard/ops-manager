<script setup lang="ts">
import { computed } from "vue";
import { approve, sendOutput, type Suggestion } from "../state/assistant";

const props = defineProps<{
  alias: string;
  suggestion: Suggestion;
  connected: boolean;
  busy: boolean;
}>();

const ended = computed(() => ["ran", "sent", "dropped"].includes(props.suggestion.state));
const ran = computed(() => ended.value && (props.suggestion.status !== null || hasOutput.value));
const hasOutput = computed(() => props.suggestion.output !== "");
const verdict = computed(() => {
  const { state, status, output } = props.suggestion;
  if (state === "dropped" && status === null && !output) return "Not run";
  if (status === null) return "Stopped waiting. It may still be running on the host.";
  return status === 0 ? "Done" : `Ended with code ${status}`;
});
const failed = computed(() => props.suggestion.status !== null && props.suggestion.status !== 0);
</script>

<template>
  <section class="command" :class="suggestion.state" aria-label="Suggested command">
    <textarea
      v-model="suggestion.script"
      class="script"
      rows="1"
      spellcheck="false"
      aria-label="Command"
      :readonly="suggestion.state !== 'suggested'"
    />

    <p v-if="suggestion.error" class="bad">{{ suggestion.error }}</p>
    <div v-if="suggestion.state === 'suggested'" class="actions">
      <span class="hint">{{ connected ? `Runs on ${alias}` : `Not connected to ${alias}` }}</span>
      <button
        type="button"
        class="button primary"
        :disabled="busy || !connected || !suggestion.script.trim()"
        @click="approve(alias, suggestion)"
      >
        Run
      </button>
    </div>
    <p v-else-if="suggestion.state === 'running'" class="hint" role="status">
      Running on {{ alias }}…
    </p>

    <template v-if="ended">
      <p class="hint" :class="{ bad: failed }">{{ verdict }}</p>
      <textarea
        v-if="hasOutput"
        v-model="suggestion.output"
        class="output"
        spellcheck="false"
        aria-label="Output"
        :readonly="suggestion.state !== 'ran'"
      />
      <p v-else-if="ran" class="hint">It printed nothing.</p>
    </template>
    <div v-if="suggestion.state === 'ran'" class="actions">
      <span class="hint">{{ hasOutput ? "Remove anything private first" : "" }}</span>
      <button
        type="button"
        class="button primary"
        :disabled="busy"
        @click="sendOutput(alias, suggestion)"
      >
        {{ hasOutput ? "Send output" : "Tell Claude" }}
      </button>
    </div>
    <p v-else-if="suggestion.state === 'sent'" class="hint">Sent to Claude</p>
  </section>
</template>

<style scoped>
.command {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  border: 1px solid var(--line-strong);
  border-radius: var(--radius-large);
  background: var(--surface-overlay);
}

.sent,
.dropped {
  border-color: var(--line);
}

textarea {
  width: 100%;
  border: 0;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  field-sizing: content;
  resize: none;
  /* Like a terminal: breaking after a dash would look like a space. */
  word-break: break-all;
}

/* Never cut: the whole command has to be read before it runs. */
.script {
  padding: 8px 10px;
  font: 12px / 1.6 var(--font-mono);
}

.output {
  max-height: 220px;
  padding: 8px 10px;
  color: var(--text-muted);
  font: 11px / 1.5 var(--font-mono);
}

.actions {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.actions .button {
  flex: none;
}

.hint {
  color: var(--text-faint);
  font-size: 12px;
}

.bad {
  color: var(--bad);
}
</style>
