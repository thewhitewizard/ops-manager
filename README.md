# Ops Manager

A fast desktop workspace for the servers you reach over SSH: your hosts on the left, as many
shells as you need in the middle, and the Docker containers of the current host on the right.

![Three shells on one host, next to its containers](docs/screenshot.png)

Ops Manager is young (0.22). It is developed and tested on Windows; the code is meant to be portable
to macOS and Linux, but neither has been tried yet.

## What it does

- **Reads `~/.ssh/config`** and lists its hosts. Edits show up when you come back to the window. The
  file is never modified.
- **Opens several shells per host** in tabs and splits, over a single SSH connection: only the first
  one authenticates.
- **Opens shells on this computer** next to them: PowerShell on Windows, your login shell elsewhere.
- **Shows containers** grouped by Compose project, with health and published ports. Follow logs or
  open a shell in one click. Start, stop or restart a container or a whole project from the
  right-click menu. It calls `docker`, then `sudo -n docker` if your account needs it.
- **Gives disk space back**: see what Docker stores, then delete the build cache and the images you
  choose, never a volume or a container.
- **Browses files**: the tree goes where your shell goes, and a file opens, read-only, in a tab or next
  to the shell.
- **Copies files and folders** both ways: download them, or drop them on a folder of the host.
- **Opens tunnels** to the ports of a host or of its containers, published or not: one click and
  Grafana is in your browser.
- **Queries Postgres and MongoDB databases**, from your computer or through a host, in a container
  or not, with nothing to publish: browse tables, views and functions, or collections and their
  indexes, and run SQL or what you would type in `mongosh`. Read only unless you allow writes.
- **Keeps programs running** in tmux sessions: list them, open them in tabs or splits, create and end
  them. Closing a tab, or losing the connection, leaves them running.
- **Starts Claude Code** on your hosts, in tmux: a new conversation, a past one, or a Remote Control
  server to work from claude.ai or your phone.
- **Asks Claude about a host**: it suggests commands, you decide which ones run and what it gets to
  read.
- **Creates projects** on your hosts: a folder under git, a GitHub repository if you want one, and
  Claude started in it.
- **Shows CPU and memory** of the host you are on, at a glance.
- **Checks web services** again and again, from your computer or from a host, and notifies you when
  one goes down or its certificate is about to end.
- **Shows disk space**, and how much of it goes to Docker images, volumes and build cache. A disk
  over 80% full stays in sight.
- **Lists the SSH sessions of a host**, and closes those that were forgotten.
- **Runs saved commands** in the shell you are in, asking for the parts that change.
- **Broadcasts a command** to several hosts, and puts together those that answer the same.
- **Runs routines** on a schedule, on one or several hosts, and keeps their output in text files.
- **Reconnects** a shell after a network cut, without losing what was on screen.

### Assistant

Press `Ctrl+Shift+I` and describe a problem: "why does this container keep restarting?". Claude
suggests one command at a time. You can edit it, run it, or just answer something else.

Select an error in a terminal and press **Ask Claude**, or `Ctrl+Shift+L`, to have it explained. The
text goes to the assistant, where you can edit it and add a question. It is sent when you press
**Send**.

- Nothing runs until you press **Run**, whatever the command.
- The output is shown to you first. Remove what is private, then press **Send output**.
- It uses [Claude Code](https://claude.com/claude-code) on your computer, with its account and
  limits. Run `claude` once to log in. Nothing has to be installed on the host.
- Claude Code is started without any tool: it cannot touch your files or your hosts.
- A conversation is about one host. It is not saved, and ends with the window.

Your messages, the name of the host in your SSH configuration, the selections and the outputs you send
go to Anthropic, with the name of the container or tmux window a selection comes from.

### Files

Open **Files** in the side panel: it shows the folder your shell is in. Type `cd /opt/app` and the tree
follows. Go elsewhere in the tree and it stays there, until you press the target to follow again.

![A shell, a file under it and the tree of its folder](docs/files.png)

- Click a file to read it in a tab. Right-click it to open it in a split, next to the shell.
- Right-click a folder to go there in the shell.
- `Ctrl+Shift+F` finds text in a file. Select a part of it to ask Claude about it.
- Right-click a file or a folder to download it. It goes to your downloads folder, unless you choose
  **Download as…**, and never replaces anything there on its own. Copies go on in the background, below
  the tree: one at a time for each host, so your shells stay quick.
- Of a folder, what cannot be read is left out, as well as links to other folders. You are told how many.
- Drop files or folders from your desktop on a folder of the tree to send them, or right-click the
  folder. You are first shown the host, the folder and every file that would be replaced: nothing else
  ever is. A replaced file keeps its owner and permissions; when your account cannot keep them, it is
  left alone. Links to folders are not followed.
- Files are read over SFTP, on the connection already open. You see what your account can read: not what
  needs `sudo`.
- Of a file over 1 MB, the start or the end is shown.
- Following a shell works on Linux hosts and in tmux. It stops where your account cannot look, such as
  in `sudo -i`. The files of containers are not shown.

### Tunnels

Hover a container and press the arrow, or right-click it, to open one of its ports. Web pages open in
your browser. For a database, the Tunnels view gives the local address to use, such as
`localhost:5432`. With **+**, reach any port of a host, or of a machine behind it.

- A tunnel uses the same port number on your computer. When it is taken, it adds 10000: 15432 for 5432.
- Only your computer can use it: nothing is published, on the host or on your network.
- It does not need an open shell, and connects again by itself after a network cut. It never asks for
  a password on its own: open a shell on the host if it needs one.
- A download left paused for long is cut, as it would freeze the shells of the same host.
- Tunnels close with the window. Star one to keep it: it then opens again in one click, from the
  Tunnels view or the status bar.

### Databases

The **Databases** section, under the hosts, keeps the Postgres and MongoDB databases you add with
**+**, each with the logo of its server:

- **Through** this computer, or a host of your SSH configuration. Through a host, choose one of its
  containers that run Postgres or MongoDB, found for you with their user and database, or an address
  the host can reach. A container is found by name each time, as Compose gives it a new address when
  it creates it again. Each connection is an SSH channel: nothing listens on your computer for
  Postgres. The MongoDB driver makes its connections itself, so it gets a port of your computer,
  on `127.0.0.1` only, open while it is connected.
- **Read only** unless you allow writes. On Postgres, every transaction then refuses to change data.
  It guards against mistakes, not against someone determined: `SET` or `BEGIN READ WRITE` lift it.
  MongoDB has no such mode: Ops Manager refuses the methods that write, and the commands it does
  not know as reading, before sending them.
- **The password** goes to the keychain of the system (Windows Credential Manager), or is asked for
  each time Ops Manager starts. Only the user and database name are read from the container, never
  its password.

Click a database to see its schemas, then its tables, views, functions and sequences; extensions
are left out. Click a table to see its columns. Double-click one to see its first 100 rows, or a
function to see its code. For MongoDB, the tree shows databases, then collections and views; click a
collection to see its indexes. Right-click for the rest.

Double-click a database for a query tab. `Ctrl+Enter` runs the selection, or everything, and
completes table and column names as you type. For MongoDB, type what you would type in `mongosh`:
`db.books.find({ year: { $gt: 2000 } }).sort({ year: -1 })`, `aggregate`, `countDocuments`,
`distinct`, `use`, `show collections`, and the methods that write when allowed. Values are
written as in the shell, with `ObjectId("…")` or `ISODate("…")`; no JavaScript runs. Each
document is a row, with a column for each field.

- Each statement shows its rows, up to 10,000: past them the query is stopped, rather than bringing
  millions of rows over the network.
- An error is underlined where the server found it. Messages from `RAISE NOTICE` show above the
  rows. **Stop** cancels the query on the server; for MongoDB, it stops reading and closes the
  cursor.
- Double-click a value to read it whole, laid out when it is JSON. Right-click to copy a value, a row,
  a column, or everything, ready to paste in a spreadsheet.

### Checks

The **Checks** view asks web addresses whether they answer as they should. With **+**, give an
address and where the request leaves from:

- **This computer**, for a public site, as a browser would.
- **A host**, through its SSH connection: `localhost` is then the host itself, so a service it does
  not publish can be checked, such as `http://localhost:8080/health`.

A check passes when the status code is below 400, or the one you expect, and when the answer
contains the text you ask for, if any. The certificate of an `https` address is read each time: its
days left show in the list, in amber below 21 days and in red below 7. A host whose checks fail turns
red in the host list, and the status bar says what is wrong.

- You get a notification after two failures in a row, and another when the service answers again. A
  certificate gets one below 21 days, and one below 7. What happens within a few seconds makes a single
  notification. Untick **Notify me** in a check to silence it.
- On Windows, notifications need the installer to have run once: with the bare `.exe` alone, Windows shows
  none.
- While a check is active, closing the window leaves an icon in the notification area, and checks go on.
  Pause or delete them all, and the routines, for the app to quit with its window.
- Redirections are not followed: their code is the answer.
- A check from a host never asks for a password on its own. When the host needs one, the check waits
  until you open a shell on it, or press **Check now**. A host that does not allow tunnels
  (`AllowTcpForwarding no`) cannot send any: the check says so, and does not count as down.
- Certificates are trusted as Windows trusts them. A self-signed one shows as not trusted, with its
  end date all the same.

### Connections

A laptop that sleeps or a network that drops can leave its SSH sessions open on the server for months.
Right-click a host you are connected to, then **Connections…**, to see them: who opened each one,
from where, when, what runs in it, and for how long its terminals were not used.

- Nothing tells a lost client from a quiet one: you choose what to close, and confirm it.
  **Select older than a day** helps.
- The connection of Ops Manager itself cannot be closed there.
- What runs in a terminal ends with its session. Programs started with `tmux` or `nohup` go on, and
  commands without a terminal may too.
- A session that does not end when asked to can be forced to.
- The sessions of other users need `sudo` without a password.
- The address is missing when the host does not tell, which is common for file transfers.
- It needs OpenSSH on a Linux host. Its configuration is never changed.

### Cleaning up Docker

Open **Disk space**, at the bottom of the **Containers** view, to see what Docker stores. **Clean up…**
lists what it could delete:

- The build cache and the images without a name, which builds leave behind, are ticked.
- Named images that no container uses are listed one by one, and never ticked for you: some are kept to
  go back to an earlier version, or for a tool started by hand. They are part of the "unused" figure, which
  is why it is larger than what is ticked.
- Volumes and stopped containers are never deleted.

Sizes are what could be freed at most, as images share layers. Docker refuses to delete an image that a
container started using in the meantime: you are told, and it stays. When a host does not answer in time,
the clean-up may still be going on there, and Ops Manager says that it does not know.

### Disk notifications

A disk that reaches 90% gets one notification, and another only after it went back below 85%. Disks are
read for the host of the active shell, or the one whose disks you look at: nothing is read without the
window.

### Status bar

The bar at the bottom shows the host of the active shell and how long it takes to answer, how much of
its CPU and memory is used, a disk about to be full, routines that run or failed, and tunnels. Apart
from the version, each item can be clicked.

The CPU is an average over the last 5 seconds. Memory that Linux keeps for files, and gives back when a
program needs it, counts as available. The **Containers** view adds cores, load and swap. These figures
come from Linux hosts only.

### Themes

The sun or moon next to the version switches between dark and light. Right-click it to follow the system,
or open **Appearance…** to choose the colours:

- **Catppuccin**, the default: Latte when light, and Frappé, Macchiato or Mocha when dark, with mauve as
  the accent, as in [Orca's port](https://github.com/vale-c/orca-catppuccin).
- **Ops Manager**, its first colours: warm greys, and the tones of paper instead of white when light.

Shells follow, even those already open. The same dialog gives files and folders the icons of
[Material Icon Theme](https://github.com/material-extensions/vscode-material-icon-theme), the default,
or simple outlines. About 300 of them, chosen for what a server holds: Docker and Compose files, nginx,
systemd units, shell scripts, logs (rotated ones too), keys and certificates, the usual languages.

Right-click a tab to give it one of 16 colours, and tell production from staging at a glance. The
colour lasts as long as the tab.

![Ops Manager's light colours](docs/light.png)

### Commands

Save `cd /opt/{project} && docker compose ps` as "Project status", then double-click it, or press
`Ctrl+Shift+K`. Ops Manager asks for `project`, suggests the last values and the Compose projects of
the host, and types the command in the active shell. It can also open a new tab or split for it.

A value always stays a single piece of text, even with spaces or quotes in it. `${HOME}`,
`{{json .}}` and `{a,b}` are left alone.

Commands also run in a shell of this computer. In PowerShell, values are quoted for it, but a command
written for Linux may not work there.

### Broadcast

Press the button next to **Hosts** to run a command on several hosts at once, or right-click a saved
command and choose **Run on several hosts…**. Pick the hosts, type the command and check both before it
runs.

![One command on four hosts: two answer the same, one differs, one fails](docs/broadcast.png)

- Hosts that answer exactly the same are shown together, so the odd one stands out. **By host** lists
  them one by one.
- Each host answers when it is ready. Try the failed ones again, or open a shell there.
- A command runs once, without a terminal: it cannot ask for a password, so `sudo` only works where it
  needs none, and `cd` does not last until the next command.
- **Stop** stops waiting. What was started may go on running on the hosts.
- A host that refuses the login is never tried again on its own.

### This computer

Double-click **This computer**, above the hosts, to open a shell without SSH. On Windows it is
PowerShell 7 when it is installed, Windows PowerShell otherwise. Closing the tab ends what runs in it,
like closing any terminal. Containers, sessions, disks, routines and the assistant are for hosts only.

### Routines

A routine runs a script on some hosts, at a set time on chosen days or at intervals. Each run writes
`Documents/Ops Manager/<routine>/<date> <host>.txt`, and the oldest files go once there are more
than you asked to keep.

- Routines run on your computer, so the application has to be running. While a routine or a
  [check](#checks) is active, closing the window leaves an icon in the notification area, without the web view.
- A run missed while the application was closed is caught up once, when it starts.
- Nobody is there to type a passphrase: use the SSH agent, or keep a shell open on the host.
- When a server refuses the login, the routine is paused instead of trying again and again.
- You get a notification when a routine starts failing. A run is stopped after one hour.

### Shortcuts

| Keys                        | Action                        |
| --------------------------- | ----------------------------- |
| `Ctrl+Shift+P`              | Connect to a host             |
| `Ctrl+Shift+K`              | Run a saved command           |
| `Ctrl+Shift+T`              | New shell on the same host    |
| `Ctrl+Shift+D` / `E`        | Split right / down            |
| `Ctrl+Shift+W`              | Close the pane                |
| `Ctrl+Shift+Arrow`          | Move between panes            |
| `Ctrl+Tab`, `Ctrl+1` to `9` | Switch tabs                   |
| `Ctrl+Shift+F`              | Find in the terminal or file  |
| `Ctrl+Shift+B` / `J`        | Toggle hosts / side panel     |
| `Ctrl+Shift+I`              | Toggle the assistant          |
| `Ctrl+Shift+L`              | Ask about the selection       |
| `Ctrl++`, `Ctrl+-`          | Text size (`Ctrl+0` to reset) |
| `Ctrl+C`, `Ctrl+V`          | Copy the selection, paste     |

Right-click copies the selection, or pastes when there is none. `Ctrl+click` opens links.
On macOS, `Cmd` replaces `Ctrl+Shift`.

## SSH support

Supported options: `Host` (with patterns), `HostName`, `User`, `Port`, `IdentityFile`,
`IdentitiesOnly`, `ProxyJump`, `StrictHostKeyChecking`, `PreferredAuthentications`,
`PubkeyAuthentication`, `PasswordAuthentication`, `KbdInteractiveAuthentication`,
`ServerAliveInterval`, `Include` and `Match all`.

Not supported yet: `ProxyCommand`, other `Match` conditions, agent forwarding, `LocalForward` and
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
that point Ops Manager at them, so you can work on the app without a real server. When Postgres is
installed, it also starts a throwaway server with a bookshop database, behind the `bookshop-db-1`
containers (user and password `bookshop`); the database tests use one too, and are skipped without
it. It finds Postgres on the path, where its installer puts it, or in `OPS_DEMO_POSTGRES_BIN`.
In the same way, when it finds `mongod` (on the path, where its installer puts it, or in
`OPS_DEMO_MONGOD`), it starts a throwaway MongoDB server with a catalog, behind the
`catalog-mongo-1` containers (user and password `catalog`).

[docs/architecture.md](docs/architecture.md) explains how the code is organised. Commits follow
[Conventional Commits](https://www.conventionalcommits.org).

## License

[MIT](LICENSE). The file icons come from Material Icon Theme, also MIT: see
[their licence](src/assets/file-icons/LICENSE).
