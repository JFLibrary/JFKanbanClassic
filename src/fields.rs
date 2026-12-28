// fields -- what the app draws itself or builds from the library's parts: texts broken into
// lines, small buttons with a glyph, labelled fields, a date and a time field that can be empty,
// messages that wrap, tooltips for long texts
//
// The WinUI XAML lays its TextBlocks out with the font's own line height (19 px for the body text)
// where the library's text styles have 20: the board and the forms take the former.

use alloc::string::String;
use alloc::vec::Vec;

use jflib::datetime::{Timestamp, Zone};
use jflib::plat;
use jflib::text::segment;
use jflib::ui::{Sp, StyleBasic, Ui, consts::*, i18n, keys::*};

use crate::calendar::{self, Month};
use crate::core::{Date, Time};
use crate::lang::{self, t};

// ---------------------------------------------------------------- texts

/// line breaks of any system -> '\n' (the .NET edition's text boxes give '\r')
pub fn lines_of(s: &str) -> String {
    if s.contains('\r') { s.replace("\r\n", "\n").replace('\r', "\n") } else { String::from(s) }
}

/// the height of a line (px)
pub fn line_h(ui: &Ui, ts: u32) -> i32 {
    ui.dp_text(match ts {
        TS_CAPTION => 16,
        TS_BODY | TS_BODY_STRONG => 19,
        TS_SUBTITLE => 27,
        _ => 36,
    })
}

/// a text broken at w px, at most `max` lines (0: all), the last one cut with "…"
pub fn wrap(ui: &mut Ui, ts: u32, s: &str, w: i32, max: usize) -> Vec<String> {
    ui.ts_font(ts);
    let s = lines_of(s);
    let mut out = Vec::new();
    for p in s.split('\n') {
        let mut at = 0;
        loop {
            let text = &mut ui.text;
            let end = segment::wrap_end(p, at, p.len(), &mut |a, b| text.width(&p[a..b]) <= w);
            if max != 0 && out.len() + 1 == max && (end < p.len() || s.len() > p.as_ptr() as usize - s.as_ptr() as usize + p.len()) {
                out.push(cut(ui, p[at..].trim_end(), w, true));
                return out;
            }
            out.push(String::from(p[at..end].trim_end()));
            at = end;
            if at >= p.len() {
                break;
            }
        }
    }
    out
}

// as much of s as fits into w px with "…" behind it (current font)
fn cut(ui: &mut Ui, s: &str, w: i32, always: bool) -> String {
    if !always && ui.text.width(s) <= w {
        return String::from(s);
    }
    let room = w - ui.text.width("…");
    let mut end = 0;
    for (i, c) in s.char_indices() {
        if ui.text.width(&s[..i + c.len_utf8()]) > room {
            break;
        }
        end = i + c.len_utf8();
    }
    let mut o = String::from(s[..end].trim_end());
    o.push('…');
    o
}

/// s, cut with "…" when it is wider than w px
pub fn fit(ui: &mut Ui, ts: u32, s: &str, w: i32) -> String {
    ui.ts_font(ts);
    cut(ui, s, w, false)
}

/// lines drawn from the top y (px)
pub fn draw_lines(ui: &mut Ui, ts: u32, x: i32, y: i32, lines: &[String], argb: u32) {
    let h = line_h(ui, ts);
    let base = ui.ts_base(ts) - ((ui.ts_line(ts) - h) >> 1); // (selects the font)
    for (k, l) in lines.iter().enumerate() {
        ui.emit_text(x, y + k as i32 * h + base, l, argb);
    }
}

/// a wrapped text as a widget (the width of its box), known to screen readers and scripts
pub fn paragraph(ui: &mut Ui, ts: u32, s: &str) {
    paragraph_in(ui, ts, s, T_TEXT);
}

pub fn paragraph_in(ui: &mut Ui, ts: u32, s: &str, token: u32) {
    ui.ts_font(ts);
    let natural = ui.text.width(s);
    let (w, _) = ui.avail_width(natural);
    let lines = wrap(ui, ts, s, w.max(1), 0);
    let h = line_h(ui, ts) * lines.len() as i32;
    let r = ui.place(w, h);
    let c = ui.color(token);
    draw_lines(ui, ts, r[0], r[1], &lines, c);
    ui.sem_rect(K_TEXT, 0, r, Some(s), lines.len() as i32);
}

/// the label above a field and the field: close it with ui.box_end()
pub fn labelled(ui: &mut Ui, label: &str) {
    ui.box_begin(0, BOX_V, 8);
    paragraph(ui, TS_BODY, label);
}

// ---------------------------------------------------------------- controls

/// a combo box: names cut to its width, a hint while nothing is selected
pub fn combo<S: AsRef<str>>(ui: &mut Ui, id: u32, sel: &mut i32, names: &[S], hint: &str) -> u32 {
    let mut list: Vec<&str> = names.iter().map(|s| s.as_ref()).collect();
    let (w, _) = ui.avail_width(ui.dp(160));
    let room = w - ui.dp(12 + 38);
    let short;
    if !ui.popup_is_open(id) {
        if let Some(s) = usize::try_from(*sel).ok().and_then(|k| list.get_mut(k)) {
            short = fit(ui, TS_BODY, s, room);
            *s = &short;
        }
    }
    let ev = ui.combobox(id, sel, &list);
    if *sel < 0 {
        let r = ui.last_rect();
        let text = fit(ui, TS_BODY, hint, room);
        let c = ui.color(T_TEXT2);
        let y = r[1] + ((r[3] - line_h(ui, TS_BODY)) >> 1);
        draw_lines(ui, TS_BODY, r[0] + ui.dp(12), y, &[text], c);
    }
    ev
}

/// a standard button at a rectangle (px) that shows a glyph and is called `name`
pub fn glyph_button(ui: &mut Ui, id: u32, r: [i32; 4], glyph: &str, name: &str) -> u32 {
    let ev = ui.hit_rect(id, r[0], r[1], r[2], r[3], HB_FOCUS);
    paint_button(ui, r, glyph, ev);
    ui.focus_ring_draw(ev);
    ui.sem(K_BUTTON, id, Some(name), 0);
    ev
}

/// the looks of glyph_button
pub fn paint_button(ui: &mut Ui, r: [i32; 4], glyph: &str, ev: u32) {
    ui.ts_font(TS_BODY);
    let tw = ui.text.width(glyph);
    let state = if ev & EV_HOVER == 0 { 0 } else if ev & EV_HELD == 0 { 1 } else { 2 };
    let mut sp = Sp { label: Some(glyph), ev, state, ..Sp::default() };
    (sp.x, sp.y, sp.w, sp.h) = (r[0], r[1], r[2], r[3]);
    sp.s[0] = tw;
    let st = ui.style;
    StyleBasic::button(st, ui, &sp);
}

// a field that opens a flyout: a combo box's looks, a text or a hint, an icon at its end
fn drop_field(ui: &mut Ui, id: u32, text: Option<&str>, hint: &str, name: &str, icon: u32) -> u32 {
    let r = ui.place(ui.dp(160), ui.dp(32));
    let ev = ui.behave(id, HB_FOCUS);
    field_frame(ui, r, ev);
    let c = ui.color(if text.is_some() { T_TEXT } else { T_TEXT2 });
    let y = r[1] + ((r[3] - line_h(ui, TS_BODY)) >> 1);
    let shown = fit(ui, TS_BODY, text.unwrap_or(hint), r[2] - ui.dp(12 + 38));
    draw_lines(ui, TS_BODY, r[0] + ui.dp(12), y, &[shown], c);
    let (s, c) = (ui.dp(16), ui.color(T_TEXT2));
    ui.draw_color(c);
    ui.draw_icon(icon, r[0] + r[2] - ui.dp(11) - s, r[1] + ((r[3] - s) >> 1), s << 8);
    ui.focus_ring_draw(ev);
    let full = alloc::format!("{name}: {}", text.unwrap_or(hint));
    ui.sem(K_COMBO, id, Some(&full), 0);
    ev
}

fn field_frame(ui: &mut Ui, r: [i32; 4], ev: u32) {
    let k = if ev & EV_HOVER == 0 { 0 } else if ev & EV_HELD == 0 { 1 } else { 2 };
    let (fill, stroke) = (ui.color(T_CTRL + 4 * k), ui.color(T_CTRL_STROKE));
    let low = if k < 2 { ui.color(T_CTRL_STROKE2) } else { stroke };
    let (rad, t) = (ui.dp(4), ui.hair());
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, t, fill, stroke, low);
}

/// today in this zone
pub fn today(zone: &Zone) -> Date {
    Date::of(&zone.to_local(Timestamp::from_nanos(plat::unix_time_ns())))
}

/// a day that can be missing (WinUI's CalendarDatePicker) -> it was picked
pub fn date_field(ui: &mut Ui, id: u32, v: &mut Option<Date>, view: &mut Month, zone: &Zone, name: &str) -> bool {
    let text = v.map(lang::date);
    let ev = drop_field(ui, id, text.as_deref(), t("Choose a date"), name, IC_CALENDAR);
    if ev & EV_ACT != 0 {
        *view = Month::of(v.unwrap_or_else(|| today(zone)));
        ui.popup_open(id);
    }
    let mut picked = false;
    if ui.flyout_begin(id, FL_BELOW) {
        ui.next_size(calendar::WIDTH, 0);
        if let Some(d) = calendar::month(ui, id + 1, view, *v, today(zone), &|_| 0) {
            *v = Some(d);
            picked = true;
            ui.popup_close_id(id);
            ui.repass();
        }
    }
    ui.flyout_end();
    picked
}

/// what the flyout of a time field shows: hour, minute, afternoon
#[derive(Clone, Copy, Default)]
pub struct TimeDraft {
    h: i32,
    m: i32,
    pm: i32,
}

const TIME_ROW: i32 = 36;

/// a time of day that can be missing (WinUI's TimePicker: hour, minute, AM or PM where the
/// language has it; the check mark takes the choice) -> it was picked
pub fn time_field(ui: &mut Ui, id: u32, v: &mut Option<Time>, d: &mut TimeDraft, zone: &Zone, name: &str) -> bool {
    let half = lang::time(Time::new(13, 0)).contains('1'); // "1:00 PM", else "13:00"
    let half = half && !lang::time(Time::new(13, 0)).contains("13");
    let parts = |t: Time| -> [String; 3] {
        let h = if half { (t.h + 11) % 12 + 1 } else { t.h };
        [alloc::format!("{h}"), alloc::format!("{:02}", t.min), String::from(if t.h < 12 { "AM" } else { "PM" })]
    };
    let r = ui.place(ui.dp(160), ui.dp(32));
    let ev = ui.behave(id, HB_FOCUS);
    field_frame(ui, r, ev);
    let shown = match *v {
        Some(t) => parts(t),
        None => [String::from(t("hour")), String::from(t("minute")), String::from("AM")],
    };
    let c = ui.color(if v.is_some() { T_TEXT } else { T_TEXT2 });
    let n = if half { 3 } else { 2 };
    let y = r[1] + ((r[3] - line_h(ui, TS_BODY)) >> 1);
    for (k, s) in shown.iter().take(n as usize).enumerate() {
        let (x0, x1) = (r[2] * k as i32 / n, r[2] * (k as i32 + 1) / n);
        ui.ts_font(TS_BODY);
        let x = r[0] + x0 + ((x1 - x0 - ui.text.width(s)) >> 1);
        draw_lines(ui, TS_BODY, x, y, core::slice::from_ref(s), c);
        if k > 0 {
            let line = ui.color(T_DIVIDER);
            ui.draw_color(line);
            ui.draw_rect(r[0] + x0, r[1] + ui.hair(), ui.hair(), r[3] - 2 * ui.hair());
        }
    }
    ui.last_set(r, ui.last_state());
    ui.focus_ring_draw(ev);
    let full = alloc::format!("{name}: {}", v.map(lang::time).unwrap_or_default());
    ui.sem(K_COMBO, id, Some(full.trim_end_matches(": ")), 0);

    if ev & EV_ACT != 0 {
        let now = zone.to_local(Timestamp::from_nanos(plat::unix_time_ns()));
        let t = v.unwrap_or(Time::new(now.hour, now.minute));
        *d = TimeDraft { h: if half { t.h as i32 % 12 } else { t.h as i32 }, m: t.min as i32, pm: (t.h >= 12) as i32 };
        for (k, sel) in [(1, d.h), (100, d.m)] {
            ui.scroll_to(id + k, -1, ((sel - 2) * TIME_ROW).max(0));
        }
        ui.popup_open(id);
    }
    let mut picked = false;
    if ui.flyout_begin(id, FL_BELOW) {
        ui.box_begin(0, BOX_H, 4);
        let col = |ui: &mut Ui, id: u32, sel: &mut i32, n: i32, f: &dyn Fn(i32) -> String| {
            ui.next_size(88, TIME_ROW * 5);
            let (a, b) = ui.list_begin(id, sel, n, TIME_ROW as u32);
            for i in a..b {
                ui.list_item(i, &f(i));
            }
            ui.list_end_full(sel);
        };
        col(ui, id + 1, &mut d.h, if half { 12 } else { 24 }, &|i| alloc::format!("{}", if half && i == 0 { 12 } else { i }));
        col(ui, id + 100, &mut d.m, 60, &|i| alloc::format!("{i:02}"));
        if half {
            col(ui, id + 200, &mut d.pm, 2, &|i| String::from(if i == 0 { "AM" } else { "PM" }));
        }
        ui.box_end();
        ui.separator();
        ui.box_begin(0, BOX_H, 4);
        for (k, icon, label) in [(210, IC_CHECK_MARK, t("Apply")), (211, IC_CANCEL, t("Cancel"))] {
            ui.next_size(-1, 0);
            ui.next_icon(icon);
            ui.next_flags(ST_SUBTLE | ST_ICON_ONLY);
            if ui.button(id + k, label) & EV_ACT != 0 {
                if k == 210 {
                    let h = d.h.clamp(0, 23) + if half { d.pm.clamp(0, 1) * 12 } else { 0 };
                    *v = Some(Time::new(h as u8, d.m.clamp(0, 59) as u8));
                    picked = true;
                }
                ui.popup_close_id(id);
                ui.repass();
            }
        }
        ui.box_end();
    }
    ui.flyout_end();
    picked
}

// ---------------------------------------------------------------- messages

/// WinUI's InfoBar with a text that wraps -> its close button was clicked (id 0: it has none)
pub fn notice(ui: &mut Ui, id: u32, severity: u32, title: &str, text: &str) -> bool {
    let (w, _) = ui.avail_width(ui.dp(400));
    let (pad, icon, gap) = (ui.dp(16), ui.dp(16), ui.dp(12));
    let close = if id != 0 { ui.dp(38 + 5) } else { 0 };
    let left = pad + icon + gap;
    ui.ts_font(TS_BODY_STRONG);
    let tw = if title.is_empty() { 0 } else { ui.text.width(title) + gap };
    ui.ts_font(TS_BODY);
    let beside = w - left - tw - close - pad;
    // beside the title when it fits there, else below it
    let one = beside > 0 && !text.contains('\n') && ui.text.width(text) <= beside;
    let lines = wrap(ui, TS_BODY, text, if one { beside } else { (w - left - close.max(pad)).max(ui.dp(60)) }, 0);
    let lh = line_h(ui, TS_BODY);
    let rows = lines.len() as i32 + if one || tw == 0 { 0 } else { 1 };
    let r = ui.place(w, (rows * lh + 2 * ui.dp(14)).max(ui.dp(48)));
    let (bg, fg) = match severity {
        IB_ERROR => (T_CRIT_BG, T_CRIT),
        IB_WARNING => (T_WARN_BG, T_WARN),
        IB_SUCCESS => (T_OK_BG, T_OK),
        _ => (T_INFO_BG, T_INFO),
    };
    let (bg, stroke) = (ui.color(bg), ui.color(T_CARD_STROKE));
    let (rad, hair) = (ui.dp(4), ui.hair());
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, hair, bg, stroke, stroke);
    // the disc with its sign
    let fg = ui.color(fg);
    ui.draw_color(fg);
    let (cx, cy) = (((r[0] + pad) << 8) + (icon << 7), (r[1] << 8) + (ui.dp(48) << 7));
    ui.draw_circle(cx, cy, icon << 7, 0);
    let on = ui.color(T_ON_ACCENT);
    if severity == IB_ERROR || severity == IB_SUCCESS {
        ui.draw_color(on);
        let s = ui.dp(10);
        ui.draw_icon(if severity == IB_ERROR { IC_CANCEL } else { IC_CHECK_MARK }, (cx >> 8) - s / 2, (cy >> 8) - s / 2, s << 8);
    } else {
        let size = ui.dp_fx(12 * 256);
        ui.text.set_font(FONT_BOLD, size);
        let s = if severity == IB_WARNING { "!" } else { "i" };
        let x = (cx >> 8) - (ui.text.width(s) >> 1);
        let y = (cy >> 8) + ((ui.text.ascent() * 70) >> 8);
        ui.emit_text(x, y, s, on);
    }
    let c = ui.color(T_TEXT);
    let mut y = r[1] + ((r[3] - rows * lh) >> 1);
    if tw != 0 {
        draw_lines(ui, TS_BODY_STRONG, r[0] + left, y, &[String::from(title)], c);
        if !one {
            y += lh;
        }
    }
    draw_lines(ui, TS_BODY, r[0] + left + if one { tw } else { 0 }, y, &lines, c);
    ui.sem_rect(K_ALERT, 0, r, Some(if title.is_empty() { text } else { title }), severity as i32);
    ui.sem_rect(K_TEXT, 0, r, Some(text), lines.len() as i32);
    if id == 0 {
        return false;
    }
    let s = ui.dp(38);
    ui.next_rect_px(r[0] + r[2] - ui.dp(5) - s, r[1] + ui.dp(5), s, s);
    ui.next_icon(IC_CANCEL);
    ui.next_flags(ST_SUBTLE | ST_ICON_ONLY);
    let closed = ui.button(id, t("Close")) & EV_ACT != 0;
    ui.last_set(r, 0);
    closed
}

/// a tooltip of any length: the widget under the pointer and since when
#[derive(Default)]
pub struct LongTip {
    id: u32,
    since: u32,
    text: String,
    at: [i32; 2],
    seen: bool,
}

pub const TIMER_TIP: u32 = 11;
const TIP_MS: u32 = 500;

impl LongTip {
    /// after the widget `id`: its events, the text to show
    pub fn offer(&mut self, ui: &mut Ui, id: u32, ev: u32, text: &str) {
        if ev & EV_HOVER == 0 || ev & EV_HELD != 0 || text.is_empty() {
            return;
        }
        self.seen = true;
        if self.id != id || self.text != text {
            let (x, y) = ui.mouse();
            *self = LongTip { id, since: ui.now(), text: String::from(text), at: [x, y], seen: true };
            ui.timer(TIMER_TIP, TIP_MS + 10);
        }
    }

    /// last in a frame: the tooltip above everything else
    pub fn draw(&mut self, ui: &mut Ui) {
        if !core::mem::take(&mut self.seen) {
            self.id = 0;
            self.text.clear();
            return;
        }
        if ui.now().wrapping_sub(self.since) < TIP_MS || ui.popup_count() != 0 {
            return;
        }
        let (win_w, win_h) = (ui.fb().w, ui.fb().h);
        let lines = wrap(ui, TS_CAPTION, &self.text, ui.dp(340).min(win_w - ui.dp(40)), 12);
        ui.ts_font(TS_CAPTION);
        let w = lines.iter().map(|l| ui.text.width(l)).max().unwrap_or(0) + ui.dp(18);
        let h = lines.len() as i32 * line_h(ui, TS_CAPTION) + ui.dp(14);
        let x = self.at[0].min(win_w - w - ui.dp(4)).max(ui.dp(4));
        let mut y = self.at[1] + ui.dp(20);
        if y + h > win_h {
            y = (self.at[1] - ui.dp(8) - h).max(0);
        }
        let layer = ui.layer_set(L_TIP);
        let shade = if ui.theme_dark() { 0x3000_0000 } else { 0x1400_0000 };
        ui.draw_color(shade);
        let (rad, depth, t) = (ui.dp(4), ui.dp(3), ui.hair());
        ui.cmd_shadow(x, y, w, h, rad, depth);
        let (fill, stroke, c) = (ui.color(T_FLYOUT), ui.color(T_FLYOUT_STROKE), ui.color(T_TEXT));
        ui.cmd_rrect(x, y, w, h, rad, t, fill, stroke, stroke);
        draw_lines(ui, TS_CAPTION, x + ui.dp(9), y + ui.dp(7), &lines, c);
        ui.sem_rect(K_TOOLTIP, 0, [x, y, w, h], Some(&self.text), 0);
        ui.layer_set(layer);
    }
}

/// a heading of the settings and dialogs
pub fn heading(ui: &mut Ui, s: &str) {
    ui.heading(2, TS_SUBTITLE, s);
}

/// the names of the library's calendar buttons in the language of the app
pub fn month_names() -> (&'static str, &'static str) {
    (i18n::tr("Vorheriger Monat"), i18n::tr("Nächster Monat"))
}
