import { reactive } from "vue";
import { listContainers, toCommandError, type Container } from "../ipc";
import { withRetry } from "../model/retry";

export interface ContainerList {
  containers: Container[];
  error: string;
  loaded: boolean;
  loading: boolean;
}

const lists = reactive(new Map<string, ContainerList>());

export function containersOf(alias: string): ContainerList {
  let list = lists.get(alias);
  if (!list) {
    lists.set(alias, { containers: [], error: "", loaded: false, loading: false });
    list = lists.get(alias)!;
  }
  return list;
}

export async function refreshContainers(alias: string) {
  const list = containersOf(alias);
  if (list.loading) return;
  list.loading = true;
  try {
    list.containers = await withRetry(() => listContainers(alias));
    list.error = "";
  } catch (error) {
    list.error = toCommandError(error).message;
  }
  list.loaded = true;
  list.loading = false;
}
