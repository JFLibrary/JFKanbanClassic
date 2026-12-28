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
/// at most this many at once, the others after a pause
const MANY: usize = 5;
const PAUSE_MS: i64 = 10_000;
/// the longest wait: the clock may be set, the computer may sleep; also until the system is asked
/// again after it refused a notification
const WAIT_MS: i64 = 60_000;

#[derive(Default)]
pub struct Reminders {
    shown: Vec<(u32, Guid)>,
    /// shown although `until` is not past them (another one of the same time is still to come)
    rang: Vec<(i64, Guid)>,
    /// the system refused the last one
    refused: bool,
}

/// what became of the due ones
#[derive(PartialEq, Debug)]
enum Rung {
    All,
    /// more after a pause; the time before the first of them
    More(i64),
    /// the system did not take one: again later; the time before it
    Refused(i64),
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
    // shows what is due, oldest first
    fn ring(&mut self, list: &[(i64, i64, TaskData)], show: &mut dyn FnMut(i64, &TaskData) -> u32) -> Rung {
        self.rang.retain(|r| list.iter().any(|(at, _, t)| (*at, t.id) == *r));
        let mut n = 0;
        for (at, due, t) in list {
            if self.rang.contains(&(*at, t.id)) {
                continue;
            }
            if n == MANY {
                return Rung::More(at - 1);
            }
            let note = show(*due, t);
            if note == 0 {
                return Rung::Refused(at - 1);
            }
            self.shown.push((note, t.id));
            self.rang.push((*at, t.id));
            n += 1;
        }
        Rung::All
    }

    /// shows what is due and waits for the next -> (`until` went on because something was due, the
    /// system refuses notifications: told once)
    pub fn update(&mut self, ui: &mut Ui, d: &Document, zone: &Zone, until: &mut i64) -> (bool, bool) {
        let now = now_ms();
        if *until == 0 || *until > now + WAIT_MS {
            *until = now; // the first start, or the clock was set back
        }
        let (list, next) = due(d, zone, (*until).max(now - OLD_MS), now);
        let rung = self.ring(&list, &mut |due, t| {
            let mut body = lines_of(&t.description);
            if !body.trim().is_empty() {
                body.push('\n');
            }
            body.push_str(&tf("Due {0:g}", &[&lang::date_time(&date::local(due, zone))]));
            ui.notify(&t.title, &body, None)
        });
        let (upto, again) = match rung {
            Rung::All => (now, None),
            Rung::More(at) => (at, Some(now + PAUSE_MS)),
            Rung::Refused(at) => (at, Some(now + WAIT_MS)),
        };
        *until = upto;
        if let Some(at) = again.into_iter().chain(next).min() {
            ui.timer(TIMER_REMIND, (at - now + 200).clamp(200, WAIT_MS) as u32);
        }
        let refused = matches!(rung, Rung::Refused(_));
        let news = refused && !self.refused;
        self.refused = refused;
        (!list.is_empty(), news)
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

    // due at the given times, without those up to `until`
    fn list(times: &[i64], until: i64) -> Vec<(i64, i64, TaskData)> {
        let all = times.iter().zip(1..).map(|(at, id)| (*at, *at, TaskData { id: Guid::of(id), ..TaskData::default() }));
        all.filter(|r| r.0 > until).collect()
    }

    #[test]
    fn many_missed_reminders_come_in_turns_and_each_once() {
        // eight, six of them at the same time
        let times = [10, 20, 20, 20, 20, 20, 20, 30];
        let (mut r, mut seen) = (Reminders::default(), Vec::new());
        let mut show = |_, t: &TaskData| {
            seen.push(t.id);
            seen.len() as u32
        };
        assert_eq!(r.ring(&list(&times, 0), &mut show), Rung::More(19));
        assert_eq!(r.ring(&list(&times, 19), &mut show), Rung::All);
        assert_eq!(seen, (1..=8).map(Guid::of).collect::<Vec<_>>());
        assert_eq!(r.clicked(8), Some(Guid::of(8)));
    }

    #[test]
    fn a_refused_reminder_comes_again_and_the_shown_ones_do_not() {
        let times = [10, 20, 20, 30];
        let (mut r, mut seen, mut works) = (Reminders::default(), Vec::new(), false);
        for expect in [Rung::Refused(19), Rung::All] {
            let from = if works { 19 } else { 0 };
            let got = r.ring(&list(&times, from), &mut |_, t| {
                if !works && t.id == Guid::of(3) {
                    return 0;
                }
                seen.push(t.id);
                1
            });
            assert_eq!(got, expect);
            works = true;
        }
        assert_eq!(seen, [1, 2, 3, 4].map(Guid::of));
    }
}
