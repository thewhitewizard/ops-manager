import { listContainers, type Container } from "../ipc";
import { remoteState } from "./remote";

export const { of: containersOf, refresh: refreshContainers } = remoteState<Container[]>(
  () => [],
  listContainers,
);
