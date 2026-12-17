<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import {
  findDatabases,
  saveDatabase,
  testDatabase,
  THIS_COMPUTER,
  toCommandError,
  type Database,
  type DatabaseCandidate,
  type DatabaseKind,
  type DatabasePassword,
  type DatabaseTls,
} from "../ipc";
import { DEFAULT_PORTS, KIND_NAMES } from "../model/databases";
import { disconnect, refreshDatabases, removeDatabase } from "../state/databases";
import { hostList } from "../state/hosts";
import { overlay } from "../state/interface";
import DatabaseLogo from "./DatabaseLogo.vue";
import DeleteButton from "./DeleteButton.vue";
import Dialog from "./Dialog.vue";
import FormField from "./FormField.vue";

const MAX_PORT = 65535;
/** As Docker allows them, and nothing a shell would read. */
const CONTAINER_NAME = /^[A-Za-z0-9][A-Za-z0-9_.-]*$/;

const props = defineProps<{ database: Database }>();
const { id, passwordSaved } = props.database;
const { target } = props.database;

const KINDS: DatabaseKind[] = ["postgres", "mongo"];

const form = reactive({
  kind: props.database.kind,
  name: props.database.name,
  via: props.database.via ?? THIS_COMPUTER,
  place: target.type,
  container: target.type === "container" ? target.name : "",
  address: target.type === "address" ? target.host : "localhost",
  port: String(target.port),
  user: props.database.user,
  database: props.database.database,
  authDatabase: props.database.authDatabase,
  password: "",
  savePassword: id === 0 || passwordSaved,
  tls: props.database.tls,
  writable: props.database.writable,
});
const error = ref("");
const tested = ref("");
const busy = ref(false);

const candidates = ref<DatabaseCandidate[] | null>(null);
const finding = ref(false);
const findError = ref("");

// A host gone from the SSH configuration stays visible, to be changed.
const aliases = computed(() => [
  ...new Set([
    ...hostList.hosts.map((host) => host.alias),
    ...(props.database.via ? [props.database.via] : []),
  ]),
]);
const local = computed(() => form.via === THIS_COMPUTER);
const mongo = computed(() => form.kind === "mongo");
/** The MongoDB driver connects to this computer, not to the name in a certificate. */
const canVerify = computed(() => !mongo.value || local.value);
const port = computed(() => (/^\d+$/.test(form.port.trim()) ? Number(form.port) : 0));
const complete = computed(
  () =>
    form.name.trim() &&
    (mongo.value || form.user.trim()) &&
    port.value > 0 &&
    port.value <= MAX_PORT &&
    (form.place === "container" && !local.value
      ? CONTAINER_NAME.test(form.container.trim())
      : form.address.trim()),
);
const addressHint = computed(() =>
  local.value
    ? "Reached from this computer."
    : `Seen from ${form.via}: localhost is ${form.via} itself.`,
);
const tlsHint = computed<Record<DatabaseTls, string>>(() => ({
  off: "SSH already encrypts what goes through a host.",
  required: mongo.value
    ? "Encrypted, whatever certificate the server shows."
    : "Encrypted, whatever certificate the server shows, as sslmode=require.",
  verified: mongo.value
    ? "Encrypted, with a certificate from a public authority, for this name."
    : "Encrypted, with a certificate this computer trusts for this name.",
}));

/** Another kind: its usual port, unless the user typed one. */
function chooseKind(kind: DatabaseKind) {
  if (form.kind === kind) return;
  if (port.value === DEFAULT_PORTS[form.kind]) form.port = String(DEFAULT_PORTS[kind]);
  form.kind = kind;
}

watch(canVerify, (can) => {
  if (!can && form.tls === "verified") form.tls = "required";
});

watch(local, (here) => {
  if (here) form.place = "address";
  candidates.value = null;
});
watch(
  () => form.via,
  () => {
    candidates.value = null;
    findError.value = "";
    if (local.value) return;
    // Databases on hosts are mostly in containers.
    if (id === 0) form.place = "container";
    if (form.place === "container") void find();
  },
);

/** Containers of the host that run Postgres. */
async function find() {
  if (local.value || finding.value) return;
  const alias = form.via;
  finding.value = true;
  findError.value = "";
  try {
    const found = await findDatabases(alias);
    if (form.via === alias) candidates.value = found;
  } catch (failure) {
    if (form.via === alias) findError.value = toCommandError(failure).message;
  }
  finding.value = false;
}

function choose(candidate: DatabaseCandidate) {
  const { container, kind, port: listening, user, database, authDatabase } = candidate;
  form.kind = kind;
  form.place = "container";
  form.container = container.name;
  form.port = String(listening);
  if (user) form.user = user;
  if (database) form.database = database;
  if (kind === "mongo") form.authDatabase = authDatabase ?? "";
  if (!form.name.trim()) form.name = container.project || container.name;
}

function draft(): Database {
  return {
    id,
    name: form.name.trim(),
    kind: form.kind,
    via: local.value ? null : form.via,
    target:
      form.place === "container" && !local.value
        ? { type: "container", name: form.container.trim(), port: port.value }
        : { type: "address", host: form.address.trim(), port: port.value },
    user: form.user.trim(),
    database: form.database.trim(),
    authDatabase: mongo.value ? form.authDatabase.trim() : "",
    tls: form.tls,
    writable: form.writable,
    passwordSaved,
  };
}

function password(): DatabasePassword {
  if (!form.savePassword) return { type: "forget" };
  if (form.password) return { type: "save", value: form.password };
  return passwordSaved ? { type: "keep" } : { type: "forget" };
}

function close() {
  overlay.dialog = null;
}

async function test() {
  if (!complete.value || busy.value) return;
  busy.value = true;
  error.value = "";
  tested.value = "";
  try {
    const server = await testDatabase(draft(), form.password || null);
    tested.value = `Connected to ${server}.`;
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}

async function save() {
  if (!complete.value || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await saveDatabase(draft(), password());
    // Its tree reads it again with the new settings.
    if (id) disconnect(id);
    await refreshDatabases();
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
  busy.value = false;
}

async function remove() {
  try {
    await removeDatabase(props.database);
    close();
  } catch (failure) {
    error.value = toCommandError(failure).message;
  }
}

if (!local.value && form.place === "container" && id === 0) void find();
</script>

<template>
  <Dialog
    :title="id ? 'Edit database' : 'New database'"
    size="medium"
    :error="error"
    @submit="save"
    @close="close"
  >
    <div class="kinds" role="group" aria-label="Server">
      <button
        v-for="kind in KINDS"
        :key="kind"
        type="button"
        class="chip kind"
        :aria-pressed="form.kind === kind"
        @click="chooseKind(kind)"
      >
        <DatabaseLogo :kind="kind" tinted />
        {{ KIND_NAMES[kind] }}
      </button>
    </div>
    <FormField label="Name">
      <input
        v-model="form.name"
        class="field"
        aria-label="Name"
        autofocus
        placeholder="Bookshop production"
        autocomplete="off"
      />
    </FormField>
    <FormField
      label="Through"
      :hint="
        local
          ? 'Connects from this computer.'
          : mongo
            ? 'Goes through the SSH connection of this host, by a port of this computer that only answers it, open while connected.'
            : 'Goes through the SSH connection of this host: nothing listens on this computer.'
      "
    >
      <select v-model="form.via" class="field" aria-label="Through">
        <option :value="THIS_COMPUTER">This computer</option>
        <option v-for="alias in aliases" :key="alias" :value="alias">{{ alias }}</option>
      </select>
    </FormField>

    <div v-if="!local" class="places" role="group" aria-label="Server">
      <button
        type="button"
        class="chip"
        :aria-pressed="form.place === 'container'"
        @click="((form.place = 'container'), candidates === null && find())"
      >
        A container
      </button>
      <button
        type="button"
        class="chip"
        :aria-pressed="form.place === 'address'"
        @click="form.place = 'address'"
      >
        An address
      </button>
    </div>

    <template v-if="form.place === 'container' && !local">
      <div class="found">
        <p v-if="finding" class="note">Looking for database containers on {{ form.via }}…</p>
        <p v-else-if="findError" class="note bad">
          {{ findError }}
          <button type="button" class="link" @click="find">Try again</button>
        </p>
        <p v-else-if="candidates?.length === 0" class="note">
          No Postgres or MongoDB container on {{ form.via }}. Type the name of the container below.
        </p>
        <ul v-else-if="candidates" aria-label="Database containers">
          <li v-for="candidate in candidates" :key="candidate.container.id">
            <button
              type="button"
              class="candidate"
              :aria-pressed="form.container === candidate.container.name"
              :disabled="candidate.container.state !== 'running'"
              @click="choose(candidate)"
            >
              <span class="light" :class="{ good: candidate.container.state === 'running' }" />
              <DatabaseLogo :kind="candidate.kind" tinted />
              <span class="truncate">{{ candidate.container.name }}</span>
              <span class="detail truncate">{{
                candidate.container.state === "running"
                  ? candidate.container.image
                  : candidate.container.status
              }}</span>
            </button>
          </li>
        </ul>
      </div>
      <div class="row">
        <FormField
          label="Container"
          hint="Found by name: Compose keeps it when it creates the container again."
        >
          <input
            v-model="form.container"
            class="field"
            aria-label="Container"
            :placeholder="mongo ? 'shop-mongo-1' : 'shop-db-1'"
            spellcheck="false"
            autocomplete="off"
          />
        </FormField>
        <FormField label="Port">
          <input
            v-model="form.port"
            class="field"
            aria-label="Port"
            inputmode="numeric"
            maxlength="5"
            autocomplete="off"
          />
        </FormField>
      </div>
    </template>
    <div v-else class="row">
      <FormField label="Address" :hint="addressHint">
        <input
          v-model="form.address"
          class="field"
          aria-label="Address"
          placeholder="localhost"
          spellcheck="false"
          autocomplete="off"
        />
      </FormField>
      <FormField label="Port">
        <input
          v-model="form.port"
          class="field"
          aria-label="Port"
          inputmode="numeric"
          maxlength="5"
          autocomplete="off"
        />
      </FormField>
    </div>

    <div class="row even">
      <FormField label="User">
        <input
          v-model="form.user"
          class="field"
          aria-label="User"
          :placeholder="mongo ? 'None, if it asks for no login' : 'postgres'"
          spellcheck="false"
          autocomplete="off"
        />
      </FormField>
      <FormField label="Database">
        <input
          v-model="form.database"
          class="field"
          aria-label="Database"
          :placeholder="mongo ? 'test' : form.user.trim() || 'The name of the user'"
          spellcheck="false"
          autocomplete="off"
        />
      </FormField>
    </div>
    <FormField
      v-if="mongo && form.user.trim()"
      label="User defined in"
      hint="The database where the user was created: admin with the official image."
    >
      <input
        v-model="form.authDatabase"
        class="field"
        aria-label="User defined in"
        placeholder="admin"
        spellcheck="false"
        autocomplete="off"
      />
    </FormField>
    <FormField label="Password">
      <input
        v-model="form.password"
        class="field"
        type="password"
        aria-label="Password"
        :placeholder="passwordSaved && form.savePassword ? 'Saved: leave empty to keep it' : ''"
        autocomplete="new-password"
      />
    </FormField>
    <label class="check">
      <input v-model="form.savePassword" type="checkbox" />
      Keep it in the keychain of the system, not asked again
    </label>

    <FormField label="Encryption" :hint="tlsHint[form.tls]">
      <select v-model="form.tls" class="field" aria-label="Encryption">
        <option value="off">None</option>
        <option value="required">Required</option>
        <option value="verified" :disabled="!canVerify">
          Required, with a trusted certificate{{ canVerify ? "" : " (not through a host)" }}
        </option>
      </select>
    </FormField>
    <label class="check">
      <input v-model="form.writable" type="checkbox" />
      Allow statements to change data
    </label>
    <p class="hint">
      {{
        form.writable
          ? "Statements run as they are. Be careful on production databases."
          : mongo
            ? "Read only: methods that write, such as insertOne or $out, are refused before being sent."
            : "Read only: every transaction refuses to write, unless a statement asks otherwise."
      }}
    </p>
    <p v-if="tested" class="tested" role="status">{{ tested }}</p>

    <template #footer>
      <DeleteButton v-if="id" @delete="remove" />
      <button type="button" class="button" :disabled="!complete || busy" @click="test">Test</button>
      <button type="button" class="button" @click="close">Cancel</button>
      <button type="submit" class="button primary" :disabled="!complete || busy">
        {{ id ? "Save" : "Add database" }}
      </button>
    </template>
  </Dialog>
</template>

<style scoped>
.kinds {
  display: flex;
  gap: 6px;
  margin-bottom: 14px;
}

.chip.kind {
  display: flex;
  align-items: center;
  gap: 7px;
}

.places {
  display: flex;
  gap: 6px;
  margin-top: 14px;
}

.found {
  margin-top: 10px;
}

.found ul {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 140px;
  overflow-y: auto;
}

.candidate {
  display: flex;
  align-items: center;
  gap: 8px;
  width: 100%;
  height: 28px;
  padding: 0 8px;
  border: 1px solid transparent;
  border-radius: var(--radius);
  text-align: left;
}

.candidate:hover:not(:disabled) {
  background: var(--hover);
}

.candidate[aria-pressed="true"] {
  border-color: var(--line-strong);
  background: var(--selected);
}

.candidate:disabled {
  opacity: 0.55;
}

.detail {
  margin-left: auto;
  padding-left: 12px;
  color: var(--text-faint);
  font-size: 12px;
}

.row {
  display: grid;
  grid-template-columns: 1fr 96px;
  gap: 10px;
  margin-top: 14px;
}

.row.even {
  grid-template-columns: 1fr 1fr;
}

.row .form-field + .form-field {
  margin-top: 0;
}

.row + .form-field,
.places + .row,
.found + .row {
  margin-top: 14px;
}

.check {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
}

.check + .form-field {
  margin-top: 14px;
}

.check input {
  accent-color: var(--accent);
}

.hint,
.note {
  margin-top: 6px;
  color: var(--text-faint);
  font-size: 12px;
}

.note {
  margin: 0;
  padding: 4px 0;
  color: var(--text-muted);
}

.bad {
  color: var(--bad);
}

.tested {
  margin-top: 12px;
  color: var(--good);
}

.link {
  color: var(--text);
  text-decoration: underline;
  text-underline-offset: 2px;
}
</style>
