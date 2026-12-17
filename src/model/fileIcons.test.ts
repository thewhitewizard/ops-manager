import { describe, expect, it } from "vitest";
import data from "./file-icons.json";
import { fileIconOf, fileIconUrl } from "./fileIcons";

describe("fileIconOf", () => {
  it.each([
    ["Dockerfile", "docker"],
    ["Dockerfile.prod", "docker"],
    ["docker-compose.yml", "docker"],
    ["compose.prod.yaml", "docker"],
    ["nginx.conf", "nginx"],
    ["app.conf", "settings"],
    ["values.yaml", "yaml"],
    ["deploy.sh", "console"],
    ["backup.tar.gz", "zip"],
    ["access.log", "log"],
    ["access.log.2", "log"],
    ["syslog.1", "log"],
    ["fullchain.pem", "key"],
    ["server.crt", "certificate"],
    ["authorized_keys", "key"],
    ["sshd_config", "settings"],
    [".bashrc", "console"],
    [".env", "tune"],
    ["backup.service", "systemd"],
    ["package.json", "nodejs"],
    ["App.test.ts", "test-ts"],
    ["main.rs", "rust"],
    ["README.md", "readme"],
    ["notes", "file"],
  ])("gives %s the %s icon", (name, icon) => {
    expect(fileIconOf(name, "file")).toBe(icon);
  });

  it("knows folders, open or not", () => {
    expect(fileIconOf("nginx", "folder")).toBe("folder-nginx");
    expect(fileIconOf(".ssh", "folder", { open: true })).toBe("folder-keys-open");
    expect(fileIconOf("Stuff", "folder")).toBe("folder");
    expect(fileIconOf("Stuff", "folder", { open: true })).toBe("folder-open");
  });

  it("takes the light drawing when there is one", () => {
    expect(fileIconOf("app.toml", "file", { light: true })).toBe("toml_light");
    expect(fileIconOf("app.json", "file", { light: true })).toBe("json");
  });
});

it("has a picture for every icon it gives", () => {
  const icons = new Set([
    ...Object.values(data.names),
    ...Object.values(data.extensions),
    ...Object.values(data.folders).flatMap((icon) => [icon, `${icon}-open`]),
    ...data.light.map((icon) => `${icon}_light`),
    "file",
    "folder",
    "folder-open",
  ]);
  for (const icon of icons) expect(fileIconUrl(icon), icon).toBeTruthy();
});
