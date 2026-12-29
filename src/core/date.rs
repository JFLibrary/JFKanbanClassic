// date -- a day and a time of day as the file writes them ("2026-09-23", "17:30:00"), instants,
// and when a reminder is due

use alloc::format;
use alloc::string::String;

use jflib::datetime::{self, Civil, LocalResult, Timestamp, Zone};

use super::doc::TaskData;

/// a day of the years 1 to 9999
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Date {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

/// a time of day; `frac` in 100 ns, as .NET keeps it
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Time {
    pub h: u8,
    pub min: u8,
    pub s: u8,
    pub frac: u32,
}

// exactly n digits
fn digits(s: &[u8], n: usize) -> Option<u32> {
    if s.len() != n || !s.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(s.iter().fold(0, |v, c| v * 10 + (c - b'0') as u32))
}

impl Date {
    pub fn new(y: i32, m: u8, d: u8) -> Date {
        Date { y, m, d }
    }

    /// "yyyy-MM-dd"
    pub fn parse(s: &str) -> Option<Date> {
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let (y, m, d) = (digits(&b[..4], 4)? as i32, digits(&b[5..7], 2)? as u8, digits(&b[8..], 2)? as u8);
        if y < 1 || !(1..=12).contains(&m) || d < 1 || d > datetime::days_in_month(y, m) {
            return None;
        }
        Some(Date { y, m, d })
    }

    pub fn text(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }

    /// days since 1970
    pub fn number(&self) -> i64 {
        datetime::days_from_civil(self.y, self.m, self.d)
    }

    pub fn from_number(n: i64) -> Date {
        let (y, m, d) = datetime::civil_from_days(n);
        Date { y, m, d }
    }

    pub fn civil(&self) -> Civil {
        Civil::date(self.y, self.m, self.d)
    }

    pub fn of(c: &Civil) -> Date {
        Date { y: c.year, m: c.month, d: c.day }
    }
}

impl Time {
    pub fn new(h: u8, min: u8) -> Time {
        Time { h, min, s: 0, frac: 0 }
    }

    /// "HH:mm[:ss[.fffffff]]"
    pub fn parse(s: &str) -> Option<Time> {
        let (hms, frac) = match s.split_once('.') {
            Some((a, f)) if a.len() == 8 && (1..=7).contains(&f.len()) => {
                (a, digits(f.as_bytes(), f.len())? * 10u32.pow(7 - f.len() as u32))
            }
            Some(_) => return None,
            None => (s, 0),
        };
        let b = hms.as_bytes();
        if !(b.len() == 5 || b.len() == 8 && b[5] == b':') || b[2] != b':' {
            return None;
        }
        let (h, min) = (digits(&b[..2], 2)?, digits(&b[3..5], 2)?);
        let sec = if b.len() == 8 { digits(&b[6..], 2)? } else { 0 };
        if h > 23 || min > 59 || sec > 59 {
            return None;
        }
        Some(Time { h: h as u8, min: min as u8, s: sec as u8, frac })
    }

    pub fn text(&self) -> String {
        let t = format!("{:02}:{:02}:{:02}", self.h, self.min, self.s);
        if self.frac == 0 { t } else { format!("{t}.{:07}", self.frac) }
    }

    pub fn civil(&self) -> Civil {
        Civil::new(2000, 1, 1, self.h, self.min, self.s)
    }
}

/// an instant in ms since 1970 as System.Text.Json writes a DateTimeOffset in UTC: the fraction
/// without trailing zeros
pub fn instant_text(ms: i64) -> String {
    let c = Civil::from_unix(ms.div_euclid(1000));
    let mut s = format!("{}T{:02}:{:02}:{:02}", Date::of(&c).text(), c.hour, c.minute, c.second);
    let f = ms.rem_euclid(1000);
    if f != 0 {
        s.push('.');
        s.push_str(format!("{f:03}").trim_end_matches('0'));
    }
    s.push_str("+00:00");
    s
}

/// an ISO 8601 instant with an offset -> ms since 1970
pub fn parse_instant(s: &str) -> Option<i64> {
    datetime::parse_rfc3339(s).map(|t| t.as_millis())
}

/// the wall clock of `ms` in `zone`
pub fn local(ms: i64, zone: &Zone) -> Civil {
    zone.to_local(Timestamp::from_millis(ms))
}

/// when a task is due and when its reminder rings (ms since 1970); None: no due time or no
/// reminder
pub fn reminder(t: &TaskData, zone: &Zone) -> Option<(i64, i64)> {
    let (date, time, minutes) = (t.due?, t.time?, t.reminder?);
    if minutes < 0 {
        return None;
    }
    let c = Civil { hour: time.h, minute: time.min, second: time.s, ..date.civil() };
    let r: LocalResult = zone.from_local(&c);
    let due = r.earliest().as_millis() + (time.frac / 10_000) as i64;
    let at = due - minutes as i64 * 60_000;
    // beyond what the calendar holds nothing can be scheduled
    (at >= -62_135_596_800_000).then_some((due, at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_times_are_read_strictly() {
        assert_eq!(Date::parse("2027-02-03"), Some(Date::new(2027, 2, 3)));
        for bad in ["2027-2-3", "2027-02-29", "2027-13-01", "0000-01-01", "2027-02-03T00:00:00", ""] {
            assert_eq!(Date::parse(bad), None, "{bad}");
        }
        assert_eq!(Time::parse("09:30:00"), Some(Time::new(9, 30)));
        assert_eq!(Time::parse("09:30"), Some(Time::new(9, 30)));
        assert_eq!(Time::parse("09:30:00.5000000").unwrap().text(), "09:30:00.5000000");
        for bad in ["24:00:00", "9:30:00", "09:60:00", "1.09:30:00", "-09:30:00", "09:30:0"] {
            assert_eq!(Time::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn instants_are_written_like_dotnet() {
        assert_eq!(instant_text(1000), "1970-01-01T00:00:01+00:00");
        assert_eq!(instant_text(1_790_000_000_120), "2026-09-21T14:13:20.12+00:00");
        assert_eq!(parse_instant("2026-09-21T14:13:20.12+00:00"), Some(1_790_000_000_120));
        assert_eq!(parse_instant("2026-09-21T16:13:20.12+02:00"), Some(1_790_000_000_120));
    }

    #[test]
    fn a_reminder_rings_before_the_local_due_time() {
        let mut t = TaskData { due: Some(Date::new(2026, 9, 23)), time: Some(Time::new(17, 30)), reminder: Some(15), ..TaskData::default() };
        let berlin = Zone::by_name("Europe/Berlin").unwrap();
        let (due, at) = reminder(&t, &berlin).unwrap();
        assert_eq!(instant_text(due), "2026-09-23T15:30:00+00:00");
        assert_eq!(due - at, 15 * 60_000);
        // a fraction of a second counts, as in .NET
        t.time = Time::parse("17:30:00.5000000");
        assert_eq!(reminder(&t, &berlin), Some((due + 500, at + 500)));
        t.reminder = None;
        assert_eq!(reminder(&t, &berlin), None);
        t.reminder = Some(0);
        t.time = None;
        assert_eq!(reminder(&t, &berlin), None);
        t.time = Some(Time::new(0, 0));
        t.due = Some(Date::new(1, 1, 1));
        t.reminder = Some(2880);
        assert_eq!(reminder(&t, &berlin), None);
    }
}
