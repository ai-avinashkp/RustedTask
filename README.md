# RustedTask

A fast, portable daily kanban task tracker for the desktop, written in Rust with [GPUI](https://www.gpui.rs/) (the UI framework behind the Zed editor).

[![Version](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2Fai-avinashkp%2FRustedTask%2Fmain%2FCargo.toml&query=%24.workspace.package.version&label=version&color=8b93ff)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)](https://www.rust-lang.org/)
[![GPUI](https://img.shields.io/badge/GPUI-0.2.2-5fe3a0)](https://crates.io/crates/gpui)
[![Platform](https://img.shields.io/badge/platform-Windows-0078D6?logo=windows)](#install)
[![Portable](https://img.shields.io/badge/portable-yes-45d9c2)](#where-your-data-lives)
[![License](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-ff7d97)](LICENSE.md)

## Screenshots

![Daily board with the date stepper and Today's task / Done columns](screenshots/board-empty-day.png)
*The daily board: step between days with ‹ / ›, or click the date to open the calendar.*

![Board showing three completed tasks with colored cards and time ranges](screenshots/board-completed-tasks.png)
*Completed tasks move to Done, keeping their color and start–end time.*

![Analysis page with streaks, a monthly heatmap and charts](screenshots/analysis-dashboard.png)
*Analysis: streaks, completion rate, a monthly heatmap, and weekly / monthly / yearly breakdowns.*

## Features

- **Daily board**: two columns, *Today's task* and *Done*, for the selected date.
- **Drag and drop**: reorder cards within a column, or drag across columns to mark done or reopen (with a confirm).
- **Tasks**: title, start and end time, and one of eight card colors.
- **Date navigation**: ‹ / › arrows step one day; the calendar popover marks days that have tasks.
- **Analysis page**: current and longest streak, completion rate, monthly heatmap, completions by week, month, year or all time, and a priority breakdown.
- **Light and dark themes**, plus zoom that scales the whole UI.
- **Remembers its window**: size and position are restored on the next launch.
- **Portable**: all data sits in plain JSON next to the executable. No account, no cloud, no telemetry.

### Keyboard shortcuts

| Keys | Action |
|---|---|
| `Ctrl` `+` / `Ctrl` `-` | Zoom in / out |
| `Ctrl` `0` | Reset zoom (or double-click the zoom %) |
| `Ctrl` `Shift` `T` | Toggle light / dark theme |
| `Enter` | Save the task dialog |
| `Esc` | Close the topmost dropdown, dialog or calendar |

## Install

**Installer (Windows):** download `rustedtask-<version>-x86_64.msi` from [Releases](https://github.com/ai-avinashkp/RustedTask/releases) and run it. It installs for the current user into `%LOCALAPPDATA%\Programs\RustedTask` (no admin prompt) and adds Start-menu and optional desktop shortcuts.

**Portable:** copy `RustedTask.exe` into any folder you can write to and run it.

## Where your data lives

RustedTask keeps everything in a `storage\` folder beside `RustedTask.exe`:

```
storage/
├── settings.json        # theme, zoom
├── window-state.json    # last window size / position
└── tasks/
    └── 2026-11.json     # one file per month
```

To move or back up your tasks, copy that folder. Upgrading or uninstalling with the MSI leaves it in place.

## Build from source

Requires a recent stable [Rust toolchain](https://rustup.rs/) (MSVC on Windows).

```sh
git clone https://github.com/ai-avinashkp/RustedTask.git
cd RustedTask
cargo run --release
```

The binary is written to `target/release/RustedTask(.exe)`. The project needs no `.cargo/config.toml`; the defaults are fine.

To build the Windows installer, see [PACKAGING.md](PACKAGING.md).

### Project layout

```
crates/
├── core/   # rustedtask-core: data model, JSON storage, analysis (no UI)
└── app/    # RustedTask: the GPUI desktop app + WiX installer template
assets/     # app icon
```

## License

[PolyForm Noncommercial 1.0.0](LICENSE.md). You may use, modify and share RustedTask for **personal and other noncommercial purposes**. **Commercial use is not permitted.** For a commercial license, open an issue to get in touch.

Copyright © 2026 Avinash Prajapati.
