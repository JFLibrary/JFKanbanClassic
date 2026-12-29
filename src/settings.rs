// settings -- the settings dialog: the data file and the app, language and theme, board groups.
// Every change applies at once.

use alloc::string::String;
use alloc::vec::Vec;

use jflib::ui::{Shared, Ui, consts::*};

use crate::app::{Do, Kanban, Then, VERSION, error_line};
use crate::core::{Document, Guid, view};
use crate::dialogs::field_keys;
use crate::fields::{combo, heading, labelled, paragraph};
use crate::lang::{self, LANGUAGES, t, tf};
use crate::palette::{THEMES, normalize};

const ID: u32 = 500;
const ID_TAB: u32 = ID; // .. + 2
const ID_PAGE: u32 = ID + 10; // .. + 2
const ID_OPEN: u32 = ID + 20;
const ID_CREATE: u32 = ID + 21;
const ID_SITE: u32 = ID + 22;
const ID_PRIVACY: u32 = ID + 23;
const ID_LANGUAGE: u32 = ID + 24;
const ID_THEME: u32 = ID + 25;
const ID_GROUPS: u32 = ID + 26;
const ID_GROUP: u32 = ID + 27;
const ID_NAME: u32 = ID + 28;
const ID_NEW: u32 = ID + 29;
const ID_RENAME: u32 = ID + 30;
const ID_DELETE: u32 = ID + 31;
const ID_ISSUES: u32 = ID + 32;

const SITE: &str = "https://kanban.jfreund.org";
const SITE_DE: &str = "https://kanban.jfreund.org/de";
const ISSUES: &str = "https://github.com/JFLibrary/JFKanbanClassic/issues";
const PRIVACY: &str = "https://github.com/JFLibrary/JFKanbanClassic/blob/main/PRIVACY.md";

#[derive(Default)]
pub struct Settings {
    tab: usize,
    /// of the language and theme page, of the groups page (message ids)
    error: String,
    group_error: String,
    // the groups of the file, the selected one, the name typed
    open: bool,
    groups: Vec<(Guid, String)>,
    selected: Option<Guid>,
    name: String,
    /// the group whose deletion waits for the second click
    sure: Option<Guid>,
}

impl Settings {
    pub fn refresh(&mut self, doc: Option<&Document>) {
        self.open = doc.is_some();
        self.groups = doc.map(|d| view::groups(d).iter().map(|g| (g.id, String::from(g.name()))).collect()).unwrap_or_default();
        let gone = !self.groups.iter().any(|g| Some(g.0) == self.selected);
        // (without a selection a name may be being typed for a new group: it stays)
        if gone && (self.selected.is_some() || self.name.is_empty()) {
            self.select(self.groups.first().map(|g| g.0));
        }
    }

    fn select(&mut self, id: Option<Guid>) {
        self.selected = id;
        self.name = self.groups.iter().find(|g| Some(g.0) == id).map(|g| g.1.clone()).unwrap_or_default();
        self.sure = None;
    }

    /// a group was created, renamed or deleted
    pub fn stored(&mut self, doc: Option<&Document>, made: Option<Guid>) {
        self.group_error.clear();
        self.sure = None;
        self.refresh(doc);
        if made.is_some() {
            self.select(made);
        }
    }

    pub fn failed(&mut self, message: &str) {
        self.group_error = message.into();
    }
}

fn left(ui: &mut Ui) {
    ui.box_begin(0, BOX_H, 8);
}

impl Kanban {
    pub fn settings_ui(&mut self, ui: &mut Ui, id: u32, open: &Shared<i32>, s: &mut Settings) {
        let (_, esc) = field_keys(ui, &[ID_NAME], &[]); // (Enter in the name of a group closes nothing)
        if ui.dialog_begin(id, t("Settings"), open) {
            let (w, h) = ui.client_size();
            let (w, h) = (460.min(w - 24 - 48).max(240), (h - 240).clamp(240, 520));
            ui.next_size(w, h);
            ui.box_begin(0, BOX_V, 0);
            tabs(ui, &mut s.tab);
            ui.spacer(4);
            ui.next_size(0, -1);
            ui.scroll_begin(ID_PAGE + s.tab as u32, SC_V);
            ui.next_size(w, 0);
            ui.box_begin(0, BOX_V | PAD_12, 16);
            match s.tab {
                0 => self.general(ui, open),
                1 => self.appearance(ui, s),
                _ => self.advanced(ui, s),
            }
            ui.box_end();
            ui.scroll_end();
            ui.box_end();
            ui.dialog_buttons(Some(t("Close")), None, None);
            if esc {
                open.set(0);
                ui.repass();
            }
        }
        ui.dialog_end();
    }

    fn general(&mut self, ui: &mut Ui, open: &Shared<i32>) {
        heading(ui, t("Data file"));
        let path = self.snap.path.clone();
        paragraph(ui, TS_BODY, path.as_deref().unwrap_or_else(|| t("No data file selected.")));
        paragraph(ui, TS_BODY, &lang::diagnostic(&self.snap.message));
        paragraph(ui, TS_BODY, t("The app saves locally after each change. Nextcloud or another sync app transfers the file. Keep it available offline on every device. Conflicting edits to the same field use the latest change."));
        for (id, label, what) in [(ID_OPEN, t("Open data file"), Do::OpenFile), (ID_CREATE, t("Create data file"), Do::CreateFile)] {
            left(ui);
            if ui.button(id, label) & EV_ACT != 0 {
                open.set(0);
                self.run(ui, what);
            }
            ui.box_end();
        }
        heading(ui, t("App updates"));
        paragraph(ui, TS_BODY, &tf("Installed version: {0}", &[VERSION]));
        paragraph(ui, TS_BODY, t("New versions are published at kanban.jfreund.org."));
        left(ui);
        if ui.button(ID_SITE, t("Open website")) & EV_ACT != 0 {
            ui.open_url(if LANGUAGES[lang::current()].0 == "de" { SITE_DE } else { SITE });
        }
        ui.box_end();
        left(ui);
        if ui.link(ID_ISSUES, t("Report a bug on GitHub"), TS_BODY) & EV_ACT != 0 {
            ui.open_url(ISSUES);
        }
        ui.box_end();
        left(ui);
        if ui.link(ID_PRIVACY, t("Privacy policy"), TS_BODY) & EV_ACT != 0 {
            ui.open_url(PRIVACY);
        }
        ui.box_end();
        ui.box_begin(0, BOX_V, 0);
        paragraph(ui, TS_CAPTION, t("Based on Kanban Tasker by Hunter Johnson. MIT license."));
        paragraph(ui, TS_CAPTION, t("Local file edition · No account required."));
        ui.box_end();
    }

    fn appearance(&mut self, ui: &mut Ui, s: &mut Settings) {
        labelled(ui, t("Language"));
        let names: Vec<&str> = LANGUAGES.iter().map(|l| l.1).collect();
        let mut sel = lang::current() as i32;
        if combo(ui, ID_LANGUAGE, &mut sel, &names, "") & EV_ACT != 0 {
            let old = core::mem::replace(&mut self.prefs.language, LANGUAGES[sel.clamp(0, 4) as usize].0.into());
            if self.prefs.save() {
                s.error.clear();
                self.relabel(ui);
                self.editor.labels(&self.zone);
            } else {
                self.prefs.language = old;
                s.error = "The settings could not be saved.".into();
            }
            ui.repass();
        }
        ui.box_end();
        paragraph(ui, TS_BODY, t("Applies immediately on this device. Board names and task content stay unchanged."));

        labelled(ui, t("Theme"));
        let names: Vec<&str> = THEMES.iter().map(|x| t(x.1)).collect();
        let now = normalize(&self.prefs.theme);
        let mut sel = THEMES.iter().position(|x| x.0 == now).unwrap_or(0) as i32;
        if combo(ui, ID_THEME, &mut sel, &names, "") & EV_ACT != 0 {
            let old = core::mem::replace(&mut self.prefs.theme, THEMES[sel.clamp(0, 4) as usize].0.into());
            if self.prefs.save() {
                s.error.clear();
                self.theme(ui);
            } else {
                self.prefs.theme = old;
                s.error = "The settings could not be saved.".into();
            }
            ui.invalidate();
        }
        ui.box_end();
        paragraph(ui, TS_BODY, t("Use system setting follows your system's light or dark mode automatically."));
        error_line(ui, &s.error);
    }

    fn advanced(&mut self, ui: &mut Ui, s: &mut Settings) {
        ui.box_begin(0, BOX_V, 4);
        paragraph(ui, TS_BODY, t("Enable board groups"));
        let mut on = self.prefs.groups as i32;
        left(ui);
        if ui.switch(ID_GROUPS, if on != 0 { t("On") } else { t("Off") }, &mut on) & EV_ACT != 0 {
            let old = (self.prefs.groups, self.prefs.group);
            (self.prefs.groups, self.prefs.group) = (on != 0, None);
            if self.prefs.save() {
                s.group_error.clear();
                self.render(ui);
            } else {
                (self.prefs.groups, self.prefs.group) = old;
                s.group_error = "The settings could not be saved.".into();
            }
            ui.repass();
        }
        ui.box_end();
        ui.box_end();
        paragraph(ui, TS_BODY, t("Show a group selector beside your boards, for example Work and Personal. This switch applies only to this device; groups are saved in the data file."));
        if self.prefs.groups {
            let idle = s.open && !self.busy();
            let off = |ok: bool| if ok { 0 } else { ST_DISABLED };
            ui.box_begin(0, BOX_V | if idle { 0 } else { BOX_DISABLED }, 12);
            labelled(ui, t("Board group"));
            let mut sel = s.groups.iter().position(|g| Some(g.0) == s.selected).map_or(-1, |k| k as i32);
            let names: Vec<&str> = s.groups.iter().map(|g| g.1.as_str()).collect();
            if combo(ui, ID_GROUP, &mut sel, &names, t("Choose a group")) & EV_ACT != 0 {
                let id = s.groups.get(sel as usize).map(|g| g.0);
                s.select(id);
                s.group_error.clear();
            }
            ui.box_end();
            labelled(ui, t("Group name"));
            if ui.textbox(ID_NAME, None, &mut s.name, 4096) & EV_ACT != 0 {
                s.sure = None;
            }
            ui.box_end();
            left(ui);
            ui.next_flags(off(idle));
            if ui.button(ID_NEW, t("Create")) & EV_ACT != 0 {
                let name = s.name.clone();
                self.commit(ui, Then::StayInDialog, move |e, made| {
                    *made.lock() = Some(e.create_group(&name)?);
                    Ok(())
                });
            }
            ui.next_flags(off(idle && s.selected.is_some()));
            if ui.button(ID_RENAME, t("Rename")) & EV_ACT != 0 {
                if let Some(id) = s.selected {
                    let name = s.name.clone();
                    self.commit(ui, Then::StayInDialog, move |e, _| e.rename_group(id, &name));
                }
            }
            ui.next_flags(off(idle && s.selected.is_some()));
            let sure = s.sure.is_some() && s.sure == s.selected;
            if ui.button(ID_DELETE, if sure { t("Confirm delete") } else { t("Delete") }) & EV_ACT != 0 {
                if let (true, Some(id)) = (sure, s.selected) {
                    self.commit(ui, Then::StayInDialog, move |e, _| e.delete_group(id));
                } else {
                    s.sure = s.selected;
                    s.group_error = "Click Confirm delete to remove this group. Its boards and tasks will be kept.".into();
                }
            }
            ui.box_end();
            ui.box_end();
            paragraph(ui, TS_BODY, if s.open {
                t("Deleting a group keeps its boards and tasks under Ungrouped.")
            } else {
                t("Open a data file to manage groups.")
            });
        }
        error_line(ui, &s.group_error);
    }
}

// WinUI's Pivot: large words, the selected one underlined
fn tabs(ui: &mut Ui, sel: &mut usize) {
    ui.box_begin(0, BOX_H, 0);
    ui.focus_group_begin(0);
    for (k, name) in [t("General"), t("Appearance"), t("Advanced")].into_iter().enumerate() {
        let size = ui.dp_fx(24 * 256) * ui.text_scale() as i32 / 100;
        ui.text.set_font(FONT_REG, size);
        let tw = ui.text.width(name);
        let r = ui.place(tw + ui.dp(24), ui.dp(48));
        let ev = ui.behave(ID_TAB + k as u32, HB_FOCUS | if *sel == k { HB_CURRENT } else { 0 });
        let state = ui.last_state();
        if ev & EV_ACT != 0 || ui.group_arrived(ID_TAB + k as u32) {
            *sel = k;
            ui.repass();
        }
        let on = *sel == k;
        let c = ui.color(if on || ev & EV_HOVER != 0 { T_TEXT } else { T_TEXT2 });
        ui.text.set_font(FONT_REG, size);
        let y = r[1] + ((r[3] + ui.text.ascent()) >> 1) - ui.dp(3);
        ui.emit_text(r[0] + ui.dp(12), y, name, c);
        if on {
            let c = ui.color(T_ACCENT);
            let (h, x) = (ui.dp(3), r[0] + ui.dp(12));
            ui.cmd_rrect(x, r[1] + r[3] - h - ui.dp(2), tw, h, h / 2, 0, c, 0, 0);
        }
        ui.last_set(r, state | if on { SS_SELECTED as u32 } else { 0 });
        ui.focus_ring_draw(ev);
        ui.sem(K_TAB, ID_TAB + k as u32, Some(name), k as i32);
    }
    ui.focus_group_end();
    ui.box_end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Clock, Editor};

    #[test]
    fn a_group_name_being_typed_survives_changes_from_outside() {
        let mut d = Document::new();
        let mut s = Settings { name: "Typed".into(), ..Settings::default() };
        s.refresh(Some(&d));
        assert_eq!((s.name.as_str(), s.selected), ("Typed", None));
        let mut c = Clock::new(Guid::of(1));
        let a = Editor::new(&mut d, &mut c).create_group("A").unwrap();
        s.refresh(Some(&d));
        assert_eq!((s.name.as_str(), s.selected), ("Typed", None));
        // the selected one is deleted elsewhere: the next takes its place
        s.select(Some(a));
        let b = Editor::new(&mut d, &mut c).create_group("B").unwrap();
        Editor::new(&mut d, &mut c).delete_group(a).unwrap();
        s.refresh(Some(&d));
        assert_eq!((s.name.as_str(), s.selected), ("B", Some(b)));
    }
}
