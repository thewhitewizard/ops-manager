import { reactive } from "vue";
import { toCommandError } from "../ipc";
import { withRetry } from "../model/retry";

/** Something read on a host and shown while it is read again. */
export interface Remote<T> {
  value: T;
  error: string;
  loaded: boolean;
  loading: boolean;
}

/** Keeps what `load` last returned for each host. */
export function remoteState<T>(initial: () => T, load: (alias: string) => Promise<T>) {
  const states = new Map<string, Remote<T>>();

  function of(alias: string): Remote<T> {
    let state = states.get(alias);
    if (!state) {
      const fresh: Remote<T> = { value: initial(), error: "", loaded: false, loading: false };
      state = reactive(fresh) as Remote<T>;
      states.set(alias, state);
    }
    return state;
  }

  const pending = new Map<string, Promise<void>>();

  /** Waits for the refresh under way, if there is one. */
  function refresh(alias: string): Promise<void> {
    let refreshing = pending.get(alias);
    if (!refreshing) {
      refreshing = read(alias).finally(() => pending.delete(alias));
      pending.set(alias, refreshing);
    }
    return refreshing;
  }

  async function read(alias: string) {
    const state = of(alias);
    state.loading = true;
    try {
      state.value = await withRetry(() => load(alias));
      state.error = "";
    } catch (error) {
      state.error = toCommandError(error).message;
    }
    state.loaded = true;
    state.loading = false;
  }

  return { of, refresh };
}
