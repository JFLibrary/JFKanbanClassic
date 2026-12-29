// editor -- the task editor beside the board.  A draft lives here alone until it is saved: the
// board underneath may change, also from another device, and only the fields the user touched are
// written (core/edit.rs).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use jflib::datetime::Zone;
use jflib::ui::{Ui, consts::*, keys::*};

use crate::app::{Do, Kanban};
use crate::board::tags_like;
use crate::calendar::Month;
use crate::core::{Document, Entity, Guid, TaskData, date, view};
use crate::fields::{TimeDraft, combo, date_field, labelled, lines_of, notice, paragraph, time_field, today, wrap};
use crate::lang::{self, t, tf};

const ID: u32 = 200;
const ID_SCROLL: u32 = ID + 1;
const ID_TITLE: u32 = ID + 2;
const ID_TEXT: u32 = ID + 3;
const ID_COLUMN: u32 = ID + 4;
const ID_PRIORITY: u32 = ID + 5;
const ID_TAG: u32 = ID + 6;
const ID_TAG_LIST: u32 = ID + 7;
const ID_DATES: u32 = ID + 8;
const ID_REMINDER: u32 = ID + 9;
const ID_SAVE: u32 = ID + 10;
const ID_CANCEL: u32 = ID + 11;
const ID_DELETE: u32 = ID + 12;
const ID_CLEAR: u32 = ID + 20; // .. + 3
const ID_FIELD: u32 = 2000; // 300 apart: due date, start, finish, due time
const ID_TAGS: u32 = 3500; // the chosen tags
const ID_LIKE: u32 = 4000; // the suggestions

const PRIORITIES: [&str; 3] = ["Low", "Medium", "High"];

/// minutes before the due time, and the text of the choice
const REMINDERS: [(Option<i32>, &str); 9] = [
    (None, "None"),
    (Some(0), "At time of due date"),
    (Some(5), "5 minutes before"),
    (Some(10), "10 minutes before"),
    (Some(15), "15 minutes before"),
    (Some(60), "1 hour before"),
    (Some(120), "2 hours before"),
    (Some(1440), "1 day before"),
    (Some(2880), "2 days before"),
];

#[derive(Default)]
pub struct TaskEditor {
    pub open: bool,
    /// the board of the draft
    pub board: Guid,
    /// the last save did not complete
    pub save_failed: bool,
    // the task as it was opened (None: a new one), the form as it was presented, the form now
    original: Option<TaskData>,
    initial: TaskData,
    data: TaskData,
    tag: String,
    columns: Vec<(Guid, String)>,
    priority: i32,
    reminder: i32,
    collapsed: bool,
    notice: Option<(u32, &'static str)>,
    // the title takes the keyboard: 2 ask for it, 1 put the caret behind the text, 0 done
    focus: u8,
    created: String,
    days: String,
    months: [Month; 3],
    time: TimeDraft,
}

impl TaskEditor {
    pub fn id(&self) -> Guid {
        self.data.id
    }

    /// a new task of a column, or an existing one
    pub fn start(&mut self, ui: &mut Ui, d: &Document, board: Guid, column: Guid, task: Option<&Entity>, zone: &Zone) {
        let original = task.map(TaskData::of);
        let data = shown(original.as_ref().unwrap_or(&TaskData { board, column, ..TaskData::default() }));
        *self = TaskEditor {
            open: true,
            board,
            initial: data.clone(),
            data,
            original,
            focus: 2,
            collapsed: self.collapsed,
            ..TaskEditor::default()
        };
        self.lists();
        self.labels(zone);
        self.refresh(d);
        ui.scroll_to(ID_SCROLL, -1, 0);
        ui.invalidate();
    }

    // the rows of the lists that belong to the data
    fn lists(&mut self) {
        self.priority = PRIORITIES.iter().position(|p| *p == self.data.priority).unwrap_or(0) as i32;
        self.reminder = REMINDERS.iter().position(|r| r.0 == self.data.reminder).unwrap_or(0) as i32;
    }

    /// the task changed elsewhere and the draft does not fit it: fields that were not touched show
    /// what the task has now, the others keep the draft
    pub fn rebase(&mut self, d: &Document, zone: &Zone) {
        if self.original.is_none() {
            return;
        }
        let Some(now) = view::task(d, self.data.id).map(TaskData::of) else { return };
        let form = shown(&now);
        self.data = self.data.over(&self.initial, &form);
        (self.initial, self.original) = (form, Some(now));
        self.lists();
        self.labels(zone);
    }

    /// the texts about when the task was made, in the language of now
    pub fn labels(&mut self, zone: &Zone) {
        let Some(o) = &self.original else {
            self.created = t("Created when first saved").into();
            self.days.clear();
            return;
        };
        let at = date::local(o.created, zone);
        self.created = tf("Created {0:g}", &[&lang::date_time(&at)]);
        let days = today(zone).number() - crate::core::Date::of(&at).number();
        self.days = tf("Days since creation: {0}", &[&format!("{days}")]);
        if let (Some(a), Some(b)) = (o.start, o.finish) {
            self.days.push('\n');
            self.days.push_str(&tf("Days worked on: {0}", &[&format!("{}", b.number() - a.number())]));
        }
    }

    /// the columns to choose from, and what happened to the task meanwhile
    pub fn refresh(&mut self, d: &Document) {
        self.columns = view::columns(d, self.board).iter().map(|c| (c.id, String::from(c.name()))).collect();
        if !self.columns.iter().any(|c| c.0 == self.data.column) {
            self.columns.push((self.data.column, t("Column no longer available").into()));
        }
        self.notice = None;
        if let Some(o) = &self.original {
            let now = view::task(d, o.id).map(TaskData::of);
            if now.is_none() {
                self.notice = Some((
                    IB_INFO,
                    "This task or its column was deleted on another device. Your draft is kept here, but cannot overwrite the deletion.",
                ));
            } else if now.as_ref() != Some(o) {
                self.notice =
                    Some((IB_INFO, "This task changed on another device. Saving updates only the fields you changed."));
            }
        }
    }

    pub fn close(&mut self) {
        *self = TaskEditor { collapsed: self.collapsed, ..TaskEditor::default() };
    }

    /// something the user would lose
    pub fn changed(&self) -> bool {
        self.open && (self.data != self.initial || !self.tag.is_empty())
    }

    /// what is saved, and what it is compared with.  A field that shows what it showed at first
    /// counts as untouched, also when the form cannot show it as it is stored
    pub fn result(&self) -> (TaskData, Option<TaskData>) {
        let mut data = self.data.clone();
        if let Some(o) = &self.original {
            let i = &self.initial;
            if data.title == i.title {
                data.title.clone_from(&o.title);
            }
            if data.description == i.description {
                data.description.clone_from(&o.description);
            }
        }
        (data, self.original.clone())
    }

    /// the tag that was typed joins the others
    pub fn add_tag(&mut self) {
        let tag = self.tag.trim();
        if !tag.is_empty() && !self.data.tags.iter().any(|t| t == tag) {
            self.data.tags.push(tag.into());
        }
        self.tag.clear();
    }
}

// a title as the form shows it: one line of text, however long
fn one_line(s: &str) -> String {
    lines_of(s).replace('\n', " ")
}

// a task as the form shows it before anything is changed
fn shown(t: &TaskData) -> TaskData {
    TaskData { title: one_line(&t.title), description: lines_of(&t.description), ..t.clone() }
}

// a text box as high as its text, at least `min` DIP
fn growing(ui: &mut Ui, id: u32, s: &mut String, min: i32) -> u32 {
    let (w, _) = ui.avail_width(ui.dp(300));
    let lines = wrap(ui, TS_BODY, s, w - ui.dp(26), 0).len() as i32;
    let h = (ui.px2dip(lines * ui.ts_line(TS_BODY)) + 13).max(min);
    ui.next_size(0, h);
    // (room for 64 KiB more than there is: the box never cuts a stored text)
    let cap = (s.len() as u32 + 65536).min(TB_CAP_MASK);
    ui.textbox(id, None, s, cap | TB_MULTI | TB_WRAP)
}

impl Kanban {
    /// the pane in the rectangle r (px)
    pub fn editor_ui(&mut self, ui: &mut Ui, r: [i32; 4]) {
        let mut e = core::mem::take(&mut self.editor);
        ui.draw_color(self.pal.editor);
        ui.draw_rect(r[0], r[1], r[2], r[3]);
        ui.hit_rect(ID, r[0], r[1], r[2], r[3], HB_BLOCK);
        ui.focus_pane_begin(ID);
        ui.next_rect_px(r[0], r[1], r[2], r[3]);
        ui.box_begin(ID + 13, BOX_V | PAD_20, 0);
        let title = if e.original.is_none() { t("New task") } else { t("Edit task") };
        ui.heading(1, TS_SUBTITLE, title);
        ui.spacer(16);
        ui.next_size(0, -1);
        ui.scroll_begin(ID_SCROLL, SC_V);
        ui.box_begin(0, BOX_H, 0);
        ui.next_size(-1, 0);
        ui.box_begin(0, BOX_V, 14);
        // while the draft is saved: what is typed now would be lost with the form
        let locked = self.saving(false);
        if locked {
            ui.disabled_push();
        }
        self.form(ui, &mut e);
        if locked {
            ui.disabled_pop();
        }
        ui.spacer(4);
        ui.box_end();
        ui.spacer(8); // the scroll bar's room
        ui.box_end();
        ui.scroll_end();
        ui.spacer(12);

        ui.box_begin(0, BOX_H, 8);
        if ui.accent_button(ID_SAVE, t("Save")) & EV_ACT != 0 {
            self.run(ui, Do::SaveTask);
        }
        if ui.button(ID_CANCEL, t("Cancel")) & EV_ACT != 0 {
            self.run(ui, Do::CloseTask);
        }
        if e.original.is_some() && ui.button(ID_DELETE, t("Delete")) & EV_ACT != 0 {
            self.run(ui, Do::DeleteTask(e.id()));
        }
        ui.box_end();
        ui.box_end();
        ui.focus_pane_end();
        self.editor = e;
    }

    fn form(&mut self, ui: &mut Ui, e: &mut TaskEditor) {
        let failed = "Your last save did not complete. Your draft is still here. Select Save to try again.";
        let message = if e.save_failed { Some((IB_WARNING, failed)) } else { e.notice };
        // (the original's closed message takes the gap above the first field too)
        ui.box_begin(0, BOX_V, 0);
        if let Some((severity, text)) = message {
            notice(ui, 0, severity, "", t(text));
        }
        ui.box_end();

        labelled(ui, t("Title"));
        if ui.focused() == ID_TITLE {
            ui.capture_shortcut(VK_RETURN, 0); // one line: Enter does nothing
        }
        growing(ui, ID_TITLE, &mut e.data.title, 32);
        if e.focus == 2 {
            ui.focus(ID_TITLE);
            e.focus = 1;
            ui.repass();
        } else if e.focus == 1 && ui.focused() == ID_TITLE {
            // (the library selects everything: a key would replace the title)
            let end = e.data.title.len();
            ui.textbox_select(ID_TITLE, &e.data.title, end, end);
            e.focus = 0;
        }
        if e.data.title.contains(['\n', '\r']) {
            e.data.title = one_line(&e.data.title);
            ui.repass();
        }
        ui.box_end();
        labelled(ui, t("Description"));
        growing(ui, ID_TEXT, &mut e.data.description, 96);
        ui.box_end();

        labelled(ui, t("Column"));
        let mut k = e.columns.iter().position(|c| c.0 == e.data.column).map_or(-1, |k| k as i32);
        let names: Vec<&str> = e.columns.iter().map(|c| c.1.as_str()).collect();
        if combo(ui, ID_COLUMN, &mut k, &names, "") & EV_ACT != 0 {
            if let Some(c) = e.columns.get(k as usize) {
                e.data.column = c.0;
            }
        }
        ui.box_end();

        labelled(ui, t("Priority"));
        let names: Vec<&str> = PRIORITIES.iter().map(|p| t(p)).collect();
        if combo(ui, ID_PRIORITY, &mut e.priority, &names, "") & EV_ACT != 0 {
            e.data.priority = PRIORITIES[e.priority.clamp(0, 2) as usize].into();
        }
        ui.box_end();
        self.tags(ui, e);

        let mut open = !e.collapsed as i32;
        if ui.expander_begin(ID_DATES, t("Date information"), &mut open) != 0 {
            ui.box_begin(0, BOX_V, 12);
            self.dates(ui, e);
            ui.box_end();
        }
        ui.expander_end();
        e.collapsed = open == 0;
    }

    fn tags(&mut self, ui: &mut Ui, e: &mut TaskEditor) {
        labelled(ui, t("Tags"));
        let enter = ui.focused() == ID_TAG && ui.capture_shortcut(VK_RETURN, 0);
        let ev = ui.textbox(ID_TAG, Some(t("Type a tag and press Enter")), &mut e.tag, 1024);
        let field = ui.last_rect();
        let like = match &self.snap.doc {
            Some(d) if !e.tag.is_empty() => tags_like(d, e.board, &e.tag, &e.data.tags, 12),
            _ => Vec::new(),
        };
        if ev & EV_ACT != 0 {
            if like.is_empty() {
                ui.popup_close_id(ID_LIKE);
            } else {
                ui.popup_open(ID_LIKE);
            }
        }
        if enter {
            e.add_tag();
            ui.popup_close_id(ID_LIKE);
            ui.repass();
        }
        ui.last_set(field, 0);
        if ui.flyout_begin(ID_LIKE, FL_BELOW | FL_MINW) {
            for (k, s) in like.iter().enumerate() {
                if ui.menu_item(ID_LIKE + 1 + k as u32, &s.replace('&', "&&")) & EV_ACT != 0 {
                    e.tag.clone_from(s);
                    e.add_tag();
                    ui.focus(ID_TAG);
                }
            }
        }
        ui.flyout_end();
        ui.box_end();

        ui.box_begin(ID_TAG_LIST, BOX_V | BOX_XSTART, 4);
        let mut gone = None;
        for (k, s) in e.data.tags.iter().enumerate() {
            let label = format!("{}  ×", crate::fields::fit(ui, TS_BODY, s, ui.dp(260)));
            if ui.button(ID_TAGS + k as u32, &label) & EV_ACT != 0 {
                gone = Some(k);
            }
            ui.tooltip(&tf("Remove tag {0}", &[s]));
        }
        if let Some(k) = gone {
            e.data.tags.remove(k);
            ui.repass();
        }
        ui.box_end();
    }

    fn dates(&mut self, ui: &mut Ui, e: &mut TaskEditor) {
        let zone = &self.zone;
        paragraph(ui, TS_BODY, &e.created);
        let mut day = |ui: &mut Ui, k: usize, name: &'static str, clear: &'static str, v: &mut Option<crate::core::Date>| {
            labelled(ui, t(name));
            date_field(ui, ID_FIELD + 300 * k as u32, v, &mut e.months[k], zone, t(name));
            ui.box_end();
            clear_button(ui, k as u32, t(clear)).then(|| *v = None);
        };
        day(ui, 0, "Due date", "Clear due date", &mut e.data.due);

        labelled(ui, t("Due time"));
        time_field(ui, ID_FIELD + 900, &mut e.data.time, &mut e.time, zone, t("Due time"));
        ui.box_end();
        clear_button(ui, 3, t("Clear due time")).then(|| e.data.time = None);

        labelled(ui, t("Reminder"));
        let names: Vec<&str> = REMINDERS.iter().map(|r| t(r.1)).collect();
        if combo(ui, ID_REMINDER, &mut e.reminder, &names, "") & EV_ACT != 0 {
            e.data.reminder = REMINDERS[e.reminder.clamp(0, 8) as usize].0;
        }
        let r = ui.last_rect();
        self.tip.offer(ui, ID_REMINDER, if ui.popup_count() == 0 { hover(ui, r) } else { 0 }, t(HINT));
        ui.box_end();

        let mut day = |ui: &mut Ui, k: usize, name: &'static str, clear: &'static str, v: &mut Option<crate::core::Date>| {
            labelled(ui, t(name));
            date_field(ui, ID_FIELD + 300 * k as u32, v, &mut e.months[k], zone, t(name));
            ui.box_end();
            clear_button(ui, k as u32, t(clear)).then(|| *v = None);
        };
        day(ui, 1, "Start date", "Clear start date", &mut e.data.start);
        day(ui, 2, "Finish date", "Clear finish date", &mut e.data.finish);
        if !e.days.is_empty() {
            paragraph(ui, TS_BODY, &e.days);
        }
    }
}

const HINT: &str = "Reminders appear while the app is open. Those due while it was closed appear at the next start.";

// the pointer is over a rectangle
fn hover(ui: &Ui, r: [i32; 4]) -> u32 {
    let (x, y) = ui.mouse();
    if x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] { EV_HOVER } else { 0 }
}

fn clear_button(ui: &mut Ui, k: u32, label: &str) -> bool {
    ui.box_begin(0, BOX_H, 0);
    let hit = ui.button(ID_CLEAR + k, label) & EV_ACT != 0;
    ui.box_end();
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_fields_are_saved_as_they_were() {
        // the .NET edition stores '\r' as line break; the form shows '\n', and a title in one line
        let o = TaskData { id: Guid::of(1), title: "A\nB".into(), description: "a\rb".into(), ..TaskData::default() };
        let initial = shown(&o);
        assert_eq!((initial.title.as_str(), initial.description.as_str()), ("A B", "a\nb"));
        let mut e = TaskEditor { open: true, original: Some(o.clone()), data: initial.clone(), initial, ..TaskEditor::default() };
        assert!(!e.changed());
        assert_eq!(e.result().0, o);
        e.data.title = "New".into();
        assert!(e.changed());
        assert_eq!(e.result().0.description, "a\rb");
        e.data.description.push('c');
        assert_eq!(e.result().0.description, "a\nbc");
    }

    #[test]
    fn a_draft_that_does_not_fit_takes_over_what_changed_elsewhere() {
        use crate::core::{Clock, Date, Editor, Time, edit::DATES_CHANGED};
        let mut d = Document::new();
        let mut clock = Clock::new(Guid::of(1));
        let mut act = |d: &mut Document, data: &TaskData, original: Option<&TaskData>| Editor::new(d, &mut clock).save_task(data, original);
        let mut c = Clock::new(Guid::of(2));
        let b = Editor::new(&mut d, &mut c).create_board("B", "", None).unwrap();
        let column = view::columns(&d, b)[0].id;
        let new = TaskData { board: b, column, title: "T".into(), due: Some(Date::new(2027, 2, 3)), time: Some(Time::new(9, 30)), ..TaskData::default() };
        let id = act(&mut d, &new, None).unwrap();
        let o = TaskData::of(d.task(id).unwrap());
        let mut e = TaskEditor { open: true, data: shown(&o), initial: shown(&o), original: Some(o.clone()), ..TaskEditor::default() };

        // elsewhere: no due date, another title; here: a reminder, a description
        act(&mut d, &TaskData { title: "Remote".into(), due: None, ..o.clone() }, Some(&o)).unwrap();
        (e.data.reminder, e.data.description) = (Some(15), "Mine".into());
        let (data, original) = e.result();
        assert_eq!(act(&mut d, &data, original.as_ref()).unwrap_err().msg, DATES_CHANGED);
        e.rebase(&d, &Zone::utc());
        assert_eq!((e.data.title.as_str(), e.data.due, e.data.time), ("Remote", None, o.time));
        assert_eq!((e.data.reminder, e.data.description.as_str(), REMINDERS[e.reminder as usize].0), (Some(15), "Mine", Some(15)));
        assert!(e.changed());

        // the day it had before counts now
        e.data.due = o.due;
        let (data, original) = e.result();
        act(&mut d, &data, original.as_ref()).unwrap();
        let t = TaskData::of(d.task(id).unwrap());
        assert_eq!((t.title.as_str(), t.description.as_str(), t.due, t.reminder), ("Remote", "Mine", o.due, Some(15)));
    }

    #[test]
    fn a_typed_tag_counts_as_a_change_and_is_added_once() {
        let mut e = TaskEditor { open: true, ..TaskEditor::default() };
        e.tag = " x ".into();
        assert!(e.changed());
        e.add_tag();
        e.tag = "x".into();
        e.add_tag();
        assert_eq!(e.data.tags, ["x"]);
        assert!(e.tag.is_empty());
    }
}
