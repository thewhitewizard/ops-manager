<script setup lang="ts">
import { overlay } from "../state/interface";
import { preferences } from "../state/preferences";
import { FLAVOURS, PALETTES, THEME_CHOICES, schemeOf, theme, type Scheme } from "../state/theme";
import Dialog from "./Dialog.vue";
import FileIcon from "./FileIcon.vue";

/** A window in miniature: chrome, terminal, text, accent and the three states. */
const PREVIEWS: Record<Scheme, [string, string, string, string, string, string, string]> = {
  dark: ["#242424", "#1b1b1b", "#e6e5e1", "#82aad8", "#8fbf95", "#d9b56a", "#e0796b"],
  light: ["#eae6dd", "#f4f1ea", "#35332e", "#386593", "#3a6b45", "#7c560d", "#a93f32"],
  latte: ["#e6e9ef", "#eff1f5", "#4c4f69", "#8538ea", "#2f7620", "#915c13", "#ce0f38"],
  frappe: ["#292c3c", "#303446", "#c6d0f5", "#ca9ee6", "#a6d189", "#e5c890", "#e78284"],
  macchiato: ["#1e2030", "#24273a", "#cad3f5", "#c6a0f6", "#a6da95", "#eed49f", "#ed8796"],
  mocha: ["#181825", "#1e1e2e", "#cdd6f4", "#cba6f7", "#a6e3a1", "#f9e2af", "#f38ba8"],
};

function look(scheme: Scheme) {
  const [chrome, terminal, text, accent, good, warn, bad] = PREVIEWS[scheme];
  return {
    "--chrome": chrome,
    "--terminal": terminal,
    "--ink": text,
    "--tint": accent,
    "--ok": good,
    "--late": warn,
    "--ko": bad,
  };
}

const FILE_ICONS = [
  ["material", "Material"],
  ["simple", "Simple"],
] as const;
const SAMPLES = ["nginx", "docker-compose.yml", "backup.sh", "access.log", "fullchain.pem"];

function close() {
  overlay.dialog = null;
}
</script>

<template>
  <Dialog title="Appearance" size="medium" @submit="close" @close="close">
    <section>
      <h3>Colours</h3>
      <div class="cards two" role="radiogroup" aria-label="Colours">
        <button
          v-for="[palette, label] in PALETTES"
          :key="palette"
          type="button"
          role="radio"
          class="card"
          :aria-checked="preferences.palette === palette"
          @click="preferences.palette = palette"
        >
          <span class="previews">
            <span
              v-for="mode in ['dark', 'light'] as const"
              :key="mode"
              class="preview"
              :style="look(schemeOf(palette, mode, preferences.flavour))"
            >
              <span class="bar" />
              <span class="line long" />
              <span class="line accent" />
              <span class="dots"><i class="ok" /><i class="late" /><i class="ko" /></span>
            </span>
          </span>
          <span class="name">{{ label }}</span>
        </button>
      </div>
    </section>

    <section>
      <h3>Mode</h3>
      <div class="chips" role="radiogroup" aria-label="Mode">
        <button
          v-for="[choice, label] in THEME_CHOICES"
          :key="choice"
          type="button"
          class="chip"
          :aria-pressed="preferences.theme === choice"
          @click="preferences.theme = choice"
        >
          {{ label }}
        </button>
      </div>
    </section>

    <section v-if="preferences.palette === 'catppuccin'">
      <h3>Dark flavour <span class="hint">· Latte when light</span></h3>
      <div class="cards three" role="radiogroup" aria-label="Dark flavour">
        <button
          v-for="[flavour, label] in FLAVOURS"
          :key="flavour"
          type="button"
          role="radio"
          class="card"
          :aria-checked="preferences.flavour === flavour"
          @click="
            preferences.flavour = flavour;
            if (theme === 'light' && preferences.theme !== 'system') preferences.theme = 'dark';
          "
        >
          <span class="previews">
            <span class="preview" :style="look(flavour)">
              <span class="bar" />
              <span class="line long" />
              <span class="line accent" />
              <span class="dots"><i class="ok" /><i class="late" /><i class="ko" /></span>
            </span>
          </span>
          <span class="name">{{ label }}</span>
        </button>
      </div>
    </section>

    <section>
      <h3>File icons</h3>
      <div class="chips" role="radiogroup" aria-label="File icons">
        <button
          v-for="[choice, label] in FILE_ICONS"
          :key="choice"
          type="button"
          class="chip"
          :aria-pressed="preferences.fileIcons === choice"
          @click="preferences.fileIcons = choice"
        >
          {{ label }}
        </button>
        <span class="samples" aria-hidden="true">
          <FileIcon
            v-for="(sample, index) in SAMPLES"
            :key="sample"
            :name="sample"
            :kind="index ? 'file' : 'folder'"
          />
        </span>
      </div>
    </section>

    <template #footer>
      <button type="submit" class="button primary" autofocus>Done</button>
    </template>
  </Dialog>
</template>

<style scoped>
section + section {
  margin-top: 16px;
}

h3 {
  margin-bottom: 8px;
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 600;
}

.hint {
  color: var(--text-faint);
  font-weight: 400;
}

.cards {
  display: grid;
  gap: 10px;
}

.two {
  grid-template-columns: repeat(2, 1fr);
}

.three {
  grid-template-columns: repeat(3, 1fr);
}

.card {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 8px;
  border: 1px solid var(--line);
  border-radius: var(--radius-large);
  text-align: left;
}

.card:hover {
  background: var(--hover);
}

.card[aria-checked="true"] {
  border-color: var(--accent);
  box-shadow: inset 0 0 0 1px var(--accent);
}

.name {
  padding: 0 2px;
}

.card[aria-checked="true"] .name {
  font-weight: 600;
}

.previews {
  display: flex;
  gap: 6px;
}

.preview {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 6px;
  height: 64px;
  padding: 22px 10px 0;
  overflow: hidden;
  border: 1px solid rgb(128 128 128 / 25%);
  border-radius: var(--radius);
  background: var(--terminal);
}

.bar {
  position: absolute;
  inset: 0 0 auto;
  height: 13px;
  background: var(--chrome);
}

.line {
  height: 5px;
  border-radius: 3px;
  background: var(--ink);
  opacity: 0.85;
}

.long {
  width: 75%;
}

.accent {
  width: 45%;
  background: var(--tint);
  opacity: 1;
}

.dots {
  display: flex;
  gap: 4px;
}

.dots i {
  width: 6px;
  height: 6px;
  border-radius: 50%;
}

.ok {
  background: var(--ok);
}

.late {
  background: var(--late);
}

.ko {
  background: var(--ko);
}

.chips {
  display: flex;
  align-items: center;
  gap: 6px;
}

.samples {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: 10px;
  color: var(--text-faint);
}

.samples svg {
  width: 14px;
  height: 14px;
}
</style>
