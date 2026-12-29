// dialogs -- the dialogs over the window, one at a time: a question, a board, a column, the
// boards to delete, the task calendar; the settings are in settings.rs

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use jflib::ui::{Shared, Ui, consts::*, keys::*};

use crate::app::{Do, Kanban, Then, error_line};
use crate::calendar::{self, Month};
use crate::core::{Date, Error, Guid, TaskData, field, view};
use crate::fields::{combo, labelled, paragraph, today};
use crate::lang::{self, t, tf};
use crate::settings::Settings;

const ID_DIALOG: u32 = 300; // + the kind
const ID_NAME: u32 = 320;
const ID_NOTES: u32 = 321;
const ID_GROUP: u32 = 322;
const ID_LIMIT: u32 = 323;
const ID_LIST: u32 = 324;
const ID_SCROLL: u32 = 325;
const ID_MONTH: u32 = 400; // .. + 60
const ID_ROWS: u32 = 5000;

/// a board's form
pub struct BoardForm {
    id: Option<Guid>,
    name: String,
    notes: String,
    group: Option<Guid>,
    old: (String, String, Option<Guid>),
    groups: Vec<(Option<Guid>, String)>,
    error: String,
    focus: bool,
}

pub struct ColumnForm {
    id: Option<Guid>,
    board: Guid,
    name: String,
    limit: i32,
    old: (String, i32),
    error: String,
    focus: bool,
}

pub struct Manage {
    boards: Vec<(Guid, String, i32)>,
    /// how many are selected and wait for the second click (0: none)
    sure: usize,
    message: &'static str,
    error: String,
}

pub struct CalendarView {
    board: Guid,
    month: Month,
    day: Date,
}

#[derive(Default)]
pub enum Dialog {
    #[default]
    None,
    Confirm { title: &'static str, text: String, action: &'static str, then: Do },
    Board(BoardForm),
    Column(ColumnForm),
    Manage(Manage),
    Calendar(CalendarView),
    Settings(Settings),
}

impl Dialog {
    fn id(&self) -> u32 {
        ID_DIALOG
            + match self {
                Dialog::None => 0,
                Dialog::Confirm { .. } => 1,
                Dialog::Board(_) => 2,
                Dialog::Column(_) => 3,
                Dialog::Manage(_) => 4,
                Dialog::Calendar(_) => 5,
                Dialog::Settings(_) => 6,
            }
    }

    pub fn is_open(&self, open: &Shared<i32>) -> bool {
        open.get() != 0 && !matches!(self, Dialog::None)
    }

    pub fn show_day(&mut self, day: u32) {
        if let Dialog::Calendar(c) = self {
            c.day = Date::from_number(day as i64);
            c.month = Month::of(c.day);
        }
    }

    /// the action of the dialog failed: it stays open and says why
    pub fn failed(&mut self, message: &str) {
        match self {
            Dialog::Board(f) => f.error = message.into(),
            Dialog::Column(f) => f.error = message.into(),
            Dialog::Manage(m) => m.error = message.into(),
            Dialog::Settings(s) => s.failed(message),
            _ => {}
        }
    }
}

/// a dialog's content is at least this wide (DIP)
const FORM_W: i32 = 320;

/// Enter and Esc of a dialog while the keyboard is in one of its text fields, which would keep
/// them: (Enter in a field of one line, Esc)
pub fn field_keys(ui: &mut Ui, one_line: &[u32], more: &[u32]) -> (bool, bool) {
    let f = ui.focused();
    let one = one_line.contains(&f);
    if ui.popup_count() != 0 || !(one || more.contains(&f)) {
        return (false, false);
    }
    // (capture_shortcut: a focused text box reserves these keys against ui.key)
    (one && ui.capture_shortcut(VK_RETURN, 0), ui.capture_shortcut(VK_ESCAPE, 0))
}

impl Kanban {
    fn show(&mut self, d: Dialog) {
        self.dialog = d;
        self.dialog_open.set(1);
    }

    pub fn confirm(&mut self, title: &'static str, text: String, action: &'static str, then: Do) {
        self.show(Dialog::Confirm { title, text, action, then });
    }

    pub fn board_dialog(&mut self, _ui: &mut Ui, id: Option<Guid>) {
        let Some(d) = self.snap.doc.clone() else { return };
        let b = id.and_then(|id| view::board(&d, id));
        let old = match b {
            Some(b) => (String::from(b.name()), crate::fields::lines_of(b.text(field::NOTES)), view::board_group(&d, b)),
            // a new board goes into the group that is shown
            None => (String::new(), String::new(), self.prefs.group.filter(|g| self.prefs.groups && !g.is_empty())),
        };
        let mut groups: Vec<(Option<Guid>, String)> = alloc::vec![(None, t("Ungrouped").into())];
        groups.extend(view::groups(&d).iter().map(|g| (Some(g.id), String::from(g.name()))));
        let form = BoardForm {
            id,
            name: old.0.clone(),
            notes: old.1.clone(),
            group: old.2,
            old,
            groups,
            error: String::new(),
            focus: true,
        };
        self.show(Dialog::Board(form));
    }

    pub fn column_dialog(&mut self, _ui: &mut Ui, id: Option<Guid>) {
        let (Some(d), Some(board)) = (self.snap.doc.clone(), self.board) else { return };
        let old = id.and_then(|id| d.column(id)).map_or((String::new(), 10), |c| (String::from(c.name()), c.limit()));
        let form = ColumnForm { id, board, name: old.0.clone(), limit: old.1, old, error: String::new(), focus: true };
        self.show(Dialog::Column(form));
    }

    pub fn manage_dialog(&mut self) {
        let mut m = Manage { boards: Vec::new(), sure: 0, message: "", error: String::new() };
        self.list_boards(&mut m);
        self.show(Dialog::Manage(m));
    }

    fn list_boards(&self, m: &mut Manage) {
        let doc = self.store.snapshot().doc;
        m.boards = doc.map(|d| view::boards(&d).iter().map(|b| (b.id, String::from(b.name()), 0)).collect()).unwrap_or_default();
    }

    pub fn calendar_dialog(&mut self) {
        if let Some(board) = self.board {
            let day = today(&self.zone);
            self.show(Dialog::Calendar(CalendarView { board, month: Month::of(day), day }));
        }
    }

    pub fn settings_dialog(&mut self) {
        let mut s = Settings::default();
        s.refresh(self.snap.doc.as_deref());
        self.show(Dialog::Settings(s));
    }

    /// an action of a dialog that stays open was stored
    pub fn dialog_stored(&mut self, made: Option<Guid>) {
        let doc = self.store.snapshot().doc;
        match core::mem::take(&mut self.dialog) {
            Dialog::Manage(mut m) => {
                if m.boards.iter().any(|b| b.2 != 0 && b.0 == self.editor.board) {
                    self.editor.close();
                }
                self.list_boards(&mut m);
                (m.sure, m.message) = (0, "Boards deleted.");
                m.error.clear();
                self.dialog = Dialog::Manage(m);
            }
            Dialog::Settings(mut s) => {
                s.stored(doc.as_deref(), made);
                self.dialog = Dialog::Settings(s);
            }
            d => self.dialog = d,
        }
    }

    /// the document changed under an open dialog
    pub fn dialog_refresh(&mut self) {
        if let Dialog::Settings(s) = &mut self.dialog {
            s.refresh(self.snap.doc.as_deref());
        }
    }

    pub fn dialog_ui(&mut self, ui: &mut Ui) {
        let id = self.dialog.id();
        if id == ID_DIALOG {
            return;
        }
        let open = self.dialog_open.clone();
        if open.get() == 0 {
            // closed: the library gives the keyboard back
            ui.dialog_begin(id, "", &open);
            ui.dialog_end();
            self.dialog = Dialog::None;
            return;
        }
        let mut d = core::mem::take(&mut self.dialog);
        match &mut d {
            Dialog::None => {}
            Dialog::Confirm { title, text, action, then } => {
                if ui.dialog_begin(id, title, &open) {
                    ui.ts_font(TS_BODY);
                    let w = ui.text.width(text);
                    let w = ui.px2dip(w) + 2;
                    ui.next_size(w.clamp(272, 440), 0);
                    paragraph(ui, TS_BODY, text);
                    if ui.dialog_buttons(Some(action), None, Some(t("Cancel"))) == DLG_PRIMARY {
                        self.run(ui, then.clone());
                    }
                }
                ui.dialog_end();
            }
            Dialog::Board(f) => self.board_form(ui, id, &open, f),
            Dialog::Column(f) => self.column_form(ui, id, &open, f),
            Dialog::Manage(m) => self.manage_ui(ui, id, &open, m),
            Dialog::Calendar(c) => self.calendar_ui(ui, id, &open, c),
            Dialog::Settings(s) => self.settings_ui(ui, id, &open, s),
        }
        // (an action may have opened the next one already)
        if matches!(self.dialog, Dialog::None) {
            self.dialog = d;
        }
    }

    fn board_form(&mut self, ui: &mut Ui, id: u32, open: &Shared<i32>, f: &mut BoardForm) {
        let (enter, esc) = field_keys(ui, &[ID_NAME], &[ID_NOTES]);
        let lock = if self.saving(true) { BOX_DISABLED } else { 0 };
        if ui.dialog_begin(id, if f.id.is_none() { t("New board") } else { t("Edit board") }, open) {
            ui.next_size(FORM_W, 0);
            ui.box_begin(0, BOX_V | lock, 14);
            labelled(ui, t("Board name"));
            ui.textbox(ID_NAME, None, &mut f.name, 4096);
            ui.box_end();
            if self.prefs.groups {
                labelled(ui, t("Board group"));
                let mut sel = f.groups.iter().position(|g| g.0 == f.group).map_or(-1, |k| k as i32);
                let names: Vec<&str> = f.groups.iter().map(|g| g.1.as_str()).collect();
                if combo(ui, ID_GROUP, &mut sel, &names, "") & EV_ACT != 0 {
                    f.group = f.groups.get(sel as usize).and_then(|g| g.0);
                }
                ui.box_end();
            }
            labelled(ui, t("Notes"));
            ui.next_size(0, 100);
            let cap = (f.notes.len() as u32 + 65536).min(TB_CAP_MASK);
            ui.textbox(ID_NOTES, None, &mut f.notes, cap | TB_MULTI | TB_WRAP);
            ui.box_end();
            error_line(ui, &f.error);
            ui.box_end();
            if core::mem::take(&mut f.focus) {
                ui.focus(ID_NAME);
            }
            let r = ui.dialog_buttons(Some(t("Save")), None, Some(t("Cancel")));
            if esc {
                open.set(0);
                ui.repass();
            } else if r == DLG_PRIMARY || enter {
                open.set(1); // until it is stored
                f.error.clear();
                let (name, notes, old, group, id) = (f.name.clone(), f.notes.clone(), f.old.clone(), f.group, f.id);
                self.commit(ui, Then::Dialog, move |e, made| {
                    let saved = match id {
                        None => e.create_board(&name, &notes, group)?,
                        Some(id) => {
                            e.edit_board(id, &name, &notes, &old.0, &old.1)?;
                            // an assignment made elsewhere stays when this form did not change it
                            if group != old.2 {
                                e.assign_group(id, group)?;
                            }
                            id
                        }
                    };
                    *made.lock() = Some(saved);
                    Ok(())
                });
            }
        }
        ui.dialog_end();
    }

    fn column_form(&mut self, ui: &mut Ui, id: u32, open: &Shared<i32>, f: &mut ColumnForm) {
        let (enter, esc) = field_keys(ui, &[ID_NAME, ID_LIMIT], &[]);
        let lock = if self.saving(true) { BOX_DISABLED } else { 0 };
        if ui.dialog_begin(id, if f.id.is_none() { t("New column") } else { t("Edit column") }, open) {
            ui.next_size(FORM_W, 0);
            ui.box_begin(0, BOX_V | lock, 14);
            labelled(ui, t("Column name"));
            ui.textbox(ID_NAME, None, &mut f.name, 4096);
            ui.box_end();
            labelled(ui, t("Task limit (0 = no limit)"));
            ui.number_box(ID_LIMIT, &mut f.limit, &jflib::ui::Range::new(0, i32::MAX, 1, 0));
            ui.box_end();
            error_line(ui, &f.error);
            ui.box_end();
            if core::mem::take(&mut f.focus) {
                ui.focus(ID_NAME);
            }
            // (a number still being typed counts)
            let mut limit = f.limit;
            let whole = !ui.nb_live(ID_LIMIT, &mut limit) || limit >= 0;
            let r = ui.dialog_buttons(Some(t("Save")), None, Some(t("Cancel")));
            if esc {
                open.set(0);
                ui.repass();
            } else if r == DLG_PRIMARY || enter {
                open.set(1);
                f.error.clear();
                let (name, old, id, board) = (f.name.clone(), f.old.clone(), f.id, f.board);
                self.commit(ui, Then::Dialog, move |e, _| {
                    if !whole {
                        return Err(Error::input("Enter a whole number for the task limit."));
                    }
                    match id {
                        None => e.create_column(board, &name, limit).map(|_| ()),
                        Some(id) => e.edit_column(id, &name, limit, &old.0, old.1),
                    }
                });
            }
        }
        ui.dialog_end();
    }

    fn manage_ui(&mut self, ui: &mut Ui, id: u32, open: &Shared<i32>, m: &mut Manage) {
        if ui.dialog_begin(id, t("Manage boards"), open) {
            ui.next_size(360, 0);
            // (while boards are deleted the selection stays what was sent)
            ui.box_begin(0, BOX_V | if self.saving(true) { BOX_DISABLED } else { 0 }, 12);
            paragraph(ui, TS_BODY, t("Select boards to delete, including all their tasks."));
            ui.next_size(0, (m.boards.len() as i32 * 36).clamp(36, 400.min(ui.client_size().1 - 280).max(72)));
            ui.scroll_begin(ID_LIST, SC_V);
            let mut changed = false;
            for (k, b) in m.boards.iter_mut().enumerate() {
                ui.next_size(0, 36);
                changed |= ui.checkbox(ID_ROWS + k as u32, &b.1, &mut b.2) & EV_ACT != 0;
            }
            ui.scroll_end();
            if changed {
                m.sure = 0;
                m.message = "";
                m.error.clear();
            }
            if m.error.is_empty() && !m.message.is_empty() {
                paragraph(ui, TS_BODY, t(m.message));
            }
            error_line(ui, &m.error);
            ui.box_end();
            let selected: Vec<Guid> = m.boards.iter().filter(|b| b.2 != 0).map(|b| b.0).collect();
            let action = if m.sure != 0 {
                tf("Confirm deletion of {0} board(s)", &[&format!("{}", m.sure)])
            } else {
                t("Delete selected boards").into()
            };
            if ui.dialog_buttons(Some(&action), None, Some(t("Close"))) == DLG_PRIMARY {
                open.set(1);
                m.error.clear();
                if selected.is_empty() {
                    m.message = "Select at least one board.";
                } else if m.sure != selected.len() {
                    // a second click deletes
                    m.sure = selected.len();
                    m.message = "Press again to permanently delete the selected boards.";
                } else {
                    m.message = "";
                    self.commit(ui, Then::StayInDialog, move |e, _| selected.iter().try_for_each(|b| e.delete_board(*b)));
                }
            }
        }
        ui.dialog_end();
    }

    fn calendar_ui(&mut self, ui: &mut Ui, id: u32, open: &Shared<i32>, c: &mut CalendarView) {
        // the tasks of the board as they are now
        let mut tasks: Vec<TaskData> = match &self.snap.doc {
            Some(d) => view::board_tasks(d, c.board).into_iter().map(TaskData::of).filter(|t| t.due.is_some()).collect(),
            None => Vec::new(),
        };
        if ui.dialog_begin(id, t("Task calendar"), open) {
            let room = (ui.client_size().1 - 240).clamp(220, 560);
            let count = |d: Date| tasks.iter().filter(|t| t.due == Some(d)).count() as u32;
            let n = count(c.day) as i32;
            let list = if n == 0 { 20 } else { (n * 40).min(160) };
            let natural = calendar::HEIGHT + 12 + 20 + 12 + list;
            ui.next_size(calendar::WIDTH, natural.min(room));
            ui.scroll_begin(ID_SCROLL, SC_V);
            ui.next_size(calendar::WIDTH, 0);
            ui.box_begin(0, BOX_V, 12);
            if let Some(d) = calendar::month(ui, ID_MONTH, &mut c.month, Some(c.day), today(&self.zone), &count) {
                c.day = d;
                ui.repass();
            }
            paragraph(ui, TS_BODY_STRONG, &format!("{} {}", t("Tasks due on"), lang::date(c.day)));
            tasks.retain(|t| t.due == Some(c.day));
            // without a time first, then by time and title
            tasks.sort_by(|a, b| a.time.cmp(&b.time).then_with(|| jflib::ui::i18n::collate(&a.title, &b.title)));
            if tasks.is_empty() {
                paragraph(ui, TS_BODY, t("No tasks due on this date."));
            } else {
                ui.next_size(0, list);
                ui.scroll_begin(ID_LIST, SC_V);
                for (k, task) in tasks.iter().enumerate() {
                    let at = task.time.map_or_else(|| String::from(t("Any time")), lang::time);
                    let label = crate::fields::fit(ui, TS_BODY, &format!("{at} · {}", task.title), ui.dp(calendar::WIDTH - 30));
                    ui.next_size(0, 40);
                    ui.next_flags(ST_SUBTLE);
                    if ui.label_button(ID_ROWS + k as u32, &label, TS_BODY, 16) & EV_ACT != 0 {
                        open.set(0);
                        self.run(ui, Do::OpenTask(task.id));
                    }
                }
                ui.scroll_end();
            }
            ui.box_end();
            ui.scroll_end();
            ui.dialog_buttons(Some(t("Close")), None, None);
        }
        ui.dialog_end();
    }
}
