<script setup lang="ts">
import { shortcutLabel } from "../shortcuts";
import { hostList } from "../state/hosts";
</script>

<template>
  <div class="welcome">
    <template v-if="hostList.hosts.length">
      <p>Double-click a host to open a shell.</p>
      <dl>
        <dt>Connect to a host</dt>
        <dd>{{ shortcutLabel("P") }}</dd>
        <dt>New shell on the same host</dt>
        <dd>{{ shortcutLabel("T") }}</dd>
        <dt>Split right, split down</dt>
        <dd>{{ shortcutLabel("D") }}, {{ shortcutLabel("E") }}</dd>
        <dt>Run a saved command</dt>
        <dd>{{ shortcutLabel("K") }}</dd>
        <dt>Find in terminal</dt>
        <dd>{{ shortcutLabel("F") }}</dd>
      </dl>
    </template>
    <template v-else-if="hostList.loaded">
      <p>
        No hosts yet. Add one to <code>~/.ssh/config</code> and it will show up next to this
        computer.
      </p>
      <pre>
Host my-server
  HostName 203.0.113.10
  User deploy</pre>
    </template>
  </div>
</template>

<style scoped>
.welcome {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 20px;
  height: 100%;
  padding: 24px;
  color: var(--text-muted);
  text-align: center;
}

dl {
  display: grid;
  grid-template-columns: auto auto;
  gap: 8px 32px;
  margin: 0;
  text-align: left;
}

dd {
  margin: 0;
  color: var(--text-faint);
}

code,
pre {
  color: var(--text);
  font-family: var(--font-mono);
  font-size: 12px;
}

pre {
  margin: 0;
  padding: 14px 18px;
  border-radius: var(--radius);
  background: var(--surface-chrome);
  line-height: 1.6;
  text-align: left;
  user-select: text;
}
</style>
