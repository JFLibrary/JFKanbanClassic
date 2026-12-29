# Changelog

All notable changes are recorded here. The format follows
[Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/), versions follow
[Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

The first version of Kanban Tasker SoloSync written in Rust with [JFLib](https://jflib.org) 0.2.2.

### Added

- Boards, columns, cards and board groups with the dialogs, menus and drag and drop of the .NET edition,
  its four themes and five languages.
- The data file in format 2, shared with the .NET edition: merge by field, conflict copies, recovery.
- Windows, Linux and macOS from one source; the code also compiles for Android.

### Changed against the .NET edition

- Reminders ring while the app is open and catch up at the next start, instead of being scheduled in Windows.
- Dates that were changed here have to fit those another device changed meanwhile (a reminder needs its due
  time, a task does not end before it starts). Otherwise the form takes over the current values and asks again.
- A damaged recovery copy is set aside under another name instead of keeping a valid data file from opening.
- *App updates* opens [kanban.jfreund.org](https://kanban.jfreund.org), a link below it the bug reports on
  GitHub; the Microsoft Store, the update from a file and the offer to pin the app to the taskbar are gone.
- The first start takes the system's language when the app speaks it.
- Narrow windows: the board selector moves into a row of its own, the buttons of the header show icons.
