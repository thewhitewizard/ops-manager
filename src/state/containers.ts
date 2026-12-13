import { reactive } from "vue";
import {
  controlContainers,
  listContainers,
  toCommandError,
  type Container,
  type ContainerAction,
} from "../ipc";
import { remoteState } from "./remote";

export const { of: containersOf, refresh: refreshContainers } = remoteState<Container[]>(
  () => [],
  listContainers,
);

const PROGRESS: Record<ContainerAction, string> = {
  start: "Starting…",
  stop: "Stopping…",
  restart: "Restarting…",
};

/** What is being done to containers, by identifier. */
const progress = reactive(new Map<string, string>());

export function progressOf(container: Container): string | undefined {
  return progress.get(container.id);
}

/** Resolves to what went wrong, or to an empty text. */
export async function control(
  alias: string,
  action: ContainerAction,
  containers: Container[],
): Promise<string> {
  const ids = containers.map(({ id }) => id);
  for (const id of ids) progress.set(id, PROGRESS[action]);
  let failure = "";
  try {
    await controlContainers(alias, action, ids);
  } catch (error) {
    failure = toCommandError(error).message;
  }
  // The first one may have been under way since before the end.
  await refreshContainers(alias);
  await refreshContainers(alias);
  for (const id of ids) progress.delete(id);
  return failure;
}
