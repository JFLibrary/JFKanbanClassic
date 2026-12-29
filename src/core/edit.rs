// edit -- one user action against the latest merged document.  Only fields whose value changes are
// written, so a remote edit of another field survives.

use alloc::vec::Vec;

use jflib::formats::json::Value;

use super::date::instant_text;
use super::doc::{Clock, Document, Entity, Stamp, TaskData, Versioned, field, json_guid, json_guids, json_opt, json_text};
use super::guid::Guid;
use super::text::is_priority;
use super::{Error, Result, view};

/// the columns of a new board
pub const NEW_COLUMNS: [&str; 5] = ["Backlog", "To Do", "In Progress", "Review", "Completed"];

pub struct Editor<'a> {
    pub doc: &'a mut Document,
    clock: &'a mut Clock,
    // every change of the action has one stamp, made by the first
    stamp: Option<Stamp>,
}

// the lists of a document stay sorted (merge and the comparison of documents rely on it)
impl Drop for Editor<'_> {
    fn drop(&mut self) {
        self.doc.sort();
    }
}

// equal but for the case, letter by letter (.NET's OrdinalIgnoreCase)
fn same_name(a: &str, b: &str) -> bool {
    fn up(c: char) -> char {
        let mut u = c.to_uppercase();
        match (u.next(), u.next()) {
            (Some(x), None) => x,
            _ => c,
        }
    }
    a.chars().map(up).eq(b.chars().map(up))
}

fn require(s: &str, msg: &str) -> Result<()> {
    if s.trim().is_empty() { Err(Error::input(msg)) } else { Ok(()) }
}

fn ids(v: &[&Entity]) -> Vec<Guid> {
    v.iter().map(|e| e.id).collect()
}

/// save_task: the form is right, but not together with what another device changed
pub const DATES_CHANGED: &str = "This task changed on another device, and its dates no longer fit together. The form now shows the current values. Check the dates and save again.";

/// a text was changed in its form: neither the text itself nor the blanks around it, which are cut
/// off, count when it is as it was (a file may hold a name with blanks)
fn edited(now: &str, old: &str) -> bool {
    now != old && now.trim() != old
}

/// where an entry goes that was put at `index` among the entries `seen` on the screen, now that the
/// document has the entries `now` (both without the entry itself): before the same neighbour, or
/// the next one still there; behind the last: at the end
pub fn place(seen: &[Guid], index: i64, now: &[Guid]) -> i64 {
    let from = index.clamp(0, seen.len() as i64) as usize;
    seen[from..].iter().find_map(|id| now.iter().position(|n| n == id)).map_or(i64::MAX, |k| k as i64)
}

impl<'a> Editor<'a> {
    pub fn new(doc: &'a mut Document, clock: &'a mut Clock) -> Editor<'a> {
        Editor { doc, clock, stamp: None }
    }

    fn stamp(&mut self) -> Result<Stamp> {
        match self.stamp {
            Some(s) => Ok(s),
            None => {
                let s = self.clock.next()?;
                self.stamp = Some(s);
                Ok(s)
            }
        }
    }

    // ------------------------------------------------------------------ groups

    pub fn create_group(&mut self, name: &str) -> Result<Guid> {
        self.check_group_name(Guid::EMPTY, name)?;
        let mut g = Entity::new(Guid::EMPTY, self.stamp()?);
        self.put(&mut g, field::NAME, json_text(name.trim()))?;
        let id = g.id;
        self.doc.groups.push(g);
        Ok(id)
    }

    pub fn rename_group(&mut self, id: Guid, name: &str) -> Result<()> {
        self.group(id)?;
        self.check_group_name(id, name)?;
        self.set(id, field::NAME, json_text(name.trim()))
    }

    pub fn delete_group(&mut self, id: Guid) -> Result<()> {
        self.group(id)?;
        let s = self.stamp()?;
        self.entity(id).deleted = Some(s);
        Ok(())
    }

    pub fn assign_group(&mut self, board: Guid, group: Option<Guid>) -> Result<()> {
        self.board(board)?;
        if let Some(g) = group {
            self.group(g)?;
        }
        self.set(board, field::GROUP_ID, json_opt(group, |g| json_guid(&g)))
    }

    // ------------------------------------------------------------------ boards

    pub fn create_board(&mut self, name: &str, notes: &str, group: Option<Guid>) -> Result<Guid> {
        require(name, "Board name cannot be empty.")?;
        if let Some(g) = group {
            self.group(g)?;
        }
        let mut b = Entity::new(Guid::EMPTY, self.stamp()?);
        self.put(&mut b, field::NAME, json_text(name.trim()))?;
        self.put(&mut b, field::NOTES, json_text(notes))?;
        self.put(&mut b, field::GROUP_ID, json_opt(group, |g| json_guid(&g)))?;
        self.put(&mut b, field::ORDER, json_guids(&[]))?;
        let id = b.id;
        self.doc.boards.push(b);
        for title in NEW_COLUMNS {
            self.create_column(id, title, 10)?;
        }
        Ok(id)
    }

    pub fn edit_board(&mut self, id: Guid, name: &str, notes: &str, old_name: &str, old_notes: &str) -> Result<()> {
        require(name, "Board name cannot be empty.")?;
        self.board(id)?;
        if edited(name, old_name) {
            self.set(id, field::NAME, json_text(name.trim()))?;
        }
        if notes != old_notes {
            self.set(id, field::NOTES, json_text(notes))?;
        }
        Ok(())
    }

    pub fn delete_board(&mut self, id: Guid) -> Result<()> {
        self.board(id)?;
        let s = self.stamp()?;
        self.entity(id).deleted = Some(s);
        for e in self.doc.columns.iter_mut().chain(&mut self.doc.tasks).filter(|e| e.board == id) {
            e.deleted.get_or_insert(s);
        }
        Ok(())
    }

    // ------------------------------------------------------------------ columns

    pub fn create_column(&mut self, board: Guid, name: &str, limit: i32) -> Result<Guid> {
        self.board(board)?;
        self.check_column(board, Guid::EMPTY, name, limit)?;
        let mut c = Entity::new(board, self.stamp()?);
        self.put(&mut c, field::NAME, json_text(name.trim()))?;
        self.put(&mut c, field::LIMIT, Value::i64(limit as i64))?;
        self.put(&mut c, field::ORDER, json_guids(&[]))?;
        let id = c.id;
        let mut order = ids(&view::columns(self.doc, board));
        order.push(id);
        self.doc.columns.push(c);
        self.set(board, field::ORDER, json_guids(&order))?;
        Ok(id)
    }

    pub fn edit_column(&mut self, id: Guid, name: &str, limit: i32, old_name: &str, old_limit: i32) -> Result<()> {
        let board = self.column(id)?;
        self.check_column(board, id, name, limit)?;
        if edited(name, old_name) {
            self.set(id, field::NAME, json_text(name.trim()))?;
        }
        if limit != old_limit {
            self.set(id, field::LIMIT, Value::i64(limit as i64))?;
        }
        Ok(())
    }

    /// the column to place `index` among the others
    pub fn move_column(&mut self, id: Guid, index: i64) -> Result<()> {
        let board = self.column(id)?;
        let mut order = ids(&view::columns(self.doc, board));
        order.retain(|c| *c != id);
        order.insert(index.clamp(0, order.len() as i64) as usize, id);
        self.set(board, field::ORDER, json_guids(&order))
    }

    pub fn delete_column(&mut self, id: Guid) -> Result<()> {
        let board = self.column(id)?;
        let s = self.stamp()?;
        self.entity(id).deleted = Some(s);
        for t in self.doc.tasks.iter_mut().filter(|t| t.board == board && t.guid(field::COLUMN_ID) == Some(id)) {
            t.deleted.get_or_insert(s);
        }
        Ok(())
    }

    // ------------------------------------------------------------------ tasks

    /// a new task (data.id empty), or the fields of an existing one that differ from `original`,
    /// the values its form was opened with
    pub fn save_task(&mut self, data: &TaskData, original: Option<&TaskData>) -> Result<Guid> {
        require(&data.title, "Task title cannot be empty.")?;
        if !is_priority(&data.priority) {
            return Err(Error::input("Choose a valid priority."));
        }
        if !data.span_fits() {
            return Err(Error::input("Finish date cannot be before start date."));
        }
        if !data.reminder_fits() {
            return Err(Error::input("A reminder needs a due date and time."));
        }
        let new = data.id.is_empty();
        let task = if new { None } else { Some(self.task(data.id)?.clone()) };
        // a move elsewhere meanwhile stays when this form did not change the column
        let column = match (&task, original) {
            (Some(t), Some(o)) if o.column == data.column => t.guid(field::COLUMN_ID).unwrap_or_default(),
            _ => data.column,
        };
        if self.column(column)? != data.board {
            return Err(Error::input("The task and column must belong to the same board."));
        }
        if task.as_ref().is_some_and(|t| t.board != data.board) {
            return Err(Error::input("A task cannot change boards."));
        }
        if !new && original.is_none() {
            return Err(Error::input("An existing task requires its original draft snapshot."));
        }
        // dates changed here have to fit those another device changed meanwhile (the .NET edition
        // looks at the form alone; a contradiction this form has no part in does not stop it)
        if let (Some(t), Some(o)) = (&task, original) {
            let after = data.over(o, &TaskData::of(t));
            let span = (data.start, data.finish) != (o.start, o.finish);
            let reminder = (data.due, data.time, data.reminder) != (o.due, o.time, o.reminder);
            if span && !after.span_fits() || reminder && !after.reminder_fits() {
                return Err(Error::input(DATES_CHANGED));
            }
        }
        let mut t = match task {
            Some(t) => t,
            None => Entity::new(data.board, self.stamp()?),
        };
        let blank = TaskData::default();
        let old = original.unwrap_or(&blank);
        let mut tags: Vec<&str> = Vec::new();
        for s in data.tags.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
            if !tags.contains(&s) {
                tags.push(s);
            }
        }
        let title = data.title.trim();
        let day = |d: Option<super::Date>| json_opt(d, |d| Value::String(d.text()));
        let edits = [
            (edited(&data.title, &old.title), field::TITLE, json_text(title)),
            (data.description != old.description, field::DESCRIPTION, json_text(&data.description)),
            (data.priority != old.priority, field::PRIORITY, json_text(&data.priority)),
            (data.tags != old.tags && tags != old.tags, field::TAGS, Value::Array(tags.iter().map(|s| json_text(s)).collect())),
            (data.due != old.due, field::DUE_DATE, day(data.due)),
            (data.time != old.time, field::DUE_TIME, json_opt(data.time, |t| Value::String(t.text()))),
            (data.start != old.start, field::START_DATE, day(data.start)),
            (data.finish != old.finish, field::FINISH_DATE, day(data.finish)),
            (data.reminder != old.reminder, field::REMINDER_MINUTES, json_opt(data.reminder, |m| Value::i64(m as i64))),
        ];
        for (changed, f, v) in edits {
            if new || changed {
                self.put(&mut t, f, v)?;
            }
        }
        let id = t.id;
        if new {
            let s = self.stamp()?;
            self.put(&mut t, field::COLUMN_ID, json_guid(&data.column))?;
            self.put(&mut t, field::CREATED_AT, Value::String(instant_text(s.ms)))?;
            let mut order = ids(&view::tasks(self.doc, column));
            order.push(id);
            self.doc.tasks.push(t);
            self.set(column, field::ORDER, json_guids(&order))?;
        } else {
            *self.entity(id) = t;
            if data.column != old.column {
                self.move_task(id, data.column, i64::MAX)?;
            }
        }
        Ok(id)
    }

    /// the task to place `index` among the others of a column
    pub fn move_task(&mut self, id: Guid, column: Guid, index: i64) -> Result<()> {
        let t = self.task(id)?;
        let (board, from) = (t.board, t.guid(field::COLUMN_ID).unwrap_or_default());
        if self.column(column)? != board {
            return Err(Error::input("Tasks can only move within their board."));
        }
        self.column(from)?;
        let others = |e: &Editor, c: Guid| -> Vec<Guid> {
            view::tasks(e.doc, c).iter().map(|t| t.id).filter(|t| *t != id).collect()
        };
        let mut order = others(self, column);
        order.insert(index.clamp(0, order.len() as i64) as usize, id);
        if from != column {
            let rest = others(self, from);
            self.set(from, field::ORDER, json_guids(&rest))?;
            self.set(id, field::COLUMN_ID, json_guid(&column))?;
        }
        self.set(column, field::ORDER, json_guids(&order))
    }

    pub fn delete_task(&mut self, id: Guid) -> Result<()> {
        self.task(id)?;
        let s = self.stamp()?;
        self.entity(id).deleted = Some(s);
        Ok(())
    }

    // ------------------------------------------------------------------ helpers

    // the value of a field when it differs
    fn put(&mut self, e: &mut Entity, f: &'static str, v: Value) -> Result<()> {
        if !e.fields.get(f).is_some_and(|c| c.value == v) {
            let stamp = self.stamp()?;
            e.fields.insert(f, Versioned { stamp, value: v });
        }
        Ok(())
    }

    fn set(&mut self, id: Guid, f: &'static str, v: Value) -> Result<()> {
        if *self.entity(id).get(f) != v {
            let stamp = self.stamp()?;
            self.entity(id).fields.insert(f, Versioned { stamp, value: v });
        }
        Ok(())
    }

    // an entity known to exist (the checks below come first)
    fn entity(&mut self, id: Guid) -> &mut Entity {
        let d = &mut *self.doc;
        let mut all = d.groups.iter_mut().chain(&mut d.boards).chain(&mut d.columns).chain(&mut d.tasks);
        all.find(|e| e.id == id).expect("a checked entity")
    }

    fn group(&self, id: Guid) -> Result<()> {
        if self.doc.groups.iter().any(|g| g.id == id && g.deleted.is_none()) {
            return Ok(());
        }
        Err(Error::data("This group was deleted. Choose another group."))
    }

    fn board(&self, id: Guid) -> Result<()> {
        view::board(self.doc, id).map(|_| ()).ok_or_else(|| Error::data("This board was deleted. Your draft has been kept."))
    }

    // the board of a live column
    fn column(&self, id: Guid) -> Result<Guid> {
        let gone = || Error::data("This column was deleted. Your draft has been kept.");
        let board = self.doc.column(id).filter(|c| c.deleted.is_none()).ok_or_else(gone)?.board;
        self.board(board)?;
        Ok(board)
    }

    fn task(&self, id: Guid) -> Result<&Entity> {
        view::task(self.doc, id).ok_or_else(|| Error::data("This task was deleted. Your draft has been kept."))
    }

    fn check_group_name(&self, id: Guid, name: &str) -> Result<()> {
        require(name, "Group name cannot be empty.")?;
        if view::groups(self.doc).iter().any(|g| g.id != id && same_name(g.name(), name.trim())) {
            return Err(Error::input("A group with this name already exists."));
        }
        Ok(())
    }

    fn check_column(&self, board: Guid, id: Guid, name: &str, limit: i32) -> Result<()> {
        require(name, "Column name cannot be empty.")?;
        if limit < 0 {
            return Err(Error::input("The task limit cannot be negative."));
        }
        if view::columns(self.doc, board).iter().any(|c| c.id != id && same_name(c.name(), name.trim())) {
            return Err(Error::input("This board already has a column with that name."));
        }
        Ok(())
    }
}
