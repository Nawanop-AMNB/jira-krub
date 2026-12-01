use crate::application::StateStore;
use crate::domain::{Entry, EntryId, EntryState, Intent, IssueKey, Ledger, StartTime};
use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

// ---- DTOs (persistence shape, decoupled from domain) --------------------

/// v2: one `ProfileState` per connection (`Credentials::profile_key`), so
/// staged entries and the watchlist never leak between accounts. A v1 file
/// had a single top-level `entries` / `watchlist`; the first profile that
/// loads it adopts that data, and the file is rewritten as v2 at once.
#[derive(Serialize, Deserialize, Default)]
struct StateFile {
    #[serde(default)]
    version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    profiles: BTreeMap<String, ProfileState>,
    // ---- v1 (read only) ----
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    entries: Vec<EntryDto>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    watchlist: Vec<WatchDto>,
}

#[derive(Serialize, Deserialize, Default)]
struct ProfileState {
    #[serde(default)]
    entries: Vec<EntryDto>,
    #[serde(default)]
    watchlist: Vec<WatchDto>,
}

impl ProfileState {
    fn of(ledger: &Ledger) -> Self {
        Self {
            entries: ledger.entries().iter().map(EntryDto::from).collect(),
            watchlist: ledger.watchlist().iter().map(|w| WatchDto { key: w.as_str().to_string() }).collect(),
        }
    }

    fn into_ledger(self) -> Ledger {
        // Skip corrupt rows rather than refusing to start.
        let entries = self.entries.into_iter().filter_map(|d| Entry::try_from(d).ok()).collect();
        let watchlist = self.watchlist.into_iter().filter_map(|w| IssueKey::parse(&w.key).ok()).collect();
        Ledger::new(entries, watchlist)
    }
}

const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
struct EntryDto {
    id: String,
    issue_key: String,
    date: NaiveDate,
    start: String,
    seconds: u64,
    #[serde(default)]
    title: String,
    /// Legacy (pre-0.3) second paragraph; folded into `title` on load.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    detail: String,
    state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    worklog_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// For `failed`: "create" | "update" | "delete" (default create).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    intent: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct WatchDto {
    key: String,
}

impl From<&Entry> for EntryDto {
    fn from(e: &Entry) -> Self {
        let (state, worklog_id, error, intent) = match &e.state {
            EntryState::Staged => ("staged", None, None, None),
            EntryState::Pushed { worklog_id } => ("pushed", Some(worklog_id.clone()), None, None),
            EntryState::Modified { worklog_id } => ("modified", Some(worklog_id.clone()), None, None),
            EntryState::Deleted { worklog_id } => ("deleted", Some(worklog_id.clone()), None, None),
            EntryState::Failed { error, intent } => {
                let (name, id) = match intent {
                    Intent::Create => ("create", None),
                    Intent::Update { worklog_id } => ("update", Some(worklog_id.clone())),
                    Intent::Delete { worklog_id } => ("delete", Some(worklog_id.clone())),
                };
                ("failed", id, Some(error.clone()), Some(name.to_string()))
            }
        };
        Self {
            id: e.id.as_str().to_string(),
            issue_key: e.issue_key.as_str().to_string(),
            date: e.date,
            start: e.start.to_string(),
            seconds: e.seconds,
            title: e.title.clone(),
            detail: String::new(),
            state: state.to_string(),
            worklog_id,
            error,
            intent,
        }
    }
}

impl TryFrom<EntryDto> for Entry {
    type Error = anyhow::Error;
    fn try_from(d: EntryDto) -> Result<Self> {
        let state = match (d.state.as_str(), d.worklog_id, d.error) {
            ("pushed", Some(id), _) => EntryState::Pushed { worklog_id: id },
            ("modified", Some(id), _) => EntryState::Modified { worklog_id: id },
            ("deleted", Some(id), _) => EntryState::Deleted { worklog_id: id },
            ("failed", id, err) => {
                let intent = match (d.intent.as_deref(), id) {
                    (Some("update"), Some(id)) => Intent::Update { worklog_id: id },
                    (Some("delete"), Some(id)) => Intent::Delete { worklog_id: id },
                    _ => Intent::Create,
                };
                EntryState::Failed { error: err.unwrap_or_default(), intent }
            }
            _ => EntryState::Staged,
        };
        Ok(Entry {
            id: EntryId::new(d.id),
            issue_key: IssueKey::parse(&d.issue_key)?,
            date: d.date,
            start: StartTime::parse(&d.start)?,
            seconds: d.seconds,
            title: if d.detail.trim().is_empty() { d.title } else { format!("{}\n{}", d.title, d.detail) },
            state,
        })
    }
}

// ---- store ---------------------------------------------------------------

pub struct JsonStateStore {
    path: PathBuf,
}

impl JsonStateStore {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn default_location() -> Result<Self> {
        Ok(Self::at(super::paths::state_file()?))
    }
}

impl JsonStateStore {
    fn read(&self) -> Result<StateFile> {
        if !self.path.exists() {
            return Ok(StateFile::default());
        }
        let raw = std::fs::read_to_string(&self.path).with_context(|| format!("read {}", self.path.display()))?;
        serde_json::from_str(&raw).with_context(|| format!("parse {}", self.path.display()))
    }

    fn write(&self, mut f: StateFile) -> Result<()> {
        f.version = VERSION;
        f.entries.clear();
        f.watchlist.clear();
        let body = serde_json::to_vec_pretty(&f)?;
        super::paths::write_atomic(&self.path, &body, Some(0o600))
    }
}

impl StateStore for JsonStateStore {
    fn load(&self, profile: &str) -> Result<Ledger> {
        let mut f = self.read()?;
        if let Some(p) = f.profiles.remove(profile) {
            return Ok(p.into_ledger());
        }
        let legacy = !f.entries.is_empty() || !f.watchlist.is_empty();
        if f.profiles.is_empty() && legacy {
            // v1 → v2: this connection inherits the single-account state, and
            // is written down now so the next account starts empty.
            let ledger = ProfileState { entries: std::mem::take(&mut f.entries), watchlist: std::mem::take(&mut f.watchlist) }.into_ledger();
            f.profiles.insert(profile.to_string(), ProfileState::of(&ledger));
            self.write(f)?;
            return Ok(ledger);
        }
        Ok(Ledger::default())
    }

    fn save(&self, profile: &str, ledger: &Ledger) -> Result<()> {
        // Keep every other account's state: read, replace this one, write.
        let mut f = match self.read() {
            Ok(f) => f,
            Err(e) => {
                // An unreadable file would otherwise block every save; keep a
                // copy for the user and start a fresh one.
                let backup = self.path.with_extension(format!("json.unreadable-{}", chrono::Local::now().format("%Y%m%d%H%M%S")));
                std::fs::rename(&self.path, &backup).with_context(|| format!("{e:#}; and could not move it to {}", backup.display()))?;
                StateFile::default()
            }
        };
        f.profiles.insert(profile.to_string(), ProfileState::of(ledger));
        self.write(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("jira-krub-test-{}", std::process::id()));
        let store = JsonStateStore::at(dir.join("state.json"));
        let mut l = Ledger::default();
        l.add(Entry {
            id: EntryId::new("a".into()),
            issue_key: IssueKey::parse("X-1").unwrap(),
            date: NaiveDate::from_ymd_opt(2026, 9, 16).unwrap(),
            start: StartTime::parse("13:30").unwrap(),
            seconds: 5400,
            title: "t\nd".into(),
            state: EntryState::Failed { error: "boom".into(), intent: Intent::Update { worklog_id: "5".into() } },
        });
        l.watch(&IssueKey::parse("OPS-7").unwrap());
        store.save("p", &l).unwrap();
        let back = store.load("p").unwrap();
        assert_eq!(back, l);
        let _ = std::fs::remove_dir_all(dir);
    }
}
