// Takes the file icons Ops Manager shows from Material Icon Theme (MIT).
//
//   npm pack material-icon-theme && tar xzf material-icon-theme-*.tgz
//   node scripts/file-icons.mjs path/to/package
//
// Copies the chosen icons into src/assets/file-icons/ and writes the names,
// extensions and folders that lead to them in src/model/file-icons.json.
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [source] = process.argv.slice(2);
if (!source) throw new Error("Give the folder of the material-icon-theme package.");
const manifest = JSON.parse(readFileSync(join(source, "dist/material-icons.json"), "utf8"));
const { version } = JSON.parse(readFileSync(join(source, "package.json"), "utf8"));

/** What a server holds, and what is written for one. */
const FILES = `
  file document readme license changelog todo markdown yaml json toml xml settings tune log lock key
  certificate console powershell docker nginx caddy systemd kubernetes helm terraform opentofu hcl
  vagrant salt puppet jinja makefile git github-actions-workflow gitlab jenkins editorconfig hosts
  database table zip image svg pdf video audio font exe dll lib http url email diff
  nodejs npm pnpm yarn bun deno javascript typescript typescript-def react react_ts vue svelte html
  css sass less tailwindcss vite webpack eslint prettier tsconfig jsconfig babel
  python python-misc poetry uv ruff go go-mod rust java jar kotlin gradle maven c cpp h hpp csharp php
  ruby gemfile perl lua swift dart elixir erlang haskell scala zig r graphql proto prisma vim assembly
  webassembly wrangler vercel netlify heroku azure gcp firebase pm2-ecosystem werf tilt taskfile just
  nix cmake meson bazel tauri claude renovate dependabot husky pre-commit shellcheck vitest jest
  playwright cypress test-js test-ts test-jsx mermaid drawio jupyter tex word powerpoint subtitles
`;

const FOLDERS = `
  folder folder-src folder-docs folder-config folder-scripts folder-log folder-home folder-nginx
  folder-docker folder-lib folder-node folder-git folder-github folder-gitlab folder-backup
  folder-secure folder-temp folder-public folder-database folder-dist folder-test folder-images
  folder-components folder-api folder-utils folder-kubernetes folder-terraform folder-helm folder-ci
  folder-vscode folder-environment folder-private folder-archive folder-download folder-app
  folder-server folder-client folder-views folder-routes folder-packages folder-include folder-target
  folder-other folder-tools folder-ansible folder-keys folder-resource folder-font folder-audio
  folder-video folder-mail folder-claude folder-linux folder-container folder-dump folder-upload
  folder-trash folder-tasks folder-job folder-messages folder-migrations folder-python folder-go
  folder-rust folder-powershell folder-json folder-markdown folder-cluster folder-vm folder-windows
  folder-macos folder-desktop folder-project folder-root folder-shared folder-plugin folder-template
  folder-coverage folder-examples folder-rules folder-policy folder-src-tauri
`;

/** What a server holds that the theme, made for code, does not name. */
const OPS_NAMES = {
  authorized_keys: "key",
  known_hosts: "key",
  id_rsa: "key",
  id_ecdsa: "key",
  id_ed25519: "key",
  sshd_config: "settings",
  ssh_config: "settings",
  crontab: "settings",
  fstab: "settings",
  sudoers: "lock",
  syslog: "log",
  messages: "log",
  ".bashrc": "console",
  ".bash_profile": "console",
  ".bash_aliases": "console",
  ".bash_logout": "console",
  ".profile": "console",
  ".zshrc": "console",
  ".env": "tune",
};
const OPS_FOLDERS = {
  ".ssh": "folder-keys",
  letsencrypt: "folder-secure",
  systemd: "folder-config",
  "conf.d": "folder-config",
  "sites-available": "folder-config",
  "sites-enabled": "folder-config",
  "init.d": "folder-scripts",
  "cron.d": "folder-tasks",
};
const OPS_EXTENSIONS = {
  service: "systemd",
  timer: "systemd",
  socket: "systemd",
  mount: "systemd",
  target: "systemd",
  path: "systemd",
};

const words = (list) => list.trim().split(/\s+/);
const wanted = new Set([...words(FILES), ...words(FOLDERS)]);
const icons = join(source, "icons");
const missing = [...wanted].filter((icon) => !existsSync(join(icons, `${icon}.svg`)));
for (const icon of missing) wanted.delete(icon);
if (missing.length) console.warn(`Not in this release: ${missing.join(" ")}`);

/** Words kept out of the repository, one a line, if .local/left-out.txt lists any. */
const LEFT_OUT = existsSync(".local/left-out.txt")
  ? readFileSync(".local/left-out.txt", "utf8").split(/\s+/).filter(Boolean)
  : [];

const keep = (mapping) =>
  Object.fromEntries(
    Object.entries(mapping)
      .filter(([name, icon]) => wanted.has(icon) && !LEFT_OUT.some((word) => name.includes(word)))
      .sort(([a], [b]) => a.localeCompare(b)),
  );

const data = {
  source: `material-icon-theme ${version}`,
  names: keep({ ...manifest.fileNames, ...OPS_NAMES }),
  extensions: keep({ ...manifest.fileExtensions, ...OPS_EXTENSIONS }),
  folders: keep({ ...manifest.folderNames, ...OPS_FOLDERS }),
  /** Icons drawn again for a light background. */
  light: [...wanted].filter((icon) => existsSync(join(icons, `${icon}_light.svg`))).sort(),
};

const target = "src/assets/file-icons";
rmSync(target, { recursive: true, force: true });
mkdirSync(target, { recursive: true });
let count = 0;
for (const icon of wanted) {
  const variants = [icon, `${icon}_light`];
  if (icon.startsWith("folder")) variants.push(`${icon}-open`);
  for (const name of variants) {
    if (!existsSync(join(icons, `${name}.svg`))) continue;
    copyFileSync(join(icons, `${name}.svg`), join(target, `${name}.svg`));
    count++;
  }
}
copyFileSync(join(source, "LICENSE"), join(target, "LICENSE"));
writeFileSync("src/model/file-icons.json", `${JSON.stringify(data, null, 2)}\n`);
console.log(
  `${count} icons; ${Object.keys(data.names).length} names, ` +
    `${Object.keys(data.extensions).length} extensions, ${Object.keys(data.folders).length} folders`,
);
