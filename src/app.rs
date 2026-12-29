// app -- the window: its header, the board or the welcome page, the task editor beside it, the
// status line; and what the user does (Do), one action at a time.
//
// Files are written by worker threads (store.rs).  While an action runs `busy` holds it and
// further actions are ignored, as in the .NET edition; when it is done `then` says how to go on.
// A monitor thread looks after the data file and wakes the window when it brought something new.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use jflib::datetime::Zone;
use jflib::gfx::Surface;
use jflib::plat;
use jflib::plat::sync::Mutex;
use jflib::plat::task::{Task, spawn_blocking};
use jflib::ui::{App, AppDesc, Mi, Shared, Ui, consts::*, keys::*};

use crate::board::{Drag, TIMER_DRAG, View};
use crate::core::{Document, Editor, Entity, Error, Guid, Result, edit::{DATES_CHANGED, place}, view};
use crate::dialogs::Dialog;
use crate::editor::TaskEditor;
use crate::fields::{self, LongTip, TIMER_TIP, combo, fit, line_h, notice, paragraph, wrap};
use crate::lang::{self, t, tf};
use crate::palette::{self, Palette};
use crate::prefs::Prefs;
use crate::reminders::{Reminders, TIMER_REMIND};
use crate::store::{Snapshot, State, Store};

pub const NAME: &str = "Kanban Tasker SoloSync";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const ID_ROOT: u32 = 100;
const ID_NEW_BOARD: u32 = 101;
const ID_CALENDAR: u32 = 102;
const ID_MORE: u32 = 103;
const ID_SETTINGS: u32 = 104;
const ID_GROUP: u32 = 110;
const ID_BOARD: u32 = 111;
const ID_ERROR: u32 = 120;
const ID_CREATE: u32 = 130;
const ID_OPEN: u32 = 131;
const ID_FIRST: u32 = 132;
const ID_PATH: u32 = 140;
const ID_STATUS: u32 = 141;
const ID_FILES: u32 = 0x0001_0000; // .. + 0x3FFF

const CMD_DO: u32 = 1;
const CMD_MENU: u32 = 0x1000; // + the row
const MENU_ROWS: u16 = 4096;
static M_MENU: [Mi; 1] = [Mi::List(CMD_MENU, MENU_ROWS, "")];

// DIP: the window as it starts, the task editor, where it moves over the board
const PANE_W: i32 = 380;
const INLINE_FROM: i32 = 1100;
const TWO_ROWS_BELOW: i32 = 1250;

// macOS draws its own title bar; elsewhere ours has the colour of the page
const TITLE_BAR: bool = cfg!(any(windows, target_os = "linux"));

pub const DESC: AppDesc = AppDesc {
    title: NAME,
    flags: AF_RESIZABLE | AF_SINGLE_INSTANCE | if TITLE_BAR { AF_CUSTOM_TITLEBAR } else { 0 },
    w: 1420,
    h: 900,
    min_w: 360,
    min_h: 400,
    ..AppDesc::NONE
};

/// what the user can do
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Nothing,
    CreateFile,
    OpenFile,
    /// this data file
    Open(String),
    SelectBoard(Guid),
    SelectGroup(Option<Guid>),
    NewBoard,
    EditBoard,
    ManageBoards,
    DeleteBoard,
    DeleteBoardNow(Guid),
    NewColumn,
    EditColumn(Guid),
    MoveColumn(Guid, i64),
    Collapse(Guid),
    DeleteColumn(Guid),
    DeleteColumnNow(Guid),
    NewTask(Guid),
    OpenTask(Guid),
    MoveTask(Guid, Guid, i64),
    DeleteTask(Guid),
    DeleteTaskNow(Guid),
    SaveTask,
    CloseTask,
    Calendar,
    Settings,
    Quit,
    /// the user agreed to lose the draft: close the editor, then this
    Discard(Box<Do>),
}

/// how an action goes on once it is stored
pub enum Then {
    Nothing,
    CloseEditor,
    /// the task editor stays open when it failed
    SaveTask,
    /// the open dialog closes, or shows the error
    Dialog,
    /// the dialog stays open in any case (settings, manage boards)
    StayInDialog,
    /// another data file
    Opened,
    Started,
}

/// the entry an action made
pub type Made = Arc<Mutex<Option<Guid>>>;

struct Busy {
    task: Task<Result<()>>,
    then: Then,
    made: Made,
    // for the status line: something is being written
    writes: bool,
}

struct Bar {
    /// a message id with its detail
    text: String,
    /// about the data file: it goes when the file is fine again
    storage: bool,
}

pub struct Kanban {
    pub prefs: Prefs,
    pub store: Arc<Store>,
    pub snap: Snapshot,
    pub board: Option<Guid>,
    boards: Vec<(Guid, String)>,
    groups: Vec<(Option<Guid>, String)>,
    pub view: View,
    // the view is made anew: another document, language or scale
    stale: bool,
    scale: (i32, u32),
    pub drag: Option<Drag>,
    pub no_click: bool,
    pub pal: Palette,
    pub editor: TaskEditor,
    pub dialog: Dialog,
    pub dialog_open: Shared<i32>,
    pub zone: Zone,
    pub tip: LongTip,
    todo: Vec<Do>,
    busy: Option<Busy>,
    bar: Option<Bar>,
    menu: Vec<Do>,
    files: Shared<i32>,
    files_create: bool,
    path: String,
    logo: Vec<(i32, Rc<Surface>)>,
    reminders: Reminders,
    /// a file another start asked for, until no action and no dialog is in the way
    asked: Option<String>,
    started: bool,
    quit: bool,
}

/// the settings folder: --config DIR, else the app's own (--demo: one in memory)
fn profile() -> String {
    let given = |name: &str| plat::args().iter().any(|a| a == name);
    if given("--demo") {
        crate::demo::prepare();
        return crate::demo::DIR.into();
    }
    if let Some(d) = plat::arg_value("--config") {
        return crate::store::full_path(&d);
    }
    if given("--shot") || given("--script") {
        return "mem://profile".into(); // a run without a window leaves the user's settings alone
    }
    plat::vfs::app_dir(plat::vfs::APP_DATA).unwrap_or_else(|| String::from("config://profile"))
}

fn local_zone() -> Zone {
    let Some(id) = plat::fs::local_zone_id() else { return Zone::utc() };
    zone_named(&id).or_else(|| zone_of_system(&id)).unwrap_or_else(Zone::utc)
}

// "Europe/Berlin", or "win:W. Europe Standard Time" on Windows
fn zone_named(id: &str) -> Option<Zone> {
    match id.strip_prefix("win:") {
        Some(key) => Zone::from_windows(key),
        None => Zone::by_name(id),
    }
}

// an older name the library's table does not have ("Europe/Kiev"): the system's own file
fn zone_of_system(id: &str) -> Option<Zone> {
    if cfg!(windows) || id.contains("..") {
        return None;
    }
    let data = plat::read_file(&format!("/usr/share/zoneinfo/{id}")).or_else(|| plat::read_file("/etc/localtime"))?;
    Zone::from_tzif(id, &data)
}

impl Kanban {
    pub fn new() -> Kanban {
        lang::init();
        let dir = profile();
        let prefs = Prefs::load(&dir);
        lang::set(&prefs.language);
        let store = Arc::new(Store::new(&plat::fs::join(&dir, "Recovery"), prefs.device));
        Kanban {
            board: prefs.board,
            snap: store.snapshot(),
            store,
            prefs,
            boards: Vec::new(),
            groups: Vec::new(),
            view: View::default(),
            stale: true,
            scale: (0, 0),
            drag: None,
            no_click: false,
            pal: Palette::default(),
            editor: TaskEditor::default(),
            dialog: Dialog::None,
            dialog_open: Shared::new(0),
            zone: local_zone(),
            tip: LongTip::default(),
            todo: Vec::new(),
            busy: None,
            bar: None,
            menu: Vec::new(),
            files: Shared::new(0),
            files_create: false,
            path: String::new(),
            logo: Vec::new(),
            reminders: Reminders::default(),
            asked: None,
            started: false,
            quit: false,
        }
    }

    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }

    /// the task editor (or the open dialog) waits until what it holds is stored
    pub fn saving(&self, dialog: bool) -> bool {
        self.busy.as_ref().is_some_and(|b| match b.then {
            Then::SaveTask => !dialog,
            Then::Dialog | Then::StayInDialog => dialog,
            _ => false,
        })
    }

    /// queues an action for after this frame
    pub fn run(&mut self, ui: &mut Ui, what: Do) {
        if what != Do::Nothing {
            self.todo.push(what);
            ui.cmd_run(CMD_DO, 0);
        }
    }

    /// a menu below a button (its rectangle in px, the menu centred to it; None: at the pointer)
    /// with rows made now: label, enabled, ML_* flags, what it does
    pub fn menu_open(&mut self, ui: &mut Ui, below: Option<[i32; 4]>, rows: Vec<(String, bool, u8, Do)>) {
        let labels: Vec<String> = rows.iter().map(|r| r.0.replace('&', "&&")).collect();
        let flags: Vec<u8> = rows.iter().map(|r| r.2).collect();
        ui.menu_list(CMD_MENU, &labels);
        ui.menu_list_flags(CMD_MENU, &flags);
        for (k, r) in rows.iter().enumerate() {
            ui.cmd_state(CMD_MENU + k as u32, if r.1 { 0 } else { CF_DISABLED });
        }
        match below {
            Some([x, y, w, h]) => {
                // as wide as the style makes it: the rows' paddings and icon column, the flyout's
                // own padding.  Kept in the window, else the library flips it to the left
                ui.ts_font(TS_BODY);
                let text = rows.iter().map(|r| ui.text.width(&r.0)).max().unwrap_or(0);
                let wide = (text + ui.dp(50)).max(ui.dp(120)) + 2 * ui.dp(4);
                let x = (x + (w - wide) / 2).min(ui.fb().w - wide - ui.dp(4)).max(ui.dp(4));
                ui.menu_popup_at(&M_MENU, x, y + h + ui.dp(4));
            }
            None => ui.menu_popup(&M_MENU),
        }
        self.menu = rows.into_iter().map(|r| r.3).collect();
    }

    pub fn error(&mut self, message: &str) {
        self.bar = Some(Bar { text: message.into(), storage: false });
    }

    pub fn save_prefs(&mut self) -> bool {
        self.prefs.board = self.board;
        self.prefs.save()
    }

    // ------------------------------------------------------------------ actions on the file

    /// one action against the document, on a worker
    pub fn commit(&mut self, ui: &mut Ui, then: Then, edit: impl FnOnce(&mut Editor, &Made) -> Result<()> + Send + 'static) {
        if self.busy.is_some() {
            return;
        }
        let made: Made = Arc::new(Mutex::new(None));
        let (store, m) = (self.store.clone(), made.clone());
        let job = move || store.commit(Box::new(move |e| edit(e, &m)));
        let task = ui.spawn(async move { spawn_blocking(job).await });
        self.busy = Some(Busy { task, then, made, writes: true });
        ui.timer(TIMER_BUSY, 250);
    }

    fn file(&mut self, ui: &mut Ui, then: Then, path: String, create: bool) {
        let store = self.store.clone();
        let job = move || if create { store.create(&path) } else { store.open(&path) };
        let task = ui.spawn(async move { spawn_blocking(job).await });
        self.busy = Some(Busy { task, then, made: Made::default(), writes: false });
    }

    fn finish(&mut self, ui: &mut Ui) {
        if !self.busy.as_ref().is_some_and(|b| b.task.is_done()) {
            return;
        }
        let Some(b) = self.busy.take() else { return };
        let r = b.task.take().unwrap_or_else(|| Err(Error::data("The file could not be written.")));
        let made = *b.made.lock();
        self.drag = None;
        match (b.then, r) {
            (Then::SaveTask, Err(e)) => {
                self.editor.save_failed = true;
                if let (true, Some(d)) = (e.msg == DATES_CHANGED, self.store.snapshot().doc) {
                    self.editor.rebase(&d, &self.zone);
                }
                self.error(&e.msg);
            }
            // (a dialog closed meanwhile cannot show it)
            (Then::Dialog | Then::StayInDialog, Err(e)) if self.dialog.is_open(&self.dialog_open) => {
                self.dialog.failed(&e.msg);
                self.quit = false; // what was entered is not stored: the window stays too
            }
            (Then::Started, _) => self.told_aside(),
            (Then::Opened, r) => {
                // (also a valid file that could not be merged with a copy beside it, or not be
                // written: the store has it open and says so)
                let path = self.store.snapshot().path;
                if r.is_ok() || path.is_some() && path != self.prefs.file {
                    self.editor.close();
                    self.prefs.file = path;
                    self.board = None;
                    if !self.save_prefs() {
                        self.error("The settings could not be saved.");
                    }
                }
                match r {
                    Err(e) => self.error(&e.msg),
                    Ok(()) => self.told_aside(),
                }
            }
            (_, Err(e)) => self.error(&e.msg),
            (Then::SaveTask | Then::CloseEditor, Ok(())) => self.editor.close(),
            (Then::Dialog, Ok(())) => {
                if let (Dialog::Board(_), Some(id)) = (&self.dialog, made) {
                    self.board = Some(id);
                    self.reveal(id);
                }
                self.dialog_open.set(0);
            }
            (Then::StayInDialog, Ok(())) => self.dialog_stored(made),
            (Then::Nothing, Ok(())) => {}
        }
        self.pull(ui);
        self.render(ui);
        ui.invalidate();
        if self.quit {
            self.quit = false;
            self.run(ui, Do::Quit);
        }
    }

    // a damaged recovery copy was set aside while the file was opened
    fn told_aside(&mut self) {
        if self.store.set_aside() {
            self.error("The local recovery copy was damaged. It was set aside, and the data file was opened without it.");
        }
    }

    // the board just saved is shown: its group is selected when the selection would hide it
    fn reveal(&mut self, id: Guid) {
        let Some(d) = self.store.snapshot().doc else { return };
        if !self.prefs.groups || self.prefs.group.is_none() {
            return;
        }
        if let Some(b) = view::board(&d, id) {
            let g = view::board_group(&d, b);
            if self.prefs.group != Some(g.unwrap_or(Guid::EMPTY)) {
                self.prefs.group = Some(g.unwrap_or(Guid::EMPTY));
            }
        }
    }

    // what the store has now -> it is something new
    fn pull(&mut self, ui: &mut Ui) -> bool {
        let s = self.store.snapshot();
        let new = s.ver != self.snap.ver || s.path != self.snap.path;
        if new {
            self.snap = s;
            ui.invalidate();
        }
        new
    }

    // ------------------------------------------------------------------ what is shown

    // the boards the group selection shows
    fn shown<'a>(&self, d: &'a crate::core::Document) -> Vec<&'a Entity> {
        match self.prefs.group {
            Some(g) if self.prefs.groups => view::boards_in_group(d, if g.is_empty() { None } else { Some(g) }),
            _ => view::boards(d),
        }
    }

    /// brings everything in line with the document, the preferences and the language
    pub fn render(&mut self, ui: &mut Ui) {
        self.stale = true;
        self.groups.clear();
        self.boards.clear();
        if let Some(d) = self.snap.doc.clone() {
            if self.prefs.group_workspace != Some(d.id) {
                self.prefs.group_workspace = Some(d.id);
                self.prefs.group = None;
            }
            self.groups.push((None, t("All boards").into()));
            self.groups.push((Some(Guid::EMPTY), t("Ungrouped").into()));
            self.groups.extend(view::groups(&d).iter().map(|g| (Some(g.id), String::from(g.name()))));
            if !self.groups.iter().any(|g| g.0 == self.prefs.group) {
                self.prefs.group = None;
            }
            // another device may move the board of an open draft into another group: it stays shown
            if self.editor.open && self.board == Some(self.editor.board) {
                let there = view::board(&d, self.editor.board).is_some();
                if there && !self.shown(&d).iter().any(|b| b.id == self.editor.board) {
                    self.prefs.group = None;
                }
            }
            self.boards = self.shown(&d).iter().map(|b| (b.id, String::from(b.name()))).collect();
        }
        if !self.boards.iter().any(|b| Some(b.0) == self.board) {
            self.board = self.boards.first().map(|b| b.0);
        }
        if self.snap.state == State::Error {
            self.bar = Some(Bar { text: self.snap.message.clone(), storage: true });
        } else if self.bar.as_ref().is_some_and(|b| b.storage) {
            self.bar = None;
        }
        let title = match self.boards.iter().find(|b| Some(b.0) == self.board) {
            Some(b) => format!("{} — {NAME}", b.1),
            None => String::from(NAME),
        };
        if ui.title() != title {
            ui.set_title(&title);
        }
        if let (true, Some(d)) = (self.editor.open, self.snap.doc.clone()) {
            self.editor.refresh(&d);
        }
        self.remind(ui);
    }

    fn remind(&mut self, ui: &mut Ui) {
        let Some(d) = self.snap.doc.clone() else { return };
        let (shown, refused) = self.reminders.update(ui, &d, &self.zone, self.prefs.reminded.entry(d.id).or_default());
        if shown {
            self.prefs.save(); // not again after a crash
        }
        if refused && self.bar.is_none() {
            self.error("The reminder could not be shown. Check your system's notification settings.");
        }
    }

    // looks at the file first and then for reminders (UIC_WAKE): one that came from another device
    // while the computer slept must not count as shown
    fn refresh_and_remind(&mut self, ui: &mut Ui) {
        if ui.headless() {
            return self.remind(ui);
        }
        let store = self.store.clone();
        ui.spawn(async move {
            spawn_blocking(move || store.refresh()).await;
            plat::wake();
        })
        .detach();
    }

    fn rebuild(&mut self, ui: &mut Ui) {
        let scale = (ui.dpi(), ui.text_scale());
        if !self.stale && scale == self.scale {
            return;
        }
        (self.stale, self.scale) = (false, scale);
        let mut v = core::mem::take(&mut self.view);
        if let (Some(d), Some(b)) = (&self.snap.doc, self.board) {
            v.build(ui, d, b, &|c| self.prefs.collapsed.contains(&c));
        }
        self.view = v;
    }

    /// after a change of the language in the settings
    pub fn relabel(&mut self, ui: &mut Ui) {
        lang::set(&self.prefs.language);
        self.render(ui);
        ui.invalidate();
    }

    pub fn theme(&mut self, ui: &mut Ui) {
        // (--theme of the command line and of a script wins over "system")
        if self.prefs.theme != "system" || !ui.headless() {
            palette::apply(ui, &self.prefs.theme);
        }
    }

    // ------------------------------------------------------------------ actions

    fn act(&mut self, ui: &mut Ui, what: Do) {
        if self.busy.is_some() {
            if what == Do::Quit {
                self.quit = true; // as soon as it is written
            }
            return;
        }
        // actions that close the task editor ask before a draft is lost
        let leaves = matches!(
            what,
            Do::CreateFile | Do::OpenFile | Do::Open(_) | Do::SelectBoard(_) | Do::SelectGroup(_) | Do::NewBoard | Do::NewTask(_) | Do::OpenTask(_) | Do::CloseTask | Do::Quit
        );
        if leaves && self.editor.changed() {
            self.confirm(
                t("Discard task draft?"),
                String::from(t("Your unsaved changes will be discarded.")),
                t("Discard"),
                Do::Discard(Box::new(what)),
            );
            return;
        }
        let doc = self.snap.doc.clone();
        match what {
            Do::Nothing => {}
            Do::Discard(next) => {
                self.editor.close();
                self.act(ui, *next);
            }
            Do::CreateFile | Do::OpenFile => {
                self.files_create = what == Do::CreateFile;
                self.path = if self.files_create {
                    let dir = plat::user_dir(plat::DIR_DOCUMENTS).unwrap_or_default();
                    plat::fs::join(&dir, "KanbanTasker.kanban.json").replace('\\', "/")
                } else {
                    self.snap.path.clone().or_else(|| plat::user_dir(plat::DIR_DOCUMENTS)).unwrap_or_default().replace('\\', "/")
                };
                self.files.set(1);
            }
            Do::Open(path) => self.file(ui, Then::Opened, path, false),
            Do::SelectBoard(id) => {
                self.editor.close();
                self.board = Some(id);
                if !self.save_prefs() {
                    self.error("The settings could not be saved.");
                }
                self.render(ui);
            }
            Do::SelectGroup(g) => {
                self.editor.close();
                let old = core::mem::replace(&mut self.prefs.group, g);
                if !self.save_prefs() {
                    self.prefs.group = old;
                    self.error("The settings could not be saved.");
                }
                self.render(ui);
            }
            Do::NewBoard => {
                if doc.is_none() {
                    self.act(ui, Do::CreateFile);
                    return;
                }
                self.editor.close();
                self.board_dialog(ui, None);
            }
            Do::EditBoard => {
                if self.board.is_some() {
                    self.board_dialog(ui, self.board);
                }
            }
            Do::ManageBoards => self.manage_dialog(),
            Do::DeleteBoard => {
                if let Some(b) = doc.as_ref().and_then(|d| view::board(d, self.board?)) {
                    let text = tf("Delete “{0}”, all its columns and all its tasks?", &[b.name()]);
                    self.confirm(t("Delete board?"), text, t("Delete"), Do::DeleteBoardNow(b.id));
                }
            }
            Do::DeleteBoardNow(id) => {
                // (a draft of another board stays: its own may have been deleted elsewhere)
                let then = if self.editor.open && self.editor.board == id { Then::CloseEditor } else { Then::Nothing };
                self.commit(ui, then, move |e, _| e.delete_board(id));
            }
            Do::NewColumn => self.column_dialog(ui, None),
            Do::EditColumn(id) => self.column_dialog(ui, Some(id)),
            Do::MoveColumn(id, to) => {
                let Some(board) = self.board else { return };
                let others = move |d: &Document| -> Vec<Guid> {
                    view::columns(d, board).iter().map(|c| c.id).filter(|c| *c != id).collect()
                };
                let seen = doc.as_ref().map(|d| others(d)).unwrap_or_default();
                self.commit(ui, Then::Nothing, move |e, _| {
                    let to = place(&seen, to, &others(e.doc));
                    e.move_column(id, to)
                });
            }
            Do::Collapse(id) => {
                if !self.prefs.collapsed.remove(&id) {
                    self.prefs.collapsed.insert(id);
                }
                if !self.save_prefs() {
                    self.error("The settings could not be saved.");
                }
                self.stale = true;
            }
            Do::DeleteColumn(id) => {
                if let Some(c) = doc.as_ref().and_then(|d| d.column(id)) {
                    let text = tf("Delete “{0}” and all its tasks?", &[c.name()]);
                    self.confirm(t("Delete column?"), text, t("Delete"), Do::DeleteColumnNow(id));
                }
            }
            Do::DeleteColumnNow(id) => self.commit(ui, Then::Nothing, move |e, _| e.delete_column(id)),
            Do::NewTask(column) => {
                if let (Some(d), Some(b)) = (&doc, self.board) {
                    self.editor.start(ui, d, b, column, None, &self.zone);
                }
            }
            Do::OpenTask(id) => {
                if let Some((d, e)) = doc.as_ref().and_then(|d| Some((d, view::task(d, id)?))) {
                    let column = e.guid(crate::core::field::COLUMN_ID).unwrap_or_default();
                    self.editor.start(ui, d, e.board, column, Some(e), &self.zone);
                }
            }
            Do::MoveTask(id, column, to) => {
                // (`to` counts what the screen showed; the file may have brought others meanwhile)
                let others = move |d: &Document| -> Vec<Guid> {
                    view::tasks(d, column).iter().map(|t| t.id).filter(|t| *t != id).collect()
                };
                let seen = doc.as_ref().map(|d| others(d)).unwrap_or_default();
                self.commit(ui, Then::Nothing, move |e, _| {
                    let to = place(&seen, to, &others(e.doc));
                    e.move_task(id, column, to)
                });
            }
            Do::DeleteTask(id) => {
                if let Some(e) = doc.as_ref().and_then(|d| d.task(id)) {
                    let text = tf("Delete “{0}”?", &[e.text(crate::core::field::TITLE)]);
                    self.confirm(t("Delete task?"), text, t("Delete"), Do::DeleteTaskNow(id));
                }
            }
            Do::DeleteTaskNow(id) => {
                let then = if self.editor.open && self.editor.id() == id { Then::CloseEditor } else { Then::Nothing };
                self.commit(ui, then, move |e, _| e.delete_task(id));
            }
            Do::SaveTask => {
                self.editor.add_tag(); // (typed, but not confirmed with Enter)
                let (data, original) = self.editor.result();
                self.commit(ui, Then::SaveTask, move |e, _| e.save_task(&data, original.as_ref()).map(|_| ()));
            }
            Do::CloseTask => self.editor.close(),
            Do::Calendar => self.calendar_dialog(),
            Do::Settings => self.settings_dialog(),
            Do::Quit => {
                self.save_prefs();
                ui.quit();
            }
        }
        ui.invalidate();
    }

    // ------------------------------------------------------------------ parts of the window

    fn title_bar(&mut self, ui: &mut Ui) {
        let title = String::from(ui.title());
        ui.titlebar_begin_opt(None, 0);
        let s = ui.dp(16);
        let r = ui.place(s, s);
        self.draw_logo(ui, r);
        ui.spacer(10);
        ui.next_size(-1, 0);
        ui.text(TS_CAPTION | TX_ELLIPSIS, &title);
        ui.titlebar_end();
    }

    // the logo at a size, scaled down once
    fn draw_logo(&mut self, ui: &mut Ui, r: [i32; 4]) {
        let size = r[2];
        if !self.logo.iter().any(|l| l.0 == size) {
            let load = || {
                let src = jflib::img_core::io::load_ex("app://logo.png", None, None).ok()?;
                let mut dst = Surface::new(size, size, src.fmt);
                let ok = jflib::img_core::resample::resize(&src, &mut dst, jflib::img_core::resample::RS_LANCZOS3, 0) == 0;
                ok.then(|| Rc::new(dst))
            };
            if let Some(sf) = load() {
                self.logo.push((size, sf));
            }
        }
        if let Some((_, sf)) = self.logo.iter().find(|l| l.0 == size) {
            ui.draw_image(sf, 1, r[0], r[1], r[2], r[3]);
        }
    }

    // the header row(s) from y on -> its height
    fn header(&mut self, ui: &mut Ui, y: i32, w: i32) -> i32 {
        let (edge, row, gap) = (ui.dp(20), ui.dp(32), ui.dp(12));
        let have = self.snap.doc.is_some();
        ui.ts_font(TS_SUBTITLE);
        let name_w = ui.text.width(NAME);
        ui.ts_font(TS_BODY);
        let (new, calendar) = (t("New board"), t("Calendar"));
        let wide = [ui.text.width(new) + ui.dp(24), ui.text.width(calendar) + ui.dp(24), ui.dp(44), ui.dp(44)];
        let narrow = [ui.dp(44); 4];
        let total = |b: &[i32; 4]| b.iter().sum::<i32>() + 3 * ui.dp(4);
        // a narrow window: the texts of the buttons become icons, then the name goes
        let logo = ui.dp(32);
        let room = w - 2 * edge;
        let named = logo + ui.dp(10) + name_w;
        let texts = total(&wide) + gap + named <= room;
        let b = if texts { wide } else { narrow };
        let named = if total(&b) + gap + named <= room { named } else { logo };
        let bx = w - edge - total(&b);
        let left = edge + named + gap;
        let groups = self.prefs.groups;
        let two = groups && ui.px2dip(w) < TWO_ROWS_BELOW || bx - gap - left < ui.dp(180);
        // the selectors, in the middle of what the row has left or in a row of their own
        let y0 = y + gap;
        let (a, e, sy) = if two { (edge, w - edge, y0 + row + gap) } else { (left, bx - gap, y0) };
        let sw = (e - a).min(ui.dp(if groups { 512 } else { 340 }));
        let sx = a + ((e - a - sw) >> 1);

        self.draw_logo(ui, [edge, y0, logo, logo]);
        ui.sem_rect(K_IMAGE, 0, [edge, y0, logo, logo], Some(t("Kanban Tasker logo")), 0);
        if named > logo {
            ui.next_rect_px(edge + logo + ui.dp(10), y0, name_w + ui.dp(2), row);
            ui.text(TS_SUBTITLE, NAME);
        }
        self.selectors(ui, [sx, sy, sw, row], groups, have);

        let mut x = bx;
        for (k, id) in [ID_NEW_BOARD, ID_CALENDAR, ID_MORE, ID_SETTINGS].into_iter().enumerate() {
            let (label, icon, on) = match id {
                ID_NEW_BOARD => (new, IC_ADD, true),
                ID_CALENDAR => (calendar, IC_CALENDAR, self.board.is_some()),
                ID_MORE => (t("Board actions"), IC_MORE, have),
                _ => (t("Settings"), IC_SETTINGS, true),
            };
            ui.next_rect_px(x, y0, b[k], row);
            let symbol = k > 1 || !texts;
            ui.next_flags(if on { 0 } else { ST_DISABLED } | if symbol { ST_ICON_ONLY } else { 0 });
            let ev = ui.button(id, label);
            if symbol {
                // as large as WinUI's SymbolIcon: its glyphs fill 20 DIP, the library's have a
                // margin (a button's own icon would be 16 DIP with it)
                let s = ui.dp(26);
                let c = ui.color(match () {
                    _ if !on => T_TEXT_DISABLED,
                    _ if ev & EV_HELD != 0 && ev & EV_HOVER != 0 => T_TEXT2,
                    _ => T_TEXT,
                });
                ui.draw_color(c);
                ui.draw_icon(icon, x + ((b[k] - s) >> 1), y0 + ((row - s) >> 1), s << 8);
            }
            let hit = ev & EV_ACT != 0;
            if id == ID_NEW_BOARD && texts {
                ui.tooltip(t("Create a board"));
            }
            if hit {
                match id {
                    ID_NEW_BOARD => self.run(ui, Do::NewBoard),
                    ID_CALENDAR => self.run(ui, Do::Calendar),
                    ID_SETTINGS => self.run(ui, Do::Settings),
                    _ => {
                        let board = self.board.is_some();
                        self.menu_open(ui, Some([x, y0, b[k], row]), alloc::vec![
                            (t("Edit board").into(), board, 0, Do::EditBoard),
                            (t("Manage boards").into(), true, 0, Do::ManageBoards),
                            (t("Delete board").into(), board, ML_SEP, Do::DeleteBoard),
                        ]);
                    }
                }
            }
            x += b[k] + ui.dp(4);
        }
        gap + row + gap + if two { row + gap } else { 0 }
    }

    fn selectors(&mut self, ui: &mut Ui, r: [i32; 4], groups: bool, have: bool) {
        let off = if have { 0 } else { ST_DISABLED };
        ui.next_rect_px(r[0], r[1], r[2], r[3]);
        ui.box_begin(0, BOX_H | BOX_XCENTER, 12);
        if groups {
            let mut sel = self.groups.iter().position(|g| g.0 == self.prefs.group).map_or(-1, |k| k as i32);
            let names: Vec<&str> = self.groups.iter().map(|g| g.1.as_str()).collect();
            // (160 DIP, less where the row is short)
            ui.next_size(160.min(ui.px2dip(r[2]) * 2 / 5), 0);
            ui.next_flags(off);
            let ev = combo(ui, ID_GROUP, &mut sel, &names, "");
            if ev & EV_ACT == 0 {
                ui.tooltip(t("Board group"));
            } else if let Some(g) = self.groups.get(sel as usize).map(|g| g.0) {
                self.run(ui, Do::SelectGroup(g));
            }
        }
        let mut sel = self.boards.iter().position(|b| Some(b.0) == self.board).map_or(-1, |k| k as i32);
        let names: Vec<&str> = self.boards.iter().map(|b| b.1.as_str()).collect();
        ui.next_size(-1, 0);
        ui.next_flags(off);
        let ev = combo(ui, ID_BOARD, &mut sel, &names, t("Choose a board"));
        if ev & EV_ACT != 0 {
            if let Some(b) = self.boards.get(sel as usize).map(|b| b.0) {
                self.run(ui, Do::SelectBoard(b));
            }
        }
        let notes = self.snap.doc.as_ref().and_then(|d| Some(String::from(d.board(self.board?)?.text(crate::core::field::NOTES))));
        let notes = notes.unwrap_or_else(|| t("Choose a board").into());
        self.tip.offer(ui, ID_BOARD, ev, notes.trim());
        ui.box_end();
    }

    fn welcome(&mut self, ui: &mut Ui, r: [i32; 4]) {
        let none = self.snap.doc.is_none();
        let empty_group = !none && self.prefs.groups && self.prefs.group.is_some();
        let (title, text) = if none {
            (
                t("Your boards, in one local file"),
                t("Create a data file or open an existing one. Choose a locally available Nextcloud folder to use the same boards on your other devices."),
            )
        } else if empty_group {
            (t("No boards in this group"), t("Create a board here or choose another group."))
        } else {
            (t("Ready for your first board"), t("Create a board to start organizing your tasks."))
        };
        let w = ui.dp(460).min(r[2] - 2 * ui.dp(24));
        let tl = wrap(ui, TS_TITLE, title, w, 0);
        let bl = wrap(ui, TS_BODY, text, w, 0);
        let (logo, gap) = (ui.dp(96), ui.dp(16));
        let (th, bh) = (tl.len() as i32 * ui.ts_line(TS_TITLE), bl.len() as i32 * line_h(ui, TS_BODY));
        let h = logo + th + bh + ui.dp(32) + 3 * gap;
        let x = r[0] + ((r[2] - w) >> 1);
        let mut y = r[1] + ((r[3] - h) >> 1).max(0);
        self.draw_logo(ui, [r[0] + ((r[2] - logo) >> 1), y, logo, logo]);
        y += logo + gap;
        for (ts, lines, lh, whole) in [(TS_TITLE, &tl, ui.ts_line(TS_TITLE), title), (TS_BODY, &bl, line_h(ui, TS_BODY), text)] {
            ui.sem_rect(if ts == TS_TITLE { K_HEADING } else { K_TEXT }, 0, [x, y, w, lines.len() as i32 * lh], Some(whole), 1);
            for l in lines {
                ui.next_rect_px(x, y, w, lh);
                ui.text(ts | TX_CENTER, l);
                y += lh;
            }
            y += gap;
        }
        ui.next_rect_px(x, y, w, ui.dp(32));
        ui.box_begin(0, BOX_H | BOX_CENTER | BOX_XCENTER, 8);
        if none {
            if ui.accent_button(ID_CREATE, t("Create data file")) & EV_ACT != 0 {
                self.run(ui, Do::CreateFile);
            }
            if ui.button(ID_OPEN, t("Open data file")) & EV_ACT != 0 {
                self.run(ui, Do::OpenFile);
            }
        } else {
            let label = if empty_group { t("New board") } else { t("Create your first board") };
            if ui.button(ID_FIRST, label) & EV_ACT != 0 {
                self.run(ui, Do::NewBoard);
            }
        }
        ui.box_end();
    }

    fn status_line(&mut self, ui: &mut Ui, r: [i32; 4]) {
        let (edge, lh) = (ui.dp(20), line_h(ui, TS_CAPTION));
        let y = r[1] + ((r[3] - lh) >> 1);
        let opening = !self.started && self.prefs.file.is_some();
        let status = match self.snap.state {
            _ if opening => t("Loading boards…"),
            _ if self.busy.as_ref().is_some_and(|b| b.writes) => t("Saving…"),
            State::Saved => t("Saved locally"),
            State::Pending => t("Saving…"),
            State::Error => t("File needs attention"),
            State::Closed => t("No data file open"),
        };
        ui.ts_font(TS_CAPTION);
        let sw = ui.text.width(status);
        let sx = r[2] - edge - sw;
        let path = if opening { self.prefs.file.as_ref() } else { self.snap.path.as_ref() };
        let shown = path.map(|p| plat::display_name(p)).map(|n| match path {
            Some(p) if !p.contains("://") => p.clone(),
            _ => n,
        });
        let text = shown.as_deref().unwrap_or_else(|| t("Choose a local data file to get started."));
        let pw = (sx - ui.dp(12) - edge).max(0);
        let short = fit(ui, TS_CAPTION, text, pw);
        ui.ts_font(TS_CAPTION);
        let used = ui.text.width(&short);
        fields::draw_lines(ui, TS_CAPTION, edge, y, &[short], self.pal.text2);
        let ev = ui.hit_rect(ID_PATH, edge, y, used, lh, 0);
        ui.sem(K_TEXT, ID_PATH, Some(text), 0);
        self.tip.offer(ui, ID_PATH, ev, shown.as_deref().unwrap_or(""));
        let c = ui.color(T_TEXT);
        fields::draw_lines(ui, TS_CAPTION, sx, y, &[String::from(status)], c);
        let ev = ui.hit_rect(ID_STATUS, sx, y, sw, lh, 0);
        ui.sem(K_STATUS, ID_STATUS, Some(status), 0);
        let more = format!("{} {}", lang::diagnostic(&self.snap.message), t("Your sync app manages transfers to other devices."));
        self.tip.offer(ui, ID_STATUS, ev, &more);
    }

    fn file_dialog(&mut self, ui: &mut Ui) {
        let mode = if self.files_create { FD_SAVE } else { FD_OPEN };
        let open = self.files.clone();
        if ui.filedlg(ID_FILES, mode, &open, &mut self.path, 4096, &["json=Kanban Tasker JSON"]) & EV_ACT != 0 && self.busy.is_none() {
            self.file(ui, Then::Opened, self.path.clone(), self.files_create);
        }
    }

    fn screen(&mut self, ui: &mut Ui) {
        let (w, h) = (ui.fb().w, ui.fb().h); // px
        // (the library cleared the window in the colour of dialogs)
        ui.draw_color(self.pal.page);
        ui.draw_rect(0, 0, w, h);
        let mut y = 0;
        if TITLE_BAR && !ui.mobile() {
            ui.next_rect_px(0, 0, w, ui.dp(32));
            ui.box_begin(ID_ROOT, BOX_V, 0);
            self.title_bar(ui);
            ui.box_end();
            y = ui.dp(32);
        }
        y += self.header(ui, y, w);
        if let Some(b) = &self.bar {
            let text = lang::diagnostic(&b.text);
            let edge = ui.dp(16);
            ui.next_rect_px(edge, y, w - 2 * edge, 0);
            ui.box_begin(ID_ERROR + 5, BOX_V, 0);
            let bar = ui.last_rect();
            if notice(ui, ID_ERROR, IB_ERROR, t("Please check"), &text) {
                self.bar = None;
                ui.repass();
            }
            ui.box_end();
            y += bar[3];
        }
        y += ui.dp(16);
        let foot = ui.dp(28);
        let area = [0, y, w, (h - foot - y).max(0)];
        let pane = if self.editor.open { ui.dp(PANE_W).min(w) } else { 0 };
        let inline = ui.px2dip(w) >= INLINE_FROM;
        let board = [0, y, if inline { w - pane } else { w }, area[3]];
        let opening = !self.started && self.prefs.file.is_some();
        if self.board.is_some() && self.snap.doc.is_some() {
            self.board_ui(ui, board);
        } else if !opening {
            self.welcome(ui, board);
        }
        if self.editor.open {
            if !inline {
                // the pane lies over the board: what is beside it waits
                ui.hit_rect(ID_ROOT + 5, 0, y, w - pane, area[3], HB_BLOCK);
            }
            self.editor_ui(ui, [w - pane, y, pane, area[3]]);
        }
        self.status_line(ui, [0, h - foot, w, foot]);
        self.drag_ui(ui);
    }
}

const TIMER_BUSY: u32 = 12;

impl App for Kanban {
    fn init(&mut self, ui: &mut Ui) -> bool {
        self.theme(ui);
        if let Some(f) = plat::arg_value("--open") {
            self.prefs.file = Some(crate::store::full_path(&f));
        }
        self.save_prefs();
        match self.prefs.file.clone() {
            Some(f) => self.file(ui, Then::Started, f, false),
            None => self.started = true,
        }
        if !ui.headless() {
            crate::store::monitor(self.store.clone());
        }
        true
    }

    fn frame(&mut self, ui: &mut Ui) {
        if !self.started && self.busy.as_ref().is_some_and(|b| b.task.is_done()) {
            self.started = true;
        }
        self.finish(ui);
        if self.started && self.busy.is_none() && !self.dialog.is_open(&self.dialog_open) && self.files.get() == 0 {
            if let Some(path) = self.asked.take() {
                self.run(ui, Do::Open(path));
            }
        }
        self.pal = palette::current(ui, &self.prefs.theme);
        self.drag_keys(ui);
        self.rebuild(ui);
        self.screen(ui);
        self.dialog_ui(ui);
        self.file_dialog(ui);
        let mut tip = core::mem::take(&mut self.tip);
        if self.drag.is_none() {
            tip.draw(ui);
        }
        self.tip = tip;
    }

    fn command(&mut self, ui: &mut Ui, id: u32, arg: u32) -> bool {
        match id {
            CMD_DO => {
                if !self.todo.is_empty() {
                    let what = self.todo.remove(0);
                    self.act(ui, what);
                }
            }
            _ if (CMD_MENU..CMD_MENU + MENU_ROWS as u32).contains(&id) => {
                if let Some(what) = self.menu.get((id - CMD_MENU) as usize).cloned() {
                    self.act(ui, what);
                }
            }
            UIC_CLOSE => {
                if self.busy.is_some() || self.editor.changed() {
                    self.act(ui, Do::Quit);
                    return true;
                }
                self.save_prefs();
                return false;
            }
            UIC_WAKE => {
                // (a running action renders, and reminds, when it is done)
                if self.busy.is_none() {
                    if self.pull(ui) {
                        self.render(ui);
                        self.dialog_refresh();
                    } else {
                        self.remind(ui);
                    }
                }
            }
            UIC_TIMER => match arg {
                TIMER_DRAG => self.drag_tick(ui),
                TIMER_REMIND => self.refresh_and_remind(ui),
                TIMER_TIP | TIMER_BUSY => ui.invalidate(),
                _ => return false,
            },
            UIC_ACTIVE | UIC_SUSPEND if arg == 0 && id == UIC_ACTIVE => self.drag_cancel(ui),
            UIC_ACTIVE | UIC_SUSPEND => {
                if id == UIC_SUSPEND && arg != 0 {
                    self.save_prefs();
                    return true;
                }
                // back in front, or awake again: take in what changed meanwhile, the time zone too
                self.zone = local_zone();
                if self.editor.open {
                    self.editor.labels(&self.zone);
                }
                self.refresh_and_remind(ui);
            }
            UIC_NOTE => {
                ui.bring_to_front();
                if let Some(task) = self.reminders.clicked(arg) {
                    let board = self.snap.doc.as_ref().and_then(|d| view::task(d, task)).map(|t| t.board);
                    if let Some(b) = board.filter(|_| !self.editor.changed() && !self.dialog.is_open(&self.dialog_open)) {
                        if self.board != Some(b) {
                            self.board = Some(b);
                            self.reveal(b);
                            self.render(ui);
                        }
                        self.run(ui, Do::OpenTask(task));
                    }
                }
            }
            UIC_OPEN => {
                // another start handed its command line over: --open FILE counts here too
                for r in ui.open_take() {
                    let file = r.args.iter().position(|a| a == "--open").and_then(|k| r.args.get(k + 1));
                    if let Some(f) = file {
                        self.asked = Some(crate::store::full_path_in(&r.cwd, f));
                    }
                }
                ui.bring_to_front();
                ui.invalidate();
            }
            UIC_THEME | UIC_DPI | UIC_SETTINGS => {
                self.stale = true;
                ui.invalidate();
            }
            UIC_EXIT | UIC_SESSION_END => {
                self.save_prefs();
            }
            CMD_DAY if ui.headless() => self.dialog.show_day(arg),
            CMD_REFRESH if ui.headless() => {
                // (scripts have no monitor thread)
                self.store.refresh();
                if self.pull(ui) {
                    self.render(ui);
                    self.dialog_refresh();
                }
            }
            _ => return false,
        }
        true
    }
}

/// test scripts: `cmd 8 N` shows day N (since 1970) in the open calendar, whatever today is
const CMD_DAY: u32 = 8;
/// test scripts: `cmd 9` looks at the data file, as the monitor does
const CMD_REFRESH: u32 = 9;

#[cfg(test)]
mod tests {
    use super::*;
    use jflib::datetime::Civil;

    #[test]
    fn the_systems_zone_is_found_by_its_name() {
        // Windows' name comes with a prefix
        let hour = |z: Zone| z.from_local(&Civil::new(2026, 7, 1, 12, 0, 0)).earliest().as_millis() / 3_600_000 % 24;
        assert_eq!(hour(zone_named("win:W. Europe Standard Time").unwrap()), 10);
        assert_eq!(hour(zone_named("Europe/Berlin").unwrap()), 10);
        assert!(zone_named("win:Nowhere").is_none() && zone_named("Europe/Kiev").is_none());
        if plat::file_exists("/usr/share/zoneinfo/Europe/Kiev") == 1 {
            assert_eq!(hour(zone_of_system("Europe/Kiev").unwrap()), 9);
        }
        assert!(zone_of_system("../../../etc/passwd").is_none());
    }
}

/// a wrapped text and its error below, in dialogs
pub fn error_line(ui: &mut Ui, message: &str) {
    if !message.is_empty() {
        paragraph(ui, TS_BODY, &lang::diagnostic(message));
    }
}
