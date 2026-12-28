// calendar -- a month as WinUI's CalendarView shows it, for the date fields and for the task
// calendar, where days with due tasks are tinted and carry a bar for each of up to three tasks
//
// Ids: id the previous month, id + 1 the next one, id + 2 the title, id + 10 .. id + 51 the days

use alloc::format;
use alloc::string::String;

use jflib::datetime;
use jflib::ui::{Ui, consts::*, i18n, keys::*};

use crate::core::Date;
use crate::fields::{draw_lines, line_h, month_names};
use crate::lang::{date, tf};

/// DIP
pub const WIDTH: i32 = 340;
const HEAD: i32 = 48;
const WEEK: i32 = 36;
const ROW: i32 = 39;
pub const HEIGHT: i32 = HEAD + WEEK + 6 * ROW + 2;

/// the month shown
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Month {
    y: i32,
    m: u8,
}

impl Month {
    pub fn of(d: Date) -> Month {
        Month { y: d.y, m: d.m }
    }

    fn step(&mut self, by: i32) {
        let n = self.y * 12 + self.m as i32 - 1 + by;
        if (12..=9999 * 12 + 11).contains(&n) {
            *self = Month { y: n / 12, m: (n % 12 + 1) as u8 };
        }
    }
}

/// the calendar in its box -> the day clicked; due(day): how many tasks are due
pub fn month(ui: &mut Ui, id: u32, view: &mut Month, sel: Option<Date>, today: Date, due: &dyn Fn(Date) -> u32) -> Option<Date> {
    if view.y == 0 {
        *view = Month::of(sel.unwrap_or(today));
    }
    let r = ui.place(ui.dp(WIDTH), ui.dp(HEIGHT));
    let (stroke, hair, rad) = (ui.color(T_DIVIDER), ui.hair(), ui.dp(4));
    ui.cmd_rrect(r[0], r[1], r[2], r[3], rad, hair, 0, stroke, stroke);
    let head = ui.dp(HEAD);
    ui.draw_color(stroke);
    ui.draw_rect(r[0], r[1] + head, r[2], hair);

    // title and arrows
    let title = format!("{} {}", capital(i18n::month_name(view.m as u32)), view.y);
    let c = ui.color(T_TEXT);
    let y = r[1] + ((head - line_h(ui, TS_BODY_STRONG)) >> 1);
    draw_lines(ui, TS_BODY_STRONG, r[0] + ui.dp(17), y, &[title.clone()], c);
    ui.sem_rect(K_HEADING, id + 2, [r[0], r[1], r[2] / 2, head], Some(&title), 3);
    let (prev, next) = month_names();
    let s = ui.dp(32);
    for (k, icon, name) in [(0, IC_CARET_UP, prev), (1, IC_CARET_DOWN, next)] {
        let x = r[0] + r[2] - ui.dp(8) - s * 2 - ui.dp(8) + k as i32 * (s + ui.dp(8));
        ui.next_rect_px(x, r[1] + ((head - s) >> 1), s, s);
        ui.next_icon(icon);
        ui.next_flags(ST_SUBTLE | ST_ICON_ONLY);
        if ui.button(id + k, name) & EV_ACT != 0 {
            view.step(if k == 0 { -1 } else { 1 });
            ui.repass();
        }
    }

    // the days: from the day on or before the 1st that starts a week
    let cw = r[2] / 7;
    let x0 = r[0] + ((r[2] - cw * 7) >> 1);
    let first_day = i18n::locale().first_weekday() as i32;
    let c2 = ui.color(T_TEXT);
    let wy = r[1] + head + ((ui.dp(WEEK) - line_h(ui, TS_CAPTION)) >> 1) + ui.dp(2);
    for k in 0..7 {
        let name = String::from(i18n::weekday_short(((k + first_day) % 7) as u32));
        ui.ts_font(TS_CAPTION);
        let tw = ui.text.width(&name);
        draw_lines(ui, TS_CAPTION, x0 + cw * k + ((cw - tw) >> 1), wy, &[name], c2);
    }
    let first = Date::new(view.y, view.m, 1);
    let lead = (datetime::weekday(view.y, view.m, 1) as i32 + 7 - first_day) % 7;
    let start = first.number() - lead as i64;
    let rh = ui.dp(ROW);
    let top = r[1] + head + ui.dp(WEEK);
    let accent = ui.color(T_ACCENT);
    let mut picked = None;
    ui.focus_group_begin(id + 10);
    for k in 0..42 {
        let n = start + k as i64;
        if !(Date::new(1, 1, 1).number()..=Date::new(9999, 12, 31).number()).contains(&n) {
            continue;
        }
        let d = Date::from_number(n);
        let cell = [x0 + cw * (k % 7), top + rh * (k / 7), cw, rh];
        let did = id + 10 + k as u32;
        let chosen = sel == Some(d);
        let ev = ui.hit_rect(did, cell[0], cell[1], cell[2], cell[3], HB_FOCUS | if chosen { HB_CURRENT } else { 0 });
        if ev & EV_ACT != 0 {
            picked = Some(d);
        }
        let count = due(d);
        let (w, h) = (cw - ui.dp(2), rh - ui.dp(3));
        let (cx, cy) = (cell[0] + ((cw - w) >> 1), cell[1] + ((rh - h) >> 1));
        let round = h >> 1;
        let is_today = d == today;
        if is_today {
            ui.cmd_rrect(cx, cy, w, h, round, 0, accent, 0, 0);
        } else {
            if count > 0 {
                ui.cmd_rrect(cx, cy, w, h, round, 0, accent & 0xFF_FFFF | 0x2000_0000, 0, 0);
            }
            if ev & EV_HOVER != 0 {
                let c = ui.color(T_SUBTLE_HOVER);
                ui.cmd_rrect(cx, cy, w, h, round, 0, c, 0, 0);
            }
        }
        if chosen {
            let ring = if is_today { ui.color(T_ON_ACCENT) } else { accent };
            let inset = if is_today { ui.dp(2) } else { 0 };
            ui.cmd_rrect(cx + inset, cy + inset, w - 2 * inset, h - 2 * inset, round - inset, hair, 0, ring, ring);
        }
        let label = format!("{}", d.d);
        let c = ui.color(match () {
            _ if is_today => T_ON_ACCENT,
            _ if chosen => T_ACCENT_TEXT,
            _ if (d.y, d.m) != (view.y, view.m) => T_TEXT2,
            _ => T_TEXT,
        });
        ui.ts_font(TS_BODY);
        let tw = ui.text.width(&label);
        draw_lines(ui, TS_BODY, cell[0] + ((cw - tw) >> 1), cell[1] + ((rh - line_h(ui, TS_BODY)) >> 1), &[label], c);
        for b in 0..count.min(3) as i32 {
            let bar = accent & 0xFF_FFFF | 0xA000_0000;
            ui.draw_color(bar);
            let bh = ui.dp(3);
            ui.draw_rect(cell[0] + ui.dp(2), cell[1] + rh - bh - b * (bh + ui.dp(1)), cw - ui.dp(4), bh);
        }
        ui.last_set(cell, ui.last_state());
        ui.focus_ring_draw(ev);
        if chosen {
            ui.last_set(cell, ui.last_state() | SS_SELECTED as u32);
        }
        let mut name = date(d);
        if count > 0 {
            name.push_str(", ");
            name.push_str(&tf("{0} tasks", &[&format!("{count}")]));
            ui.tooltip(&tf("{0} tasks", &[&format!("{count}")]));
        }
        ui.sem(K_BUTTON, did, Some(&name), count as i32);
    }
    ui.focus_group_end();
    ui.last_set(r, 0);
    picked
}

// "septembre 2026" at the start of a title
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_step_over_the_years() {
        let mut m = Month::of(Date::new(2026, 12, 31));
        m.step(1);
        assert_eq!(m, Month { y: 2027, m: 1 });
        m.step(-13);
        assert_eq!(m, Month { y: 2025, m: 12 });
        let mut m = Month::of(Date::new(9999, 12, 1));
        m.step(1);
        assert_eq!(m, Month { y: 9999, m: 12 });
        let mut m = Month::of(Date::new(1, 1, 1));
        m.step(-1);
        assert_eq!(m, Month { y: 1, m: 1 });
    }
}
