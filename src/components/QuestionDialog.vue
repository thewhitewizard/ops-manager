<script setup lang="ts">
import { ref } from "vue";
import type { Question } from "../ipc";
import { reply } from "../state/questions";
import Dialog from "./Dialog.vue";

const props = defineProps<{ question: Question }>();
const secret = ref("");

function title(question: Question): string {
  if (question.type === "hostKey") return `First connection to ${question.host}`;
  switch (question.kind) {
    case "passphrase":
      return "Unlock your SSH key";
    case "password":
      return `Password for ${question.subject} on ${question.host}`;
    case "challenge":
      return `${question.host} asks`;
  }
}

function submit() {
  if (props.question.type === "hostKey") reply({ type: "trust" });
  else reply({ type: "secret", value: secret.value });
}
</script>

<template>
  <Dialog :title="title(question)" @submit="submit" @close="reply({ type: 'cancel' })">
    <template v-if="question.type === 'hostKey'">
      <p>Check that this fingerprint is the one of your server. It will be remembered.</p>
      <p class="fingerprint">{{ question.algorithm }}<br />{{ question.fingerprint }}</p>
    </template>
    <template v-else>
      <p v-if="question.kind !== 'password'">{{ question.subject }}</p>
      <input
        v-model="secret"
        class="field"
        :type="question.echo ? 'text' : 'password'"
        :aria-label="title(question)"
        autocomplete="off"
        autofocus
      />
    </template>
    <p v-if="question.type === 'secret' && question.retry" class="retry" role="alert">
      That did not work. Try again.
    </p>
    <template #footer>
      <button type="button" class="button" @click="reply({ type: 'cancel' })">Cancel</button>
      <button type="submit" class="button primary" :autofocus="question.type === 'hostKey'">
        {{ question.type === "hostKey" ? "Trust and connect" : "Continue" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
p {
  background: rgb(0 0 0 / 35%);
}

h2 {
  margin-bottom: 8px;
  font-size: 15px;
  font-weight: 600;
}

p {
  margin-bottom: 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
}

.fingerprint {
  padding: 10px 12px;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  color: var(--text);
  font: 12px / 1.6 var(--font-mono);
  user-select: text;
}

.retry {
  margin: 10px 0 0;
  color: var(--bad);
}
</style>
