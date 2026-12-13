<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { toCommandError } from "../ipc";
import { hostList } from "../state/hosts";
import { overlay } from "../state/interface";
import { startTunnel } from "../state/tunnels";
import { activePane } from "../state/workspace";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const MAX_PORT = 65535;

const form = reactive({
  alias: activePane.value?.alias ?? hostList.hosts[0]?.alias ?? "",
  port: "",
  address: "",
});
const error = ref("");
const busy = ref(false);
const port = computed(() => (/^\d+$/.test(form.port.trim()) ? Number(form.port) : 0));
const ready = computed(() => !busy.value && form.alias && port.value > 0 && port.value <= MAX_PORT);

function close() {
  overlay.dialog = null;
}

async function submit() {
  if (!ready.value) return;
  busy.value = true;
  error.value = "";
  const host = form.address.trim() || "localhost";
  try {
    await startTunnel(form.alias, { type: "address", host, port: port.value });
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}
</script>

<template>
  <Dialog title="New tunnel" :error="error" @submit="submit" @close="close">
    <FormField label="Through">
      <select v-model="form.alias" class="field" aria-label="Host">
        <option v-for="host in hostList.hosts" :key="host.alias" :value="host.alias">
          {{ host.alias }}
        </option>
      </select>
    </FormField>
    <FormField label="Port">
      <input
        v-model="form.port"
        class="field"
        aria-label="Port"
        autofocus
        inputmode="numeric"
        maxlength="5"
        placeholder="9090"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <FormField
      label="Address (optional)"
      hint="Another machine the host can reach. The host itself if empty."
    >
      <input
        v-model="form.address"
        class="field"
        aria-label="Address"
        placeholder="localhost"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <template #footer>
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!ready">Open tunnel</button>
    </template>
  </Dialog>
</template>
