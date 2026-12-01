use crate::application::config::{Account, GlobalSettings, Holiday, YearSettings, default_account_name};
use crate::application::{Config, ConfigStore, Credentials};
use crate::domain::{Deployment, SiteUrl, StartTime, duration};
use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

// ---- file shape -----------------------------------------------------------
//
// [connection]  the account in use: name, base_url, deployment ("cloud" |
//               "server"), email (Cloud) or username (Server / DC; absent =
//               api_token is a PAT), api_token, account_id (who /myself said,
//               recorded on test)
// [accounts.<name>]  every other saved account, same keys (no `name`)
// [global]      hours_per_day, workdays, default_start_time, quick_stage,
//               lookback_weeks, auto_watch, jql
// [year.2026]   hours_per_day, holidays = [{ date, name }]
//
// Pre-0.2 files had base_url / email / api_token / hours_per_day / jql /
// default_start_time at the top level; those still load. Pre-0.6 files have
// no `deployment`: it is inferred from the host (`*.atlassian.net` = Cloud).

#[derive(Debug, Default, Serialize, Deserialize)]
struct ConnectionFile {
    /// The account's name; only on `[connection]` (in `[accounts]` it is the
    /// table key). Absent before 0.7: derived from the site.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default)]
    base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deployment: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    email: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    username: String,
    /// Recorded by `Test connection`; keys the local state for a PAT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_token: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct GlobalFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hours_per_day: Option<u32>,
    /// e.g. ["mon","tue","wed","thu","fri"]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workdays: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_start_time: Option<String>,
    /// Jira duration grammar, e.g. "1h"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    quick_stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lookback_weeks: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    auto_watch: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jql: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct HolidayFile {
    date: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct YearFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hours_per_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    holidays: Vec<HolidayFile>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ConfigFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connection: Option<ConnectionFile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    accounts: BTreeMap<String, ConnectionFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    global: Option<GlobalFile>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    year: BTreeMap<String, YearFile>,
    // ---- legacy top-level keys (read only) ----
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    api_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hours_per_day: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    jql: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_start_time: Option<String>,
}

const DAY_NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn parse_workdays(names: &[String]) -> [bool; 7] {
    let mut out = [false; 7];
    for n in names {
        if let Some(i) = DAY_NAMES.iter().position(|d| d.eq_ignore_ascii_case(n.trim())) {
            out[i] = true;
        }
    }
    out
}

fn workday_names(w: &[bool; 7]) -> Vec<String> {
    DAY_NAMES.iter().zip(w).filter(|(_, on)| **on).map(|(n, _)| n.to_string()).collect()
}

/// One connection's keys → credentials. `None` when it has no token yet.
fn credentials_of(conn: ConnectionFile) -> Result<Option<Credentials>> {
    let Some(api_token) = conn.api_token.filter(|t| !t.is_empty()) else { return Ok(None) };
    let site = SiteUrl::parse(&conn.base_url)?;
    let deployment = match conn.deployment.as_deref() {
        Some(d) => Deployment::parse(d).with_context(|| format!("deployment '{d}': expected \"cloud\" or \"server\""))?,
        None => site.likely_deployment(),
    };
    let username = [conn.username, conn.email].into_iter().find(|u| !u.trim().is_empty()).unwrap_or_default();
    let account_id = conn.account_id.filter(|a| !a.trim().is_empty());
    Ok(Some(Credentials { site, deployment, username, api_token, account_id }))
}

fn connection_file(c: &Credentials) -> ConnectionFile {
    ConnectionFile {
        name: String::new(),
        base_url: c.site.as_str().to_string(),
        deployment: Some(c.deployment.as_str().to_string()),
        // Cloud keeps the `email` key so an older build can still read it.
        email: if c.deployment == Deployment::Cloud { c.username.clone() } else { String::new() },
        username: if c.deployment == Deployment::Server { c.username.clone() } else { String::new() },
        account_id: c.account_id.clone(),
        api_token: Some(c.api_token.clone()),
    }
}

pub struct TomlConfigStore {
    path: PathBuf,
}

impl TomlConfigStore {
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn default_location() -> Result<Self> {
        Ok(Self::at(super::paths::config_file()?))
    }
}

impl ConfigStore for TomlConfigStore {
    fn load(&self) -> Result<Option<Config>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&self.path).with_context(|| format!("read {}", self.path.display()))?;
        let f: ConfigFile = toml::from_str(&raw).with_context(|| format!("parse {}", self.path.display()))?;

        // connection: new section, else legacy top-level
        let mut conn = f.connection.unwrap_or_default();
        if conn.base_url.is_empty() {
            conn.base_url = f.base_url.clone().unwrap_or_default();
        }
        if conn.username.trim().is_empty() && conn.email.trim().is_empty() {
            conn.email = f.email.clone().unwrap_or_default();
        }
        // JIRA_API_TOKEN stands in for the token of the account in use only.
        conn.api_token = std::env::var("JIRA_API_TOKEN").ok().filter(|t| !t.is_empty()).or(conn.api_token).or(f.api_token);
        let name = conn.name.trim().to_string();
        let Some(credentials) = credentials_of(conn).context("[connection]")? else {
            return Ok(None); // no token → needs the Connect screen
        };
        let mut others = Vec::new();
        for (other, cf) in f.accounts {
            // An incomplete saved account is skipped, not fatal.
            if let Some(c) = credentials_of(cf).with_context(|| format!("[accounts.{other}]"))? {
                others.push(Account { name: other, credentials: c });
            }
        }
        let account = if name.is_empty() {
            default_account_name(&credentials.site, |n| others.iter().any(|a| a.name.eq_ignore_ascii_case(n)))
        } else {
            name
        };

        let g = f.global.unwrap_or_default();
        let defaults = GlobalSettings::default();
        let start_raw = g.default_start_time.or(f.default_start_time);
        let global = GlobalSettings {
            hours_per_day: g.hours_per_day.or(f.hours_per_day).unwrap_or(defaults.hours_per_day),
            workdays: g.workdays.as_deref().map(parse_workdays).unwrap_or(defaults.workdays),
            default_start: match start_raw.as_deref() {
                Some(s) => StartTime::parse(s).context("default_start_time")?,
                None => defaults.default_start,
            },
            quick_stage_seconds: match g.quick_stage.as_deref() {
                Some(s) => duration::parse(s).context("quick_stage")?,
                None => defaults.quick_stage_seconds,
            },
            lookback_weeks: g.lookback_weeks.unwrap_or(defaults.lookback_weeks),
            auto_watch: g.auto_watch.unwrap_or(defaults.auto_watch),
        };

        let mut years = BTreeMap::new();
        for (y, yf) in f.year {
            let Ok(year) = y.parse::<i32>() else { continue };
            let mut holidays = Vec::new();
            for h in yf.holidays {
                let date = NaiveDate::parse_from_str(h.date.trim(), "%Y-%m-%d").with_context(|| format!("holiday date '{}' in year {year}", h.date))?;
                holidays.push(Holiday { date, name: h.name });
            }
            holidays.sort_by_key(|h| h.date);
            years.insert(year, YearSettings { hours_per_day: yf.hours_per_day, holidays });
        }

        Ok(Some(Config {
            account,
            credentials,
            others,
            global,
            years,
            jql: g.jql.or(f.jql).filter(|j| !j.trim().is_empty()),
        }))
    }

    fn save(&self, c: &Config) -> Result<()> {
        let f = ConfigFile {
            connection: Some(ConnectionFile { name: c.account.clone(), ..connection_file(&c.credentials) }),
            accounts: c.others.iter().map(|a| (a.name.clone(), connection_file(&a.credentials))).collect(),
            global: Some(GlobalFile {
                hours_per_day: Some(c.global.hours_per_day),
                workdays: Some(workday_names(&c.global.workdays)),
                default_start_time: Some(c.global.default_start.to_string()),
                quick_stage: Some(duration::format(c.global.quick_stage_seconds).replace(' ', "")),
                lookback_weeks: Some(c.global.lookback_weeks),
                auto_watch: Some(c.global.auto_watch),
                jql: c.jql.clone(),
            }),
            year: c
                .years
                .iter()
                .filter(|(_, ys)| !ys.is_empty())
                .map(|(y, ys)| {
                    (
                        y.to_string(),
                        YearFile {
                            hours_per_day: ys.hours_per_day,
                            holidays: ys.holidays.iter().map(|h| HolidayFile { date: h.date.format("%Y-%m-%d").to_string(), name: h.name.clone() }).collect(),
                        },
                    )
                })
                .collect(),
            ..Default::default()
        };
        let body = toml::to_string_pretty(&f)?;
        super::paths::write_atomic(&self.path, body.as_bytes(), Some(0o600))
    }

    fn location(&self) -> String {
        self.path.display().to_string()
    }
}
