<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { TAB_COLOURS } from "../model/colours";
import { overlay, type MenuColours, type MenuItem } from "../state/interface";

const MARGIN = 8;

const props = defineProps<{
  x: number;
  y: number;
  items: MenuItem[];
  colours?: MenuColours;
}>();
const menu = ref<HTMLElement>();
const place = ref({ left: props.x, top: props.y });
const previousFocus = document.activeElement as HTMLElement | null;

onMounted(() => {
  const { width, height } = menu.value!.getBoundingClientRect();
  place.value = {
    left: Math.min(props.x, window.innerWidth - width - MARGIN),
    top: Math.min(props.y, window.innerHeight - height - MARGIN),
  };
  menu.value!.focus();
  window.addEventListener("blur", close);
});
onBeforeUnmount(() => window.removeEventListener("blur", close));

function close() {
  overlay.menu = null;
}

function dismiss() {
  close();
  previousFocus?.focus();
}

function choose(item: MenuItem) {
  close();
  item.action();
}

function pick(colour: string) {
  close();
  props.colours!.choose(colour);
}

function move(step: number) {
  const buttons = [...menu.value!.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
  const from = index < 0 && step < 0 ? 0 : index;
  buttons[(from + step + buttons.length) % buttons.length]?.focus();
}
</script>

<template>
  <div class="backdrop" @pointerdown.self="dismiss" @contextmenu.self.prevent="dismiss">
    <div
      ref="menu"
      class="menu"
      role="menu"
      tabindex="-1"
      :style="{ left: `${place.left}px`, top: `${place.top}px` }"
      @keydown.esc.prevent.stop="dismiss"
      @keydown.up.prevent="move(-1)"
      @keydown.down.prevent="move(1)"
    >
      <div v-if="colours" class="colours">
        <button
          v-for="{ name, value } in TAB_COLOURS"
          :key="value"
          type="button"
          role="menuitemradio"
          class="colour"
          :class="{ current: value === colours.current }"
          :aria-checked="value === colours.current"
          :aria-label="name"
          :title="name"
          :style="{ background: value }"
          @click="pick(value)"
        />
      </div>
      <button
        v-for="item in items"
        :key="item.label"
        type="button"
        role="menuitem"
        :class="{ separated: item.separated || (colours && item === items[0]) }"
        :disabled="!!item.disabled"
        :title="item.disabled"
        @click="choose(item)"
      >
        <span v-if="item.light" class="light" :class="item.light" />
        {{ item.label }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.backdrop {
  position: fixed;
  z-index: 20;
  inset: 0;
}

.menu {
  position: absolute;
  width: max-content;
  min-width: 190px;
  max-width: calc(100vw - 16px);
  padding: 5px;
  border: 1px solid var(--line-strong);
  border-radius: 9px;
  outline: none;
  background: var(--surface-overlay);
  box-shadow: var(--shadow-overlay);
}

.colours {
  display: grid;
  grid-template-columns: repeat(4, 32px);
  gap: 8px;
  justify-content: center;
  padding: 8px 5px 6px;
}

.colours .colour {
  width: 32px;
  height: 32px;
  padding: 0;
  border-radius: 5px;
}

.colours .colour:hover,
.colours .colour:focus-visible {
  outline: 2px solid var(--ring);
  outline-offset: 1px;
}

.colours .colour.current {
  outline: 2px solid var(--text);
  outline-offset: 2px;
}

button {
  display: block;
  width: 100%;
  padding: 5px 10px;
  border-radius: 5px;
  text-align: left;
}

.light {
  display: inline-block;
  margin-right: 8px;
  vertical-align: 1px;
}

.separated {
  position: relative;
  margin-top: 11px;
}

.separated::before {
  position: absolute;
  top: -6px;
  right: 5px;
  left: 5px;
  height: 1px;
  background: var(--line);
  content: "";
}

button:disabled {
  color: var(--text-faint);
  opacity: 0.7;
}

button:not(.colour, :disabled):hover,
button:not(.colour):focus-visible {
  outline: none;
  background: var(--selected);
}
</style>
