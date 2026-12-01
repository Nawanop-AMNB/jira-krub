use crate::domain::{Deployment, SiteUrl, StartTime, WorkCalendar};
use crate::domain::calendar::MON_TO_FRI;
use chrono::{Datelike, NaiveDate};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub site: SiteUrl,
    pub deployment: Deployment,
    /// Cloud: the account email. Server / Data Center: the login name, or
    /// empty when `api_token` is a personal access token (sent as Bearer —
    /// the token alone says who you are).
    pub username: String,
    /// Cloud: API token. Server / Data Center: PAT, or the password when
    /// `username` is set.
    pub api_token: String,
    /// Who `/myself` said this is (Cloud `accountId`, Server user key),
    /// recorded when the connection is tested. A PAT carries no username, so
    /// this is what tells two PAT accounts on one site apart.
    pub account_id: Option<String>,
}

impl Credentials {
    /// Server / Data Center with no username: the token is a PAT.
    pub fn uses_bearer(&self) -> bool {
        self.deployment == Deployment::Server && self.username.trim().is_empty()
    }

    /// Which local state (staged entries, watchlist) belongs to this
    /// connection: one per site + account, so switching accounts never mixes
    /// them. Username-based for email / username sign-ins (stable across
    /// token rotation); the recorded account id for a PAT.
    pub fn profile_key(&self) -> String {
        let who = if self.uses_bearer() {
            match &self.account_id {
                Some(id) => format!("id:{id}"),
                None => "pat".to_string(),
            }
        } else {
            self.username.trim().to_lowercase()
        };
        format!("{}#{who}", self.site.as_str())
    }

    /// Who this connects as, for the Settings screen.
    pub fn who(&self) -> String {
        if self.uses_bearer() { "personal access token".to_string() } else { self.username.clone() }
    }
}

/// Settings that apply to every year.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalSettings {
    pub hours_per_day: u32,
    /// Mon..Sun
    pub workdays: [bool; 7],
    pub default_start: StartTime,
    pub quick_stage_seconds: u64,
    pub lookback_weeks: u32,
    /// Staging a Jira search result also adds it to the watchlist.
    pub auto_watch: bool,
}

impl Default for GlobalSettings {
    fn default() -> Self {
        Self { hours_per_day: 8, workdays: MON_TO_FRI, default_start: StartTime::NINE, quick_stage_seconds: 3600, lookback_weeks: 3, auto_watch: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    pub date: NaiveDate,
    pub name: String,
}

/// Settings for one calendar year.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct YearSettings {
    /// Overrides `GlobalSettings::hours_per_day` for this year.
    pub hours_per_day: Option<u32>,
    pub holidays: Vec<Holiday>,
}

impl YearSettings {
    pub fn is_empty(&self) -> bool {
        self.hours_per_day.is_none() && self.holidays.is_empty()
    }
}

/// A saved Jira connection, by the name the user gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub credentials: Credentials,
}

/// A name for a new account from its site: the first host label that says
/// something (`acme.atlassian.net` → `acme`, `jira.corp.com` → `corp`),
/// suffixed `-2`, `-3`, … while `taken` says it is in use.
pub fn default_account_name(site: &SiteUrl, taken: impl Fn(&str) -> bool) -> String {
    let base = site
        .host()
        .split('.')
        .find(|l| !matches!(*l, "jira" | "www" | "atlassian" | "net" | "com"))
        .filter(|l| !l.is_empty())
        .unwrap_or("jira")
        .to_string();
    if !taken(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}-{n}")).find(|n| !taken(n)).unwrap_or(base)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Name of the account in use, whose connection is `credentials`.
    pub account: String,
    /// The account in use.
    pub credentials: Credentials,
    /// The other saved accounts (not in use), switched to from the Accounts
    /// screen without typing their tokens again.
    pub others: Vec<Account>,
    pub global: GlobalSettings,
    pub years: BTreeMap<i32, YearSettings>,
    /// Advanced: override the "work for me" JQL (file only, no UI).
    pub jql: Option<String>,
}

pub const DEFAULT_JQL: &str =
    "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC";

impl Config {
    pub fn with_defaults(credentials: Credentials) -> Self {
        let account = default_account_name(&credentials.site, |_| false);
        Self { account, credentials, others: Vec::new(), global: GlobalSettings::default(), years: BTreeMap::new(), jql: None }
    }

    // ---- accounts ------------------------------------------------------

    /// Every saved account, the one in use included, sorted by name.
    pub fn accounts(&self) -> Vec<Account> {
        let mut all: Vec<Account> = std::iter::once(Account { name: self.account.clone(), credentials: self.credentials.clone() })
            .chain(self.others.iter().cloned())
            .collect();
        all.sort_by_key(|a| a.name.to_lowercase());
        all
    }

    /// Whether `name` (case-insensitive) belongs to a saved account other
    /// than `except`.
    pub fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        let is_except = |n: &str| except.is_some_and(|e| same(e, n));
        std::iter::once(self.account.as_str())
            .chain(self.others.iter().map(|a| a.name.as_str()))
            .any(|n| same(n, name) && !is_except(n))
    }

    /// A free default name for a new account on `site`.
    pub fn new_account_name(&self, site: &SiteUrl) -> String {
        default_account_name(site, |n| self.name_taken(n, None))
    }

    /// Start using the saved account `name`; the one in use joins `others`.
    /// False when there is no such saved account (or it is already in use).
    pub fn switch_to(&mut self, name: &str) -> bool {
        let Some(i) = self.others.iter().position(|a| a.name == name) else { return false };
        let next = self.others.remove(i);
        let prev = Account { name: std::mem::replace(&mut self.account, next.name), credentials: std::mem::replace(&mut self.credentials, next.credentials) };
        self.others.push(prev);
        true
    }

    /// Save a new account and start using it.
    pub fn add_and_use(&mut self, name: String, credentials: Credentials) {
        let prev = Account { name: std::mem::replace(&mut self.account, name), credentials: std::mem::replace(&mut self.credentials, credentials) };
        self.others.push(prev);
    }

    /// Replace the saved account `old_name` (in use or not) with `name` /
    /// `credentials`, keeping which one is in use.
    pub fn update_account(&mut self, old_name: &str, name: String, credentials: Credentials) {
        if self.account == old_name {
            self.account = name;
            self.credentials = credentials;
        } else if let Some(a) = self.others.iter_mut().find(|a| a.name == old_name) {
            *a = Account { name, credentials };
        }
    }

    /// Forget a saved account. The one in use can't be removed (switch
    /// first); its local state stays in the state file either way.
    pub fn remove_account(&mut self, name: &str) -> bool {
        let before = self.others.len();
        self.others.retain(|a| a.name != name);
        self.others.len() != before
    }
    pub fn jql(&self) -> &str {
        self.jql.as_deref().unwrap_or(DEFAULT_JQL)
    }
    pub fn year(&self, y: i32) -> YearSettings {
        self.years.get(&y).cloned().unwrap_or_default()
    }
    /// The day off recorded for `date`, if any.
    pub fn day_off(&self, date: NaiveDate) -> Option<&Holiday> {
        self.years.get(&date.year())?.holidays.iter().find(|h| h.date == date)
    }
    /// Record a day off on `date` (replacing the name if one is already
    /// there). `moved_from` is the date it used to be on: that entry is
    /// dropped, so editing a date moves the day off rather than copying it.
    pub fn set_day_off(&mut self, moved_from: Option<NaiveDate>, date: NaiveDate, name: String) {
        if let Some(old) = moved_from {
            self.remove_day_off(old);
        }
        let ys = self.years.entry(date.year()).or_default();
        ys.holidays.retain(|h| h.date != date);
        ys.holidays.push(Holiday { date, name });
        ys.holidays.sort_by_key(|h| h.date);
    }
    /// Forget the day off on `date`; a year left with no settings is dropped.
    pub fn remove_day_off(&mut self, date: NaiveDate) {
        let year = date.year();
        if let Some(ys) = self.years.get_mut(&year) {
            ys.holidays.retain(|h| h.date != date);
            if ys.is_empty() {
                self.years.remove(&year);
            }
        }
    }
    /// The calendar the UI and summaries run on.
    pub fn calendar(&self) -> WorkCalendar {
        let mut cal = WorkCalendar::simple(self.global.hours_per_day as u64 * 3600);
        cal.workdays = self.global.workdays;
        for (year, ys) in &self.years {
            if let Some(h) = ys.hours_per_day {
                cal.year_target.insert(*year, h as u64 * 3600);
            }
            for hol in &ys.holidays {
                cal.holidays.insert(hol.date, hol.name.clone());
            }
        }
        cal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::with_defaults(Credentials {
            site: SiteUrl::parse("https://acme.atlassian.net").unwrap(),
            deployment: crate::domain::Deployment::Cloud,
            username: "me@example.com".into(),
            api_token: "tok".into(),

            account_id: None,
        })
    }
    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn set_day_off_creates_the_year_and_keeps_dates_sorted_one_per_date() {
        let mut c = cfg();
        c.set_day_off(None, d(2026, 5, 2), "b".into());
        c.set_day_off(None, d(2026, 1, 2), "a".into());
        c.set_day_off(None, d(2026, 5, 2), "b2".into());
        let names: Vec<_> = c.year(2026).holidays.iter().map(|h| (h.date, h.name.clone())).collect();
        assert_eq!(names, vec![(d(2026, 1, 2), "a".to_string()), (d(2026, 5, 2), "b2".to_string())]);
    }

    #[test]
    fn set_day_off_with_moved_from_moves_across_years() {
        let mut c = cfg();
        c.set_day_off(None, d(2026, 12, 31), "x".into());
        c.set_day_off(Some(d(2026, 12, 31)), d(2027, 1, 1), "x".into());
        assert!(c.day_off(d(2026, 12, 31)).is_none());
        assert_eq!(c.day_off(d(2027, 1, 1)).map(|h| h.name.as_str()), Some("x"));
        assert!(!c.years.contains_key(&2026), "emptied year is dropped");
    }

    #[test]
    fn remove_day_off_keeps_a_year_that_still_has_settings() {
        let mut c = cfg();
        c.years.insert(2026, YearSettings { hours_per_day: Some(7), holidays: Vec::new() });
        c.set_day_off(None, d(2026, 3, 3), "x".into());
        c.remove_day_off(d(2026, 3, 3));
        assert_eq!(c.year(2026).hours_per_day, Some(7));
        assert!(c.year(2026).holidays.is_empty());
    }
}
