// The tests of the .NET edition's store (StorageTests, LiveSyncTests, InputSafetyTests)

use super::*;
use crate::core::{TaskData, field, view};
use alloc::boxed::Box;

struct Dir(String);

impl Dir {
    fn new() -> Dir {
        let d = format!("{}/kanban-test-{}", plat::temp_dir().unwrap(), Guid::new().simple());
        assert!(plat::mkdir(&format!("{d}/sync")));
        Dir(d)
    }
    fn file(&self) -> String {
        format!("{}/sync/test.kanban.json", self.0)
    }
    fn store(&self, device: u32) -> Store {
        Store::new(&format!("{}/recovery-{device}", self.0), Guid::of(device))
    }
    fn beside(&self, name: &str) -> String {
        format!("{}/sync/{name}", self.0)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn act(s: &Store, f: impl FnOnce(&mut Editor) -> Result<()> + Send + 'static) -> Result<()> {
    s.commit(Box::new(f))
}

fn doc(s: &Store) -> Arc<Document> {
    s.snapshot().doc.unwrap()
}

fn disk(d: &Dir) -> Document {
    text::parse(&plat::read_file(&d.file()).unwrap()).unwrap()
}

fn add_task(s: &Store, title: &'static str) {
    act(s, move |e| {
        let b = view::boards(e.doc)[0].id;
        let c = view::columns(e.doc, b)[0].id;
        e.save_task(&TaskData { board: b, column: c, title: title.into(), ..TaskData::default() }, None).map(|_| ())
    })
    .unwrap();
}

fn seeded(d: &Dir) -> Store {
    let s = d.store(1);
    s.create(&d.file()).unwrap();
    act(&s, |e| e.create_board("Work", "", None).map(|_| ())).unwrap();
    s
}

fn count(d: &Document) -> usize {
    view::all_tasks(d).len()
}

#[test]
fn create_commit_and_reopen() {
    let d = Dir::new();
    let s = seeded(&d);
    add_task(&s, "One");
    assert_eq!((s.snapshot().state, s.snapshot().message.as_str()), (State::Saved, "Saved locally."));
    assert_eq!(disk(&d), *doc(&s));
    let again = d.store(1);
    again.open(&d.file()).unwrap();
    assert_eq!(*doc(&again), *doc(&s));
    // no temporary files stay behind
    assert_eq!(plat::fs::read_dir(&format!("{}/sync", d.0)).unwrap().len(), 1);
}

#[test]
fn create_refuses_a_file_with_data_and_takes_an_empty_one() {
    let d = Dir::new();
    plat::write_file(&d.file(), b"{\"mine\":1}");
    let s = d.store(1);
    assert!(s.create(&d.file()).unwrap_err().msg.contains("already contains data"));
    assert_eq!(s.snapshot().state, State::Error);
    assert_eq!(plat::read_file(&d.file()).unwrap(), b"{\"mine\":1}");
    plat::write_file(&d.file(), b"");
    s.create(&d.file()).unwrap();
    assert!(s.create(&format!("{}/recovery-1/x.json", d.0)).unwrap_err().msg.contains("private recovery"));
}

#[test]
fn paths_are_compared_without_detours() {
    let unix = |p| normal(p, false);
    assert_eq!(unix("/a/./b//../c/x.json"), "/a/c/x.json");
    assert_eq!(unix("/../x\\y.json"), "/x\\y.json");
    let win = |p| normal(p, true);
    assert_eq!(win("C:/a/./b/../x.json"), "C:\\a\\x.json");
    assert_eq!(win("C:\\..\\..\\x.json"), "C:\\x.json");
    assert_eq!(win("C:\\a\\.."), "C:\\");
    assert_eq!(win("\\\\server\\share\\..\\..\\x.json"), "\\\\server\\share\\x.json");
    assert_eq!(full_path_in("/home/me", "../you/x.json"), "/home/you/x.json");
}

#[cfg(unix)]
#[test]
fn the_folder_of_the_recovery_copies_is_private_under_every_name() {
    use std::os::unix::fs::PermissionsExt;
    let d = Dir::new();
    // one that is there already, readable for others
    let dir = format!("{}/recovery-1", d.0);
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = seeded(&d);
    d.store(2);
    for n in [1, 2] {
        assert_eq!(std::fs::metadata(format!("{}/recovery-{n}", d.0)).unwrap().permissions().mode() & 0o777, 0o700);
    }
    std::os::unix::fs::symlink(&dir, d.beside("link")).unwrap();
    for p in ["recovery-1/x.json", "sync/../recovery-1/./x.json", "sync/link/x.json", "sync/link/sub/x.json"] {
        for r in [s.create(&format!("{}/{p}", d.0)), s.open(&format!("{}/{p}", d.0))] {
            assert!(r.unwrap_err().msg.contains("private recovery"), "{p}");
        }
    }
    // the open workspace is as it was
    assert_eq!((s.snapshot().state, s.snapshot().path), (State::Saved, Some(d.file())));
}

#[test]
fn a_damaged_recovery_copy_does_not_lock_the_file_out() {
    let d = Dir::new();
    let id = {
        let s = seeded(&d);
        add_task(&s, "Kept");
        doc(&s).id
    };
    let copy = format!("{}/recovery-1/{}.recovery.json", d.0, id.simple());
    plat::write_file(&copy, b"{broken");
    let s = d.store(1);
    s.open(&d.file()).unwrap();
    assert_eq!((count(&doc(&s)), s.snapshot().state, s.set_aside(), s.set_aside()), (1, State::Saved, true, false));
    // it is kept, beside a new one
    let kept = plat::fs::read_dir(&format!("{}/recovery-1", d.0)).unwrap().into_iter().find(|e| e.name.contains(".damaged-")).unwrap();
    assert_eq!(plat::read_file(&format!("{}/recovery-1/{}", d.0, kept.name)).unwrap(), b"{broken");
    assert!(text::parse(&plat::read_file(&copy).unwrap()).is_ok());
    // one of a later version is left alone
    let newer = String::from_utf8(plat::read_file(&copy).unwrap()).unwrap().replace("\"schemaVersion\": 2", "\"schemaVersion\": 3");
    plat::write_file(&copy, newer.as_bytes());
    let s = d.store(1);
    assert_eq!(s.open(&d.file()).unwrap_err().msg, text::NEWER);
    assert_eq!(plat::read_file(&copy).unwrap(), newer.as_bytes());
}

#[test]
fn a_file_that_cannot_be_opened_leaves_the_open_one_alone() {
    let d = Dir::new();
    let s = seeded(&d);
    plat::write_file(&d.beside("other.txt"), b"{broken");
    for r in [s.open(&d.beside("other.txt")), s.open(&d.beside("none.json")), s.create(&d.beside("other.txt"))] {
        assert!(r.is_err());
        assert_eq!((s.snapshot().state, s.snapshot().path), (State::Saved, Some(d.file())));
    }
}

#[test]
fn a_missing_or_damaged_file_does_not_keep_the_monitor_busy() {
    let d = Dir::new();
    let s = seeded(&d);
    let good = plat::read_file(&d.file()).unwrap();
    for bad in [None, Some(&b"{broken"[..])] {
        match bad {
            None => assert!(plat::delete(&d.file())),
            Some(b) => assert!(plat::write_file(&d.file(), b)),
        }
        assert!(s.stirred());
        s.refresh();
        assert_eq!(s.snapshot().state, State::Error);
        assert!(!s.stirred());
        plat::write_file(&d.file(), &good);
        assert!(s.stirred());
        s.refresh();
        assert_eq!((s.snapshot().state, s.stirred()), (State::Saved, false));
    }
}

#[test]
fn two_devices_take_turns() {
    let d = Dir::new();
    let a = seeded(&d);
    let b = d.store(2);
    b.open(&d.file()).unwrap();
    add_task(&b, "From B");
    assert!(a.refresh());
    assert_eq!(count(&doc(&a)), 1);
    add_task(&a, "From A");
    assert!(b.refresh());
    assert_eq!(*doc(&a), *doc(&b));
    assert!(!a.refresh() && !b.refresh());
}

#[test]
fn a_late_older_file_does_not_lose_changes() {
    let d = Dir::new();
    let s = seeded(&d);
    let old = plat::read_file(&d.file()).unwrap();
    add_task(&s, "New");
    plat::write_file(&d.file(), &old); // the sync client puts the old version back
    s.refresh();
    assert_eq!(count(&disk(&d)), 1);
    // also when the app was closed meanwhile: the recovery copy has it
    plat::write_file(&d.file(), &old);
    let again = d.store(1);
    again.open(&d.file()).unwrap();
    assert_eq!((count(&doc(&again)), count(&disk(&d))), (1, 1));
}

#[test]
fn a_conflict_copy_replaced_with_the_same_size_and_time_is_noticed() {
    let d = Dir::new();
    let s = seeded(&d);
    let b = d.store(2);
    let copy = d.beside("copy.json");
    plat::write_file(&copy, &plat::read_file(&d.file()).unwrap());
    b.open(&copy).unwrap();
    add_task(&b, "Aaaa");
    s.refresh();
    let was = plat::fs::stat(&copy).unwrap();
    act(&b, |e| {
        let t = TaskData::of(view::all_tasks(e.doc)[0]);
        e.save_task(&TaskData { title: "Bbbb".into(), ..t.clone() }, Some(&t)).map(|_| ())
    })
    .unwrap();
    assert!(plat::fs::set_times(&copy, was.mtime_ns, was.mtime_ns));
    assert_eq!(plat::fs::stat(&copy).unwrap().size, was.size);
    for _ in 0..FULL_EVERY {
        s.refresh();
    }
    assert_eq!(view::all_tasks(&doc(&s))[0].text(field::TITLE), "Bbbb");
}

#[test]
fn conflict_copies_are_merged_and_other_files_ignored() {
    let d = Dir::new();
    let s = seeded(&d);
    let b = d.store(2);
    let copy = d.beside("test.kanban (conflicted copy).JSON");
    plat::write_file(&copy, &plat::read_file(&d.file()).unwrap());
    b.open(&copy).unwrap();
    add_task(&b, "In the copy");
    plat::write_file(&d.beside("other.json"), b"{\"a\":[1,2]}");
    plat::write_file(&d.beside("half.json"), b"{\"documentId\":");
    s.refresh();
    assert_eq!((s.snapshot().state, count(&doc(&s)), count(&disk(&d))), (State::Saved, 1, 1));
    // a deletion here wins over the copy that still has the task
    let id = view::all_tasks(&doc(&s))[0].id;
    act(&s, move |e| e.delete_task(id)).unwrap();
    s.refresh();
    assert_eq!(count(&disk(&d)), 0);
}

#[test]
fn a_missing_file_is_not_brought_back() {
    let d = Dir::new();
    let s = seeded(&d);
    plat::delete(&d.file());
    let e = act(&s, |e| e.create_board("Lost", "", None).map(|_| ())).unwrap_err();
    assert!(!e.input);
    assert_eq!(s.snapshot().state, State::Error);
    assert!(s.snapshot().message.starts_with("Not saved to the data file: "));
    assert_eq!(plat::file_exists(&d.file()), 0);
    assert_eq!(view::boards(&doc(&s)).len(), 1);
    s.refresh();
    assert!(s.snapshot().message.starts_with("File unavailable; last valid data kept. "));
    // a start without the file shows the recovery copy
    let again = d.store(1);
    assert!(again.open(&d.file()).is_err());
    assert!(again.snapshot().message.starts_with("File unavailable; showing the last valid local recovery. "));
    assert_eq!(view::boards(&doc(&again)).len(), 1);
}

#[test]
fn a_damaged_file_is_not_replaced_and_heals() {
    let d = Dir::new();
    let s = seeded(&d);
    let good = plat::read_file(&d.file()).unwrap();
    plat::write_file(&d.file(), b"{ broken");
    s.refresh();
    assert_eq!(s.snapshot().state, State::Error);
    assert!(act(&s, |e| e.create_board("No", "", None).map(|_| ())).is_err());
    assert_eq!(plat::read_file(&d.file()).unwrap(), b"{ broken");
    plat::write_file(&d.file(), &good);
    assert!(s.refresh());
    assert_eq!(s.snapshot().state, State::Saved);
}

#[test]
fn another_workspace_under_the_same_name_is_refused() {
    let d = Dir::new();
    let s = seeded(&d);
    let other = Document::new();
    plat::write_file(&d.file(), &text::serialize(&other).unwrap());
    s.refresh();
    assert_eq!(s.snapshot().state, State::Error);
    assert_eq!(disk(&d), other);
    // choosing it opens it
    s.open(&d.file()).unwrap();
    assert_eq!(doc(&s).id, other.id);
}

#[test]
fn invalid_input_changes_neither_file_nor_state() {
    let d = Dir::new();
    let s = seeded(&d);
    let before = plat::read_file(&d.file()).unwrap();
    assert!(act(&s, |e| e.create_board(" ", "", None).map(|_| ())).unwrap_err().input);
    assert_eq!(s.snapshot().state, State::Saved);
    assert_eq!(plat::read_file(&d.file()).unwrap(), before);
}

#[test]
fn a_file_of_another_layout_is_not_rewritten() {
    // the .NET edition on Windows writes CRLF: the same document, no reason to write
    let d = Dir::new();
    let s = seeded(&d);
    let crlf = String::from_utf8(plat::read_file(&d.file()).unwrap()).unwrap().replace('\n', "\r\n");
    plat::write_file(&d.file(), crlf.as_bytes());
    s.refresh();
    s.open(&d.file()).unwrap();
    assert_eq!(plat::read_file(&d.file()).unwrap(), crlf.as_bytes());
    let name = doc(&s).boards[0].text(field::NAME).to_string();
    assert_eq!(name, "Work");
}

#[test]
fn a_change_is_noticed_by_size_or_time() {
    let d = Dir::new();
    let s = seeded(&d);
    assert!(!s.stirred());
    let b = d.store(2);
    b.open(&d.file()).unwrap();
    add_task(&b, "x");
    assert!(s.stirred());
    s.refresh();
    assert!(!s.stirred());
    // a conflict copy appears beside it
    plat::write_file(&d.beside("copy.json"), &plat::read_file(&d.file()).unwrap());
    assert!(s.stirred());
    s.refresh();
    assert!(!s.stirred());
}

#[test]
fn many_commits_from_two_threads_all_arrive() {
    let d = Dir::new();
    let s = Arc::new(seeded(&d));
    let t: std::vec::Vec<_> = (0..2)
        .map(|_| {
            let s = s.clone();
            std::thread::spawn(move || (0..10).for_each(|_| add_task(&s, "t")))
        })
        .collect();
    t.into_iter().for_each(|t| t.join().unwrap());
    assert_eq!(count(&disk(&d)), 20);
}
