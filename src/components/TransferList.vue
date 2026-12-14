<script setup lang="ts">
import { computed } from "vue";
import { revealTransfer } from "../ipc";
import { describeTransfer, isActive, shareOf } from "../model/transfers";
import { dismiss, dismissOver, transferList } from "../state/transfers";
import Icon from "./Icon.vue";
import IconButton from "./IconButton.vue";

const over = computed(() => transferList.transfers.some((transfer) => !isActive(transfer)));
</script>

<template>
  <section v-if="transferList.transfers.length || transferList.error" aria-label="Copies">
    <div class="toolbar">
      <span>Copies</span>
      <button v-if="over" type="button" class="clear" @click="dismissOver">Clear</button>
    </div>
    <p v-if="transferList.error" class="error" role="alert">{{ transferList.error }}</p>
    <ul>
      <li v-for="transfer in transferList.transfers" :key="transfer.id">
        <div class="line">
          <Icon :name="transfer.direction" />
          <span class="truncate" :title="`${transfer.name}\n${transfer.alias}`">
            {{ transfer.name }}
          </span>
          <span class="alias truncate">{{ transfer.alias }}</span>
          <IconButton
            v-if="transfer.direction === 'download' && transfer.state.type === 'finished'"
            icon="folder"
            label="Show in folder"
            small
            @click="revealTransfer(transfer.id)"
          />
          <IconButton
            icon="close"
            :label="isActive(transfer) ? 'Cancel' : 'Dismiss'"
            small
            @click="dismiss(transfer)"
          />
        </div>
        <div v-if="isActive(transfer)" class="bar">
          <span :style="{ width: `${shareOf([transfer]) * 100}%` }" />
        </div>
        <p class="detail" :class="{ bad: transfer.state.type === 'failed' }">
          {{ describeTransfer(transfer) }}
        </p>
      </li>
    </ul>
  </section>
</template>

<style scoped>
section {
  display: flex;
  flex: none;
  flex-direction: column;
  max-height: 40%;
  margin-top: auto;
  padding-top: 4px;
  border-top: 1px solid var(--line);
}

.clear {
  padding: 2px 6px;
  border-radius: 4px;
}

.clear:hover {
  background: var(--selected);
  color: var(--text);
}

ul {
  padding: 0 8px 10px 14px;
  overflow-y: auto;
}

li + li {
  margin-top: 8px;
}

.line {
  display: flex;
  align-items: center;
  gap: 4px;
}

.line svg {
  width: 13px;
  height: 13px;
  color: var(--text-faint);
}

.alias {
  flex: 1 1 0;
  min-width: 40px;
  padding: 0 4px;
  color: var(--text-faint);
  font-size: 11.5px;
}

.bar {
  height: 4px;
  margin: 3px 6px 3px 0;
  overflow: hidden;
  border-radius: 2px;
  background: var(--line);
}

.bar span {
  display: block;
  height: 100%;
  background: var(--accent);
}

.detail {
  color: var(--text-faint);
  font-size: 11.5px;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
  user-select: text;
}

.error,
.detail.bad {
  color: var(--bad);
}

.error {
  padding: 0 14px 10px;
  overflow-wrap: anywhere;
}
</style>
