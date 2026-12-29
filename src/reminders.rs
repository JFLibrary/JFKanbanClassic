// reminders -- system notifications for tasks with a due time.  The .NET edition hands them to
// Windows ahead of time; other systems have no such schedule, so the app rings itself while it is
// open and catches up on what came due while it was closed.  The preferences keep for each
// workspace up to when its reminders have been shown on this device.

use alloc::vec::Vec;

use jflib::datetime::Zone;
use jflib::ui::Ui;

use crate::core::{Document, Guid, TaskData, date, doc::now_ms, view};
use crate::fields::lines_of;
use crate::lang::{self, tf};
use crate::prefs::Reminded;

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
    /// the system refused the last one
    refused: bool,
    /// nothing is shown before this time, whoever asks (a pause, or a refusal)
    hold: i64,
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
    fn ring(&mut self, list: &[(i64, i64, TaskData)], rang: &mut Vec<(i64, Guid)>, show: &mut dyn FnMut(i64, &TaskData) -> u32) -> Rung {
        rang.retain(|r| list.iter().any(|(at, _, t)| (*at, t.id) == *r));
        let mut n = 0;
        for (at, due, t) in list {
            if rang.contains(&(*at, t.id)) {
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
            rang.push((*at, t.id));
            n += 1;
        }
        Rung::All
    }

    /// shows what is due and waits for the next -> (`until` went on because something was due, the
    /// system refuses notifications: told once)
    pub fn update(&mut self, ui: &mut Ui, d: &Document, zone: &Zone, done: &mut Reminded) -> (bool, bool) {
        let now = now_ms();
        let (again, shown, news) = self.look(d, zone, now, done, &mut |due, t| {
            let mut body = lines_of(&t.description);
            if !body.trim().is_empty() {
                body.push('\n');
            }
            body.push_str(&tf("Due {0:g}", &[&lang::date_time(&date::local(due, zone))]));
            ui.notify(&t.title, &body, None)
        });
        if let Some(at) = again {
            ui.timer(TIMER_REMIND, (at - now + 200).clamp(200, WAIT_MS) as u32);
        }
        (shown, news)
    }

    // the same at a time `now`, before the timer: (when to look again, and as above)
    fn look(
        &mut self,
        d: &Document,
        zone: &Zone,
        now: i64,
        done: &mut Reminded,
        show: &mut dyn FnMut(i64, &TaskData) -> u32,
    ) -> (Option<i64>, bool, bool) {
        if done.until == 0 || done.until > now + WAIT_MS {
            done.until = now; // the first start, or the clock was set back
        }
        // (every change of the board and every return to the window asks too)
        if now < self.hold && self.hold <= now + WAIT_MS {
            return (Some(self.hold), false, false);
        }
        let (list, next) = due(d, zone, done.until.max(now - OLD_MS), now);
        let rung = self.ring(&list, &mut done.rang, show);
        (done.until, self.hold) = match rung {
            Rung::All => (now, 0),
            Rung::More(at) => (at, now + PAUSE_MS),
            Rung::Refused(at) => (at, now + WAIT_MS),
        };
        done.rang.retain(|r| r.0 > done.until);
        let again = if self.hold != 0 { Some(self.hold) } else { next };
        let refused = matches!(rung, Rung::Refused(_));
        let news = refused && !self.refused;
        self.refused = refused;
        (again, !list.is_empty(), news)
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

    // tasks due on 23 September 2026: title, hour, reminder
    fn tasks(list: &[(&str, u8, Option<i32>)]) -> Document {
        let mut d = Document::new();
        let mut c = Clock::new(Guid::of(1));
        let mut e = Editor::new(&mut d, &mut c);
        let b = e.create_board("B", "", None).unwrap();
        let col = view::columns(e.doc, b)[0].id;
        for &(title, h, minutes) in list {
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
        d
    }

    fn at(h: i64, m: i64) -> i64 {
        date::parse_instant("2026-09-23T00:00:00+00:00").unwrap() + (h * 60 + m) * 60_000
    }

    #[test]
    fn a_pause_holds_whoever_asks() {
        let zone = Zone::utc();
        let six = tasks(&[("a", 9, Some(0)), ("b", 9, Some(0)), ("c", 9, Some(0)), ("d", 9, Some(0)), ("e", 9, Some(0)), ("f", 9, Some(0))]);
        let from = |until| Reminded { until, rang: Vec::new() };
        let (mut r, mut until, now) = (Reminders::default(), from(at(8, 0)), at(10, 0));
        let asked = core::cell::Cell::new(0);
        let mut show = |_, _: &TaskData| {
            asked.set(asked.get() + 1);
            1
        };
        assert_eq!(r.look(&six, &zone, now, &mut until, &mut show), (Some(now + PAUSE_MS), true, false));
        assert_eq!(r.look(&six, &zone, now + 1, &mut until, &mut show), (Some(now + PAUSE_MS), false, false));
        assert_eq!(asked.get(), 5);
        // five of the same time: the file knows which, so that a new start shows the sixth alone
        assert_eq!((until.until, until.rang.len()), (at(9, 0) - 1, 5));
        assert_eq!(Reminders::default().look(&six, &zone, now + 2, &mut until.clone(), &mut |_, t| {
            assert!(!until.rang.iter().any(|r| r.1 == t.id));
            1
        }), (None, true, false));
        assert_eq!(r.look(&six, &zone, now + PAUSE_MS, &mut until, &mut show), (None, true, false));
        assert_eq!((asked.get(), &until), (6, &from(now + PAUSE_MS)));

        // refused: asked once a minute, told once; then it is shown
        let one = tasks(&[("a", 9, Some(0)), ("next", 18, Some(0))]);
        let (mut r, mut until, tries, works) = (Reminders::default(), from(at(8, 0)), core::cell::Cell::new(0), core::cell::Cell::new(false));
        let mut show = |_, _: &TaskData| {
            tries.set(tries.get() + 1);
            works.get() as u32
        };
        assert_eq!(r.look(&one, &zone, now, &mut until, &mut show), (Some(now + WAIT_MS), true, true));
        for ms in [1, 5000, WAIT_MS - 1] {
            assert_eq!(r.look(&one, &zone, now + ms, &mut until, &mut show), (Some(now + WAIT_MS), false, false));
        }
        assert_eq!(tries.get(), 1);
        assert_eq!(r.look(&one, &zone, now + WAIT_MS, &mut until, &mut show), (Some(now + 2 * WAIT_MS), true, false));
        works.set(true);
        assert_eq!(r.look(&one, &zone, now + 2 * WAIT_MS, &mut until, &mut show), (Some(at(18, 0)), true, false));
        assert_eq!(tries.get(), 3);
        // the clock was set back: the hold does not last for hours
        r.hold = now + 3_600_000;
        assert_eq!(r.look(&one, &zone, now, &mut until, &mut show), (Some(at(18, 0)), false, false));
    }

    #[test]
    fn each_reminder_rings_once_in_its_window() {
        let zone = Zone::utc();
        let d = tasks(&[("late", 12, Some(0)), ("early", 11, Some(60)), ("next", 18, Some(15)), ("none", 11, None)]);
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
        let (mut r, mut rang, mut seen) = (Reminders::default(), Vec::new(), Vec::new());
        let mut show = |_, t: &TaskData| {
            seen.push(t.id);
            seen.len() as u32
        };
        assert_eq!(r.ring(&list(&times, 0), &mut rang, &mut show), Rung::More(19));
        assert_eq!(r.ring(&list(&times, 19), &mut rang, &mut show), Rung::All);
        assert_eq!(seen, (1..=8).map(Guid::of).collect::<Vec<_>>());
        assert_eq!(r.clicked(8), Some(Guid::of(8)));
    }

    #[test]
    fn a_refused_reminder_comes_again_and_the_shown_ones_do_not() {
        let times = [10, 20, 20, 30];
        let (mut r, mut rang, mut seen, mut works) = (Reminders::default(), Vec::new(), Vec::new(), false);
        for expect in [Rung::Refused(19), Rung::All] {
            let from = if works { 19 } else { 0 };
            let got = r.ring(&list(&times, from), &mut rang, &mut |_, t| {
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
