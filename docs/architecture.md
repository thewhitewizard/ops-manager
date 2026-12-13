# Architecture

```
src/                 Interface: Vue 3 and xterm.js
src-tauri/           Desktop shell: exposes the core as commands
crates/ops-core/     SSH configuration, connections, shells, Docker
crates/ops-demo/     Local SSH server with a fake Docker engine
```

Dependencies go one way: the interface calls `src-tauri`, which calls `ops-core`. The core knows
nothing about Tauri, so it can be tested alone and reused by a command line or a scheduler.

## Core

`Workspace` is the entry point. Each host has at most one connection, created by its first shell.
Shells hold a reference to it, and it closes with the last one. Listing containers uses an existing
connection and never opens one.

The core asks questions (unknown host key, passphrase, password) through the `Prompter` trait and
delivers output through the `Screen` trait. The desktop shell implements both.

### Output flow

1. Everything already received from the server is merged into one message, so a busy program costs
   one message per batch instead of one per packet.
2. The interface acknowledges bytes once xterm.js has rendered them.
3. Past 2 MiB waiting to be rendered, the shell stops reading, SSH flow control takes over and the
   remote program slows down. Memory stays flat and `Ctrl+C` acts at once.

While a shell is paused, the other channels of the same connection can wait for it briefly.

## Interface

- `model/` holds pure logic: the split tree and container grouping.
- `state/` holds reactive state. `workspace.ts` owns tabs and panes.
- `terminal/session.ts` joins one xterm.js terminal to one remote shell.
- `components/` draws all of it.

Panes are positioned from rectangles computed from the split tree, not from nested elements.
Splitting or closing a pane therefore never recreates the other terminals.

## Adding to it

Saved commands and scheduled routines are the next steps. Both need the same thing from the core:
running a command on a host without a terminal and collecting its output, which
`Connection::exec` already does for Docker.
