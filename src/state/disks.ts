import { reactive } from "vue";
import { dockerUsage, listDisks, toCommandError, type Disk, type DockerUsage } from "../ipc";

/** Measuring volumes makes the server work: not more often than this. */
const DOCKER_USAGE_MS = 15 * 60_000;

interface Storage {
  disks: Disk[];
  error: string;
  docker?: DockerUsage;
  /** When Docker was last asked. */
  measured: number;
}

const storages = reactive(new Map<string, Storage>());

export function storageOf(alias: string): Storage | undefined {
  return storages.get(alias);
}

/** Rereads the disks and, from time to time or when `forced`, Docker's share. */
export async function refreshStorage(alias: string, forced = false) {
  if (!storages.has(alias)) storages.set(alias, { disks: [], error: "", measured: 0 });
  const storage = storages.get(alias)!;
  if (forced || Date.now() - storage.measured > DOCKER_USAGE_MS) {
    storage.measured = Date.now();
    void dockerUsage(alias).then(
      (docker) => (storage.docker = docker),
      // The list of containers already tells why.
      () => {},
    );
  }
  try {
    storage.disks = await listDisks(alias);
    storage.error = "";
  } catch (error) {
    storage.error = toCommandError(error).message;
  }
}
