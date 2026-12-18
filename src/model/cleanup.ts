import type { Cleaned, CleanupChoice, DockerUsage, Leftovers } from "../ipc";
import { formatSize } from "./disks";

/** Whether Docker stores something nothing uses, besides volumes. */
export function canCleanUp(docker?: DockerUsage): boolean {
  return !!docker && docker.images.unused + docker.buildCache.unused > 0;
}

/** Named images are never ticked in advance: some are kept on purpose. */
export function initialChoice({ unnamed, buildCache }: Leftovers): CleanupChoice {
  return { images: [], unnamed: unnamed.count > 0, buildCache: buildCache > 0 };
}

/** At most: layers shared by several images are counted for each of them. */
export function sizeOfChoice(leftovers: Leftovers, choice: CleanupChoice): number {
  const named = leftovers.images
    .filter(({ reference }) => choice.images.includes(reference))
    .reduce((sum, { size }) => sum + size, 0);
  return (
    named +
    (choice.unnamed ? leftovers.unnamed.size : 0) +
    (choice.buildCache ? leftovers.buildCache : 0)
  );
}

export function countImages(count: number): string {
  return count === 1 ? "1 image" : `${count} images`;
}

/** Such as "Delete 3 images and the build cache", or nothing without a choice. */
export function describeChoice({ unnamed }: Leftovers, choice: CleanupChoice): string {
  const images = choice.images.length + (choice.unnamed ? unnamed.count : 0);
  const parts = [images && countImages(images), choice.buildCache && "the build cache"];
  const what = parts.filter(Boolean).join(" and ");
  return what && `Delete ${what}`;
}

export interface CleanupReport {
  /** What was deleted and the space it took, in sentences. */
  done: string;
  /** What was not deleted, or may not have been. */
  problems: { what: string; why: string }[];
}

export function reportOf(cleaned: Cleaned[]): CleanupReport {
  const deleted = cleaned.filter(({ fate }) => fate.type === "deleted");
  const named = deleted.filter(({ item }) => item.type === "image").length;
  const parts = [
    named && countImages(named),
    deleted.some(({ item }) => item.type === "unnamed") && "the images without a name",
    deleted.some(({ item }) => item.type === "buildCache") && "the build cache",
  ].filter(Boolean);
  const last = parts.pop();
  const what = parts.length ? `${parts.join(", ")} and ${last}` : last;

  const figures = deleted.flatMap(({ fate }) =>
    fate.type === "deleted" && fate.freed !== null ? [fate.freed] : [],
  );
  const freed = formatSize(figures.reduce((sum, figure) => sum + figure, 0));
  const uncounted = named === 1 ? "the named image" : "the named images";
  const sentences = [
    what ? `Deleted ${what}.` : "Nothing was deleted.",
    figures.length &&
      `Docker says it freed ${freed}${named ? `, without counting ${uncounted}` : ""}.`,
    !figures.length && named && `Docker does not say how much space ${uncounted} took.`,
  ];
  return { done: sentences.filter(Boolean).join(" "), problems: cleaned.flatMap(problemOf) };
}

function problemOf({ item, fate }: Cleaned): CleanupReport["problems"] {
  const name = { unnamed: "Images without a name", buildCache: "Build cache" };
  const what = item.type === "image" ? item.reference : name[item.type];
  switch (fate.type) {
    case "deleted":
      return [];
    case "untagged":
      return [
        { what, why: "Only this name was removed: the image has others, so no space was freed." },
      ];
    case "refused":
      return [{ what, why: `Not deleted. Docker says: ${fate.reason}` }];
    case "unknown":
      return [{ what, why: "No answer: it may be deleted, or still being deleted on the host." }];
    case "skipped":
      return [{ what, why: "Not deleted: the clean-up stopped before." }];
  }
}
