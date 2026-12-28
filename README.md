<p align="center">
  <img src="assets/logo.png" width="88" alt="Kanban Tasker logo">
</p>

# Kanban Tasker SoloSync

**[kanban.jfreund.org](https://kanban.jfreund.org)** · [jflib.org](https://jflib.org) · [Discord](https://discord.gg/cX3jUxVvTm)

A pragmatic kanban app for your own projects: organise tasks in columns, keep track of due dates and
take your boards between devices in one local JSON file. No account, no built-in cloud, no telemetry.

This is the edition written in Rust with [JFLib](https://github.com/JFLibrary/JFLib), the rebuild of the
[.NET / WinUI 3 app](https://github.com/Graphsto/Kanban-Tasker-Solosync): the same boards, dialogs and
themes and the same data file, as one small program without a runtime to install.

![A personal project with tasks arranged in four columns, shown in the dark theme](docs/images/board-dark.png)

## Features

- **Boards for different projects**, with notes and columns you rename, reorder and collapse. A column
  limit warns when too much is in progress, without getting in the way.
- **Board groups** (optional, *Settings → Advanced*): a second selector keeps work and personal boards apart.
- **Cards with the details you need**: description, priority, tags, start, finish and due dates, reminders.
- **Drag cards and columns.** The item follows the pointer; drop a card between others or on a column's
  heading. Every move is in the context menus too.
- **A calendar** highlights the days with due tasks and opens them.
- **Four themes** (Dark, Light, Light blue, Dark blue) or the system's choice; high contrast is respected.
- **Five languages**: English, Deutsch, Español, Français, Italiano. Your own texts stay as you wrote them.
- **One file.** Put it into a Nextcloud folder or another synced folder and use it on your other devices.

| Edit a task beside the board | See what is due |
| --- | --- |
| ![The task editor beside the board in the light blue theme](docs/images/task-details.png) | ![The calendar with highlighted due dates and the tasks of a day](docs/images/calendar.png) |

| Drag a card to another column | Board groups, in the dark blue theme |
| --- | --- |
| ![A dragged card follows the pointer, its target column is framed](docs/images/drag-and-drop.png) | ![The Projects group selected beside the board selector](docs/images/board-groups.png) |

## The data file

The app reads and writes **format 2**, byte for byte as the .NET edition does. Both can open the same
file, also in turns. A file of the earlier format 1 is refused, not converted.

*SoloSync* means one device at a time: save, let your sync client finish, then open the file on the next
device. The app still guards against late or overlapping copies. Before each write it reads the file again
and merges it field by field, takes in conflict copies (`*.json` of the same workspace in the same folder)
and keeps a recovery copy in its own folder. A missing or damaged file is never replaced; the last valid
state stays readable until the file is back. Recovery is no backup: keep your own.

**Reminders** are system notifications of the running app. Those that came due while it was closed appear
at the next start (up to a week later). This differs from the .NET edition, which hands them to Windows
ahead of time.

## Build and run

You need Rust through rustup (1.98 or later). JFLib comes from crates.io as the one dependency.

```sh
cargo run                        # build and start (Windows, Linux, macOS)
cargo run -- --demo              # with example data, in memory only
cargo build --release            # target/release/KanbanTasker
```

`--open FILE` opens a data file, `--config DIR` keeps settings and recovery copies in another folder;
JFLib adds `--theme`, `--scale` and more.

The tool `cargo jflib` (`cargo install cargo-jflib`) makes the packages, from any machine:

```sh
cargo jflib package              # a setup for Windows and a .deb, in target/jflib-package/
cargo jflib package --formats all
cargo jflib android              # an APK (needs the Android SDK and NDK)
```

### Tests

```sh
cargo test --lib --features jflib/std    # the data model, the store, languages
cargo jflib test                         # the window: every tests/*.uis
```

`src/lib.rs` names the modules; the data model in `src/core` knows no UI.

## Privacy and license

The app has no network access of its own: its [PERMISSIONS](PERMISSIONS) allow no connection, and JFLib
enforces them in its platform layer. See the [privacy policy](PRIVACY.md).

[MIT licensed](LICENSE). Original application and logo: copyright 2019 hjohnson12, from
[Kanban Tasker by Hunter Johnson](https://github.com/hjo12/kanban-tasker-uwp). This edition is
independent, not affiliated with or endorsed by its author. JFLib, its fonts and icons keep their own
terms; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
