// board -- the columns and cards of the selected board: what they show (View, made anew when the
// document, the language or the scale changes), how they are drawn, and dragging them
//
// A column is 300 DIP wide (64 collapsed), its cards scroll.  The texts are broken into lines once
// and a frame draws only the cards in view, so a board with thousands of cards stays quick.
//
// Dragging follows the original: the card or the whole column goes with the pointer, its original
// stays faded in place, a line or a frame in the accent colour marks the target.  The heading of a
// column, its buttons and the gap above the first card are one target: before the first card.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use jflib::ui::{Ui, consts::*, keys::*};

use crate::app::{Do, Kanban};
use crate::core::{Document, Guid, TaskData, field, view};
use crate::fields::{draw_lines, glyph_button, line_h, lines_of, paint_button, wrap};
use crate::lang::{self, t, tf};
use crate::palette::Palette;

const ID_SCROLL: u32 = 1000;
const ID_ADD: u32 = 1001;
pub const TIMER_DRAG: u32 = 10;
/// ms between two steps of scrolling at an edge
const DRAG_TICK: u32 = 50;
/// widget ids of an entity: base + 8 k
const ID_ENTITY: u32 = 0x0010_0000;

// DIP
const WIDE: i32 = 300;
const NARROW: i32 = 64;
const GAP: i32 = 12;
const EDGE: i32 = 20;
/// border and padding
const PAD_COLUMN: i32 = 11;
const PAD_CARD: i32 = 13;
const BUTTON_H: i32 = 27;
const CARD_GAP: i32 = 8;

/// a card, broken into lines
#[derive(Clone, Default)]
struct Card {
    id: Guid,
    wid: u32,
    title: Vec<String>,
    text: Vec<String>,
    tags: Vec<String>,
    /// 0 low, 1 medium, 2 high
    priority: u8,
    due: Option<String>,
    /// what a screen reader says
    name: String,
    h: i32,
}

#[derive(Clone, Default)]
struct Column {
    id: Guid,
    wid: u32,
    name: String,
    collapsed: bool,
    title: Vec<String>,
    count: Vec<String>,
    /// the limit is reached
    full: bool,
    cards: Vec<Card>,
}

/// what the board shows
#[derive(Default)]
pub struct View {
    columns: Vec<Column>,
    // where they were drawn last (px)
    area: [i32; 4],
    places: Vec<Place>,
    // the widget numbers stay with their entity while it moves
    ids: BTreeMap<Guid, u32>,
}

#[derive(Clone, Default)]
struct Place {
    id: Guid,
    rect: [i32; 4],
    list: Option<[i32; 4]>,
    cards: Vec<(Guid, [i32; 4])>,
}

/// lines of a column's name at most
const TITLE_LINES: usize = 8;

/// a pressed card or column title; it moves once the pointer went 6 px
pub struct Drag {
    id: Guid,
    column: bool,
    start: (i32, i32),
    at: (i32, i32),
    /// where the card or column was (px)
    from: [i32; 4],
    pub moving: bool,
    /// dropped: shown at its place until the move is stored
    pub dropped: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Drop {
    column: Guid,
    index: i64,
    /// the frame of the target and its thicker edges (left, top, right, bottom; DIP)
    mark: [i32; 4],
    edge: [i32; 4],
    clip: Option<[i32; 4]>,
    round: i32,
}

fn inside(r: &[i32; 4], p: (i32, i32)) -> bool {
    p.0 >= r[0] && p.0 < r[0] + r[2] && p.1 >= r[1] && p.1 < r[1] + r[3]
}

impl View {
    fn wid(&mut self, id: Guid) -> u32 {
        let n = self.ids.len() as u32;
        ID_ENTITY + 8 * *self.ids.entry(id).or_insert(n)
    }

    /// the card behind a widget id
    pub fn build(&mut self, ui: &mut Ui, doc: &Document, board: Guid, collapsed: &dyn Fn(Guid) -> bool) {
        self.columns.clear();
        let (cw, tw) = (ui.dp(WIDE - 2 * PAD_COLUMN), ui.dp(WIDE - 2 * PAD_COLUMN - 2 * PAD_CARD));
        for c in view::columns(doc, board) {
            let tasks = view::tasks(doc, c.id);
            let (narrow, limit, n) = (collapsed(c.id), c.limit(), tasks.len());
            let inner = if narrow { ui.dp(NARROW - 2 * PAD_COLUMN) } else { cw };
            let full = limit > 0 && n >= limit as usize;
            let mut count = if limit == 0 { tf("{0} tasks", &[&format!("{n}")]) } else { format!("{n} / {limit}") };
            if full {
                count.push_str(t(" · limit reached"));
            }
            let mut col = Column {
                id: c.id,
                wid: self.wid(c.id),
                name: String::from(c.name()),
                collapsed: narrow,
                // (a very long name must not push the buttons out of the window)
                title: wrap(ui, TS_BODY_STRONG, c.name(), inner - ui.dp(4), TITLE_LINES),
                count: wrap(ui, TS_CAPTION, &count, inner, 0),
                full,
                cards: Vec::new(),
            };
            if !narrow {
                for e in tasks {
                    let mut card = card_of(ui, &TaskData::of(e), tw);
                    card.wid = self.wid(card.id);
                    col.cards.push(card);
                }
            }
            self.columns.push(col);
        }
    }

    fn column(&self, id: Guid) -> Option<&Column> {
        self.columns.iter().find(|c| c.id == id)
    }

    fn card(&self, id: Guid) -> Option<&Card> {
        self.columns.iter().flat_map(|c| &c.cards).find(|c| c.id == id)
    }

    // where a drag would go (the original's FindBoardDrop)
    fn target(&self, d: &Drag) -> Option<Drop> {
        if !inside(&self.area, d.at) {
            return None;
        }
        let k = self.places.iter().position(|p| d.at.0 >= p.rect[0] && d.at.0 <= p.rect[0] + p.rect[2])?;
        let p = &self.places[k];
        let hit = Drop { column: p.id, index: 0, mark: p.rect, edge: [2; 4], clip: None, round: 8 };
        if d.column {
            let from = self.places.iter().position(|p| p.id == d.id)?;
            let after = d.at.0 > p.rect[0] + p.rect[2] / 2;
            let mut to = k + after as usize;
            if from < to {
                to -= 1;
            }
            let edge = if after { [1, 1, 3, 1] } else { [3, 1, 1, 1] };
            return Some(Drop { index: to as i64, edge, ..hit });
        }
        // the cards of a collapsed column are not shown: at its end
        let Some(list) = p.list else { return Some(Drop { index: i64::MAX, edge: [1, 1, 1, 3], ..hit }) };
        let top = p.cards.first().map_or(list[1], |c| list[1].max(c.1[1]));
        if d.at.1 < top {
            return Some(hit);
        }
        let own = p.cards.iter().position(|c| c.0 == d.id);
        let before = p.cards.iter().position(|(_, r)| d.at.1 < r[1] + r[3] / 2);
        let mut to = before.unwrap_or(p.cards.len());
        if own.is_some_and(|o| o < to) {
            to -= 1;
        }
        Some(match before {
            Some(b) => Drop { index: to as i64, mark: p.cards[b].1, edge: [1, 3, 1, 1], clip: Some(list), round: 6, ..hit },
            None => Drop { index: to as i64, edge: [1, 1, 1, 3], ..hit },
        })
    }
}

fn card_of(ui: &mut Ui, d: &TaskData, w: i32) -> Card {
    let priority = match d.priority.as_str() {
        "High" => 2,
        "Medium" => 1,
        _ => 0,
    };
    let due = d.due.map(|day| {
        let mut s = tf("Due {0:d}", &[&lang::date(day)]);
        if let Some(at) = d.time {
            s.push_str(" · ");
            s.push_str(&lang::time(at));
        }
        s
    });
    let mut c = Card {
        id: d.id,
        wid: 0,
        title: wrap(ui, TS_BODY_STRONG, &d.title, w, 0),
        text: if d.description.trim().is_empty() { Vec::new() } else { wrap(ui, TS_BODY, &lines_of(&d.description), w, 4) },
        tags: if d.tags.is_empty() { Vec::new() } else { wrap(ui, TS_CAPTION, &d.tags.join("  ·  "), w, 0) },
        priority,
        name: format!("{}, {}", d.title, priority_text(priority)),
        due,
        h: 0,
    };
    let gap = ui.dp(7);
    let (body, small) = (line_h(ui, TS_BODY), line_h(ui, TS_CAPTION));
    let mut h = 2 * ui.dp(PAD_CARD) + c.title.len() as i32 * body + gap + small;
    if !c.text.is_empty() {
        h += gap + c.text.len() as i32 * body;
    }
    if !c.tags.is_empty() {
        h += gap + c.tags.len() as i32 * small;
    }
    if c.due.is_some() {
        h += gap + small;
    }
    c.h = h;
    c
}

fn priority_text(p: u8) -> &'static str {
    match p {
        2 => t("High priority"),
        1 => t("Medium priority"),
        _ => t("Low priority"),
    }
}

fn draw_card(ui: &mut Ui, pal: &Palette, c: &Card, r: [i32; 4]) {
    let (rad, hair) = (ui.dp(6), ui.hair());
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, hair, pal.card, pal.stroke, pal.stroke);
    let (x, gap) = (r[0] + ui.dp(PAD_CARD), ui.dp(7));
    let (body, small) = (line_h(ui, TS_BODY), line_h(ui, TS_CAPTION));
    let text = ui.color(T_TEXT);
    let mut y = r[1] + ui.dp(PAD_CARD);
    draw_lines(ui, TS_BODY_STRONG, x, y, &c.title, text);
    y += c.title.len() as i32 * body + gap;
    if !c.text.is_empty() {
        draw_lines(ui, TS_BODY, x, y, &c.text, pal.text2);
        y += c.text.len() as i32 * body + gap;
    }
    if !c.tags.is_empty() {
        draw_lines(ui, TS_CAPTION, x, y, &c.tags, text);
        y += c.tags.len() as i32 * small + gap;
    }
    let mark = ui.color([T_OK, T_WARN, T_CRIT][c.priority as usize]);
    let (mw, mh) = (ui.dp(4), ui.dp(12));
    ui.cmd_rrect(x, y + ((small - mh) >> 1), mw, mh, mw / 2, 0, mark, 0, 0);
    draw_lines(ui, TS_CAPTION, x + ui.dp(4 + 6), y, &[String::from(priority_text(c.priority))], pal.text2);
    y += small + gap;
    if let Some(s) = &c.due {
        draw_lines(ui, TS_CAPTION, x, y, core::slice::from_ref(s), text);
    }
}

// the frame of a drop target: a line all around, thicker where the edges say so
fn draw_mark(ui: &mut Ui, d: &Drop) {
    let c = ui.color(T_ACCENT);
    let r = d.mark;
    let (rad, even) = (ui.dp(d.round), d.edge.iter().all(|e| *e == d.edge[0]));
    if let Some(k) = d.clip {
        ui.clip_push(k[0], k[1], k[2], k[3]);
    }
    let t = if even { ui.dp(d.edge[0]) } else { ui.hair() };
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, t, 0, c, c);
    if !even {
        // the thick edge: the frame at its width, cut to that side
        let t = ui.dp(3);
        let side = [
            [r[0], r[1], t, r[3]],
            [r[0], r[1], r[2], t],
            [r[0] + r[2] - t, r[1], t, r[3]],
            [r[0], r[1] + r[3] - t, r[2], t],
        ];
        for (k, s) in side.iter().enumerate().filter(|(k, _)| d.edge[*k] == 3) {
            let _ = k;
            ui.clip_push(s[0], s[1], s[2], s[3]);
            ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, t, 0, c, c);
            ui.clip_pop();
        }
    }
    if d.clip.is_some() {
        ui.clip_pop();
    }
}

// the parts of a column's heading (px)
struct Head {
    title: [i32; 4],
    buttons: Vec<[i32; 4]>,
    count_y: i32,
    list_y: i32,
}

fn head_of(ui: &Ui, c: &Column, r: [i32; 4]) -> Head {
    let (x, w) = (r[0] + ui.dp(PAD_COLUMN), r[2] - 2 * ui.dp(PAD_COLUMN));
    let mut y = r[1] + ui.dp(PAD_COLUMN);
    let title = [x, y, w, c.title.len() as i32 * line_h(ui, TS_BODY_STRONG) + ui.dp(8)];
    y += title[3] + ui.dp(8);
    let (h, gap) = (ui.dp(BUTTON_H), ui.dp(4));
    let mut buttons = Vec::new();
    if c.collapsed {
        for bw in [27, 36] {
            buttons.push([x, y, ui.dp(bw), h]);
            y += h + gap;
        }
        y -= gap;
    } else {
        let mut bx = x;
        for bw in [27, 32, 36] {
            buttons.push([bx, y, ui.dp(bw), h]);
            bx += ui.dp(bw) + gap;
        }
        y += h;
    }
    y += ui.dp(8);
    let count_y = y;
    y += c.count.len() as i32 * line_h(ui, TS_CAPTION) + ui.dp(10);
    Head { title, buttons, count_y, list_y: y }
}

fn glyphs(c: &Column) -> &'static [&'static str] {
    if c.collapsed { &["›", "···"] } else { &["‹", "+", "···"] }
}

fn draw_column(ui: &mut Ui, pal: &Palette, c: &Column, r: [i32; 4], h: &Head) {
    let (rad, hair) = (ui.dp(8), ui.hair());
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, hair, pal.surface, pal.stroke, pal.stroke);
    let text = ui.color(T_TEXT);
    draw_lines(ui, TS_BODY_STRONG, h.title[0] + ui.dp(2), h.title[1] + ui.dp(4), &c.title, text);
    let color = ui.color(if c.full { T_CRIT } else { T_TEXT });
    draw_lines(ui, TS_CAPTION, h.title[0], h.count_y, &c.count, color);
    if !c.collapsed && c.cards.is_empty() {
        let s = [String::from(t("Drop a task here"))];
        draw_lines(ui, TS_CAPTION, h.title[0] + ui.dp(8), h.list_y + ui.dp(16), &s, pal.text2);
    }
}

impl Kanban {
    /// the board in the rectangle r (px)
    pub fn board_ui(&mut self, ui: &mut Ui, r: [i32; 4]) {
        self.view.area = r;
        let v = core::mem::take(&mut self.view);
        let pal = self.pal;
        let mut places = Vec::with_capacity(v.columns.len());
        ui.next_rect_px(r[0], r[1], r[2], r[3]);
        ui.scroll_begin(ID_SCROLL, SC_H);
        // the width of everything, then each part at its place
        ui.ts_font(TS_BODY);
        let add_w = ui.text.width(t("+ New column")) + ui.dp(24);
        let widths = |c: &Column| ui.dp(if c.collapsed { NARROW } else { WIDE });
        let sum: i32 = v.columns.iter().map(|c| widths(c) + ui.dp(GAP)).sum();
        let all = ui.place(sum + add_w + ui.dp(2 * EDGE), r[3]);
        let mut x = all[0] + ui.dp(EDGE);
        let (y, h) = (r[1] + ui.dp(8), r[3] - ui.dp(8 + 16));
        for (k, c) in v.columns.iter().enumerate() {
            let w = ui.dp(if c.collapsed { NARROW } else { WIDE });
            let place = self.column_ui(ui, &v, k, [x, y, w, h], &pal);
            places.push(place);
            x += w + ui.dp(GAP);
        }
        ui.next_rect_px(x, y + ui.dp(4), add_w, ui.dp(32));
        if ui.button(ID_ADD, t("+ New column")) & EV_ACT != 0 {
            self.run(ui, Do::NewColumn);
        }
        ui.scroll_end();
        let area = v.area;
        self.view = View { places, area, ..v };
    }

    fn column_ui(&mut self, ui: &mut Ui, v: &View, k: usize, r: [i32; 4], pal: &Palette) -> Place {
        let c = &v.columns[k];
        let h = head_of(ui, c, r);
        draw_column(ui, pal, c, r, &h);
        ui.sem_rect(K_BOX, 0, r, Some(&tf("{0} column", &[&c.name])), k as i32);
        ui.focus_pane_begin(c.wid + 7);

        // the title is the handle that moves the column
        let [tx, ty, tw, th] = h.title;
        let ev = ui.hit_rect(c.wid, tx, ty, tw, th, 0);
        ui.touch_take(TF_BOTH | TF_HOLD);
        ui.sem(K_HEADING, c.wid, Some(&c.name), 2);
        ui.tooltip(t("Drag to move this column"));
        self.press(ui, ev, c.id, true, r);

        for (b, glyph) in h.buttons.iter().zip(glyphs(c)) {
            match *glyph {
                "+" => {
                    if glyph_button(ui, c.wid + 2, *b, glyph, &tf("New task in {0}", &[&c.name])) & EV_ACT != 0 {
                        self.run(ui, Do::NewTask(c.id));
                    }
                }
                "···" => {
                    if glyph_button(ui, c.wid + 3, *b, glyph, &tf("{0} column actions", &[&c.name])) & EV_ACT != 0 {
                        self.column_menu(ui, v, k, *b);
                    }
                }
                _ => {
                    let (name, tip) = if c.collapsed {
                        (tf("Expand {0}", &[&c.name]), t("Expand column"))
                    } else {
                        (tf("Collapse {0}", &[&c.name]), t("Collapse column"))
                    };
                    if glyph_button(ui, c.wid + 1, *b, glyph, &name) & EV_ACT != 0 {
                        self.run(ui, Do::Collapse(c.id));
                    }
                    ui.tooltip(tip);
                }
            }
        }
        for (s, y) in c.count.iter().zip(0..) {
            let lh = line_h(ui, TS_CAPTION);
            ui.sem_rect(K_TEXT, 0, [h.title[0], h.count_y + y * lh, h.title[2], lh], Some(s), 0);
        }
        let mut place = Place { id: c.id, rect: r, list: None, cards: Vec::new() };
        if !c.collapsed {
            let list = [h.title[0], h.list_y, h.title[2], (r[1] + r[3] - ui.dp(PAD_COLUMN) - h.list_y).max(ui.dp(20))];
            place.list = Some(list);
            self.cards_ui(ui, v, k, list, pal, &mut place);
        }
        ui.focus_pane_end();
        // while it is dragged the column stays, faded
        if self.drag.as_ref().is_some_and(|d| d.moving && d.id == c.id) {
            let (rad, veil) = (ui.dp(8), pal.page & 0xFF_FFFF | 0xC700_0000);
            ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, 0, veil, 0, 0);
        }
        place
    }

    fn cards_ui(&mut self, ui: &mut Ui, v: &View, k: usize, list: [i32; 4], pal: &Palette, place: &mut Place) {
        let c = &v.columns[k];
        ui.next_rect_px(list[0], list[1], list[2], list[3]);
        ui.scroll_begin(c.wid + 4, SC_V);
        ui.focus_group_begin(c.wid + 5);
        for (i, card) in c.cards.iter().enumerate() {
            let r = ui.place(list[2], card.h);
            ui.place(0, ui.dp(CARD_GAP));
            place.cards.push((card.id, r));
            let ev = ui.hit_rect(card.wid, r[0], r[1], r[2], r[3], HB_FOCUS);
            let state = ui.last_state();
            ui.touch_take(TF_BOTH | TF_HOLD);
            if r[1] < list[1] + list[3] && r[1] + r[3] > list[1] {
                draw_card(ui, pal, card, r);
                if self.drag.as_ref().is_some_and(|d| d.moving && d.id == card.id) {
                    let (rad, veil) = (ui.dp(6), pal.surface & 0xFF_FFFF | 0xC700_0000);
                    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, 0, veil, 0, 0);
                }
            }
            ui.last_set(r, state);
            ui.focus_ring_draw(ev);
            ui.sem(K_LISTITEM, card.wid, Some(&card.name), i as i32);
            // a click opens the task; not the release that ends a drag
            if ev & EV_ACT != 0 && !self.no_click && !self.drag.as_ref().is_some_and(|d| d.moving) {
                self.run(ui, Do::OpenTask(card.id));
            }
            if ev & EV_RCLICK != 0 {
                self.card_menu(ui, v, k, i);
            }
            self.press(ui, ev, card.id, false, r);
        }
        ui.focus_group_end();
        ui.scroll_end();
    }

    // ------------------------------------------------------------------ menus

    fn column_menu(&mut self, ui: &mut Ui, v: &View, k: usize, b: [i32; 4]) {
        let id = v.columns[k].id;
        self.menu_open(ui, Some((b[0], b[1] + b[3])), alloc::vec![
            (t("Move left").into(), k > 0, 0, Do::MoveColumn(id, k as i64 - 1)),
            (t("Move right").into(), k + 1 < v.columns.len(), 0, Do::MoveColumn(id, k as i64 + 1)),
            (t("Edit column").into(), true, 0, Do::EditColumn(id)),
            (t("Delete column").into(), true, ML_SEP, Do::DeleteColumn(id)),
        ]);
    }

    fn card_menu(&mut self, ui: &mut Ui, v: &View, k: usize, i: usize) {
        let (column, n) = (v.columns[k].id, v.columns[k].cards.len());
        let id = v.columns[k].cards[i].id;
        let mut rows: Vec<(String, bool, u8, Do)> = alloc::vec![
            (t("Edit task").into(), true, 0, Do::OpenTask(id)),
            (t("Move up").into(), i > 0, 0, Do::MoveTask(id, column, i as i64 - 1)),
            (t("Move down").into(), i + 1 < n, 0, Do::MoveTask(id, column, i as i64 + 1)),
            (t("Move to column").into(), true, 0, Do::Nothing),
        ];
        for c in &v.columns {
            rows.push((c.name.clone(), c.id != column, ML_CHILD, Do::MoveTask(id, c.id, i64::MAX)));
        }
        rows.push((t("Delete task").into(), true, 0, Do::DeleteTask(id)));
        self.menu_open(ui, None, rows);
    }

    // ------------------------------------------------------------------ dragging

    // a press on a card or a column's title begins a drag that may come
    fn press(&mut self, ui: &mut Ui, ev: u32, id: Guid, column: bool, from: [i32; 4]) {
        if ev & EV_HELD != 0 && self.drag.is_none() && !self.no_click && !self.busy() && ui.pressed() & (1 << BTN_LEFT) != 0 {
            let p = ui.mouse();
            self.drag = Some(Drag { id, column, start: p, at: p, from, moving: false, dropped: false });
        }
    }

    /// before anything else in a frame: Esc ends a drag
    pub fn drag_keys(&mut self, ui: &mut Ui) {
        if ui.mbtn() & (1 << BTN_LEFT) == 0 && ui.released() & (1 << BTN_LEFT) == 0 {
            self.no_click = false;
        }
        if self.drag.as_ref().is_some_and(|d| d.moving && !d.dropped) && ui.key(VK_ESCAPE) {
            self.drag_cancel(ui);
        }
    }

    pub fn drag_cancel(&mut self, ui: &mut Ui) {
        if self.drag.take().is_some() {
            self.no_click = true; // the release that follows is no click
            ui.invalidate();
        }
    }

    /// after the board: the drag follows the pointer, marks its target, ends with the release
    pub fn drag_ui(&mut self, ui: &mut Ui) {
        let Some(mut d) = self.drag.take() else { return };
        if !d.dropped {
            d.at = ui.mouse();
            let far = (d.at.0 - d.start.0).abs() + (d.at.1 - d.start.1).abs();
            if !d.moving && far >= ui.dp(6) {
                d.moving = true;
                ui.timer(TIMER_DRAG, DRAG_TICK);
                ui.repass(); // the original fades in this frame
            }
            if ui.mbtn() & (1 << BTN_LEFT) == 0 {
                let target = if d.moving { self.view.target(&d) } else { None };
                let Some(to) = target else {
                    ui.repass();
                    return;
                };
                d.dropped = true;
                let go = if d.column { Do::MoveColumn(d.id, to.index) } else { Do::MoveTask(d.id, to.column, to.index) };
                self.run(ui, go);
            }
        }
        if d.moving {
            if let Some(to) = self.view.target(&d) {
                let a = self.view.area;
                ui.clip_push(a[0], a[1], a[2], a[3]);
                draw_mark(ui, &to);
                ui.clip_pop();
            }
            self.draw_dragged(ui, &d);
        }
        self.drag = Some(d);
    }

    fn draw_dragged(&self, ui: &mut Ui, d: &Drag) {
        let pal = self.pal;
        let r = [d.from[0] + d.at.0 - d.start.0, d.from[1] + d.at.1 - d.start.1, d.from[2], d.from[3]];
        let layer = ui.layer_set(L_TIP);
        let (rad, depth) = (ui.dp(if d.column { 8 } else { 6 }), ui.dp(6));
        ui.draw_color(0x1000_0000);
        ui.cmd_shadow(r[0], r[1], r[2], r[3], rad, depth);
        if d.column {
            if let Some(c) = self.view.column(d.id) {
                let h = head_of(ui, c, r);
                draw_column(ui, &pal, c, r, &h);
                for (b, g) in h.buttons.iter().zip(glyphs(c)) {
                    paint_button(ui, *b, g, 0);
                }
                let place = self.view.places.iter().find(|p| p.id == c.id);
                if let Some((list, p)) = place.and_then(|p| p.list.map(|l| (l, p))) {
                    let (dx, dy) = (r[0] - p.rect[0], r[1] - p.rect[1]);
                    ui.clip_push(list[0] + dx, list[1] + dy, list[2], list[3]);
                    for (card, (_, q)) in c.cards.iter().zip(&p.cards) {
                        if q[1] < list[1] + list[3] && q[1] + q[3] > list[1] {
                            draw_card(ui, &pal, card, [q[0] + dx, q[1] + dy, q[2], q[3]]);
                        }
                    }
                    ui.clip_pop();
                }
            }
        } else if let Some(c) = self.view.card(d.id) {
            draw_card(ui, &pal, c, r);
        }
        ui.layer_set(layer);
    }

    /// TIMER_DRAG: near an edge the board and the list under the pointer scroll
    pub fn drag_tick(&mut self, ui: &mut Ui) {
        let Some(d) = self.drag.as_ref().filter(|d| d.moving && !d.dropped) else { return };
        ui.timer(TIMER_DRAG, DRAG_TICK);
        let (a, edge) = (self.view.area, ui.dp(36));
        if !inside(&a, d.at) {
            return;
        }
        let step = |p: i32, lo: i32, hi: i32, by: i32| if p < lo + edge { -by } else if p > hi - edge { by } else { 0 };
        let dx = step(d.at.0, a[0], a[0] + a[2], 24);
        if dx != 0 {
            let x = ui.scroll_pos(ID_SCROLL).0;
            ui.scroll_to(ID_SCROLL, (x + dx).max(0), -1);
        }
        if d.column {
            return;
        }
        for (p, c) in self.view.places.iter().zip(&self.view.columns) {
            let Some(l) = p.list.filter(|l| inside(l, d.at)) else { continue };
            let dy = step(d.at.1, l[1], l[1] + l[3], 20);
            if dy != 0 {
                let y = ui.scroll_pos(c.wid + 4).1;
                ui.scroll_to(c.wid + 4, -1, (y + dy).max(0));
            }
        }
    }
}

/// the tags of a board's tasks that contain what was typed, without those already chosen
pub fn tags_like(doc: &Document, board: Guid, typed: &str, chosen: &[String], max: usize) -> Vec<String> {
    let typed = typed.to_lowercase();
    let mut v: Vec<String> = Vec::new();
    for t in view::board_tasks(doc, board) {
        for tag in t.get(field::TAGS).as_array().unwrap_or(&[]).iter().filter_map(|t| t.as_str()) {
            if tag.to_lowercase().contains(&typed) && !chosen.iter().any(|c| c == tag) && !v.iter().any(|c| c == tag) {
                v.push(tag.into());
            }
        }
    }
    v.sort_by(|a, b| jflib::ui::i18n::collate(a, b));
    v.truncate(max);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    // two columns of 100 px with three cards of 30 px each in the first
    fn view_of() -> (View, Vec<Guid>, Vec<Guid>) {
        let columns: Vec<Guid> = (1..4).map(Guid::of).collect();
        let cards: Vec<Guid> = (10..13).map(Guid::of).collect();
        let rect = |k: i32| [k * 110, 0, 100, 400];
        let mut v = View { area: [0, 0, 330, 400], ..View::default() };
        for (k, id) in columns.iter().enumerate() {
            let mut p = Place { id: *id, rect: rect(k as i32), list: Some([k as i32 * 110, 100, 100, 300]), cards: Vec::new() };
            if k == 0 {
                p.cards = cards.iter().enumerate().map(|(i, c)| (*c, [0, 100 + 40 * i as i32, 100, 30])).collect();
            }
            if k == 2 {
                p.list = None; // collapsed
            }
            v.places.push(p);
        }
        (v, columns, cards)
    }

    fn at(id: Guid, column: bool, x: i32, y: i32) -> Drag {
        Drag { id, column, start: (0, 0), at: (x, y), from: [0; 4], moving: true, dropped: false }
    }

    #[test]
    fn cards_drop_between_cards_on_headings_and_into_collapsed_columns() {
        let (v, col, card) = view_of();
        let to = |id, x, y| v.target(&at(id, false, x, y)).map(|d| (d.column, d.index));
        // on the heading: first; above a card's middle: before it
        assert_eq!(to(card[2], 50, 20), Some((col[0], 0)));
        assert_eq!(to(card[2], 50, 110), Some((col[0], 0)));
        assert_eq!(to(card[2], 50, 120), Some((col[0], 1)));
        // its own place counts as taken out
        assert_eq!(to(card[0], 50, 160), Some((col[0], 1)));
        assert_eq!(to(card[0], 50, 390), Some((col[0], 2)));
        assert_eq!(to(card[0], 150, 300), Some((col[1], 0)));
        assert_eq!(to(card[0], 250, 50), Some((col[2], i64::MAX)));
        // between two columns and outside: nowhere
        assert_eq!(to(card[0], 105, 50), None);
        assert_eq!(to(card[0], 50, 401), None);
    }

    #[test]
    fn columns_drop_before_or_after_a_column() {
        let (v, col, _) = view_of();
        let to = |k: usize, x| v.target(&at(col[k], true, x, 50)).map(|d| d.index);
        assert_eq!(to(0, 120), Some(0));
        assert_eq!(to(0, 200), Some(1));
        assert_eq!(to(0, 300), Some(2));
        assert_eq!(to(2, 10), Some(0));
        assert_eq!(to(2, 90), Some(1));
    }
}
