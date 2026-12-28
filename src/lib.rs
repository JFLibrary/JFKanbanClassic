// Kanban Tasker SoloSync -- personal kanban boards in one local file: the JFLib edition.
//
// The rebuild of the .NET / WinUI 3 app https://github.com/Graphsto/Kanban-Tasker-Solosync (an
// edition of Hunter Johnson's Kanban Tasker, MIT) for Windows, Linux, macOS, Android and the
// browser.  Both editions read and write the same file format.
//
//   core/       the document: format, merge, edits (no UI)
//   store       the data file, its recovery copy, the copies of a sync client
//   app         the window, the actions
//   board       columns and cards, drag and drop
//   editor      the task editor beside the board
//   dialogs, settings, calendar, fields, reminders, lang, palette, prefs
//
// Command line: --config DIR (another folder for the settings), --open FILE, --demo (example data
// in memory), and JFLib's own (--theme, --scale, --shot, --script ..).
#![cfg_attr(not(test), no_std)]
#![deny(unsafe_code)]

extern crate alloc;

mod app;
mod board;
mod calendar;
mod core;
mod demo;
mod dialogs;
mod editor;
mod fields;
mod lang;
mod palette;
mod prefs;
mod reminders;
mod settings;
mod store;

use jflib::{style, ui};

ui::main!(ui::launch(&app::DESC, app::Kanban::new(), &style::STYLE));
