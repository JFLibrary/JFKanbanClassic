# Privacy — Kanban Tasker SoloSync (JFLib edition)

Last updated: 28 December 2026.

Kanban Tasker SoloSync has no account, advertising, telemetry or cloud storage of its own. It opens no
network connection: its permission manifest ([PERMISSIONS](PERMISSIONS)) has no network rule.

## Local files

The app reads and writes the JSON file you choose. It contains boards, optional board groups, notes, tasks,
tags, dates and synchronization metadata. The file is plain text, not encrypted by the app. Deletion markers
can retain old contents; deleting a card is not secure erasure.

To take in the copies a sync client may create, the app also reads the other `.json` files in the folder of
your data file. Files that do not belong to the same workspace are ignored.

The app's own folder holds `preferences.json` (the selected path, language, theme, board and group selection,
collapsed columns, which reminders were shown, and a random device identifier used to reconcile edits)
and **Recovery**: a local copy of the workspace and which file belongs to it. It is
`%LOCALAPPDATA%\KanbanTasker` on Windows, `~/.local/share/KanbanTasker` on Linux and
`~/Library/Application Support/KanbanTasker` on macOS; started with `--config DIR`, the app uses `DIR`
instead and keeps all of this, Recovery included, there. Recovery is not a backup history. Unsaved
form input exists in memory only.

## Synchronization and reminders

If you place the file in Nextcloud or another synchronized folder, that service handles transfer, retention
and backups under its own privacy policy.

Reminders are notifications of your operating system. It may show task titles and descriptions on the lock
screen and keep them in its notification list, according to your settings.

## Links and removal

*Open website* opens kanban.jfreund.org in your browser; its [privacy policy](https://jfreund.org/privacy)
applies there. *Report a bug on GitHub* and *Privacy policy* open your browser at GitHub, whose
[privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
applies to the visit. Do not post personal workspace files in public issues.

Uninstalling the app does not delete your data file or the app's own folder. To remove board information, also
consider Recovery files, conflict copies, backups and your sync provider's version history.
