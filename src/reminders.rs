// reminders -- system notifications for tasks with a due time.  The .NET edition hands them to
// Windows ahead of time; other systems have no such schedule, so the app rings itself while it is
// open and catches up on what came due while it was closed.  `until` (in the preferences) is up to
// when reminders have been shown on this device.

use alloc::vec::Vec;

use jflib::datetime::Zone;
use jflib::ui::Ui;

use crate::core::{Document, Guid, TaskData, date, doc::now_ms, view};
use crate::fields::lines_of;
use crate::lang::{self, tf};

pub const TIMER_REMIND: u32 = 13;
/// what is older than this is not shown any more after a start
const OLD_MS: i64 = 7 * 86_400_000;
/// at most this many at once
const MANY: usize = 5;
/// the longest wait: the clock may be set, the computer may sleep
const WAIT_MS: i64 = 60_000;

#[derive(Default)]
pub struct Reminders {
    shown: Vec<(u32, Guid)>,
}

// the reminders that ring after `from` and up to `to`, oldest first, and when the next one rings
fn due(d: &Document, zone: &Zone, from: i64, to: i64) -> (Vec<(i64, i64, TaskData)>, Option<i64>) {
    let (mut now, mut next) = (Vec::new(), None::<i64>);
    for e in view::all_tasks(d) {
        let t = TaskData::of(e);
        let Some((due, at)) = date::reminder(&t, zone) else { continue };
        if at > to {
            next = Some(next.map_or(at, |n| n.min(at)));
        } else if at > from {
            now.push((at, due, t));
        }
    }
    now.sort_by_key(|r| (r.0, r.2.id));
    (now, next)
}

impl Reminders {
    /// shows what is due and waits for the next -> (something was due, the system took it all)
    pub fn update(&mut self, ui: &mut Ui, d: &Document, zone: &Zone, until: &mut i64) -> (bool, bool) {
        let now = now_ms();
        if *until == 0 || *until > now + WAIT_MS {
            *until = now; // the first start, or the clock was set back
        }
        let (list, next) = due(d, zone, (*until).max(now - OLD_MS), now);
        let skip = list.len().saturating_sub(MANY);
        let mut ok = true;
        for (_, due, t) in &list[skip..] {
            let mut body = lines_of(&t.description);
            if !body.trim().is_empty() {
                body.push('\n');
            }
            body.push_str(&tf("Due {0:g}", &[&lang::date_time(&date::local(*due, zone))]));
            let note = ui.notify(&t.title, &body, None);
            if note != 0 {
                self.shown.push((note, t.id));
            } else {
                ok = false;
            }
        }
        *until = now;
        if let Some(at) = next {
            ui.timer(TIMER_REMIND, (at - now + 200).clamp(200, WAIT_MS) as u32);
        }
        (!list.is_empty(), ok)
    }

    /// the task of a notification that was clicked
    pub fn clicked(&mut self, note: u32) -> Option<Guid> {
        let k = self.shown.iter().position(|s| s.0 == note)?;
        Some(self.shown.remove(k).1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Clock, Date, Editor, Time};
    use alloc::string::String;

    #[test]
    fn each_reminder_rings_once_in_its_window() {
        let mut d = Document::new();
        let mut c = Clock::new(Guid::of(1));
        let mut e = Editor::new(&mut d, &mut c);
        let b = e.create_board("B", "", None).unwrap();
        let col = view::columns(e.doc, b)[0].id;
        for (title, h, minutes) in [("late", 12, Some(0)), ("early", 11, Some(60)), ("next", 18, Some(15)), ("none", 11, None)] {
            let t = TaskData {
                board: b,
                column: col,
                title: String::from(title),
                due: Some(Date::new(2026, 9, 23)),
                time: Some(Time::new(h, 0)),
                reminder: minutes,
                ..TaskData::default()
            };
            e.save_task(&t, None).unwrap();
        }
        drop(e);
        let zone = Zone::utc();
        let at = |h: i64, m: i64| date::parse_instant("2026-09-23T00:00:00+00:00").unwrap() + (h * 60 + m) * 60_000;
        let names = |from, to| due(&d, &zone, from, to).0.iter().map(|r| r.2.title.clone()).collect::<Vec<_>>();
        assert_eq!(names(at(9, 0), at(12, 0)), ["early", "late"]);
        assert_eq!(names(at(10, 0), at(12, 0)), ["late"]);
        assert!(names(at(12, 0), at(17, 44)).is_empty());
        assert_eq!(due(&d, &zone, at(12, 0), at(12, 0)).1, Some(at(17, 45)));
    }
}
