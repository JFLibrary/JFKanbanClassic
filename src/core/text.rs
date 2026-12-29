// text -- the workspace file: strict reading, validation, and writing byte for byte as the .NET
// edition's System.Text.Json does (indented, camel case, its default escaping)

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use jflib::formats::json::{self, Limits, Value};

use super::doc::{Document, Entity, MAX_MS, SCHEMA_VERSION, Stamp, TaskData, Versioned, as_guids, as_int, field};
use super::guid::Guid;
use super::{Error, Result};

/// a file of a later app
pub const NEWER: &str = "This workspace uses an unsupported format version. Update the app before opening it.";

/// the size limit of a file, read or written
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
const LIMITS: Limits = Limits { bytes: MAX_BYTES, depth: 32, values: 16 << 20, string_bytes: MAX_BYTES, members: 4 << 20 };

pub fn too_large() -> Error {
    Error::data("The workspace exceeds the 64 MB safety limit.")
}

fn invalid() -> Error {
    Error::data("The workspace file is not valid Kanban Tasker JSON.")
}

pub fn parse(bytes: &[u8]) -> Result<Document> {
    if bytes.len() > MAX_BYTES {
        return Err(too_large());
    }
    let root = json::parse_with_limits(bytes, LIMITS).map_err(|e| {
        if e.kind == "duplicate_key" { Error::data("Duplicate JSON property.") } else { invalid() }
    })?;
    let missing = |name: &str| Error::data(format!("Missing workspace property: {name}."));
    root.as_object().ok_or_else(invalid)?;
    for name in ["schemaVersion", "documentId", "boards", "columns", "tasks"] {
        root.get(name).ok_or_else(|| missing(name))?;
    }
    match root.get("schemaVersion").and_then(as_int).ok_or_else(invalid)? as i64 {
        1 => {
            let m = "This data file uses the previous format. Create a new data file for this version of Kanban Tasker.";
            return Err(Error::data(m));
        }
        SCHEMA_VERSION => {}
        _ => {
            return Err(Error::data(NEWER));
        }
    }
    root.get("groups").ok_or_else(|| missing("groups"))?;
    // the types of the members; an unknown one is refused
    let mut d = Document { id: Guid::EMPTY, groups: Vec::new(), boards: Vec::new(), columns: Vec::new(), tasks: Vec::new() };
    for (k, v) in root.as_object().unwrap_or(&[]) {
        match k.as_str() {
            "schemaVersion" => {}
            "documentId" => d.id = guid(v)?,
            "groups" => d.groups = entities(v)?,
            "boards" => d.boards = entities(v)?,
            "columns" => d.columns = entities(v)?,
            "tasks" => d.tasks = entities(v)?,
            _ => return Err(invalid()),
        }
    }
    d.sort();
    validate(&d)?;
    Ok(d)
}

/// the document id of any JSON file (None: not one of ours, or not readable)
pub fn document_id(bytes: &[u8]) -> Option<Guid> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    json::parse_with_limits(bytes, LIMITS).ok()?.get("documentId")?.as_str().and_then(Guid::parse)
}

fn guid(v: &Value) -> Result<Guid> {
    v.as_str().and_then(Guid::parse).ok_or_else(invalid)
}

fn entities(v: &Value) -> Result<Vec<Entity>> {
    if *v == Value::Null {
        return Err(Error::data("Invalid workspace header."));
    }
    v.as_array().ok_or_else(invalid)?.iter().map(entity).collect()
}

fn entity(v: &Value) -> Result<Entity> {
    if *v == Value::Null {
        return Err(Error::data("Missing or duplicate entry ID."));
    }
    let mut e = Entity { id: Guid::EMPTY, board: Guid::EMPTY, created: Stamp::default(), deleted: None, fields: BTreeMap::new() };
    for (k, v) in v.as_object().ok_or_else(invalid)? {
        match k.as_str() {
            "id" => e.id = guid(v)?,
            "boardId" => e.board = guid(v)?,
            "created" => e.created = stamp(v)?,
            "deleted" => e.deleted = if *v == Value::Null { None } else { Some(stamp(v)?) },
            "fields" => {
                if *v == Value::Null {
                    return Err(Error::data("Missing or duplicate entry ID."));
                }
                for (name, v) in v.as_object().ok_or_else(invalid)? {
                    let name = field::known(name).ok_or_else(unsupported)?;
                    e.fields.insert(name, versioned(v)?);
                }
            }
            _ => return Err(invalid()),
        }
    }
    Ok(e)
}

fn unsupported() -> Error {
    Error::data("An entry has missing or unsupported fields.")
}

fn versioned(v: &Value) -> Result<Versioned> {
    if *v == Value::Null {
        return Err(Error::data("Missing field value."));
    }
    let (mut s, mut value) = (Stamp::default(), None);
    for (k, v) in v.as_object().ok_or_else(invalid)? {
        match k.as_str() {
            "stamp" => s = stamp(v)?,
            "value" => value = Some(v.clone()),
            _ => return Err(invalid()),
        }
    }
    let value = value.ok_or_else(|| Error::data("Missing field value."))?;
    Ok(Versioned { stamp: s, value })
}

fn stamp(v: &Value) -> Result<Stamp> {
    let mut s = Stamp::default();
    for (k, v) in v.as_object().ok_or_else(invalid)? {
        match k.as_str() {
            "milliseconds" => s.ms = v.as_i64().ok_or_else(invalid)?,
            "counter" => s.counter = v.as_i64().ok_or_else(invalid)?,
            "deviceId" => s.device = guid(v)?,
            _ => return Err(invalid()),
        }
    }
    Ok(s)
}

// ---------------------------------------------------------------- validation

pub fn validate(d: &Document) -> Result<()> {
    let bad = |m: &str| Err(Error::data(m));
    if d.id.is_empty() {
        return bad("Invalid workspace header.");
    }
    let mut ids = BTreeSet::new();
    for e in d.entities() {
        if e.id.is_empty() || !ids.insert(e.id) {
            return bad("Missing or duplicate entry ID.");
        }
        check_stamp(&e.created)?;
        e.deleted.iter().try_for_each(check_stamp)?;
        e.fields.values().try_for_each(|f| check_stamp(&f.stamp))?;
    }
    for g in &d.groups {
        check_fields(g, field::GROUP)?;
        if !g.board.is_empty() {
            return bad("A group cannot belong to a board.");
        }
        check_text(g, field::NAME, true)?;
    }
    let groups: BTreeSet<Guid> = d.groups.iter().map(|g| g.id).collect();
    for b in &d.boards {
        check_fields(b, field::BOARD)?;
        if !b.board.is_empty() {
            return bad("A board cannot belong to another board.");
        }
        if *b.get(field::GROUP_ID) != Value::Null && !groups.contains(&guid(b.get(field::GROUP_ID))?) {
            return bad("A board references an unknown group.");
        }
        check_text(b, field::NAME, true)?;
        check_text(b, field::NOTES, false)?;
        check_order(b)?;
    }
    let boards: BTreeSet<Guid> = d.boards.iter().map(|b| b.id).collect();
    for c in &d.columns {
        check_fields(c, field::COLUMN)?;
        if !boards.contains(&c.board) {
            return bad("A column references an unknown board.");
        }
        check_text(c, field::NAME, true)?;
        check_order(c)?;
        if as_int(c.get(field::LIMIT)).ok_or_else(invalid)? < 0 {
            return bad("Column limits cannot be negative.");
        }
    }
    let columns: BTreeMap<Guid, Guid> = d.columns.iter().map(|c| (c.id, c.board)).collect();
    for t in &d.tasks {
        check_fields(t, field::TASK)?;
        // (null texts and tags have messages of their own)
        if *t.get(field::TAGS) == Value::Null || t.get(field::TAGS).as_array().is_some_and(|a| a.contains(&Value::Null)) {
            return bad("Invalid task fields.");
        }
        for f in [field::TITLE, field::DESCRIPTION] {
            if *t.get(f) == Value::Null {
                return Err(Error::data(format!("Invalid {f}.")));
            }
        }
        if *t.get(field::PRIORITY) == Value::Null {
            return bad("Invalid task fields.");
        }
        let v = TaskData::read(t).ok_or_else(invalid)?;
        if columns.get(&v.column) != Some(&t.board) {
            return bad("A task references an unknown column or board.");
        }
        check_text(t, field::TITLE, true)?;
        if !is_priority(&v.priority) || v.reminder.is_some_and(|m| m < 0) {
            return bad("Invalid task fields.");
        }
    }
    Ok(())
}

pub fn is_priority(s: &str) -> bool {
    matches!(s, "Low" | "Medium" | "High")
}

fn check_stamp(s: &Stamp) -> Result<()> {
    if s.device.is_empty() || s.counter < 0 || !(0..=MAX_MS).contains(&s.ms) {
        return Err(Error::data("Invalid change timestamp."));
    }
    Ok(())
}

fn check_fields(e: &Entity, fields: &[&str]) -> Result<()> {
    if e.fields.len() != fields.len() || !fields.iter().all(|f| e.fields.contains_key(f)) {
        return Err(unsupported());
    }
    Ok(())
}

fn check_text(e: &Entity, f: &str, required: bool) -> Result<()> {
    match e.get(f) {
        Value::String(s) if !required || !s.trim().is_empty() => Ok(()),
        Value::String(_) | Value::Null => Err(Error::data(format!("Invalid {f}."))),
        _ => Err(invalid()),
    }
}

fn check_order(e: &Entity) -> Result<()> {
    let bad = || Error::data("Invalid item order.");
    if *e.get(field::ORDER) == Value::Null {
        return Err(bad());
    }
    let v = as_guids(e.get(field::ORDER)).ok_or_else(invalid)?;
    let set: BTreeSet<&Guid> = v.iter().collect();
    if set.len() != v.len() || v.iter().any(Guid::is_empty) { Err(bad()) } else { Ok(()) }
}

// ---------------------------------------------------------------- writing

/// the file of a valid document
pub fn serialize(d: &Document) -> Result<Vec<u8>> {
    validate(d)?;
    let mut w = Writer { out: String::new(), depth: 0, first: true };
    w.open('{');
    w.key("schemaVersion");
    w.out.push_str(&SCHEMA_VERSION.to_string());
    w.key("documentId");
    w.string(&d.id.to_string());
    for (name, list) in [("groups", &d.groups), ("boards", &d.boards), ("columns", &d.columns), ("tasks", &d.tasks)] {
        w.key(name);
        w.open('[');
        for e in list {
            w.item();
            w.entity(e);
        }
        w.close(']');
    }
    w.close('}');
    if w.out.len() > MAX_BYTES { Err(too_large()) } else { Ok(w.out.into_bytes()) }
}

struct Writer {
    out: String,
    depth: usize,
    // nothing written in this container yet
    first: bool,
}

impl Writer {
    fn open(&mut self, c: char) {
        self.out.push(c);
        self.depth += 1;
        self.first = true;
    }

    fn close(&mut self, c: char) {
        self.depth -= 1;
        if !self.first {
            self.line();
        }
        self.out.push(c);
        self.first = false;
    }

    fn line(&mut self) {
        self.out.push('\n');
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }

    // the next element: a comma after the one before, a line of its own
    fn item(&mut self) {
        if !self.first {
            self.out.push(',');
        }
        self.first = false;
        self.line();
    }

    fn key(&mut self, name: &str) {
        self.item();
        self.string(name);
        self.out.push_str(": ");
    }

    fn entity(&mut self, e: &Entity) {
        self.open('{');
        self.key("id");
        self.string(&e.id.to_string());
        self.key("boardId");
        self.string(&e.board.to_string());
        self.key("created");
        self.stamp(&e.created);
        self.key("deleted");
        match &e.deleted {
            Some(s) => self.stamp(s),
            None => self.out.push_str("null"),
        }
        self.key("fields");
        self.open('{');
        for (name, f) in &e.fields {
            self.key(name);
            self.open('{');
            self.key("stamp");
            self.stamp(&f.stamp);
            self.key("value");
            self.value(&f.value);
            self.close('}');
        }
        self.close('}');
        self.close('}');
    }

    fn stamp(&mut self, s: &Stamp) {
        self.open('{');
        self.key("milliseconds");
        self.out.push_str(&s.ms.to_string());
        self.key("counter");
        self.out.push_str(&s.counter.to_string());
        self.key("deviceId");
        self.string(&s.device.to_string());
        self.close('}');
    }

    fn value(&mut self, v: &Value) {
        match v {
            Value::Null => self.out.push_str("null"),
            Value::Bool(b) => self.out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => self.out.push_str(n.as_str()),
            Value::String(s) => self.string(s),
            Value::Array(a) => {
                self.open('[');
                for v in a {
                    self.item();
                    self.value(v);
                }
                self.close(']');
            }
            Value::Object(o) => {
                self.open('{');
                for (k, v) in o {
                    self.key(k);
                    self.value(v);
                }
                self.close('}');
            }
        }
    }

    // System.Text.Json's default encoder: ASCII only, without the characters HTML gives a meaning
    fn string(&mut self, s: &str) {
        self.out.push('"');
        for c in s.chars() {
            match c {
                '\\' => self.out.push_str("\\\\"),
                '\n' => self.out.push_str("\\n"),
                '\r' => self.out.push_str("\\r"),
                '\t' => self.out.push_str("\\t"),
                '\u{8}' => self.out.push_str("\\b"),
                '\u{c}' => self.out.push_str("\\f"),
                ' '..='~' if !matches!(c, '"' | '&' | '\'' | '+' | '<' | '>' | '`') => self.out.push(c),
                _ => {
                    for u in c.encode_utf16(&mut [0; 2]) {
                        self.out.push_str(&format!("\\u{u:04X}"));
                    }
                }
            }
        }
        self.out.push('"');
    }
}
