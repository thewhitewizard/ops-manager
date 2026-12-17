<script setup lang="ts">
const STAR = "M8 2.2l1.8 3.7 4 .6-2.9 2.8.7 4L8 11.4l-3.6 1.9.7-4-2.9-2.8 4-.6z";

const SHAPES = {
  assistant: "M2.5 3h11v8H8l-3 2.5V11H2.5zM5.5 6h5M5.5 8.2h3",
  bookmark: "M4 2.5h8v11l-4-3-4 3z",
  braces:
    "M6 2.5c-1.3 0-2 .6-2 1.9v1.8c0 .9-.5 1.5-1.5 1.8 1 .3 1.5.9 1.5 1.8v1.8c0 1.3.7 1.9 2 1.9M10 2.5c1.3 0 2 .6 2 1.9v1.8c0 .9.5 1.5 1.5 1.8-1 .3-1.5.9-1.5 1.8v1.8c0 1.3-.7 1.9-2 1.9",
  broadcast: "M2.5 8h3.5M6 8l3-4.5h4.5M6 8h7.5M6 8l3 4.5h4.5",
  claude: "M8 2.5v11M3.2 5.2l9.6 5.6M12.8 5.2l-9.6 5.6",
  clock: "M8 13.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11zM8 4.8V8l2.2 1.6",
  close: "M4.5 4.5l7 7M11.5 4.5l-7 7",
  containers: "M2.5 5.5L8 2.5l5.5 3v5L8 13.5l-5.5-3zM2.5 5.5L8 8.5l5.5-3M8 8.5v5",
  copy: "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3",
  database:
    "M3 4.2C3 3.3 5.2 2.5 8 2.5s5 .8 5 1.7v7.6c0 .9-2.2 1.7-5 1.7s-5-.8-5-1.7zM3 4.2c0 .9 2.2 1.7 5 1.7s5-.8 5-1.7M3 8c0 .9 2.2 1.7 5 1.7s5-.8 5-1.7",
  function: "M10.5 2.5H9.6A1.6 1.6 0 0 0 8 4.1v8.3a1.6 1.6 0 0 1-1.6 1.6H5.5M5.5 7h5",
  down: "M4 6.5l4 4 4-4",
  edit: "M3 13l.6-2.7 7.4-7.4 2.1 2.1-7.4 7.4z",
  file: "M4 2.5h5l3 3v8H4zM9 2.5v3h3",
  download: "M8 2.5v7.5M4.8 7L8 10.2 11.2 7M3 13.5h10",
  external: "M9.5 2.5h4v4M13.5 2.5l-6 6M11.5 9.5v4h-9v-9h4",
  folder: "M2.5 4h4l1.5 1.5h5.5v7h-11z",
  key: "M10 9.5a3 3 0 1 0-2.8-2L2.5 12.2v1.3h2v-1.2h1.2v-1.2h1.2l1.2-1.2a3 3 0 0 0 1.9-.4zM10.7 5.3h.01",
  sequence: "M6 2.5l-1.5 11M11.5 2.5l-1.5 11M2.5 6h11M2 10h11",
  follow: "M8 10.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5zM8 2v2M8 12v2M2 8h2M12 8h2",
  logs: "M3 4h10M3 8h10M3 12h6",
  more: "M3.5 8h.01M8 8h.01M12.5 8h.01",
  panel: "M2.5 3.5h11v9h-11zM9.5 3.5v9",
  play: "M5 3.5l7.5 4.5L5 12.5z",
  pulse: "M1.5 8.5h3l1.6-4 3.3 7.5 1.6-3.5h3.5",
  plus: "M8 3.5v9M3.5 8h9",
  refresh: "M13 8a5 5 0 1 1-1.6-3.7M13 2.5v2.8h-2.8",
  right: "M6.5 4l4 4-4 4",
  search: "M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.3 10.3l3.2 3.2",
  session: "M2.5 3.5h11v9h-11zM2.5 10.5h11M5 10.5v2",
  shell: "M3.5 4.5L7 8l-3.5 3.5M8.5 11.5h4",
  sidebar: "M2.5 3.5h11v9h-11zM6.5 3.5v9",
  splitDown: "M2.5 3h11v10h-11zM2.5 8h11",
  splitRight: "M2.5 3h11v10h-11zM8 3v10",
  stop: "M4.5 4.5h7v7h-7z",
  table: "M2.5 3.5h11v9h-11zM2.5 6.5h11M2.5 9.5h11M6.5 6.5v6",
  star: STAR,
  starred: STAR,
  sun: "M8 5.2a2.8 2.8 0 1 0 0 5.6 2.8 2.8 0 0 0 0-5.6zM8 1.5v1.3M8 13.2v1.3M1.5 8h1.3M13.2 8h1.3M3.4 3.4l.9.9M11.7 11.7l.9.9M12.6 3.4l-.9.9M4.3 11.7l-.9.9",
  moon: "M13.3 9.6A5.6 5.6 0 0 1 6.4 2.7a5.6 5.6 0 1 0 6.9 6.9z",
  tunnel: "M1.5 13h13M2.5 13V8a5.5 5.5 0 0 1 11 0v5M5.75 13V8.5a2.25 2.25 0 0 1 4.5 0V13",
  upload: "M8 10V2.5M4.8 5.5L8 2.3l3.2 3.2M3 13.5h10",
  view: "M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8zM8 9.8a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6z",
  up: "M4 9.5l4-4 4 4",
} as const;

defineProps<{ name: keyof typeof SHAPES }>();
</script>

<template>
  <svg
    viewBox="0 0 16 16"
    width="16"
    height="16"
    aria-hidden="true"
    :class="{ filled: name === 'starred' }"
  >
    <path :d="SHAPES[name]" />
  </svg>
</template>

<style scoped>
svg {
  display: block;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.25;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.filled {
  fill: currentColor;
}
</style>
