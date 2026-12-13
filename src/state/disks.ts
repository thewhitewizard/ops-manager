import { reactive } from "vue";
import { dockerUsage, listDisks, toCommandError, type Disk, type DockerUsage } from "../ipc";
import { withRetry } from "../model/retry";

const MINUTE = 60_000;
const DISKS_MS = MINUTE;
/** Measuring volumes makes the server work: not more often than this. */
const DOCKER_MS = 15 * MINUTE;

interface Storage {
  disks: Disk[];
  error: string;
  docker?: DockerUsage;
  /** When each part is to be read again. */
  disksDue: number;
  dockerDue: number;
}

const storages = reactive(new Map<string, Storage>());

export function storageOf(alias: string): Storage | undefined {
  return storages.get(alias);
}

/** Rereads what is out of date, or everything when `forced`. */
export function refreshStorage(alias: string, forced = false) {
  if (!storages.has(alias)) {
    storages.set(alias, { disks: [], error: "", disksDue: 0, dockerDue: 0 });
  }
  const storage = storages.get(alias)!;
  const now = Date.now();
  if (forced || now >= storage.disksDue) void readDisks(alias, storage);
  if (forced || now >= storage.dockerDue) void readDocker(alias, storage);
}

async function readDisks(alias: string, storage: Storage) {
  // Not again until this is over.
  storage.disksDue = Infinity;
  try {
    storage.disks = await withRetry(() => listDisks(alias));
    storage.error = "";
    storage.disksDue = Date.now() + DISKS_MS;
  } catch (error) {
    storage.error = toCommandError(error).message;
    storage.disksDue = 0;
  }
}

async function readDocker(alias: string, storage: Storage) {
  storage.dockerDue = Infinity;
  try {
    storage.docker = await withRetry(() => dockerUsage(alias));
    storage.dockerDue = Date.now() + DOCKER_MS;
  } catch {
    // The list of containers already tells why.
    storage.dockerDue = Date.now() + MINUTE;
  }
}
