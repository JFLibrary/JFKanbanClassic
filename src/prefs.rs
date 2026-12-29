// prefs -- what this device remembers: the data file, language, theme, the selected board, the
// collapsed columns.  A JSON file of the app's own folder; nothing of it is in the data file.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use jflib::formats::json::{self, Limits, Value};
use jflib::plat;

use crate::core::Guid;
use crate::lang;

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    path: String,
    /// this device in the change stamps
    pub device: Guid,
    pub file: Option<String>,
    pub language: String,
    /// "system", "dark", "light", "lightBlue", "darkBlue"
    pub theme: String,
    pub board: Option<Guid>,
    pub groups: bool,
    /// the workspace `group` belongs to
    pub group_workspace: Option<Guid>,
    /// None: all boards; the empty id: those without a group
    pub group: Option<Guid>,
    pub collapsed: BTreeSet<Guid>,
    /// what reminders have been shown, for each workspace
    pub reminded: BTreeMap<Guid, Reminded>,
}

/// until when reminders of a workspace have been shown
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Reminded {
    /// ms since 1970; 0: never
    pub until: i64,
    /// shown already although they are later (others of the same time are still to come)
    pub rang: Vec<(i64, Guid)>,
}

impl Reminded {
    fn read(v: &Value) -> Option<Reminded> {
        let rang = v.get("Shown").and_then(Value::as_array).unwrap_or(&[]).iter();
        let rang = rang.filter_map(|r| Some((r.get("At")?.as_i64()?, Guid::parse(r.get("Task")?.as_str()?)?))).collect();
        Some(Reminded { until: v.get("Until")?.as_i64()?, rang })
    }

    fn write(&self) -> Value {
        let rang = self.rang.iter().map(|(at, id)| Value::object([("At", Value::i64(*at)), ("Task", Value::String(id.to_string()))]));
        Value::object([("Until", Value::i64(self.until)), ("Shown", Value::Array(rang.collect()))])
    }
}

fn opt(v: &Option<Guid>) -> Value {
    v.as_ref().map_or(Value::Null, |g| Value::String(g.to_string()))
}

impl Prefs {
    /// the preferences of a folder; what is missing or damaged starts anew
    pub fn load(dir: &str) -> Prefs {
        let path = plat::fs::join(dir, "preferences.json");
        let root = plat::read_file(&path).and_then(|b| json::parse(&b).ok()).unwrap_or(Value::Null);
        let text = |k: &str| root.get(k).and_then(Value::as_str);
        let guid = |k: &str| text(k).and_then(Guid::parse);
        Prefs {
            device: guid("DeviceId").filter(|g| !g.is_empty()).unwrap_or_else(Guid::new),
            file: text("FilePath").map(String::from),
            language: String::from(text("Language").unwrap_or_else(|| lang::of_system())),
            theme: String::from(text("Theme").unwrap_or("system")),
            board: guid("SelectedBoard"),
            groups: root.get("GroupsEnabled").and_then(Value::as_bool).unwrap_or(false),
            group_workspace: guid("GroupWorkspaceId"),
            group: guid("SelectedGroup"),
            collapsed: root
                .get("CollapsedColumns")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|g| g.as_str().and_then(Guid::parse))
                .collect(),
            reminded: root
                .get("Reminded")
                .and_then(Value::as_array)
                .unwrap_or(&[])
                .iter()
                .filter_map(|r| Some((Guid::parse(r.get("Workspace")?.as_str()?)?, Reminded::read(r.get("Reminders")?)?)))
                .collect(),
            path,
        }
    }

    /// false: the file could not be written
    pub fn save(&self) -> bool {
        let collapsed: Vec<Value> = self.collapsed.iter().map(|g| Value::String(g.to_string())).collect();
        let reminded = self.reminded.iter().map(|(id, r)| Value::object([("Workspace", Value::String(id.to_string())), ("Reminders", r.write())]));
        let v = Value::object([
            ("DeviceId", Value::String(self.device.to_string())),
            ("FilePath", self.file.as_ref().map_or(Value::Null, |s| Value::string(s.as_str()))),
            ("Language", Value::string(self.language.as_str())),
            ("Theme", Value::string(self.theme.as_str())),
            ("SelectedBoard", opt(&self.board)),
            ("GroupsEnabled", Value::Bool(self.groups)),
            ("GroupWorkspaceId", opt(&self.group_workspace)),
            ("SelectedGroup", opt(&self.group)),
            ("CollapsedColumns", Value::Array(collapsed)),
            ("Reminded", Value::Array(reminded.collect())),
        ]);
        plat::mkdir(plat::fs::parent(&self.path));
        json::stringify_pretty(&v, Limits::default(), 2).is_ok_and(|s| plat::write_file(&self.path, s.as_bytes()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip_and_survive_damage() {
        let dir = alloc::format!("{}/kanban-prefs-{}", plat::temp_dir().unwrap(), Guid::new().simple());
        let mut p = Prefs::load(&dir);
        assert!(!p.groups && p.theme == "system" && p.file.is_none());
        p.file = Some("C:\\Ä \"x\".json".into());
        (p.groups, p.group, p.group_workspace) = (true, Some(Guid::EMPTY), Some(Guid::new()));
        p.reminded.insert(Guid::new(), Reminded { until: 1_790_000_000_000, rang: Vec::new() });
        p.reminded.insert(Guid::new(), Reminded { until: 5, rang: alloc::vec![(6, Guid::new()), (6, Guid::new())] });
        p.collapsed.insert(Guid::new());
        assert!(p.save());
        assert_eq!(Prefs::load(&dir), p);
        plat::write_file(&alloc::format!("{dir}/preferences.json"), b"{");
        assert!(Prefs::load(&dir).file.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
