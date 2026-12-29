// lang -- the five languages of the interface.  The catalogue locales/ui.tsv has the English texts
// as ids; names of boards and tasks are never translated.
//
//   set(code)              choose a language ("de", "fr-CA"; unknown: English); the library's own
//                          texts (file dialog, calendar) and the date formats follow
//   t(id)                  a text; tf(id, &[..]) with its {0}, {0:d}, {1} filled in
//   diagnostic(message)    a message of the core in the chosen language, its details as they are
//   date, time, date_time  in the language's format

use alloc::string::String;

use jflib::datetime::Civil;
use jflib::rt::sync::SpinLock;
use jflib::ui::i18n::{self, Catalog};

use crate::core::{Date, Time};

pub use jflib::ui::i18n::t;

const TSV: &str = include_str!("../locales/ui.tsv");

/// code, name, the region of its formats
pub const LANGUAGES: [(&str, &str, &str); 5] = [
    ("en", "English", "en-US"),
    ("de", "Deutsch", "de-DE"),
    ("es", "Español", "es-ES"),
    ("fr", "Français", "fr-FR"),
    ("it", "Italiano", "it-IT"),
];

// the catalogue again, for texts that are not known when the program is built
static DYNAMIC: SpinLock<Option<&'static Catalog>> = SpinLock::new(None);

/// installs the catalogue; call it before the window opens
pub fn init() {
    i18n::set_catalog(Catalog::from_tsv(TSV));
    *DYNAMIC.lock() = Some(alloc::boxed::Box::leak(alloc::boxed::Box::new(Catalog::from_tsv(TSV))));
}

/// the index in LANGUAGES of a language tag (English when there is none)
pub fn index_of(code: &str) -> usize {
    let c = code.split(['-', '_']).next().unwrap_or("");
    LANGUAGES.iter().position(|l| l.0.eq_ignore_ascii_case(c)).unwrap_or(0)
}

/// the first of the user's languages that we speak
pub fn of_system() -> &'static str {
    let list = i18n::user_languages();
    let known = |l: &String| LANGUAGES.iter().find(|k| l.len() >= 2 && l[..2].eq_ignore_ascii_case(k.0));
    list.iter().find_map(known).map_or("en", |k| k.0)
}

pub fn set(code: &str) {
    let l = LANGUAGES[index_of(code)];
    i18n::set_language_code(l.0);
    i18n::set_locale(l.2);
}

/// the index in LANGUAGES of the language shown
pub fn current() -> usize {
    index_of(&i18n::language_code())
}

fn lookup(s: &str) -> Option<&'static str> {
    let c = (*DYNAMIC.lock())?;
    c.get_static(s)
}

fn known(s: &str) -> bool {
    let c = *DYNAMIC.lock();
    c.is_some_and(|c| c.has(s))
}

/// "{0}", "{1}", "{0:d}": the arguments are texts already, the format after the colon only names
/// what the original gave there
pub fn fill(text: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(a) = rest.find('{') {
        let Some(b) = rest[a..].find('}') else { break };
        out.push_str(&rest[..a]);
        let n = rest[a + 1..a + b].split(':').next().and_then(|n| n.parse::<usize>().ok());
        out.push_str(n.and_then(|n| args.get(n)).copied().unwrap_or(""));
        rest = &rest[a + b + 1..];
    }
    out.push_str(rest);
    out
}

pub fn tf(id: &'static str, args: &[&str]) -> String {
    fill(t(id), args)
}

// the messages of the core with a detail behind them; nested: the detail is a message as well
const TEMPLATES: [(&str, bool); 6] = [
    ("File unavailable; showing the last valid local recovery. {0}", true),
    ("Saved in local recovery; the data file could not be updated. Retrying automatically. {0}", true),
    ("Not saved to the data file: {0}", true),
    ("File unavailable; last valid data kept. {0}", true),
    ("Missing workspace property: {0}.", false),
    ("Invalid {0}.", false),
];

pub fn diagnostic(message: &str) -> String {
    let tr = |s: &str| String::from(lookup(s).unwrap_or(s));
    if known(message) {
        return tr(message);
    }
    for (id, nested) in TEMPLATES {
        let Some((head, tail)) = id.split_once("{0}") else { continue };
        let Some(detail) = message.strip_prefix(head).and_then(|r| r.strip_suffix(tail)) else { continue };
        let detail = if nested { diagnostic(detail) } else { String::from(detail) };
        return fill(&tr(id), &[&detail]);
    }
    String::from(message)
}

pub fn date(d: Date) -> String {
    i18n::fmt_date(&d.civil(), i18n::DATE_SHORT)
}

pub fn time(t: Time) -> String {
    i18n::fmt_time(&t.civil())
}

/// the short date and the time, a blank between them
pub fn date_time(c: &Civil) -> String {
    let mut s = i18n::fmt_date(c, i18n::DATE_SHORT);
    s.push(' ');
    s.push_str(&i18n::fmt_time(c));
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    // (the language is the whole process's: one test uses it)
    #[test]
    fn texts_formats_and_diagnostics_follow_the_language() {
        init();
        let day = Date::new(2026, 9, 9);
        let at = Time::new(17, 5);
        let due = |code: &str| {
            set(code);
            alloc::format!("{} {}", tf("Due {0:d}", &[&date(day)]), time(at))
        };
        assert_eq!(due("en"), "Due 9/9/2026 5:05 PM");
        assert_eq!(due("de"), "Fällig am 09.09.2026 17:05");
        assert!(due("it-CH").ends_with("09/09/2026 17:05"));
        assert!(due("fr").ends_with("09/09/2026 17:05"));
        assert_eq!(due("xx"), due("en"));
        set("de-AT");
        let details = "C:\\Users\\François\\日本語\\Kanban.json";
        let m = alloc::format!("File unavailable; last valid data kept. {details}");
        assert_eq!(diagnostic(&m), alloc::format!("Datei nicht verfügbar; letzter gültiger Datenstand bleibt erhalten. {details}"));
        assert_eq!(
            diagnostic("Not saved to the data file: Task title cannot be empty."),
            "Nicht in der Datendatei gespeichert: Der Aufgabentitel darf nicht leer sein."
        );
        assert_eq!(diagnostic("Missing workspace property: tasks."), "Fehlende Eigenschaft in der Datendatei: tasks.");
        assert_eq!(diagnostic(details), details);
        set("en");
        assert_eq!(diagnostic("Not saved to the data file: x {0} y"), "Not saved to the data file: x {0} y");
        assert_eq!(t("Settings"), "Settings");
    }

    fn args(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split(['}', ':']).next()).collect();
        v.sort();
        v.dedup();
        v
    }

    #[test]
    fn the_catalogue_is_complete() {
        let mut lines = TSV.lines();
        assert_eq!(lines.next(), Some("en\tde\tes\tfr\tit"));
        let mut ids = Vec::new();
        for l in lines {
            let c: Vec<&str> = l.split('\t').collect();
            assert_eq!(c.len(), 5, "{l}");
            for s in &c {
                assert!(!s.trim().is_empty(), "{l}");
                assert_eq!(args(c[0]), args(s), "{l}");
            }
            ids.push(c[0]);
        }
        // every text the sources use is in it, and nothing else
        let mut used = Vec::new();
        for f in ["app", "board", "calendar", "dialogs", "editor", "fields", "palette", "reminders", "settings", "store", "core/doc", "core/edit", "core/merge", "core/text"] {
            let s = std::fs::read_to_string(alloc::format!("{}/src/{f}.rs", env!("CARGO_MANIFEST_DIR"))).unwrap();
            // (the tests at the end of a file have texts of their own)
            let s = s.split("#[cfg(test)]").next().unwrap().replace("\\\"", "\u{1}");
            used.extend(s.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| {
                l.split('"').skip(1).step_by(2).map(|t| t.replace('\u{1}', "\"")).collect::<Vec<_>>()
            }));
        }
        for t in TEMPLATES {
            used.push(t.0.into());
        }
        for id in &ids {
            assert!(used.iter().any(|u| u == id || u.replace("{}", "{0}") == *id || u.replace("{name}", "{0}").replace("{f}", "{0}") == *id), "unused: {id}");
        }
        // (the product's name and the columns of a new board are the same in every language, the
        // library has translations of its own)
        let own = |u: &str| u.contains("Kanban Tasker") && u.len() < 25 || crate::core::edit::NEW_COLUMNS.contains(&u) || i18n::library_keys().any(|k| k == u);
        let text = |u: &&String| u.len() > 3 && u.contains(' ') && u.starts_with(|c: char| c.is_uppercase()) && !u.contains('{');
        let missing: Vec<&String> = used.iter().filter(text).filter(|u| !own(u) && !ids.contains(&u.as_str())).collect();
        assert!(missing.is_empty(), "missing: {missing:?}");
    }
}
