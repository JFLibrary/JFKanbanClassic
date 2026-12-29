// doc -- the document: entities with versioned fields, change stamps and the clock that makes them

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use jflib::formats::json::Value;
use jflib::plat;

use super::date::{Date, Time, parse_instant};
use super::guid::Guid;
use super::{Error, Result};

/// the format of the file
pub const SCHEMA_VERSION: i64 = 2;
/// the last millisecond of the year 9999
pub const MAX_MS: i64 = 253_402_300_799_999;

/// when a value was written: the physical time orders concurrent edits, the counter keeps
/// causality, the device breaks ties
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Stamp {
    pub ms: i64,
    pub counter: i64,
    pub device: Guid,
}

/// makes the stamps of this device; never falls behind a stamp it has seen
pub struct Clock {
    device: Guid,
    last: Stamp,
    now: fn() -> i64,
}

/// ms since 1970
pub fn now_ms() -> i64 {
    plat::unix_time_ns().div_euclid(1_000_000)
}

impl Clock {
    pub fn new(device: Guid) -> Clock {
        Clock::with(device, now_ms)
    }

    pub fn with(device: Guid, now: fn() -> i64) -> Clock {
        Clock { device, last: Stamp::default(), now }
    }

    pub fn observe(&mut self, s: Stamp) {
        self.last = self.last.max(s);
    }

    pub fn observe_document(&mut self, d: &Document) {
        for e in d.entities() {
            self.observe(e.created);
            if let Some(s) = e.deleted {
                self.observe(s);
            }
            for f in e.fields.values() {
                self.observe(f.stamp);
            }
        }
    }

    pub fn next(&mut self) -> Result<Stamp> {
        let physical = (self.now)();
        let l = self.last;
        self.last = if physical > l.ms {
            Stamp { ms: physical, counter: 0, device: self.device }
        } else if l.counter < i64::MAX {
            Stamp { ms: l.ms, counter: l.counter + 1, device: self.device }
        } else if l.ms < MAX_MS {
            Stamp { ms: l.ms + 1, counter: 0, device: self.device }
        } else {
            return Err(Error::data("The change timestamp is exhausted. The data file was not modified."));
        };
        Ok(self.last)
    }
}

/// a field's value with the stamp of its last change
#[derive(Clone, PartialEq, Debug)]
pub struct Versioned {
    pub stamp: Stamp,
    pub value: Value,
}

/// the names of the fields
pub mod field {
    pub const NAME: &str = "name";
    pub const NOTES: &str = "notes";
    pub const ORDER: &str = "order";
    pub const LIMIT: &str = "limit";
    pub const GROUP_ID: &str = "groupId";
    pub const COLUMN_ID: &str = "columnId";
    pub const TITLE: &str = "title";
    pub const DESCRIPTION: &str = "description";
    pub const PRIORITY: &str = "priority";
    pub const TAGS: &str = "tags";
    pub const CREATED_AT: &str = "createdAt";
    pub const DUE_DATE: &str = "dueDate";
    pub const DUE_TIME: &str = "dueTime";
    pub const START_DATE: &str = "startDate";
    pub const FINISH_DATE: &str = "finishDate";
    pub const REMINDER_MINUTES: &str = "reminderMinutes";

    /// the fields of a group, a board, a column and a task, each exactly these
    pub const GROUP: &[&str] = &[NAME];
    pub const BOARD: &[&str] = &[NAME, NOTES, ORDER, GROUP_ID];
    pub const COLUMN: &[&str] = &[NAME, LIMIT, ORDER];
    pub const TASK: &[&str] = &[
        COLUMN_ID, TITLE, DESCRIPTION, PRIORITY, TAGS, CREATED_AT, DUE_DATE, DUE_TIME, START_DATE, FINISH_DATE,
        REMINDER_MINUTES,
    ];

    /// the name as a constant (None: no field has it)
    pub fn known(name: &str) -> Option<&'static str> {
        [GROUP, BOARD, COLUMN, TASK].iter().flat_map(|l| l.iter()).copied().find(|f| *f == name)
    }
}

/// a group, a board, a column or a task
#[derive(Clone, PartialEq, Debug)]
pub struct Entity {
    pub id: Guid,
    /// the board of a column or a task, else empty
    pub board: Guid,
    pub created: Stamp,
    /// the tombstone: a deleted entity stays in the file
    pub deleted: Option<Stamp>,
    /// sorted by name, as the file has them
    pub fields: BTreeMap<&'static str, Versioned>,
}

/// JSON of an id, a text, an optional value
pub fn json_guid(g: &Guid) -> Value {
    Value::String(g.to_string())
}

pub fn json_guids(v: &[Guid]) -> Value {
    Value::Array(v.iter().map(json_guid).collect())
}

pub fn json_text(s: &str) -> Value {
    Value::String(String::from(s))
}

pub fn json_opt<T>(v: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    v.map_or(Value::Null, f)
}

/// a whole number of 32 bits, as .NET reads an int
pub fn as_int(v: &Value) -> Option<i32> {
    match v {
        Value::Number(n) if n.as_str().bytes().all(|c| c.is_ascii_digit() || c == b'-') => n.as_i64().and_then(|n| i32::try_from(n).ok()),
        _ => None,
    }
}

/// a list of ids
pub fn as_guids(v: &Value) -> Option<Vec<Guid>> {
    v.as_array()?.iter().map(|g| g.as_str().and_then(Guid::parse)).collect()
}

impl Entity {
    pub fn new(board: Guid, created: Stamp) -> Entity {
        Entity { id: Guid::new(), board, created, deleted: None, fields: BTreeMap::new() }
    }

    pub fn get(&self, f: &str) -> &Value {
        self.fields.get(f).map_or(&Value::Null, |v| &v.value)
    }

    // the typed getters of a validated document; what does not fit reads as empty

    pub fn text(&self, f: &str) -> &str {
        self.get(f).as_str().unwrap_or("")
    }

    pub fn guid(&self, f: &str) -> Option<Guid> {
        self.get(f).as_str().and_then(Guid::parse)
    }

    pub fn guids(&self, f: &str) -> Vec<Guid> {
        as_guids(self.get(f)).unwrap_or_default()
    }

    pub fn int(&self, f: &str) -> Option<i32> {
        as_int(self.get(f))
    }

    pub fn name(&self) -> &str {
        self.text(field::NAME)
    }

    pub fn limit(&self) -> i32 {
        self.int(field::LIMIT).unwrap_or(0)
    }
}

/// a workspace: every list sorted by id, as the file has them
#[derive(Clone, PartialEq, Debug)]
pub struct Document {
    pub id: Guid,
    pub groups: Vec<Entity>,
    pub boards: Vec<Entity>,
    pub columns: Vec<Entity>,
    pub tasks: Vec<Entity>,
}

impl Document {
    pub fn new() -> Document {
        Document { id: Guid::new(), groups: Vec::new(), boards: Vec::new(), columns: Vec::new(), tasks: Vec::new() }
    }

    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.groups.iter().chain(&self.boards).chain(&self.columns).chain(&self.tasks)
    }

    /// the order of the file; two equal documents compare equal after it
    pub fn sort(&mut self) {
        for l in [&mut self.groups, &mut self.boards, &mut self.columns, &mut self.tasks] {
            l.sort_by_key(|e| e.id);
        }
    }

    pub fn board(&self, id: Guid) -> Option<&Entity> {
        self.boards.iter().find(|e| e.id == id)
    }

    pub fn column(&self, id: Guid) -> Option<&Entity> {
        self.columns.iter().find(|e| e.id == id)
    }

    pub fn task(&self, id: Guid) -> Option<&Entity> {
        self.tasks.iter().find(|e| e.id == id)
    }
}

/// a task's fields as values
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TaskData {
    /// empty: a new task
    pub id: Guid,
    pub board: Guid,
    pub column: Guid,
    pub title: String,
    pub description: String,
    pub priority: String,
    pub tags: Vec<String>,
    /// ms since 1970
    pub created: i64,
    pub due: Option<Date>,
    pub time: Option<Time>,
    pub start: Option<Date>,
    pub finish: Option<Date>,
    /// minutes before the due time
    pub reminder: Option<i32>,
}

impl Default for TaskData {
    fn default() -> TaskData {
        TaskData {
            id: Guid::EMPTY,
            board: Guid::EMPTY,
            column: Guid::EMPTY,
            title: String::new(),
            description: String::new(),
            priority: String::from("Low"),
            tags: Vec::new(),
            created: 0,
            due: None,
            time: None,
            start: None,
            finish: None,
            reminder: None,
        }
    }
}

// a value that may be null: Some(None) for null, None when it does not fit
fn opt<T>(v: &Value, f: impl FnOnce(&Value) -> Option<T>) -> Option<Option<T>> {
    if *v == Value::Null { Some(None) } else { f(v).map(Some) }
}

impl TaskData {
    /// these values where they differ from `original`, elsewhere those of `now`: what a save
    /// leaves when the task changed since its form was opened
    pub fn over(&self, original: &TaskData, now: &TaskData) -> TaskData {
        fn pick<T: Clone + PartialEq>(mine: &T, original: &T, now: &T) -> T {
            if mine != original { mine.clone() } else { now.clone() }
        }
        TaskData {
            id: now.id,
            board: now.board,
            created: now.created,
            column: pick(&self.column, &original.column, &now.column),
            title: pick(&self.title, &original.title, &now.title),
            description: pick(&self.description, &original.description, &now.description),
            priority: pick(&self.priority, &original.priority, &now.priority),
            tags: pick(&self.tags, &original.tags, &now.tags),
            due: pick(&self.due, &original.due, &now.due),
            time: pick(&self.time, &original.time, &now.time),
            start: pick(&self.start, &original.start, &now.start),
            finish: pick(&self.finish, &original.finish, &now.finish),
            reminder: pick(&self.reminder, &original.reminder, &now.reminder),
        }
    }

    /// the task does not end before it starts
    pub fn span_fits(&self) -> bool {
        !matches!((self.start, self.finish), (Some(s), Some(f)) if f < s)
    }

    /// a reminder has a time to count from
    pub fn reminder_fits(&self) -> bool {
        self.reminder.is_none() || self.due.is_some() && self.time.is_some()
    }

    /// the values of a task; None when one has the wrong type
    pub fn read(e: &Entity) -> Option<TaskData> {
        let date = |f: &str| opt(e.get(f), |v| v.as_str().and_then(Date::parse));
        let text = |f: &str| e.get(f).as_str().map(String::from);
        Some(TaskData {
            id: e.id,
            board: e.board,
            column: e.guid(field::COLUMN_ID)?,
            title: text(field::TITLE)?,
            description: text(field::DESCRIPTION)?,
            priority: text(field::PRIORITY)?,
            tags: e.get(field::TAGS).as_array()?.iter().map(|t| t.as_str().map(String::from)).collect::<Option<_>>()?,
            created: e.get(field::CREATED_AT).as_str().and_then(parse_instant)?,
            due: date(field::DUE_DATE)?,
            time: opt(e.get(field::DUE_TIME), |v| v.as_str().and_then(Time::parse))?,
            start: date(field::START_DATE)?,
            finish: date(field::FINISH_DATE)?,
            reminder: opt(e.get(field::REMINDER_MINUTES), as_int)?,
        })
    }

    /// the values of a task of a validated document
    pub fn of(e: &Entity) -> TaskData {
        TaskData::read(e).unwrap_or_default()
    }
}
