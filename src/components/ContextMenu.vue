<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { overlay, type MenuItem } from "../state/interface";

const MARGIN = 8;

const props = defineProps<{ x: number; y: number; items: MenuItem[] }>();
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

function move(step: number) {
  const buttons = [...menu.value!.querySelectorAll("button")];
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
      <button
        v-for="item in items"
        :key="item.label"
        type="button"
        role="menuitem"
        @click="choose(item)"
      >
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
  min-width: 190px;
  padding: 5px;
  border: 1px solid var(--line-strong);
  border-radius: 9px;
  outline: none;
  background: var(--surface-overlay);
  box-shadow: var(--shadow-overlay);
}

button {
  display: block;
  width: 100%;
  padding: 5px 10px;
  border-radius: 5px;
  text-align: left;
}

button:hover,
button:focus-visible {
  outline: none;
  background: var(--selected);
}
</style>
