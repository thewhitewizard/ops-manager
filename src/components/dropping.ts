import { getCurrentWebview } from "@tauri-apps/api/webview";
import { onBeforeUnmount, onMounted, ref } from "vue";
import { covered } from "../state/interface";

/**
 * Receives files dragged from the desktop. `folderAt` tells which folder an
 * element stands for; the one under the pointer is returned.
 */
export function useDropping(
  folderAt: (element: Element) => string | undefined,
  drop: (folder: string, paths: string[]) => void,
) {
  const target = ref<string>();
  let gone = false;
  let stop: (() => void) | undefined;

  function locate({ x, y }: { x: number; y: number }) {
    if (covered.value) return undefined;
    // The system counts real pixels.
    const element = document.elementFromPoint(x / devicePixelRatio, y / devicePixelRatio);
    return element ? folderAt(element) : undefined;
  }

  onMounted(async () => {
    const unlisten = await getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") {
        target.value = undefined;
        return;
      }
      const folder = locate(payload.position);
      target.value = payload.type === "drop" ? undefined : folder;
      if (payload.type === "drop" && folder && payload.paths.length) drop(folder, payload.paths);
    });
    if (gone) unlisten();
    else stop = unlisten;
  });
  onBeforeUnmount(() => {
    gone = true;
    stop?.();
  });
  return target;
}
