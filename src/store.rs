// store -- the open workspace: the data file, its local recovery copy and the copies a sync client
// may leave beside it.  The port of KanbanTasker.Core.WorkspaceStore.
//
// Every change goes into the recovery copy first and then into the data file, each written beside
// the target, flushed and renamed over it.  Before each write the file is read again and merged,
// so what a sync client put there is taken in, not overwritten.  Between that check and the rename
// a moment remains in which another replacement is lost from the file (no system offers a rename
// on condition).  It is not lost for good: the device it came from has it in its recovery copy and
// merges it into the file at its next refresh or start.  A missing or damaged data file is never
// created anew or replaced: the last valid state stays readable and the next refresh tries again.
//
// A Store is used from worker threads (app.rs hands every action to one; the monitor refreshes in
// the background), so all of it sits behind one lock.  What the UI shows is a Snapshot.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

use jflib::crypto::sha2::sha256;
use jflib::plat;
use jflib::plat::sync::Mutex;

use crate::core::doc::now_ms;
use crate::core::merge::merge;
use crate::core::{Clock, Document, Editor, Error, Guid, Result, text};

/// how often the file is read even when nothing seems to have changed
pub const POLL_MS: i64 = 3000;
/// how often the monitor looks at the file's size and time
pub const LOOK_MS: u32 = 400;
/// the tries of a read (a sync client may be replacing the file), of a write, of a merge while the
/// file keeps changing
const READ_WAITS: [u32; 2] = [150, 300];
const WRITE_WAITS: [u32; 3] = [100, 250, 500];
const RECONCILE_TRIES: usize = 6;
/// after so many quick checks the files are read again although size and time are the same
const FULL_EVERY: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Closed,
    Saved,
    Pending,
    Error,
}

/// what the UI shows: the open document, its file and how it is stored
#[derive(Clone, Default)]
pub struct Snapshot {
    pub path: Option<String>,
    pub doc: Option<Arc<Document>>,
    pub state: State,
    /// an English message id, maybe with a detail behind it (i18n::diagnostic)
    pub message: String,
    /// counts every change of the above
    pub ver: u32,
}

/// one user action against the document
pub type Edit = dyn FnOnce(&mut Editor) -> Result<()> + Send;

pub struct Store {
    dir: String,
    inner: Mutex<Inner>,
    // the snapshot after the last action: the UI never waits for a disk
    shown: Mutex<Snapshot>,
    // a damaged recovery copy was set aside
    aside: AtomicBool,
}

struct Inner {
    clock: Clock,
    show: Snapshot,
    siblings: BTreeMap<String, Sibling>,
    // the recovery copy as last written or read
    recovery: Option<[u8; 32]>,
    // size and time of the data file and its siblings at the last reconciliation
    seen: Vec<(String, u64, i64)>,
    // the time of the data file's folder then
    folder: i64,
    checks: u32,
}

struct Sibling {
    size: u64,
    mtime: i64,
    hash: [u8; 32],
    doc: Option<Document>,
}

const READ_FAILED: &str = "The file could not be read.";
const WRITE_FAILED: &str = "The file could not be written.";
const GONE: &str = "The file no longer exists or is not available.";

fn read(path: &str) -> Result<Vec<u8>> {
    let mut tries = READ_WAITS.iter();
    loop {
        if plat::fs::stat(path).is_some_and(|m| m.size > text::MAX_BYTES as u64) {
            return Err(text::too_large());
        }
        if let Some(b) = plat::read_file(path) {
            // (it may have grown after its size was read)
            return if b.len() > text::MAX_BYTES { Err(text::too_large()) } else { Ok(b) };
        }
        match tries.next() {
            Some(ms) => plat::sleep_ms(*ms),
            None => return Err(Error::data(if plat::file_exists(path) == 0 { GONE } else { READ_FAILED })),
        }
    }
}

// replace: the file must be there; a deleted data file is not brought back
fn write_once(path: &str, bytes: &[u8], replace: bool) -> Result<()> {
    if replace && plat::file_exists(path) != 1 {
        return Err(Error::data(GONE));
    }
    if plat::write_file(path, bytes) { Ok(()) } else { Err(Error::data(WRITE_FAILED)) }
}

fn write(path: &str, bytes: &[u8]) -> Result<()> {
    let mut tries = WRITE_WAITS.iter();
    loop {
        let r = write_once(path, bytes, false);
        match (r, tries.next()) {
            (Err(_), Some(ms)) => plat::sleep_ms(*ms),
            (r, _) => return r,
        }
    }
}

/// a real file whose folder can be listed (not a document of Android's picker)
fn has_folder(path: &str) -> bool {
    !path.contains("://") && !plat::fs::parent(path).is_empty()
}

/// an absolute path with the system's separators
pub fn full_path(path: &str) -> String {
    full_path_in(&plat::cwd(), path)
}

/// the same, a relative path against `cwd`
pub fn full_path_in(cwd: &str, path: &str) -> String {
    if path.contains("://") {
        return String::from(path);
    }
    let absolute = path.starts_with('/') || cfg!(windows) && (path.starts_with('\\') || path.as_bytes().get(1) == Some(&b':'));
    let p = if absolute { String::from(path) } else { plat::fs::join(cwd, path) };
    normal(&p, cfg!(windows))
}

// without "." and "..", as .NET's Path.GetFullPath
fn normal(path: &str, windows: bool) -> String {
    let p = if windows { path.replace('/', "\\") } else { String::from(path) };
    let sep = if windows { "\\" } else { "/" };
    // what ".." does not leave: the server and its share, or the drive
    let (lead, keep) = match () {
        _ if windows && p.starts_with("\\\\") => ("\\\\", 2),
        _ if p.starts_with(sep) => (sep, 0),
        _ => ("", 1),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in p.split(sep) {
        match part {
            "" | "." => {}
            ".." if parts.len() > keep => _ = parts.pop(),
            ".." => {}
            _ => parts.push(part),
        }
    }
    let mut out = format!("{lead}{}", parts.join(sep));
    if windows && keep == 1 && parts.len() == 1 {
        out.push_str(sep);
    }
    out
}

impl Store {
    /// dir: the app's private folder for recovery copies
    pub fn new(dir: &str, device: Guid) -> Store {
        Store::with(dir, Clock::new(device))
    }

    pub fn with(dir: &str, clock: Clock) -> Store {
        let show = Snapshot { message: String::from("No data file open."), ..Snapshot::default() };
        let inner = Inner { clock, show, siblings: BTreeMap::new(), recovery: None, seen: Vec::new(), folder: 0, checks: 0 };
        let dir = full_path(dir);
        // a folder of the user alone; where the system cannot promise that (a share, a stick), an
        // ordinary one (a failure shows with the first write)
        if !plat::fs::mkdir_private(&dir) {
            plat::mkdir(&dir);
        }
        Store { dir, shown: Mutex::new(inner.show.clone()), inner: Mutex::new(inner), aside: AtomicBool::new(false) }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.shown.lock().clone()
    }

    /// whether a damaged recovery copy was set aside since the last call
    pub fn set_aside(&self) -> bool {
        self.aside.swap(false, Relaxed)
    }

    fn publish(&self, s: &Inner) {
        *self.shown.lock() = s.show.clone();
    }

    /// a new, empty workspace in a file that is not there yet or empty
    pub fn create(&self, path: &str) -> Result<()> {
        let mut s = self.inner.lock();
        let r = self.create_in(&mut s, path);
        // (a workspace that is open stays as it is: the caller reports what failed)
        if let (Err(e), None) = (&r, &s.show.doc) {
            s.status(State::Error, &e.msg);
        }
        self.publish(&s);
        r
    }

    fn create_in(&self, s: &mut Inner, path: &str) -> Result<()> {
        let path = self.check_path(path)?;
        let there = plat::file_exists(&path) != 0;
        if there && read(&path)?.iter().any(|b| !b.is_ascii_whitespace()) {
            return Err(Error::data("This file already contains data. Choose Open or use a new filename."));
        }
        let doc = Document::new();
        let bytes = text::serialize(&doc)?;
        write(&path, &bytes)?;
        s.recovery = None;
        self.save_recovery(s, doc.id, &bytes)?;
        self.remember_path(&path, doc.id)?;
        s.set_workspace(path, doc);
        s.status(State::Saved, "Saved locally.");
        Ok(())
    }

    pub fn open(&self, path: &str) -> Result<()> {
        let mut s = self.inner.lock();
        let before = s.show.doc.clone().map(|_| s.show.path.clone());
        let r = self.open_in(&mut s, path);
        // (the same for a file that could not be opened)
        if let (Err(e), false) = (&r, before == Some(s.show.path.clone())) {
            if s.show.doc.is_none() {
                self.load_last_good(&mut s, path);
            }
            let m = match s.show.doc {
                None => e.msg.clone(),
                Some(_) => format!("File unavailable; showing the last valid local recovery. {}", e.msg),
            };
            s.status(State::Error, &m);
        }
        self.publish(&s);
        r
    }

    fn open_in(&self, s: &mut Inner, path: &str) -> Result<()> {
        let path = self.check_path(path)?;
        let mut doc = text::parse(&read(&path)?)?;
        let recovery = self.recovery_path(doc.id);
        if plat::file_exists(&recovery) == 1 {
            match text::parse(&read(&recovery)?) {
                Ok(r) => doc = merge(&doc, &r)?,
                // a newer app wrote it: nothing for this one to touch
                Err(e) if e.msg == text::NEWER => return Err(e),
                // damaged: kept under another name, so that it does not lock the file out
                Err(e) => {
                    let aside = plat::fs::join(&self.dir, &format!("{}.damaged-{}.json", doc.id.simple(), now_ms()));
                    if !plat::rename(&recovery, &aside) {
                        return Err(e);
                    }
                    self.aside.store(true, Relaxed);
                }
            }
        }
        // the open workspace changes only once the file is valid
        self.remember_path(&path, doc.id)?;
        s.set_workspace(path, doc);
        self.reconcile(s)
    }

    /// one action: merged with what is on the disk, kept in the recovery copy, then in the file.
    /// Ok also when only the file could not be written: the action is safe and is written later
    pub fn commit(&self, edit: alloc::boxed::Box<Edit>) -> Result<()> {
        let mut s = self.inner.lock();
        let mut durable = false;
        let r = self.commit_in(&mut s, edit, &mut durable);
        let r = match r {
            // (an invalid input says nothing about the file)
            Err(e) if !e.input => {
                if durable {
                    let m = format!(
                        "Saved in local recovery; the data file could not be updated. Retrying automatically. {}",
                        e.msg
                    );
                    s.status(State::Error, &m);
                    Ok(())
                } else {
                    s.status(State::Error, &format!("Not saved to the data file: {}", e.msg));
                    Err(e)
                }
            }
            r => r,
        };
        self.publish(&s);
        r
    }

    fn commit_in(&self, s: &mut Inner, edit: alloc::boxed::Box<Edit>, durable: &mut bool) -> Result<()> {
        if s.show.doc.is_none() {
            return Err(Error::data("Open a data file first."));
        }
        // a missing or damaged file stops the action here
        self.reconcile(s)?;
        let Some(current) = s.show.doc.clone() else { return Ok(()) };
        let mut next = (*current).clone();
        s.clock.observe_document(&next);
        edit(&mut Editor::new(&mut next, &mut s.clock))?;
        text::validate(&next)?;
        if next != *current {
            let bytes = text::serialize(&next)?;
            self.save_recovery(s, next.id, &bytes)?;
            *durable = true;
            s.set_doc(next);
            s.status(State::Pending, "Saved in local recovery; writing the data file…");
            self.reconcile(s)?;
        }
        Ok(())
    }

    /// takes in what changed on the disk -> the snapshot is another one now
    pub fn refresh(&self) -> bool {
        let mut s = self.inner.lock();
        if s.show.doc.is_none() {
            return false;
        }
        let before = s.show.ver;
        // nothing changed since the last time: nothing to read
        s.checks += 1;
        if s.checks.is_multiple_of(FULL_EVERY) {
            // the copies beside it too: their contents are compared, not size and time
            s.siblings.values_mut().for_each(|c| c.mtime = i64::MIN);
        } else if s.show.state == State::Saved && s.look() == s.seen {
            return false;
        }
        if let Err(e) = self.reconcile(&mut s) {
            s.status(State::Error, &format!("File unavailable; last valid data kept. {}", e.msg));
        }
        self.publish(&s);
        s.show.ver != before
    }

    /// the monitor's quick look: whether size or time of the data file differ from the last time,
    /// or an entry of its folder came, went or was replaced (what else changes there waits for
    /// the next refresh)
    pub fn stirred(&self) -> bool {
        let Some(s) = self.inner.try_lock() else { return false };
        let Some(path) = &s.show.path else { return false };
        let now = plat::fs::stat(path).map(|m| (m.size, m.mtime_ns));
        let was = s.seen.first().filter(|f| f.0 == *path).map(|f| (f.1, f.2));
        now != was || folder_time(path) != s.folder
    }

    // ------------------------------------------------------------------ reconciliation

    fn reconcile(&self, s: &mut Inner) -> Result<()> {
        // a scanner or a sync client can hold the file for a moment: the whole step runs again, so
        // what arrived meanwhile is merged too
        let mut tries = WRITE_WAITS.iter();
        loop {
            match self.reconcile_once(s) {
                Err(e) if e.msg == WRITE_FAILED => match tries.next() {
                    Some(ms) => plat::sleep_ms(*ms),
                    None => {
                        self.looked(s);
                        return Err(e);
                    }
                },
                r => {
                    if r.is_err() {
                        self.looked(s);
                    }
                    return r;
                }
            }
        }
    }

    // after a failure: the monitor tries again at its usual pace, or when the file changes
    fn looked(&self, s: &mut Inner) {
        s.seen = s.look();
        s.folder = s.show.path.as_ref().map_or(0, |p| folder_time(p));
    }

    fn reconcile_once(&self, s: &mut Inner) -> Result<()> {
        let (Some(current), Some(path)) = (s.show.doc.clone(), s.show.path.clone()) else { return Ok(()) };
        let mut current = current;
        for _ in 0..RECONCILE_TRIES {
            let seen = s.look();
            let bytes = read(&path)?;
            let disk = text::parse(&bytes)?;
            let mut merged = merge(&current, &disk)?;
            s.merge_siblings(&mut merged, &path)?;
            let out = text::serialize(&merged)?;
            self.save_recovery(s, merged.id, &out)?;
            let same = merged == disk;
            s.clock.observe_document(&merged);
            if merged != *current {
                s.set_doc(merged);
                if let Some(d) = &s.show.doc {
                    current = d.clone();
                }
            }
            if !same {
                // replaced while it was read and merged: once more
                if read(&path)? != bytes {
                    continue;
                }
                write_once(&path, &out, true)?;
            }
            s.status(State::Saved, "Saved locally.");
            s.seen = if same { seen } else { s.look() };
            s.folder = folder_time(&path);
            return Ok(());
        }
        Err(Error::data("The file is changing frequently. Changes are kept in local recovery; retrying automatically."))
    }

    // ------------------------------------------------------------------ recovery

    fn recovery_path(&self, id: Guid) -> String {
        plat::fs::join(&self.dir, &format!("{}.recovery.json", id.simple()))
    }

    fn save_recovery(&self, s: &mut Inner, id: Guid, bytes: &[u8]) -> Result<()> {
        let path = self.recovery_path(id);
        let hash = sha256(bytes);
        if s.recovery == Some(hash) && plat::file_exists(&path) == 1 {
            return Ok(());
        }
        write(&path, bytes)?;
        s.recovery = Some(hash);
        Ok(())
    }

    // which workspace a path held, for the time the file is gone or damaged
    fn link_path(&self, path: &str) -> String {
        let p = if cfg!(windows) { path.to_uppercase() } else { String::from(path) };
        let hash: String = sha256(p.as_bytes()).iter().map(|b| format!("{b:02X}")).collect();
        plat::fs::join(&self.dir, &format!("path-{hash}.link"))
    }

    fn remember_path(&self, path: &str, id: Guid) -> Result<()> {
        let link = self.link_path(path);
        let text = id.to_string();
        if plat::read_file(&link).is_some_and(|b| b == text.as_bytes()) {
            return Ok(());
        }
        write(&link, text.as_bytes())
    }

    fn load_last_good(&self, s: &mut Inner, path: &str) {
        let path = full_path(path);
        let id = plat::read_file(&self.link_path(&path)).and_then(|b| Guid::parse(core::str::from_utf8(&b).ok()?.trim()));
        let Some(id) = id else { return };
        // (a damaged recovery copy is left as it is)
        if let Ok(d) = read(&self.recovery_path(id)).and_then(|b| text::parse(&b)) {
            if d.id == id {
                s.set_workspace(path, d);
            }
        }
    }

    fn check_path(&self, path: &str) -> Result<String> {
        let path = full_path(path);
        if self.holds(&path) {
            return Err(Error::data("Choose a data file outside the application's private recovery directory."));
        }
        Ok(path)
    }
}

impl Store {
    // whether a file lies in the folder of the recovery copies, also under another name of it
    fn holds(&self, path: &str) -> bool {
        let same_case = |s: &str| if cfg!(windows) { s.to_lowercase() } else { String::from(s) };
        if same_case(path).strip_prefix(&same_case(&self.dir)).is_some_and(|r| r.starts_with(['/', '\\'])) {
            return true;
        }
        let Some(own) = plat::dev_ino(&self.dir).filter(|_| has_folder(path)) else { return false };
        let mut at = path;
        loop {
            let up = plat::fs::parent(at);
            if up.is_empty() || up == at {
                return false;
            }
            if plat::dev_ino(up) == Some(own) {
                return true;
            }
            at = up;
        }
    }
}

impl Inner {
    fn status(&mut self, state: State, message: &str) {
        if self.show.state != state || self.show.message != message {
            self.show.state = state;
            self.show.message = String::from(message);
            self.show.ver = self.show.ver.wrapping_add(1);
        }
    }

    fn set_doc(&mut self, d: Document) {
        self.show.doc = Some(Arc::new(d));
        self.show.ver = self.show.ver.wrapping_add(1);
    }

    fn set_workspace(&mut self, path: String, d: Document) {
        self.siblings.clear();
        self.recovery = None;
        self.seen.clear();
        self.folder = 0;
        self.clock.observe_document(&d);
        self.show.path = Some(path);
        self.set_doc(d);
    }

    // size and time of the data file and of the JSON files beside it
    fn look(&self) -> Vec<(String, u64, i64)> {
        let Some(path) = &self.show.path else { return Vec::new() };
        let mut v = Vec::new();
        let mut add = |p: String| {
            if let Some(m) = plat::fs::stat(&p) {
                v.push((p, m.size, m.mtime_ns));
            }
        };
        add(path.clone());
        for p in siblings(path) {
            add(p);
        }
        v
    }

    fn merge_siblings(&mut self, d: &mut Document, path: &str) -> Result<()> {
        let list = siblings(path);
        self.siblings.retain(|p, _| list.contains(p));
        for p in list {
            let Some(m) = plat::fs::stat(&p) else { continue };
            if !self.siblings.get(&p).is_some_and(|c| c.size == m.size && c.mtime == m.mtime_ns) {
                let Ok(bytes) = read(&p) else { continue };
                let hash = sha256(&bytes);
                match self.siblings.get_mut(&p) {
                    Some(c) if c.hash == hash => (c.size, c.mtime) = (m.size, m.mtime_ns),
                    _ => {
                        // another JSON file, or a copy the sync client has not finished, is ignored
                        // until it changes; a damaged copy of this workspace is reported
                        let doc = if text::document_id(&bytes) == Some(d.id) { Some(text::parse(&bytes)?) } else { None };
                        self.siblings.insert(p.clone(), Sibling { size: m.size, mtime: m.mtime_ns, hash, doc });
                    }
                }
            }
            if let Some(o) = self.siblings.get(&p).and_then(|c| c.doc.as_ref()) {
                *d = merge(d, o)?;
            }
        }
        Ok(())
    }
}

// the folder of a file ("C:\\" for a file in the root of a drive: "C:" is another folder)
fn folder(path: &str) -> String {
    let dir = plat::fs::parent(path);
    if cfg!(windows) && dir.ends_with(':') { format!("{dir}\\") } else { String::from(dir) }
}

// when the folder's entries changed last (0: it has none that can be asked)
fn folder_time(path: &str) -> i64 {
    if !has_folder(path) {
        return 0;
    }
    plat::fs::stat(&folder(path)).map_or(0, |m| m.mtime_ns)
}

// the other *.json files of the data file's folder
fn siblings(path: &str) -> Vec<String> {
    if !has_folder(path) {
        return Vec::new();
    }
    let dir = &folder(path);
    let mut v: Vec<String> = plat::fs::read_dir(dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.kind != plat::fs::FileKind::Dir && e.name.len() > 5 && e.name.as_bytes()[e.name.len() - 5..].eq_ignore_ascii_case(b".json"))
        .map(|e| plat::fs::join(dir, &e.name))
        .filter(|p| p != path)
        .collect();
    v.sort();
    v
}

/// watches the open file on a thread of its own: refreshes when its size or time change, and every
/// POLL_MS; wakes the UI when that gave another snapshot
pub fn monitor(store: Arc<Store>) {
    let run = move || {
        let mut last = now_ms();
        loop {
            plat::sleep_ms(LOOK_MS);
            let now = now_ms();
            if now - last >= POLL_MS || now < last || store.stirred() {
                last = now;
                if store.refresh() {
                    plat::wake();
                }
            }
        }
    };
    let _ = plat::thread_spawn(0, alloc::boxed::Box::new(run)); // (runs until the program ends)
}

#[cfg(test)]
mod tests;
