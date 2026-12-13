import { onBeforeUnmount, onMounted, watch } from "vue";

/**
 * Calls `refresh` now, whenever `source` changes, and then regularly for as
 * long as the component is there and the window visible.
 */
export function usePolling(source: () => unknown, refresh: () => void, interval: number) {
  const refreshVisible = () => {
    if (document.visibilityState === "visible") refresh();
  };
  let timer = 0;
  onMounted(() => {
    timer = window.setInterval(refreshVisible, interval);
    document.addEventListener("visibilitychange", refreshVisible);
  });
  onBeforeUnmount(() => {
    clearInterval(timer);
    document.removeEventListener("visibilitychange", refreshVisible);
  });
  watch(source, refreshVisible, { immediate: true });
}
