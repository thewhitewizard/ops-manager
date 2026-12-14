<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { previewUpload, toCommandError, type UploadPreview } from "../ipc";
import { localName, sizeOf } from "../model/files";
import { overlay } from "../state/interface";
import { upload } from "../state/transfers";
import Dialog from "./Dialog.vue";

const props = defineProps<{ alias: string; folder: string; sources: string[] }>();

const preview = ref<UploadPreview>();
const error = ref("");

const what = computed(() =>
  props.sources.length === 1 ? localName(props.sources[0]!) : `${props.sources.length} items`,
);
const replaced = computed(() => preview.value?.replaced ?? []);
const count = computed(() => {
  const { files = 0, bytes = 0 } = preview.value ?? {};
  return `${files === 1 ? "1 file" : `${files} files`}, ${sizeOf(bytes)}`;
});

onMounted(async () => {
  try {
    preview.value = await previewUpload(props.alias, props.sources, props.folder);
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
});

function close() {
  overlay.dialog = null;
}

function submit() {
  if (!preview.value) return;
  close();
  void upload(props.alias, props.sources, props.folder, replaced.value);
}
</script>

<template>
  <Dialog :title="`Send ${what}?`" :error="error" @submit="submit" @close="close">
    <dl>
      <dt>Host</dt>
      <dd>{{ alias }}</dd>
      <dt>Folder</dt>
      <dd class="path">{{ folder }}</dd>
      <template v-if="!error">
        <dt>Content</dt>
        <dd>{{ preview ? count : "Looking at what is there…" }}</dd>
      </template>
    </dl>
    <p v-if="preview?.skipped" class="text">
      {{ preview.skipped }} cannot be sent: links to folders, or files that cannot be read.
    </p>
    <template v-if="replaced.length">
      <p class="warning">
        {{ replaced.length === 1 ? "This file is" : `These ${replaced.length} files are` }} already
        there and will be replaced:
      </p>
      <ul>
        <li v-for="path in replaced" :key="path">{{ path }}</li>
      </ul>
    </template>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">Cancel</button>
      <button
        type="submit"
        class="button"
        :class="replaced.length ? 'replace' : 'primary'"
        :disabled="!preview"
      >
        {{ replaced.length ? "Send and replace" : "Send" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
dl {
  display: grid;
  grid-template-columns: max-content 1fr;
  gap: 4px 14px;
  margin: 0;
}

dt,
.text {
  color: var(--text-muted);
}

dd {
  min-width: 0;
  margin: 0;
  overflow-wrap: anywhere;
}

.path,
li {
  font: 12px / 1.6 var(--font-mono);
}

.text,
.warning {
  margin-top: 12px;
}

.warning {
  color: var(--warn);
}

ul {
  max-height: 30vh;
  margin-top: 6px;
  overflow-y: auto;
}

li {
  overflow-wrap: anywhere;
}

.replace {
  color: var(--bad);
}
</style>
