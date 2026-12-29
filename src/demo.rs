// demo -- a workspace with example data in memory (--demo): the test scripts and the pictures of
// the README use it, and it shows the app without touching a file.  The same data as in the .NET
// edition's screenshots, written at a fixed time.

use alloc::string::String;
use alloc::vec::Vec;

use jflib::plat;

use crate::core::{Clock, Date, Document, Editor, Guid, Result, TaskData, Time, text, view};
use crate::prefs::Prefs;

/// the settings folder of the demo
pub const DIR: &str = "mem://demo";
const FILE: &str = "mem://demo/Studio.kanban.json";

struct Item(usize, &'static str, &'static str, &'static str, &'static str, Option<(u8, Option<Time>)>);

const fn at(h: u8, min: u8) -> Option<Time> {
    Some(Time { h, min, s: 0, frac: 0 })
}

// column, title, description, priority, tags, due in September 2026
const TASKS: [Item; 10] = [
    Item(0, "Collect workspace ideas", "A place for sketches, colour palettes and things worth trying.", "Low", "ideas", None),
    Item(0, "Find a desk lamp", "Warm light, a small footprint and an adjustable arm.", "Low", "workspace", None),
    Item(0, "Make room for plants", "A bit of green for the reading corner.", "Low", "weekend", None),
    Item(1, "Choose the wall colour", "Compare the samples in daylight before deciding.", "Medium", "design", Some((22, None))),
    Item(1, "Order shelves", "Measure twice. Leave enough room for the sketchbooks.", "High", "workspace", Some((24, None))),
    Item(1, "Sort reference photos", "Keep favourites together for the next project.", "Low", "ideas", Some((26, None))),
    Item(
        2,
        "Plan the gallery wall",
        "Pick six favourite prints.\nTry the layout on paper before hanging them.",
        "High",
        "design weekend",
        Some((23, at(17, 30))),
    ),
    Item(2, "Organise the materials", "Label the drawers so everything is easy to find.", "Medium", "workspace", Some((23, at(11, 0)))),
    Item(4, "Clear the desk", "A clean surface for a fresh start.", "Low", "workspace", None),
    Item(4, "Sketch the room layout", "Space for work, a reading chair and a little storage.", "Medium", "design", None),
];

fn workspace() -> Result<Document> {
    let mut d = Document::new();
    let mut clock = Clock::with(Guid::new(), || 1_789_900_000_000); // 20 September 2026
    {
        let mut e = Editor::new(&mut d, &mut clock);
        let notes = "A little more space to make things. One project, one step at a time.";
        let board = e.create_board("Studio refresh", notes, None)?;
        let columns: Vec<Guid> = view::columns(e.doc, board).iter().map(|c| c.id).collect();
        e.delete_column(columns[3])?; // a workflow of four columns
        e.edit_column(columns[2], "In Progress", 3, "In Progress", 10)?;
        for Item(k, title, description, priority, tags, due) in TASKS {
            let task = TaskData {
                board,
                column: columns[k],
                title: title.into(),
                description: description.into(),
                priority: priority.into(),
                tags: tags.split(' ').map(String::from).collect(),
                due: due.map(|d| Date::new(2026, 9, d.0)),
                time: due.and_then(|d| d.1),
                start: due.map(|_| Date::new(2026, 9, 20)),
                ..TaskData::default()
            };
            e.save_task(&task, None)?;
        }
    }
    // (the next action is a later one)
    let mut later = Clock::with(Guid::new(), || 1_789_900_060_000);
    Editor::new(&mut d, &mut later).create_board("Weekend plans", "Small projects, walks and time away from the screen.", None)?;
    Ok(d)
}

/// writes the workspace and preferences that open it
pub fn prepare() {
    plat::mkdir(DIR);
    if let Ok(bytes) = workspace().and_then(|d| text::serialize(&d)) {
        plat::write_file(FILE, &bytes);
    }
    let mut p = Prefs::load(DIR);
    p.file = Some(FILE.into());
    p.language = String::from("en");
    p.save();
}
