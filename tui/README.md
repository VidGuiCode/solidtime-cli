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

## Install an archive

The TUI archives support Apple Silicon and Intel on macOS 12 or later,
Linux on `x86_64` and `aarch64`, and Windows x64. Install Node.js 20.10 or later and make sure
`node` is on your PATH. Look for **Solidtime Dashboard** in the repository's
GitHub Releases. Each dashboard release has a tag such as `tui-v0.2.4` and
an archive plus a SHA-256 checksum for each platform. Run `./install.sh`
from the extracted archive on macOS or Linux.

Open the dashboard with:

```sh
solidtime dashboard
```

The archive includes the CLI built from this repository. The installer puts
the `solidtime` and `solidtime-tui` commands in `~/.local/bin` and stores their
files in `~/.local/lib/solidtime-tui`. It preserves an existing `solidtime`
command at that location. If your shell finds an older CLI first, use the
path printed by the installer or update your separately installed CLI.
`solidtime-tui` is also available as a direct entry point.

Both commands use the same saved account and timer files. To set up an
account, run `solidtime login`. Set `SOLIDTIME_TUI_PREFIX` to an absolute
path to use a different install prefix.

On macOS and Linux, update the dashboard by running the installer from the
new dashboard archive.
`solidtime upgrade` follows the upstream CLI release channel.

The macOS binary uses an ad-hoc signature. You can also run from source.

### Windows

Extract the portable Windows ZIP into a folder and open PowerShell in that
folder. Start the dashboard with:

```powershell
.\solidtime.cmd dashboard
```

The ZIP includes the CLI. Add the extracted folder to your user PATH if you
want to run `solidtime dashboard` from other folders. Windows resolves the
first matching command on PATH. To update, extract the new ZIP and use its
launcher. The CLI and dashboard use the same profile and timer files.

## Run from source

Use Rust 1.88 or later with Cargo, and Node.js 20.10 or later with npm.
From the repository root:

```sh
npm ci
npm run build
SOLIDTIME_TUI_CLI="$PWD/tui/scripts/checkout-cli.sh" \
  cargo run --release --locked --manifest-path tui/Cargo.toml
```

The checkout launcher uses the root CLI build. Run `npm run build` again
after editing the TypeScript CLI. For a standalone TUI binary,
`SOLIDTIME_TUI_CLI` can point to a compatible CLI executable. By default,
the TUI uses its bundled CLI when available and falls back to `solidtime`
on PATH.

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
| `D` | Review deletion of a completed entry or discard of a selected local timer |
| `B` | Log a completed entry for past work |
| `W` | Open My week. Use `←` and `→` to change the week |
| `G` | Open Activity. Use the arrow keys to inspect a day, `Tab` to switch charts in compact terminals, and `R` to refresh |
| `T` | Open Team Activity. Use `↑` and `↓` to scroll and `R` to refresh |
| `H` | Browse History. Use `/` to search, `F` to filter, and `L` to load older pages |
| `A` | Switch accounts or organizations. Use `Tab` to switch lists and `Enter` to apply |
| `P` | Browse projects and their tasks |
| `V` | Open Reports |
| `?` | Open the dashboard menu with Views, Time, and Workspace sections |
| `:` | Find and run other Solidtime actions |
| `Y` or `,` | Open Appearance settings |
| `Ctrl+S` | Submit a form |
| `R` on the main screen | Refresh data |
| `Esc` | Close a form, picker, view, or confirmation |
| `Q` | Quit from the main screen |

The bottom bar keeps timer shortcuts together. Stop appears when a running
timer is selected. Press `?` to browse the other dashboard shortcuts. Use
`←` and `→` to change sections, `↑` and `↓` to select, and `Enter` to open.

In a form, press `Tab` to move between fields. Press `Enter` to open a picker, then
type to filter the choices. Press `Enter` to select a project or task, or to
toggle a tag. For past entries, enter local times as `YYYY-MM-DD HH:MM` or use
ISO 8601 timestamps with an offset.

History fetches pages from the CLI and searches descriptions in the TUI. Press
`L` to continue searching older pages. The filters accept an inclusive local
date range, project, task, client, tag, and billing status. Use an exact name or
ID for a project, task, client, or tag. In History, use `Enter` for details or
`E` to edit a completed entry. Press Space to mark individual rows across
loaded pages, `B` to edit the marked entries, or `D` to review deletion. The
review shows descriptions, durations and the total before any entries change.
A new search, filter or reload clears the selection.

For a custom stop time, enter `HH:MM` for today, a local `YYYY-MM-DD HH:MM`
date and time, or an ISO timestamp with an offset. The end must be after the
timer started and at or before the current time.

An account or organization change also changes the active context in the
Solidtime CLI. Sessions that use Solidtime environment overrides show account
information with switching disabled.

In Projects, select a project and press `Enter` to see its tracked time and
tasks. Press `N` to add a task, `E` to edit the name or estimate, or `Space` to
review a task status change. Press `Enter` to confirm or `Esc` to cancel.
Estimates accept values such as `90m` or `1h30m`. Press `M` in Projects
to manage the selected project and its members. In project details, that menu
also moves the selected task. Press `M` in Accounts to manage settings and
invitations for the active organization.

In Reports, use `F` to set the date range and `G` to switch between project
and task grouping. Enter opens History with the same dates and selected group
across the organization. Esc returns to the report. Changes to entries in
the drilldown are reflected in the report when you return.

My week includes completed entries for the active member. It puts each entry's
duration on the local calendar day when the entry started. When you change an
existing entry's tags, the CLI requires at least one tag in the replacement list.

## Actions

Press `:` in the dashboard and search by command or description. Open an
action with Enter. Use Tab to move between fields and Space to toggle a flag.
On supported entity fields, F2 opens a searchable list of names. For fields
that accept multiple selections, use Tab in the list to mark items and Enter
to apply them. Existing names and IDs are kept when you open the picker.
When the form has a project filter, the task picker uses the same projects.
For fields that accept several values, separate them with commas or enter a
JSON array. Enter runs read-only actions and opens a confirmation for changes.
Enable `dry-run` where available to preview the change.

Use Actions for bulk editing, reports and grouping, filtering time entries by
member, timer labels, project and task maintenance, customers, tags, members,
project assignments, invitations, and account or organization settings.
Results can be scrolled with the arrow keys. Esc returns to the form and then
to the action list. In the dashboard and History, `D` reviews the selected
entry deletion or discards a selected local timer after confirmation.

The action list and form fields come from the bundled CLI. The built-in
dashboard, History and weekly views remain shortcuts to commonly used tasks.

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

From the repository root, install npm dependencies and run both suites.

```sh
npm ci
npm test
./tui/scripts/check.sh
```

The TUI check needs Rust with rustfmt and Clippy, and Python 3. It runs the
Rust checks, stages the CLI from the checkout in the same layout as the release
archive, and drives the dashboard in a pseudoterminal. The integration test
uses a temporary account and timer store and the CLI suite's mock server.

The CLI follows the `upstream/main` history. Keep TUI changes under `tui/`
and run both suites when updating the integration branch from upstream. The
TUI version comes from `tui/Cargo.toml`.

### Build a macOS archive

On macOS, install the Xcode command-line tools and Python 3. From the
repository root:

```sh
npm ci
rustup target add aarch64-apple-darwin x86_64-apple-darwin
./tui/scripts/package-macos.sh
```

### Build a Linux archive

Run this on Linux for the architecture you want to package. Use a musl-capable
linker and install Git, Node.js with npm, Python 3, and GNU binutils for
`readelf`. Alpine Linux with Rust and the `build-base` package provides a
native musl toolchain. From the repository root:

```sh
npm ci
rustup target add "$(uname -m)-unknown-linux-musl"
./tui/scripts/package-linux.sh
```

Both scripts build the CLI from the current checkout using its lockfile. The
archive and SHA-256 checksum go to `tui/target/packages` by default. Pass an
output directory as the first argument to write them elsewhere.

### Build a Windows ZIP

On Windows x64, install Git for Windows, the Visual Studio C++ build tools,
Rust, Node.js with npm, and Python 3. Run these commands from Git Bash in the
repository root:

```sh
npm ci
rustup target add x86_64-pc-windows-msvc
./tui/scripts/package-windows.sh
```

The ZIP and SHA-256 checksum go to `tui/target/packages` by default. To run
the Windows package check, install `pywinpty==3.0.3` and run
`tui/scripts/verify-windows-package.ps1` with the path to the ZIP.

### Release the dashboard

Set the dashboard version in `tui/Cargo.toml` and `tui/Cargo.lock` and add
a matching section to the [dashboard changelog](CHANGELOG.md). Run the
**TUI Release** workflow manually to build and verify all four archives
and retrieve them as workflow artifacts. A push of the matching
`tui-v<version>` tag publishes the checked archives and checksums as a
dashboard release. The CLI release page's Latest link stays on the CLI
channel.

The workflow installs the actual archives into temporary prefixes and
drives the dashboard with the local mock server on Linux x86_64, Linux
ARM64, Apple Silicon, and Intel macOS. On Windows x64 it checks the portable
launcher and stops a dummy timer in a Windows pseudoconsole. To verify a
macOS or Linux package from the checkout that produced it, use
`./tui/scripts/verify-package.sh /path/to/archive.tar.gz`.
