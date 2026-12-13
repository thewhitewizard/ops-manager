<script setup lang="ts">
import { computed } from "vue";
import { readReply } from "../model/assistant";

const props = defineProps<{ text: string }>();

const TAGS = { text: "span", strong: "strong", code: "code" } as const;

const blocks = computed(() => readReply(props.text).blocks);
</script>

<template>
  <div v-if="blocks.length" class="reply">
    <template v-for="(block, index) in blocks" :key="index">
      <pre v-if="block.type === 'code'">{{ block.text }}</pre>
      <p v-else :class="block.type">
        <component :is="TAGS[span.type]" v-for="(span, at) in block.spans" :key="at">{{
          span.text
        }}</component>
      </p>
    </template>
  </div>
</template>

<style scoped>
.reply {
  line-height: 1.5;
}

p {
  white-space: pre-wrap;
}

.reply > :not(:first-child) {
  margin-top: 8px;
}

.item {
  position: relative;
  padding-left: 14px;
}

.reply > .item + .item {
  margin-top: 3px;
}

.item::before {
  content: "–";
  position: absolute;
  left: 0;
  color: var(--text-faint);
}

strong {
  font-weight: 600;
}

code,
pre {
  font: 12px / 1.5 var(--font-mono);
}

code {
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--selected);
}

pre {
  margin: 0;
  padding: 8px 10px;
  border-radius: var(--radius);
  background: var(--surface-terminal);
  white-space: pre-wrap;
}
</style>
