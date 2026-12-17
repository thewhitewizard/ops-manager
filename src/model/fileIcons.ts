import data from "./file-icons.json";

const NAMES: Record<string, string> = data.names;
const EXTENSIONS: Record<string, string> = data.extensions;
const FOLDERS: Record<string, string> = data.folders;
const LIGHT = new Set(data.light);

/** Logs turned over by logrotate, as `syslog.1` or `access.log.2.gz`. */
const ROTATED = /\.log\.\d+$|^(syslog|messages|kern\.log)\.\d+$/;

/**
 * The Material icon of a file or folder, as `src/assets/file-icons` names it:
 * its exact name first, case aside, then its longest known extension.
 */
export function fileIconOf(
  name: string,
  kind: "file" | "folder",
  options: { open?: boolean; light?: boolean } = {},
): string {
  const lower = name.toLowerCase();
  let icon: string;
  if (kind === "folder") {
    icon = (FOLDERS[lower] ?? "folder") + (options.open ? "-open" : "");
  } else {
    icon = NAMES[lower] ?? extensionIcon(lower) ?? "file";
  }
  const base = icon.replace(/-open$/, "");
  return options.light && LIGHT.has(base) ? `${icon}_light` : icon;
}

function extensionIcon(name: string): string | undefined {
  if (ROTATED.test(name)) return "log";
  if (name.startsWith("dockerfile") || name.endsWith(".dockerfile")) return "docker";
  if (/^(docker-)?compose[.-].*\.ya?ml$/.test(name)) return "docker";
  const parts = name.split(".");
  for (let start = 1; start < parts.length; start++) {
    const icon = EXTENSIONS[parts.slice(start).join(".")];
    if (icon) return icon;
  }
  return undefined;
}

const URLS = import.meta.glob<string>("../assets/file-icons/*.svg", {
  eager: true,
  query: "?url",
  import: "default",
});

export function fileIconUrl(icon: string): string {
  return (
    URLS[`../assets/file-icons/${icon}.svg`] ??
    URLS[`../assets/file-icons/${icon.replace(/_light$/, "")}.svg`]!
  );
}
