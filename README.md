# Ops Manager

A fast desktop workspace for the servers you reach over SSH: your hosts on the left, as many
shells as you need in the middle, and the Docker containers of the current host on the right.

![Three shells on one host, next to its containers](docs/screenshot.png)

Ops Manager is young (0.1). It is developed and tested on Windows; the code is meant to be portable
to macOS and Linux, but neither has been tried yet.

## What it does

- **Reads `~/.ssh/config`** and lists its hosts. Edits show up when you come back to the window. The
  file is never modified.
- **Opens several shells per host** in tabs and splits, over a single SSH connection: only the first
  one authenticates.
- **Shows containers** grouped by Compose project, with health and published ports. Follow logs or
  open a shell in one click. It calls `docker`, then `sudo -n docker` if your account needs it.
- **Reconnects** a shell after a network cut, without losing what was on screen.

### Shortcuts

| Keys                        | Action                        |
| --------------------------- | ----------------------------- |
| `Ctrl+Shift+P`              | Connect to a host             |
| `Ctrl+Shift+T`              | New shell on the same host    |
| `Ctrl+Shift+D` / `E`        | Split right / down            |
| `Ctrl+Shift+W`              | Close the pane                |
| `Ctrl+Shift+Arrow`          | Move between panes            |
| `Ctrl+Tab`, `Ctrl+1` to `9` | Switch tabs                   |
| `Ctrl+Shift+F`              | Find in the terminal          |
| `Ctrl+Shift+B` / `J`        | Toggle hosts / containers     |
| `Ctrl++`, `Ctrl+-`          | Text size (`Ctrl+0` to reset) |
| `Ctrl+C`, `Ctrl+V`          | Copy the selection, paste     |

Right-click copies the selection, or pastes when there is none. `Ctrl+click` opens links.
On macOS, `Cmd` replaces `Ctrl+Shift`.

## SSH support

Supported options: `Host` (with patterns), `HostName`, `User`, `Port`, `IdentityFile`,
`IdentitiesOnly`, `ProxyJump`, `StrictHostKeyChecking`, `PreferredAuthentications`,
`PubkeyAuthentication`, `PasswordAuthentication`, `KbdInteractiveAuthentication`,
`ServerAliveInterval`, `Include` and `Match all`.

Not supported yet: `ProxyCommand`, other `Match` conditions, agent forwarding, port forwarding and
certificates. Other options are ignored.

Security choices:

- Keys come from the SSH agent or from your key files. Passphrases and passwords are asked when
  needed and never stored.
- `~/.ssh/known_hosts` is read but not written: newly trusted keys go to Ops Manager's own file, in
  its application data folder.
- A host whose key changed is always refused, even with `StrictHostKeyChecking no`.

## Development

You need [Rust](https://rustup.rs), Node.js 22 or later, pnpm, and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
pnpm install
pnpm app          # run with live reload
pnpm app:build    # build the installer into target/release/bundle
pnpm test         # interface tests
cargo test        # SSH and Docker tests, against a local server
```

`pnpm demo` starts four fake Docker hosts on your machine and prints the two environment variables
that point Ops Manager at them, so you can work on the app without a real server.

[docs/architecture.md](docs/architecture.md) explains how the code is organised. Commits follow
[Conventional Commits](https://www.conventionalcommits.org).

## License

[MIT](LICENSE)
