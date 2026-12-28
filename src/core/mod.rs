// core -- the data model of Kanban Tasker, format 2, without any UI: the port of
// KanbanTasker.Core.  Files, merges and change stamps behave exactly like the .NET edition, so
// both editions can open the same file.
//
//   guid      Guid, the ids in the file
//   doc       Stamp, Clock, Entity, Document, TaskData, the field names
//   text      Document <-> JSON (strict reading, .NET's writing), validation
//   merge     the union of two copies: field registers and tombstones
//   view      what a user sees of a document: live groups, boards, columns, tasks in order
//   edit      Editor: one user action against a document
//   date      Date and Time of day as the file writes them, reminder times
//
// Errors are English message ids; the UI translates them (i18n::diagnostic).

pub mod date;
pub mod doc;
pub mod edit;
pub mod guid;
pub mod merge;
pub mod text;
pub mod view;

pub use date::{Date, Time};
pub use doc::{Clock, Document, Entity, TaskData, field};
#[cfg(test)]
use doc::{Stamp, Versioned};
pub use edit::Editor;
pub use guid::Guid;

use alloc::string::String;

/// why an action failed
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// an invalid input of the user (the stored state is untouched and stays "saved")
    pub input: bool,
    pub msg: String,
}

impl Error {
    /// invalid input: an empty title, a duplicate name
    pub fn input(msg: impl Into<String>) -> Error {
        Error { input: true, msg: msg.into() }
    }

    /// damaged data, a file that cannot be used, an entry that is gone
    pub fn data(msg: impl Into<String>) -> Error {
        Error { input: false, msg: msg.into() }
    }
}

pub type Result<T> = core::result::Result<T, Error>;

#[cfg(test)]
mod tests;
