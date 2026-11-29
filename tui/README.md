# Solidtime TUI

Solidtime TUI is a keyboard-driven Rust terminal app for time tracking on macOS
and Linux. It shows server timers for the active organization, local timers
from the CLI's timer store, and pages of up to 20 completed entries for the
active member.

Start a Solidtime timer or a local timer, stop a selected timer, or start a new
timer from a previous entry. You can also edit completed entries, log past work,
and view your own weekly totals by day and project. Browse older entries with
search and filters, switch accounts or organizations, and manage project tasks.

The dashboard shows Last 7 Days, a 13-week Activity Graph, and Team Activity
between Running timers and Recent entries. The three cards appear side by side
when the window is at least 108 columns wide and 27 rows tall. Otherwise, at 76
columns or more, Last 7 Days and Activity Graph split the first row evenly and
Team Activity fills the second row. Below 76 columns, all three cards stack at
full width. Use `Page Up` and `Page Down` to scroll when needed. Press `G` to open
Activity or `T` to browse current server timers and last completed entries for
members in your active organization.

## Install

Download a platform archive from the repository's Releases page.
Install [Node.js](https://nodejs.org/) 20.10 or later and make
sure `node` is on your PATH.

### macOS

The universal archive supports Apple Silicon and Intel on macOS 12 or later.

```sh
tar -xzf solidtime-tui-v0.2.2-macos-universal.tar.gz
./solidtime-tui-v0.2.2-macos-universal/install.sh
solidtime-tui
```

The macOS binary uses an ad-hoc signature. If macOS blocks the downloaded
binary, use **Build from source** below.

### Linux

Choose the archive for your architecture. Run `uname -m` to check.

```sh
archive="solidtime-tui-v0.2.2-linux-$(uname -m)"
tar -xzf "$archive.tar.gz"
"./$archive/install.sh"
solidtime-tui
```

The release offers statically linked binaries for `x86_64` and `aarch64`.

### Launcher and login

The installer adds `solidtime-tui` to `~/.local/bin` and installs its files under
`~/.local/lib/solidtime-tui`. If the shell cannot find the command, add
`$HOME/.local/bin` to its PATH or run `~/.local/bin/solidtime-tui` directly.
Set `SOLIDTIME_TUI_PREFIX` before running the installer to use a different
absolute install prefix.

The archive includes the compatible Solidtime CLI. It uses the same stored
account and timer files as the CLI. Use this command to set up an account.

```sh
solidtime-tui --login
```

## Build from source

Use Rust 1.88 or later with Cargo, and Node.js 20.10 or later with npm.
Run these commands from the TUI checkout.

```sh
git clone https://github.com/VidGuiCode/solidtime-cli.git ../solidtime-cli
git -C ../solidtime-cli checkout --detach 85b144615de9ca0e99bbac9f7eeb8041d889024c
./scripts/setup-backend.sh ../solidtime-cli
cargo build --release --locked
./target/release/solidtime-tui
```

If you already installed a compatible executable, you can also point the TUI
to that executable.

```sh
SOLIDTIME_TUI_CLI=/absolute/path/to/solidtime ./target/release/solidtime-tui
```

The [Solidtime CLI](https://github.com/VidGuiCode/solidtime-cli) must provide
`te`, `track`, `project`, `task`, `member`, `discover`, `account`, `org`, and `where`.
Each release archive uses CLI v0.2.0 at
[commit `85b1446`](https://github.com/VidGuiCode/solidtime-cli/commit/85b144615de9ca0e99bbac9f7eeb8041d889024c).
See the [CLI README](https://github.com/VidGuiCode/solidtime-cli#readme)
for login options and supported commands.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| `Tab` | Switch between running timers and recent entries |
| `↑` / `↓` or `k` / `j` | Move the selection |
| `Page Up` / `Page Down` or `Ctrl+U` / `Ctrl+D` | Scroll the dashboard when it extends beyond the window |
| `←` / `→` in Recent entries | Show a newer or older page |
| `/` | Search entry descriptions from the dashboard |
| `N` | Start a server or local timer |
| `S`, then `Enter` | Stop the selected timer now |
| `S`, then `E` | Enter an end time for the selected timer |
| `Enter` in Recent entries | Open the selected entry |
| `R` in Entry details | Copy that entry into a new timer form |
| `E` | Edit the selected completed entry |
| `B` | Log a completed entry for past work |
| `W` | Open My week. Use `←` and `→` to change the week |
| `G` | Open Activity. Use the arrow keys to inspect a day, `Tab` to switch charts in compact terminals, and `R` to refresh |
| `T` | Open Team Activity. Use `↑` and `↓` to scroll and `R` to refresh |
| `H` | Browse History. Use `/` to search, `F` to filter, and `L` to load older pages |
| `A` | Switch accounts or organizations. Use `Tab` to switch lists and `Enter` to apply |
| `P` | Browse projects and their tasks |
| `Y` or `,` | Open Appearance settings |
| `Ctrl+S` | Submit a form |
| `R` on the main screen | Refresh data |
| `Esc` | Close a form, picker, view, or confirmation |
| `Q` | Quit from the main screen |

In a form, press `Tab` to move between fields. Press `Enter` to open a picker, then
type to filter the choices. Press `Enter` to select a project or task, or to
toggle a tag. For past entries, enter local times as `YYYY-MM-DD HH:MM` or use
ISO 8601 timestamps with an offset.

History fetches pages from the CLI and searches descriptions in the TUI. Press
`L` to continue searching older pages. The filters accept an inclusive local
date range, project, task, client, tag, and billing status. Use an exact name or
ID for a project, task, client, or tag. In History, use `Enter` for details or
`E` to edit a completed entry.

For a custom stop time, enter `HH:MM` for today, a local `YYYY-MM-DD HH:MM`
date and time, or an ISO timestamp with an offset. The end must be after the
timer started and at or before the current time.

An account or organization change also changes the active context in the
Solidtime CLI. Sessions that use Solidtime environment overrides show account
information with switching disabled.

In Projects, select a project and press `Enter` to see its tracked time and
tasks. Press `N` to add a task, `E` to edit the name or estimate, or `Space` to
review a task status change. Press `Enter` to confirm or `Esc` to cancel.
Estimates accept values such as `90m` or `1h30m`.

My week includes completed entries for the active member. It puts each entry's
duration on the local calendar day when the entry started. When you change an
existing entry's tags, the CLI requires at least one tag in the replacement list.

## Technical basis

The interface uses [Ratatui](https://ratatui.rs/) for rendering and Crossterm
for keyboard input and terminal handling. Themes color the background, tables,
charts, and dialogs. Screens such as My week, History, Projects, and Account
open in front of the main view.

### Themes

Press `Y` or `,` to open **Settings → Appearance**. Press `Tab` to switch
between Dark and Light, use the arrow keys to browse the previews, or type
to filter by name. `Enter` applies the preview and `Esc` cancels.

The TUI remembers the last applied theme for each mode in
`$XDG_CONFIG_HOME/solidtime-tui/theme` or `~/.config/solidtime-tui/theme`.
To try a theme for one session, run `solidtime-tui --theme NAME`.

| Name | Mode | Palette |
| --- | --- | --- |
| `default` | Dark | Violet panels and lilac accents |
| `graphite` | Dark | Charcoal panels and silver accents |
| `yaru` | Dark | Warm panels with Ubuntu orange |
| `discord` | Dark | Cool panels with blurple accents |
| `spotify` | Dark | Near-black panels with vivid green accents |
| `crimson` | Dark | Pure black panels with vivid red accents |
| `midnight` | Dark | Ink blue with ice blue accents |
| `evergreen` | Dark | Forest green with pale lime accents |
| `ember` | Dark | Warm brown with copper accents |
| `paper` | Light | Cool white with cobalt accents |
| `porcelain` | Light | Lavender white with violet accents |
| `sandstone` | Light | Warm cream with terracotta accents |
| `matcha` | Light | Pale sage with olive green accents |

### CLI backend

The Rust app runs the Solidtime CLI in short-lived child processes and reads
its JSON output. The CLI manages authentication, the active organization, API
requests, and the files for local timers. For example:

| Action | CLI commands |
| --- | --- |
| Read the active timers and personal history | `te list --mine --active`, `track list`, `te list --mine` |
| Start and stop timers | `te start` / `te stop`, `track start` / `track stop` |
| Find projects, tasks, and tags for forms | `discover projects`, `discover tasks`, `discover tags` |
| Edit or log completed entries | `te update`, `te create` |
| Stop at a specified time | `te update --end` for a server timer, `track stop --end` for a local timer |
| Switch the active context | `account use`, `org use` |
| Browse projects and manage tasks | `project list`, `project show`, `task list`, `task create`, `task update` |

A local timer stays on the device until the CLI submits it as a completed
entry. The TUI computes the live clock locally. The main view refreshes every
30 seconds while a timer is running in the app or visible Team Activity. When
idle, it refreshes every 60 seconds. Changes in the TUI and manual refreshes
still update data immediately. The weekly view loads the selected week on demand.

Activity uses completed personal entries from the active Solidtime context.
Each entry counts toward the local date it started, like in My week. The
daily bars share a scale, and the graph uses fixed color levels for tracked
hours. The graph requests up to 500 entries per page and caches its totals for
five minutes. Changes made in the TUI refresh those totals.

Team Activity reads the organization's time entries through the CLI while
visible. It follows the same refresh interval and caches the team roster for
five minutes. A manual refresh reloads the roster. Your Solidtime account needs
permission to view team entries. Local timers appear once their entries have
been submitted to Solidtime.

## Development

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

The repository contains the Rust source, the Cargo lockfile, and the CLI setup
script. Cargo output and the local CLI copy are ignored by Git.

### Build a macOS archive

On macOS, install the Xcode command-line tools and Python 3. Add both Rust
targets, then run the package script with the path to the Solidtime CLI
checkout.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./scripts/package-macos.sh ../solidtime-cli
```

The script builds both architectures and writes the archive and SHA-256
checksum to `target/packages`.

### Build a Linux archive

Run this on Linux for the architecture you want to package. Use a musl-capable
linker and install Git, Node.js with npm, Python 3, and GNU binutils for
`readelf`. Alpine Linux with Rust and the `build-base` package provides a
native musl toolchain.

```sh
rustup target add "$(uname -m)-unknown-linux-musl"
./scripts/package-linux.sh ../solidtime-cli
```

The script verifies static linking and writes the architecture-specific archive
and SHA-256 checksum to `target/packages`.
