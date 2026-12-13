<script setup lang="ts">
import logo from "../../src-tauri/icons/icon.svg";
</script>

<template>
  <img :src="logo" alt="" width="20" height="20" draggable="false" data-tauri-drag-region />
</template>

<style scoped>
img {
  display: block;
  flex: none;
}
</style>
