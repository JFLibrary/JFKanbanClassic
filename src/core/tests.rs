// The tests of the .NET edition's core (MergeTests, GroupTests), and the byte format of the file.

use super::doc::{Clock, json_text};
use super::edit::{DATES_CHANGED, place};
use jflib::formats::json::Value;
use super::*;
use crate::core::merge::merge;
use alloc::vec::Vec;

fn at(ms: i64) -> fn() -> i64 {
    match ms {
        1000 => || 1000,
        2000 => || 2000,
        3000 => || 3000,
        4000 => || 4000,
        9000 => || 9000,
        _ => unreachable!(),
    }
}

/// one action of a device at a time
fn edit<T>(d: &mut Document, device: u32, ms: i64, f: impl FnOnce(&mut Editor) -> Result<T>) -> Result<T> {
    let mut c = Clock::with(Guid::of(device), at(ms));
    c.observe_document(d);
    f(&mut Editor::new(d, &mut c))
}

fn task(board: Guid, column: Guid, title: &str) -> TaskData {
    TaskData { board, column, title: title.into(), ..TaskData::default() }
}

/// a board "Work" with one task "Original" in its first column
pub fn example() -> (Document, Guid, Guid, Guid) {
    let mut d = Document::new();
    let board = edit(&mut d, 1, 1000, |e| e.create_board("Work", "Notes", None)).unwrap();
    let column = view::columns(&d, board)[0].id;
    let t = edit(&mut d, 1, 1000, |e| e.save_task(&task(board, column, "Original"), None)).unwrap();
    (d, board, column, t)
}

fn round_trip(d: &Document) -> Document {
    text::parse(&text::serialize(d).unwrap()).unwrap()
}

fn titles(d: &Document) -> Vec<&str> {
    view::all_tasks(d).iter().map(|t| t.text(field::TITLE)).collect()
}

#[test]
fn independent_fields_and_an_open_draft_preserve_remote_edits() {
    let (d, _, _, id) = example();
    let original = TaskData::of(&d.tasks[0]);
    let mut remote = d.clone();
    let new = TaskData { description: "Remote description".into(), ..original.clone() };
    edit(&mut remote, 2, 2000, |e| e.save_task(&new, Some(&original))).unwrap();
    let mut local = remote.clone();
    let new = TaskData { title: "Local title".into(), ..original.clone() };
    edit(&mut local, 1, 2000, |e| e.save_task(&new, Some(&original))).unwrap();
    let t = TaskData::of(merge(&remote, &local).unwrap().task(id).unwrap());
    assert_eq!((t.description.as_str(), t.title.as_str()), ("Remote description", "Local title"));
}

#[test]
fn a_field_that_was_not_edited_is_not_tidied_over_a_remote_edit() {
    let (mut d, board, column, id) = example();
    // (a file may hold what the forms would not write)
    for (f, v) in [(field::TITLE, json_text(" A ")), (field::TAGS, Value::Array([" x", "x", ""].map(json_text).to_vec()))] {
        d.tasks[0].fields.get_mut(f).unwrap().value = v;
    }
    d.columns[0].fields.get_mut(field::NAME).unwrap().value = json_text(" C ");
    let original = TaskData::of(&d.tasks[0]);
    let remote = TaskData { title: "Remote".into(), tags: alloc::vec!["remote".into()], ..original.clone() };
    edit(&mut d, 2, 2000, |e| e.save_task(&remote, Some(&original))).unwrap();
    edit(&mut d, 2, 2000, |e| e.edit_column(column, "Remote", 10, " C ", 10)).unwrap();
    let local = TaskData { description: "Local".into(), ..original.clone() };
    edit(&mut d, 1, 3000, |e| e.save_task(&local, Some(&original))).unwrap();
    edit(&mut d, 1, 3000, |e| e.edit_column(column, " C ", 5, " C ", 10)).unwrap();
    let t = TaskData::of(d.task(id).unwrap());
    assert_eq!((t.title.as_str(), t.description.as_str(), t.tags.join("|").as_str()), ("Remote", "Local", "remote"));
    let c = view::columns(&d, board)[0];
    assert_eq!((c.name(), c.limit()), ("Remote", 5));
}

#[test]
fn dates_have_to_fit_what_another_device_changed() {
    let (mut d, _, _, id) = example();
    let first = TaskData::of(&d.tasks[0]);
    let day = |n| Some(Date::new(2027, 2, n));
    let o = TaskData { due: day(9), time: Some(Time::new(9, 30)), start: day(20), finish: day(25), ..first.clone() };
    edit(&mut d, 1, 1000, |e| e.save_task(&o, Some(&first))).unwrap();
    let remote = TaskData { due: None, time: None, start: day(24), ..o.clone() };
    edit(&mut d, 2, 2000, |e| e.save_task(&remote, Some(&o))).unwrap();
    let before = d.clone();
    let mut save = |new: TaskData| edit(&mut d, 1, 3000, |e| e.save_task(&new, Some(&o)));
    // a reminder without its due time, an end before the start: nothing is written
    for new in [TaskData { reminder: Some(15), ..o.clone() }, TaskData { finish: day(22), ..o.clone() }] {
        let e = save(new).unwrap_err();
        assert_eq!((e.input, e.msg.as_str()), (true, DATES_CHANGED));
    }
    // what fits is saved
    save(TaskData { title: "Edited".into(), finish: day(26), ..o.clone() }).unwrap();
    let t = TaskData::of(d.task(id).unwrap());
    assert_eq!((t.title.as_str(), t.due, t.start, t.finish), ("Edited", None, day(24), day(26)));
    assert_ne!(d, before);

    // two devices that saved without each other can still leave a contradiction; it does not stop
    // a form that has no part in it
    let (mut a, mut b) = (before.clone(), before);
    let now = TaskData::of(&a.tasks[0]);
    let due = TaskData { due: day(9), time: Some(Time::new(9, 30)), ..now.clone() };
    edit(&mut a, 1, 3000, |e| e.save_task(&due, Some(&now))).unwrap();
    edit(&mut a, 1, 3000, |e| e.save_task(&TaskData { reminder: Some(15), ..due.clone() }, Some(&due))).unwrap();
    edit(&mut b, 2, 4000, |e| e.save_task(&due, Some(&now))).unwrap();
    edit(&mut b, 2, 9000, |e| e.save_task(&now, Some(&due))).unwrap();
    let mut m = merge(&a, &b).unwrap();
    assert!(!TaskData::of(&m.tasks[0]).reminder_fits());
    edit(&mut m, 1, 9000, |e| e.save_task(&TaskData { title: "Edited".into(), ..due.clone() }, Some(&due))).unwrap();
    assert_eq!(titles(&m), ["Edited"]);
}

#[test]
fn a_drop_keeps_its_neighbour_when_others_arrive() {
    let [a, b, n, m] = [1, 2, 3, 4].map(Guid::of);
    let seen = [a, b];
    for k in 0..2 {
        assert_eq!(place(&seen, k, &seen), k); // nothing new: as it was dropped
    }
    assert_eq!(place(&seen, 1, &[n, a, b]), 2); // still before b
    assert_eq!(place(&seen, 0, &[n, b]), 1); // a is gone: before the next one
    assert_eq!(place(&seen, 2, &[a, b, m]), i64::MAX); // at the end
    assert_eq!(place(&seen, i64::MAX, &seen), i64::MAX);
    assert_eq!(place(&seen, -1, &seen), 0);
}

#[test]
fn the_last_write_of_a_field_wins_and_ties_converge() {
    let (d, ..) = example();
    let original = TaskData::of(&d.tasks[0]);
    let with = |device, ms, title: &str| {
        let mut c = d.clone();
        edit(&mut c, device, ms, |e| e.save_task(&TaskData { title: title.into(), ..original.clone() }, Some(&original))).unwrap();
        c
    };
    let (a, b, later) = (with(2, 2000, "A"), with(3, 2000, "B"), with(1, 3000, "Later"));
    assert_eq!(titles(&merge(&a, &b).unwrap()), ["B"]);
    assert_eq!(merge(&a, &b).unwrap(), merge(&b, &a).unwrap());
    assert_eq!(titles(&merge(&b, &later).unwrap()), ["Later"]);
}

#[test]
fn the_clock_survives_a_rollback_and_a_remote_future_clock() {
    let mut c = Clock::with(Guid::of(1), at(2000));
    let first = c.next().unwrap();
    let second = c.next().unwrap();
    assert!(second > first);
    let future = Stamp { ms: 9000, counter: 99, device: Guid::of(7) };
    c.observe(future);
    assert!(c.next().unwrap() > future);
    c.observe(Stamp { ms: doc::MAX_MS, counter: i64::MAX, device: Guid::of(7) });
    assert!(c.next().is_err());
}

#[test]
fn concurrent_creation_is_not_lost_when_orders_conflict() {
    let (d, board, column, _) = example();
    let (mut a, mut b) = (d.clone(), d.clone());
    edit(&mut a, 2, 2000, |e| e.save_task(&task(board, column, "A"), None)).unwrap();
    edit(&mut b, 3, 2000, |e| e.save_task(&task(board, column, "B"), None)).unwrap();
    let m = merge(&a, &b).unwrap();
    assert_eq!(view::tasks(&m, column).len(), 3);
}

#[test]
fn deletions_survive_late_files_and_concurrent_edits() {
    for kind in 0..3 {
        let (d, board, column, id) = example();
        let (mut deleted, mut edited) = (d.clone(), d.clone());
        edit(&mut deleted, 2, 2000, |e| match kind {
            0 => e.delete_task(id),
            1 => e.delete_column(column),
            _ => e.delete_board(board),
        })
        .unwrap();
        let original = TaskData::of(&d.tasks[0]);
        let new = TaskData { title: "Changed later".into(), ..original.clone() };
        edit(&mut edited, 3, 9000, |e| e.save_task(&new, Some(&original))).unwrap();
        let m = merge(&deleted, &edited).unwrap();
        assert!(view::all_tasks(&m).is_empty());
        assert!(view::task(&m, id).is_none());
        assert!(view::all_tasks(&merge(&m, &d).unwrap()).is_empty());
    }
}

#[test]
fn deleting_a_column_keeps_the_same_name_on_other_boards() {
    let (mut d, _, column, _) = example();
    let second = edit(&mut d, 2, 2000, |e| e.create_board("Other", "", None)).unwrap();
    let other = view::columns(&d, second)[0].id;
    edit(&mut d, 2, 2000, |e| e.save_task(&task(second, other, "Keep me"), None)).unwrap();
    edit(&mut d, 2, 2000, |e| e.delete_column(column)).unwrap();
    assert_eq!(titles(&d), ["Keep me"]);
}

#[test]
fn a_moved_column_keeps_its_tasks_and_round_trips() {
    let (mut d, board, column, id) = example();
    edit(&mut d, 2, 2000, |e| e.move_column(column, 4)).unwrap();
    let mut d = round_trip(&d);
    assert_eq!(view::columns(&d, board).last().unwrap().id, column);
    assert_eq!(view::tasks(&d, column)[0].id, id);
    edit(&mut d, 3, 2000, |e| e.move_column(column, 0)).unwrap();
    assert_eq!(view::columns(&d, board)[0].id, column);
}

#[test]
fn concurrent_moves_give_one_place_and_a_stable_order() {
    let (d, board, _, id) = example();
    let columns: Vec<Guid> = view::columns(&d, board).iter().map(|c| c.id).collect();
    let (mut a, mut b) = (d.clone(), d.clone());
    edit(&mut a, 2, 2000, |e| e.move_task(id, columns[1], 0)).unwrap();
    edit(&mut b, 3, 2000, |e| e.move_task(id, columns[2], 0)).unwrap();
    let m = merge(&a, &b).unwrap();
    assert_eq!(view::all_tasks(&m).len(), 1);
    assert_eq!(view::tasks(&m, columns[2])[0].id, id);
}

#[test]
fn the_merge_algebra_holds_for_any_order_of_delivery() {
    let (d, board, column, _) = example();
    let replicas: Vec<Document> = (2..10)
        .map(|device| {
            let mut c = d.clone();
            edit(&mut c, device, 2000, |e| {
                e.create_column(board, &alloc::format!("Column {device}"), device as i32)?;
                e.save_task(&task(board, column, &alloc::format!("Task {device}")), None)
            })
            .unwrap();
            c
        })
        .collect();
    let all = |order: &[usize]| order.iter().fold(d.clone(), |m, k| merge(&m, &replicas[*k]).unwrap());
    let expected = all(&[0, 1, 2, 3, 4, 5, 6, 7]);
    let mut seed = 1234u32;
    for _ in 0..30 {
        let order: Vec<usize> = (0..24)
            .map(|k| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                if k < 16 { (seed >> 16) as usize % 8 } else { k - 16 }
            })
            .collect();
        let m = all(&order);
        assert_eq!(m, expected);
        assert_eq!(merge(&m, &m).unwrap(), m);
    }
    assert_eq!(view::all_tasks(&expected).len(), 9);
    assert_eq!(view::columns(&expected, board).len(), 13);
}

#[test]
fn dates_unicode_and_tags_round_trip() {
    let (mut d, ..) = example();
    let original = TaskData::of(&d.tasks[0]);
    let new = TaskData {
        title: "Überprüfung 日本語".into(),
        tags: ["one,two", "💡", " spaces allowed ", "💡", ""].map(Into::into).to_vec(),
        due: Some(Date::new(2027, 2, 3)),
        time: Some(Time::new(9, 30)),
        reminder: Some(15),
        start: Some(Date::new(2027, 2, 1)),
        finish: Some(Date::new(2027, 2, 2)),
        ..original.clone()
    };
    edit(&mut d, 2, 2000, |e| e.save_task(&new, Some(&original))).unwrap();
    let t = TaskData::of(&round_trip(&d).tasks[0]);
    assert_eq!(t, TaskData { tags: ["one,two", "💡", "spaces allowed"].map(Into::into).to_vec(), ..new });
}

#[test]
fn an_open_draft_does_not_undo_a_remote_move() {
    let (mut d, board, column, id) = example();
    let original = TaskData::of(&d.tasks[0]);
    let next = view::columns(&d, board)[1].id;
    edit(&mut d, 2, 2000, |e| e.move_task(id, next, 0)).unwrap();
    edit(&mut d, 2, 3000, |e| e.delete_column(column)).unwrap();
    let new = TaskData { title: "Edited after move".into(), ..original.clone() };
    edit(&mut d, 3, 4000, |e| e.save_task(&new, Some(&original))).unwrap();
    assert_eq!(view::tasks(&d, next)[0].id, id);
    assert_eq!(titles(&d), ["Edited after move"]);
}

#[test]
fn concurrent_column_moves_and_creation_have_one_order() {
    let (d, board, first, _) = example();
    let (mut a, mut b) = (d.clone(), d.clone());
    edit(&mut a, 2, 2000, |e| e.move_column(first, 4)).unwrap();
    edit(&mut b, 3, 2000, |e| e.create_column(board, "New column", 0)).unwrap();
    let m = merge(&a, &b).unwrap();
    assert_eq!(view::columns(&m, board).len(), 6);
    assert_eq!(m, merge(&b, &a).unwrap());
    assert!(merge(&Document::new(), &Document::new()).is_err());
}

#[test]
fn tasks_move_inside_and_between_columns() {
    let (mut d, board, first, id) = example();
    let mut ids = alloc::vec![id];
    for t in ["B", "C"] {
        ids.push(edit(&mut d, 1, 2000, |e| e.save_task(&task(board, first, t), None)).unwrap());
    }
    edit(&mut d, 1, 3000, |e| e.move_task(ids[2], first, 0)).unwrap();
    assert_eq!(titles(&d), ["C", "Original", "B"]);
    let second = view::columns(&d, board)[1].id;
    edit(&mut d, 1, 4000, |e| e.move_task(ids[0], second, i64::MAX)).unwrap();
    assert_eq!(view::tasks(&d, first).len(), 2);
    assert_eq!(view::tasks(&d, second)[0].id, ids[0]);
}

#[test]
fn invalid_input_is_refused_as_input() {
    let (mut d, board, column, _) = example();
    let before = d.clone();
    let bad = [
        task(board, column, "  "),
        TaskData { priority: "Urgent".into(), ..task(board, column, "x") },
        TaskData { reminder: Some(5), ..task(board, column, "x") },
        TaskData { start: Some(Date::new(2027, 2, 2)), finish: Some(Date::new(2027, 2, 1)), ..task(board, column, "x") },
    ];
    for t in &bad {
        assert!(edit(&mut d, 1, 2000, |e| e.save_task(t, None)).unwrap_err().input);
    }
    assert!(edit(&mut d, 1, 2000, |e| e.create_column(board, " backlog ", 1)).unwrap_err().input);
    assert!(edit(&mut d, 1, 2000, |e| e.create_column(board, "New", -1)).unwrap_err().input);
    assert!(edit(&mut d, 1, 2000, |e| e.create_board("", "", None)).unwrap_err().input);
    assert!(!edit(&mut d, 1, 2000, |e| e.delete_task(Guid::of(9))).unwrap_err().input);
    assert_eq!(d, before);
}

// ---------------------------------------------------------------- groups

#[test]
fn groups_and_assignments_round_trip() {
    let (mut d, board, column, id) = example();
    let g = edit(&mut d, 1, 2000, |e| e.create_group(" Work ")).unwrap();
    edit(&mut d, 1, 2000, |e| e.assign_group(board, Some(g))).unwrap();
    edit(&mut d, 1, 2000, |e| e.rename_group(g, "Office")).unwrap();
    let mut p = round_trip(&d);
    assert_eq!(p, d);
    assert_eq!(view::groups(&p)[0].name(), "Office");
    assert_eq!(view::boards_in_group(&p, Some(g))[0].id, board);
    assert!(view::boards_in_group(&p, None).is_empty());
    assert_eq!((view::all_tasks(&p)[0].id, view::all_tasks(&p)[0].guid(field::COLUMN_ID)), (id, Some(column)));
    edit(&mut p, 1, 2000, |e| e.assign_group(board, None)).unwrap();
    assert_eq!(view::boards_in_group(&p, None)[0].id, board);
}

#[test]
fn deleting_a_group_keeps_its_boards() {
    let (mut d, board, _, id) = example();
    let g = edit(&mut d, 1, 2000, |e| e.create_group("Work")).unwrap();
    edit(&mut d, 1, 2000, |e| e.assign_group(board, Some(g))).unwrap();
    let old = d.clone();
    edit(&mut d, 1, 2000, |e| e.delete_group(g)).unwrap();
    let mut m = merge(&old, &d).unwrap();
    assert!(view::groups(&m).is_empty());
    assert_eq!(view::boards_in_group(&m, None)[0].id, board);
    assert_eq!((view::columns(&m, board).len(), view::all_tasks(&m)[0].id), (5, id));
    assert_eq!(m, d);
    assert!(edit(&mut m, 1, 2000, |e| e.assign_group(board, Some(g))).is_err());
}

#[test]
fn a_board_created_in_a_deleted_group_stays_visible() {
    let mut seed = Document::new();
    let g = edit(&mut seed, 1, 2000, |e| e.create_group("Work")).unwrap();
    let (mut a, mut b) = (seed.clone(), seed.clone());
    let board = edit(&mut a, 2, 2000, |e| e.create_board("Parallel board", "", Some(g))).unwrap();
    edit(&mut b, 3, 2000, |e| e.delete_group(g)).unwrap();
    let m = merge(&a, &b).unwrap();
    assert_eq!(view::boards_in_group(&m, None)[0].id, board);
    assert_eq!(m, merge(&b, &a).unwrap());
    assert_eq!(m, merge(&m, &a).unwrap());
    round_trip(&m);
}

#[test]
fn group_changes_merge_with_board_edits_and_clock_ties() {
    let (mut seed, board, ..) = example();
    let work = edit(&mut seed, 1, 2000, |e| e.create_group("Work")).unwrap();
    let home = edit(&mut seed, 1, 2000, |e| e.create_group("Home")).unwrap();
    let (mut a, mut b, mut c) = (seed.clone(), seed.clone(), seed.clone());
    edit(&mut a, 2, 2000, |e| e.assign_group(board, Some(work))).unwrap();
    edit(&mut b, 3, 2000, |e| e.assign_group(board, Some(home))).unwrap();
    edit(&mut c, 4, 2000, |e| {
        e.edit_board(board, "Renamed board", "Updated notes", "Work", "Notes")?;
        e.rename_group(home, "Personal")
    })
    .unwrap();
    let m = merge(&merge(&a, &b).unwrap(), &c).unwrap();
    assert_eq!(view::board_group(&m, &m.boards[0]), Some(home));
    assert_eq!(m.boards[0].name(), "Renamed board");
    assert_eq!(view::groups(&m)[1].name(), "Personal");
    assert_eq!(m, merge(&c, &merge(&b, &a).unwrap()).unwrap());
    assert_eq!(m, merge(&a, &merge(&b, &c).unwrap()).unwrap());
}

#[test]
fn duplicate_and_empty_group_names_are_refused() {
    let mut d = Document::new();
    let work = edit(&mut d, 1, 2000, |e| e.create_group("Work")).unwrap();
    let home = edit(&mut d, 1, 2000, |e| e.create_group("Home")).unwrap();
    assert!(edit(&mut d, 1, 2000, |e| e.create_group(" work ")).unwrap_err().input);
    assert!(edit(&mut d, 1, 2000, |e| e.rename_group(home, "WORK")).unwrap_err().input);
    assert!(edit(&mut d, 1, 2000, |e| e.create_group(" \t")).unwrap_err().input);
    edit(&mut d, 1, 2000, |e| e.rename_group(work, "Office")).unwrap();
    assert!(edit(&mut d, 1, 2000, |e| e.create_board("Invalid", "", Some(Guid::of(5)))).is_err());
    assert!(d.boards.is_empty());
}

// ---------------------------------------------------------------- the file

fn message(s: &str) -> String {
    text::parse(s.as_bytes()).unwrap_err().msg
}

#[test]
fn invalid_files_are_refused() {
    assert_eq!(message("{}"), "Missing workspace property: schemaVersion.");
    assert_eq!(message("null"), "The workspace file is not valid Kanban Tasker JSON.");
    assert_eq!(message("{\"schemaVersion\":1,\"schemaVersion\":1}"), "Duplicate JSON property.");
    let head = |v: u32| {
        alloc::format!("{{\"schemaVersion\":{v},\"documentId\":\"11111111-1111-1111-1111-111111111111\",\"boards\":[],\"columns\":[],\"tasks\":[]}}")
    };
    assert!(message(&head(1)).contains("previous format"));
    assert!(message(&head(99)).contains("unsupported format"));
    assert_eq!(message(&head(2)), "Missing workspace property: groups.");
}

#[test]
fn damaged_entries_are_refused() {
    let (mut d, board, ..) = example();
    edit(&mut d, 1, 2000, |e| e.create_group("Group")).unwrap();
    let good = String::from_utf8(text::serialize(&d).unwrap()).unwrap();
    let b = alloc::string::ToString::to_string(&board);
    let g = alloc::string::ToString::to_string(&d.groups[0].id);
    let swap = |a: &str, b: &str| {
        assert!(good.contains(a), "{a}");
        good.replacen(a, b, 1)
    };
    let null = "00000000-0000-0000-0000-000000000000";
    let bad = [
        swap("\"groups\": [", "\"groups\": null, \"x\": ["),
        swap("\"groups\": [", "\"groups\": [null,"),
        swap(&alloc::format!("\"id\": \"{g}\""), &alloc::format!("\"id\": \"{b}\"")),
        swap(&alloc::format!("\"boardId\": \"{null}\""), &alloc::format!("\"boardId\": \"{b}\"")),
        swap("\"value\": \"Group\"", "\"value\": \" \""),
        swap("\"value\": \"Low\"", "\"value\": \"Urgent\""),
        swap("\"value\": 10", "\"value\": -1"),
        swap("\"value\": 10", "\"value\": 10.5"),
        swap("\"counter\": 0", "\"counter\": -1"),
        swap("\"counter\": 0", "\"counter\": 0, \"more\": 1"),
        swap("\"name\"", "\"nom\""),
        swap("\"notes\"", "\"title\""),
        good.replace(&b, &alloc::string::ToString::to_string(&Guid::of(77))).replacen("\"boardId\": \"0000004d", "\"boardId\": \"0000004e", 1),
        good[..good.len() / 2].into(),
    ];
    for (k, s) in bad.iter().enumerate() {
        assert!(text::parse(s.as_bytes()).is_err(), "case {k}");
    }
    text::parse(good.as_bytes()).unwrap();
}

#[test]
fn the_file_is_written_as_dotnet_writes_it() {
    let stamp = Stamp { ms: 1, counter: 0, device: Guid::of(1) };
    let mut g = Entity::new(Guid::EMPTY, stamp);
    g.id = Guid::of(2);
    let value = jflib::formats::json::Value::string("Ä \"q\" <a&b> 'x' + `\\/ \n💡\u{7f}");
    g.fields.insert(field::NAME, Versioned { stamp, value });
    let d = Document { id: Guid::of(3), groups: alloc::vec![g], boards: Vec::new(), columns: Vec::new(), tasks: Vec::new() };
    let s = String::from_utf8(text::serialize(&d).unwrap()).unwrap();
    let expected = r#"{
  "schemaVersion": 2,
  "documentId": "00000003-0000-0000-0000-000000000000",
  "groups": [
    {
      "id": "00000002-0000-0000-0000-000000000000",
      "boardId": "00000000-0000-0000-0000-000000000000",
      "created": {
        "milliseconds": 1,
        "counter": 0,
        "deviceId": "00000001-0000-0000-0000-000000000000"
      },
      "deleted": null,
      "fields": {
        "name": {
          "stamp": {
            "milliseconds": 1,
            "counter": 0,
            "deviceId": "00000001-0000-0000-0000-000000000000"
          },
          "value": "\u00C4 \u0022q\u0022 \u003Ca\u0026b\u003E \u0027x\u0027 \u002B \u0060\\/ \n\uD83D\uDCA1\u007F"
        }
      }
    }
  ],
  "boards": [],
  "columns": [],
  "tasks": []
}"#;
    assert_eq!(s, expected);
    assert_eq!(text::parse(s.as_bytes()).unwrap(), d);
}
