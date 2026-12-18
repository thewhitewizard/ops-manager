<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { dockerLeftovers, toCommandError, type CleanupChoice, type Leftovers } from "../ipc";
import { countImages, describeChoice, initialChoice, sizeOfChoice } from "../model/cleanup";
import { formatSize } from "../model/disks";
import { withRetry } from "../model/retry";
import { cleanUp, cleanupOf, dismissCleanup } from "../state/cleanup";
import { storageOf } from "../state/disks";
import { overlay } from "../state/interface";
import Dialog from "./Dialog.vue";

const props = defineProps<{ alias: string }>();

const leftovers = ref<Leftovers>();
const choice = ref<CleanupChoice>({ images: [], unnamed: false, buildCache: false });
const error = ref("");

/** The one under way, or over and not read yet. */
const cleanup = computed(() => cleanupOf(props.alias));
const unused = computed(() => storageOf(props.alias)?.docker?.images.unused);
const action = computed(() => leftovers.value && describeChoice(leftovers.value, choice.value));
const empty = computed(() => {
  const list = leftovers.value;
  return !!list && !list.buildCache && !list.unnamed.count && !list.images.length;
});

onMounted(() => {
  if (!cleanup.value) void read();
});

async function read() {
  error.value = "";
  try {
    const list = await withRetry(() => dockerLeftovers(props.alias));
    choice.value = initialChoice(list);
    leftovers.value = list;
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
}

function close() {
  dismissCleanup(props.alias);
  overlay.dialog = null;
}

function submit() {
  if (action.value) void cleanUp(props.alias, choice.value);
  else if (error.value) void read();
}
</script>

<template>
  <!-- A dialog of its own for each step, so that the focus starts in the right place. -->
  <Dialog
    v-if="!cleanup"
    key="choose"
    :title="`Clean up Docker on ${alias}`"
    size="medium"
    :error="error"
    @submit="submit"
    @close="close"
  >
    <p v-if="!leftovers && !error" class="text" role="status">
      Asking Docker what it could delete. This can take a minute on a busy host…
    </p>
    <p v-if="empty" class="text">There is no image or build cache to delete.</p>
    <template v-else-if="leftovers">
      <ul v-if="leftovers.buildCache || leftovers.unnamed.count" class="rows">
        <li v-if="leftovers.buildCache">
          <label>
            <input v-model="choice.buildCache" type="checkbox" />
            <span class="what">
              <span>Build cache</span>
              <span class="detail">The next builds will take longer</span>
            </span>
            <span class="size">{{ formatSize(leftovers.buildCache) }}</span>
          </label>
        </li>
        <li v-if="leftovers.unnamed.count">
          <label>
            <input v-model="choice.unnamed" type="checkbox" />
            <span class="what">
              <span>Images without a name</span>
              <span class="detail">
                {{ countImages(leftovers.unnamed.count) }}, mostly left behind by builds
              </span>
            </span>
            <span class="size">{{ formatSize(leftovers.unnamed.size) }}</span>
          </label>
        </li>
      </ul>
      <template v-if="leftovers.images.length">
        <h3>Named images no container uses</h3>
        <p class="text">
          Tick those you no longer need. Some may be there on purpose: to go back to an earlier
          version, or for a tool started by hand.
          <template v-if="unused">
            They are part of the {{ formatSize(unused) }} of images shown as unused.
          </template>
        </p>
        <ul class="rows images">
          <li v-for="image in leftovers.images" :key="image.reference">
            <label>
              <input v-model="choice.images" type="checkbox" :value="image.reference" />
              <span class="what">
                <span class="truncate" :title="image.reference">{{ image.reference }}</span>
                <span class="detail">
                  {{ image.created }}
                  <template v-if="image.own !== null && image.own < image.size">
                    · {{ formatSize(image.own) }} not shared with other images
                  </template>
                </span>
              </span>
              <span class="size">{{ formatSize(image.size) }}</span>
            </label>
          </li>
        </ul>
      </template>
      <p class="text note">
        <template v-if="action">
          Frees up to {{ formatSize(sizeOfChoice(leftovers, choice)) }}: images share layers, so
          their sizes do not add up.
        </template>
        Stopped containers and volumes<template v-if="leftovers.volumes">
          ({{ formatSize(leftovers.volumes) }})</template
        >
        are never deleted.
      </p>
    </template>
    <template #footer>
      <button type="button" class="button" autofocus @click="close">
        {{ empty ? "Done" : "Cancel" }}
      </button>
      <button v-if="error" type="submit" class="button">Try again</button>
      <button v-else-if="!empty" type="submit" class="button danger" :disabled="!action">
        {{ action || "Delete" }}
      </button>
    </template>
  </Dialog>
  <Dialog
    v-else
    :key="cleanup.running ? 'running' : 'report'"
    :title="cleanup.running ? `Cleaning up Docker on ${alias}…` : `Docker on ${alias}`"
    size="medium"
    :error="cleanup.error"
    @submit="close"
    @close="close"
  >
    <p v-if="cleanup.running" class="text" role="status">
      This can take minutes. You can close this and go on working: what was deleted will be told in
      Disk space.
    </p>
    <template v-if="cleanup.report">
      <p role="status">{{ cleanup.report.done }}</p>
      <ul v-if="cleanup.report.problems.length" class="problems">
        <li v-for="{ what, why } in cleanup.report.problems" :key="what">
          <span>{{ what }}</span>
          <span class="detail">{{ why }}</span>
        </li>
      </ul>
    </template>
    <template #footer>
      <button type="submit" class="button" autofocus>
        {{ cleanup.running ? "Close" : "Done" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.text {
  color: var(--text-muted);
}

h3 {
  margin: 14px 0 4px;
  font-size: 13px;
  font-weight: 600;
}

.rows {
  margin: 0 -8px;
}

.images {
  max-height: 34vh;
  margin-top: 6px;
  overflow-y: auto;
}

label {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 6px 8px;
  border-radius: var(--radius);
}

label:hover {
  background: var(--hover);
}

input {
  flex: none;
  margin: 0;
  accent-color: var(--accent);
}

.what,
.problems li {
  display: flex;
  flex-direction: column;
}

.what {
  flex: 1;
  min-width: 0;
}

.size {
  flex: none;
  font-variant-numeric: tabular-nums;
}

.detail {
  color: var(--text-faint);
  font-size: 11.5px;
}

.note {
  margin-top: 12px;
}

.problems {
  max-height: 46vh;
  margin-top: 8px;
  overflow-y: auto;
}

.problems li {
  padding: 4px 0;
  overflow-wrap: anywhere;
  user-select: text;
}

.danger {
  color: var(--bad);
}
</style>
