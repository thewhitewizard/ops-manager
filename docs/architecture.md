# Architecture

```
src/                 Interface: Vue 3 and xterm.js
src-tauri/           Desktop shell: exposes the core as commands
crates/ops-core/     SSH configuration, connections, shells, Docker, commands, routines,
                     assistant, tunnels, databases, files, copies
crates/ops-demo/     Local SSH server with a fake Docker engine and files, and throwaway
                     Postgres and MongoDB servers when they are installed
```

Dependencies go one way: the interface calls `src-tauri`, which calls `ops-core`. The core knows
nothing about Tauri, so it can be tested alone and reused by a command line or a scheduler.

## Core

`Workspace` is the entry point. Each host has at most one connection, created by its first shell
or tunnel. They hold a reference to it, and it closes with the last one. Listing containers uses an
existing connection and never opens one.

The core asks questions (unknown host key, passphrase, password) through the `Prompter` trait and
delivers output through the `Screen` trait. The desktop shell implements both.

CPU and memory come from `/proc`, in one command every 5 seconds. The counters of the processor start
with the host, so `state/usage.ts` compares two readings, and drops the former one when it is too old.
Figures stay for a minute when a reading fails.

Servers limit how many sessions run at once on a connection (`MaxSessions`, 10 by default, less on
hardened ones). Shells hold theirs, so commands refused for lack of room try again for 4 seconds.

Disk space comes from `df`, without the `overlay` mounts: there is one for each container and they all
report the disk below. What Docker stores comes from `docker system df`, asked every 15 minutes at
most because the server has to measure its volumes. Shared layers can make it exceed the used
space; the interface then scales it down.

### Cleaning up Docker

`docker/cleanup.rs` reads `docker system df --verbose` when the dialog opens, then deletes what was chosen.

- `docker system prune`, `docker image prune -a`, `docker volume prune` and `docker rmi -f` are never used. A
  named image goes with a `docker rmi <reference>` of its own: Docker then refuses one that a container
  uses, even stopped, and its words are shown.
- References come from the host: `ImageReference` only lets through a name with a tag, without anything a
  shell reads. An image whose name does not pass, or whose containers Docker cannot count, is not offered.
- Docker gives the first name of an image only. When it has others, `docker rmi` removes the name and
  frees nothing, which is reported as such.
- Commands run one after the other, images first: the cache they share layers with can then go too.
- Docker tells what it freed for the cache and the unnamed images, not for named ones: no figure is made
  up for these.
- Without an answer after 10 minutes, or when the connection is lost, the result is unknown, as the
  program goes on without its channel. Nothing more is asked after that.
- `state/cleanup.ts` keeps a clean-up and its report, so that the dialog can be closed meanwhile.

### SSH sessions

`sessions` finds the processes titled `sshd: user@pts/0`, or `sshd-session:` since OpenSSH 9.8, in
`/proc`: one for each connection, whose children are what runs in it. Everything is read by one
command, in plain `sh`, as a host may allow only 2 sessions at once.

- Our own connection is the parent of the command. It is refused by the command that closes, before
  any signal, and nothing is listed on a host where it cannot be found.
- A process number may be used again. A session is its number and its start time; both are checked
  with the title of the process right before the signal.
- `TERM` is sent, then the command looks for 5 seconds at what is left. `KILL` is only sent when asked.
- Signals to other users go through `sudo -n kill`, and nothing else does.
- Of the environment of a program, only `SSH_CONNECTION` leaves the host. `sftp-server` hides its own,
  and `who` knows terminals only: the address of a file transfer is often unknown.
- The advice about `ClientAliveInterval` is given only when all of `sshd_config` could be read.

### Shells

A `Shell` shows what a `Source` gives: an SSH channel, or a terminal of this computer opened by
`local` with `portable-pty`. Flow control is the same for both. Terminals only have blocking calls, so
a local one takes three threads: to read, to write, and to wait for the program.

- Closing a terminal ends what runs in it. Windows may wait for its output to be read first: the
  reader goes on after the tab is closed. A shell still there 6 seconds later is killed.
- Windows asks where the cursor is before it starts anything; xterm.js answers. It also redraws the
  screen when it is resized, so xterm.js is told its version.
- The interface uses the alias `This computer` for these shells. An alias cannot contain spaces, so
  no host is hidden by it.

### Tunnels

`Tunnels` listens on both loopback addresses and opens one `direct-tcpip` channel for each local
connection. A port the container does not publish is reached through the address of the container,
read with `docker inspect` by name: the name stays when Compose creates the container again.

- A tunnel holds its host's connection. When it is lost, the next local connection opens it again
  with a prompter that declines every question, and not more than once every 10 seconds.
- `russh` lets the host send more before a channel has been read, and reads channels in turn: one
  that is not read ends up blocking the whole connection, shells included. Each tunnelled connection
  therefore has a 32 MiB buffer, and is closed when it is full and not read at all for 3 seconds.
- Windows lets two programs listen on the same port at different addresses. A port is only used when
  it is free on all of them, so a tunnel never hides a local server.
- `Favorites` stores where starred tunnels lead, not the tunnels: the interface matches them with the
  open ones by host and target.

### Databases

`Databases` keeps saved databases in `databases.json` and their passwords in a `Vault`: the desktop
shell gives the keychain of the system (`keyring`), with a service of its own for each data folder,
so test instances never touch the real entries. `Kind` is Postgres or MongoDB: each brings its own
session and catalog, behind one `Session` enum, and shares the rest.

- A session is a `tokio-postgres` client over a stream Ops Manager makes: a socket of this computer,
  or an SSH channel through a `Route`, the part of tunnels that finds the connection and the
  address of a container, moved to `route.rs` to be shared. The channel goes through the same
  copy as tunnels, as a channel nobody reads blocks the whole connection.
- The stream is an enum, not a trait object: futures holding `Box<dyn …>` with the TLS connector
  could not be proven `Send`, which Tauri commands need.
- Read only is `SET default_transaction_read_only = on` after connecting, not a startup option:
  connection poolers refuse those.
- Statements go through the simple protocol: several at once, every value as text, as `psql`
  shows it. A statement past 10,000 rows, or 64 MiB of text in all, is cancelled on a connection
  of its own, rather than read to the end over SSH. Values over 64 KiB are cut.
- Notices are read from the connection while it is driven, and returned with the rows.
- The catalog leaves out what belongs to extensions. Definitions come from `pg_get_viewdef` and
  `pg_get_functiondef`; Postgres has nothing for tables, so their `CREATE TABLE` is put together
  from columns, constraints and indexes.
- Containers that run Postgres are recognised by their image. `docker inspect` is given a template
  that prints only users and database names, such as `POSTGRES_USER` and `POSTGRES_DB`: the
  password never leaves the host.
- A lost connection is opened again when the session is next used, through a route that never asks
  questions.

MongoDB:

- The official driver makes its connections itself and cannot be handed a stream. Through a host,
  `relay.rs` listens on a port of `127.0.0.1` chosen by the system and sends each connection
  through the `Route`; the port closes with the session. The driver is told to talk to that one
  server only (`directConnection`): the members of a replica set may not be reachable. It checks
  certificates against public authorities only, and through a host it connects to `127.0.0.1`, so
  a verified certificate is refused there.
- `shell.rs` reads the part of the `mongosh` language Ops Manager runs: `db.<collection>.<method>(…)`
  with chained calls, `getSiblingDB`, `getCollection`, `use`, `show`, and values written as in the
  shell (`ObjectId`, `ISODate`, `NumberLong`, regular expressions…). No JavaScript runs. It also
  writes values back that way, for definitions.
- MongoDB has no read-only transactions: a database that does not allow writes has its writing
  methods, `$out` and `$merge` stages, and commands not known to read refused before anything is
  sent, for the whole text.
- Documents become rows: a column for each field at the top, `_id` first. Documents and arrays are
  relaxed Extended JSON, for the reader; other values are written as the shell writes them. A cursor
  past 10,000 documents is dropped, which closes it on the server. **Stop** drops what runs.
- The tree shows databases (only those the user may list, and always its own), collections and
  views; indexes take the place of columns. Collections get a number from the session, in the place
  of an `oid`.
- Containers that run MongoDB are recognised by their image, `mongo-express` left out. The same
  `docker inspect` template prints the users and databases of the official and Bitnami images.

The interface keeps one session for the tree of each database, and one for each query pane, closed
with it. A password typed in the app is kept in memory until it closes. `model/databases.ts` turns
the positions Postgres gives, in characters, into offsets of the editor, which counts some
characters twice; MongoDB errors are placed the same way, at the method that failed. The editor is
CodeMirror, with SQL for Postgres and JavaScript colours for MongoDB, whose completion of
collections, methods and operators is in `model/mongo.ts`. The grid draws only the rows in view.
`DatabaseLogo.vue` holds the logos of the servers, from Simple Icons (CC0).

### Checks

`Checks` keeps checks in `checks.json` and their recent answers in memory. Each request is plain
HTTP/1.1 with `Connection: close`, written by hand: it goes the same way through a socket of this
computer or a `direct-tcpip` channel of the host. TLS is rustls with ring, and certificates are
verified by `rustls-platform-verifier`, wrapped to keep the certificate of the server even when it
is refused, so that its end date is known.

- A check from a host uses the open connection, or opens one with a prompter that declines every
  question. A host that needs the user is not tried again until it is connected.
- A host that forbids tunnels leaves the check `Blocked`, not `Down`: the service was not asked.
- Every request has 10 seconds in all, connection included, and reads 256 KiB of the answer at most.
- The answer to a check that was changed, paused or deleted in the meantime is dropped: each request has
  a ticket.
- `checks/watch.rs` decides what deserves a notification, and holds the thresholds of certificates. The
  interface gets `ending` with each check, and only counts the days.

### Notifications

Checks tell their `Observer` about an `Alert`, and `list_disks` shows `Alerts` every reading of disks.
`Alerts` gathers for 5 seconds what both raise, then gives its own observer one `Notice`, with its words.
The desktop shell only shows it.

- A failure is told at the second one in a row. A request that could not be sent interrupts the row.
- The certificates and disks that were told about are in `certificates.json` and `disks.json`, so that
  nothing is repeated after a restart. A certificate is known by its check and its end date.
- Nothing is read for the sake of a notification about a disk.
- Windows shows the notifications of an application it knows by its identifier, which comes with the
  shortcut the installer puts in the Start menu. Seen on Windows 11: installed, the banner shows with the
  name and icon of the app. A bare `.exe` on a computer where it was never installed shows no banner,
  and Windows reports no error. From `target/debug` or `target/release`, the notification plugin leaves
  the identifier out.

### Files

`Files` keeps one SFTP session for each connection, started when first needed and dropped when it fails.
It only reads. A file is opened once it is known to be a regular one: opening a pipe would block the
server.

`Transfers` copies files. Each copy has its own SFTP session, not to delay browsing, and holds the
connection of its host.

- The copies of a host wait for each other: OpenSSH allows 10 sessions on a connection, and each shell
  is one.
- About 1 MB is on its way at most. More would be faster far away, but the output of the shells would
  wait behind it.
- A download is written next to its place under the name `*.part`, then renamed. It is deleted when it
  fails or is stopped.
- What an upload would replace is listed before it starts, and again when it does: a file that appeared
  in between stops it. A new file is renamed with the plain SFTP request, which OpenSSH refuses when the
  name is taken, and an approved replacement with `posix-rename@openssh.com`, which swaps the file in
  one step.
- An upload is written on the host as `.ops-manager-*.part`, in the folder of the file. It is deleted
  when the upload fails or is stopped, also by closing the app. Only a lost connection leaves it.
- A replacement is private until it has the owner and permissions of the former file.
- File names come from the host, and `..\run.bat` is a valid one on Linux: they are cleaned before they
  are used on this computer.
- The interface asks for the list of copies every 400 ms while one runs.

`whereabouts` finds the folder of a shell from outside, as most shells do not tell it. The terminals of
a connection are the children of its `sshd` process that have a tty, and `/proc` gives the folder of
each one.

- Nothing in `/proc` names our channels. Terminals are opened one at a time, so both lists match when
  sorted by age. A process found once is kept; nothing is guessed while the numbers differ.
- The folder is that of the program in the foreground, such as a shell started in the shell. When it
  belongs to someone else, as with `sudo`, the folder of the login shell is used.
- The interface asks after each Enter, and every 5 seconds.
- tmux is asked for the folder of its windows.

### Status bar

The status bar only uses connections that are already open. It pings the host of the active shell every
5 seconds, and reads its disks at most once a minute. It never asks Docker for its disk usage, which
makes the host work.

### tmux windows

The Sessions view needs nothing but `tmux` on the host. Clients of a tmux session all show the same
window, so each terminal opens a session of its own, linked to the original one and named
`ops-manager-…`. It has `destroy-unattached`: tmux deletes it when the terminal goes away, and the
windows stay. These sessions are left out of the list.

A host without tmux is not an error: the list is then `None`, and the interface tells how to install
it.

### Claude Code

Claude windows live in a tmux session named `claude`. They run through the user's login shell:
commands sent over SSH do not read the files that set `PATH`, so `claude` would not be found. A
conversation leaves a shell behind when it ends; a Remote Control server is started again until its
window is closed. The kind of a window is kept in the tmux option `@cproj-kind`, shared with the
`cproj` command line tool, which is not needed.

New projects are created by `new_project.sh`, sent over SSH and never written on the host. It checks
git, its identity and `gh` before creating anything. A failure on GitHub comes after that: it is
reported as a warning, as the project is usable.

### Output flow

1. Everything already received from the server is merged into one message, so a busy program costs
   one message per batch instead of one per packet.
2. The interface acknowledges bytes once xterm.js has rendered them.
3. Past 2 MiB waiting to be rendered, the shell stops reading, SSH flow control takes over and the
   remote program slows down. Memory stays flat and `Ctrl+C` acts at once.

While a shell is paused, the other channels of the same connection can wait for it briefly.

### Commands and routines

`script` finds `{variables}` and quotes their values according to the quotes around them. It is the
only implementation: the interface calls it for its previews.

`Routines` owns the schedule, the history and the result files. Its loop wakes up for the next
occurrence, and at least every 30 seconds as the clock may jump. An occurrence is due when it falls
after the last start (or the last change of the routine) and before now, which is also how a missed
one is caught up, once.

A scheduled run connects with a prompter that declines every question. Errors only the user can fix
pause the routine, as repeated failed logins can get a computer banned.

Commands, favorite tunnels, routines and history are JSON files in the application data folder. They
are read afresh each time, replaced atomically, and never overwritten when they cannot be read.

### Broadcast

The interface asks for one run per host, all under an identifier that stops them together. Hosts are
independent, and each answer shows as it comes. `model/broadcast.ts` puts together those with the same
status and the same output.

- An output over 256 KiB loses its middle. It is never said to be the same as another: the part left
  out may differ.
- Stopping closes the channel. Without a terminal, a program is not told, and may run to its end.
- A broadcast belongs to no host, so the alias of its pane is empty, until a question to the assistant
  makes it about one.

### Assistant

`Assistant` keeps one Claude Code process for each conversation and exchanges JSON lines with it. The
process has no tool, and is stopped if it announces any. It only writes text; a command is a code
block marked `run` at the end of a reply, read by `model/assistant.ts` once the reply is whole.

- The interface shows the command in full, with characters that do not show made visible, as this is
  what the user approves. `Assistant::run` runs it through `Workspace::run`.
- Output is cut in the middle past 32 KiB and stripped of what does not show, so the user sees
  everything that is sent.
- A selection is cleaned and cut the same way by `model/assistant.ts`, then shown in an editable field
  next to the question. Its origin, such as a container, is sent with it.
- Claude is told what it cannot know: that a command was edited, not run, or that its output is kept
  back.
- Conversations are not written to disk. A process takes about 140 MB until its conversation ends.

### Life without a window

Closing the window destroys it, and its shells with it. The process stays while a routine or
a check is active (`src-tauri/src/lifecycle.rs`), and so does the icon in the notification area.

## Interface

- `model/` holds pure logic: the split tree, container grouping, the wording of schedules.
- `state/` holds reactive state. `workspace.ts` owns tabs and panes.
- A pane holds a program or a file. A file does not keep the connection open.
- `terminal/session.ts` joins one xterm.js terminal to one remote shell.
- `components/` draws all of it.

Panes are positioned from rectangles computed from the split tree, not from nested elements.
Splitting or closing a pane therefore never recreates the other terminals.

Colours are variables in `styles/base.css`, one set for each scheme: Ops Manager's dark and light, and
the four Catppuccin flavours. `model/appearance.ts` picks the scheme from the chosen colours and the
dark or light theme, and `state/theme.ts` puts its name on the page. Those of the shells are in
`terminal/theme.ts`, as xterm cannot read the former. A test checks that text stays readable in each.
The icons of files are a selection of Material Icon Theme's, taken by `scripts/file-icons.mjs`: the
SVGs in `assets/file-icons/`, and the names, extensions and folders that lead to them in
`model/file-icons.json`. `model/fileIcons.ts` picks one: exact name, then longest extension.
The colours of tabs are in `model/colours.ts`, which writes their names in dark or light, whichever
reads better; a test checks each of them.

## Adding to it

Anything new a model can suggest has to go through the user before it runs, and so does anything it
gets to read.
