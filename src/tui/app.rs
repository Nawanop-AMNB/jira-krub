use super::action::{Action, PushScope};
use super::deps::Deps;
use super::features::{accounts, connect, day, day_off, entry_form, push, settings, tasks, week};
use super::hit::HitRegistry;
use super::msg::{Msg, SyncError};
use crate::application::ports::{GatewayErrorKind, Window};
use crate::application::use_cases::sync::{self, SyncInput, SyncProgress};
use crate::application::{Config, JiraGateway};
use crate::domain::{Issue, IssueKey, Ledger, RemoteWorklog, StartTime, Week, WorkCalendar};
use crate::infrastructure::Worker;
use anyhow::Result;
use chrono::{Days, Local, NaiveDate};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;
use std::sync::Arc;
use std::time::{Duration, Instant};

const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// Second Ctrl+C must arrive within this to quit.
const CTRL_C_WINDOW: Duration = Duration::from_secs(2);

/// What we last heard from Jira.
#[derive(Default)]
pub struct RemoteCache {
    pub account_id: Option<String>,
    pub display_name: String,
    pub mine: Vec<Issue>,
    pub watched: Vec<Issue>,
    pub history: Vec<Issue>,
    pub worklogs: Vec<RemoteWorklog>,
    /// Days the cached worklogs are complete for.
    pub window: Option<Window>,
    pub syncing: bool,
    pub offline: bool,
}

impl RemoteCache {
    /// Also finds a sub-task nested in `mine[..].subtasks` or
    /// `watched[..].subtasks` — an unassigned sub-task of an assigned or
    /// watched card never gets a row of its own here, but a staged entry on
    /// it still needs its title and parent (R2/R4).
    pub fn issue(&self, key: &IssueKey) -> Option<&Issue> {
        self.watched
            .iter()
            .chain(self.mine.iter())
            .chain(self.history.iter())
            .find(|i| &i.key == key)
            .or_else(|| self.mine.iter().chain(self.watched.iter()).flat_map(|i| i.subtasks.iter()).find(|s| &s.key == key))
    }
    /// Remember a freshly fetched issue (from search or sync) for display.
    pub fn upsert_watched(&mut self, issue: &Issue) {
        match self.watched.iter_mut().find(|i| i.key == issue.key) {
            Some(slot) => *slot = issue.clone(),
            None => self.watched.push(issue.clone()),
        }
    }
}

pub enum Screen {
    Connect(connect::Model),
    Accounts(accounts::Model),
    Settings(settings::Model),
    Week(week::Model),
    Tasks(tasks::Model),
    Day(day::Model),
}

/// The two tabs of the main screen (R17). Remembered across Settings and
/// Connect so those screens return to the tab they were opened from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Worklog,
    Tasks,
}

pub enum Overlay {
    Form(Box<entry_form::Model>),
    DayOff(day_off::Model),
    Confirm(Confirm),
}

pub struct Confirm {
    pub text: String,
    pub yes: Action,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Error,
    Busy,
}

pub struct Status {
    pub text: String,
    pub kind: StatusKind,
}

pub struct PushProgress {
    pub total: usize,
    pub done: usize,
}

pub struct App {
    pub deps: Deps,
    pub gateway: Option<Arc<dyn JiraGateway>>,
    pub config: Option<Config>,
    /// The ledger of `profile` only: staged entries and the watchlist are
    /// per connection (site + account).
    pub ledger: Ledger,
    /// `Credentials::profile_key` of the connection `ledger` belongs to;
    /// `None` before any connection is configured (nothing is saved then).
    pub profile: Option<String>,
    pub remote: RemoteCache,
    pub screen: Screen,
    pub main_tab: MainTab,
    pub overlay: Option<Overlay>,
    pub status: Option<Status>,
    pub worker: Worker<Msg>,
    pub hits: HitRegistry,
    pub quit: bool,
    pub today: NaiveDate,
    pub push: Option<PushProgress>,
    pub search_req: u64,
    last_click: Option<(Instant, Position)>,
    drag: Option<(IssueKey, Position)>,
    ctrl_c_at: Option<Instant>,
}

impl App {
    pub fn new(deps: Deps) -> Result<Self> {
        let today = Local::now().date_naive();
        let config = deps.config_store.load().unwrap_or(None);
        let profile = config.as_ref().map(|c| c.credentials.profile_key());
        let (ledger, ledger_err) = match profile.as_deref().map(|p| deps.state_store.load(p)) {
            None => (Ledger::default(), None),
            Some(Ok(l)) => (l, None),
            Some(Err(e)) => (Ledger::default(), Some(e.to_string())),
        };
        let gateway = config.as_ref().and_then(|c| (deps.gateway_factory)(&c.credentials).ok());
        let screen = if gateway.is_some() {
            Screen::Tasks(tasks::Model::new())
        } else {
            Screen::Connect(connect::Model::current(config.as_ref(), None))
        };
        let mut app = Self {
            deps,
            gateway,
            config,
            ledger,
            profile,
            remote: RemoteCache::default(),
            screen,
            main_tab: MainTab::Tasks,
            overlay: None,
            status: None,
            worker: Worker::default(),
            hits: HitRegistry::default(),
            quit: false,
            today,
            push: None,
            search_req: 0,
            last_click: None,
            drag: None,
            ctrl_c_at: None,
        };
        if let Some(e) = ledger_err {
            app.set_error(format!("state file unreadable, starting empty: {e}"));
        }
        if app.gateway.is_some() {
            app.start_sync();
        }
        Ok(app)
    }

    // ---- per-frame ----------------------------------------------------

    pub fn begin_tick(&mut self) {
        self.today = Local::now().date_naive();
    }

    pub fn tick(&mut self) {
        day::tick(self);
    }

    // ---- config helpers -----------------------------------------------

    pub fn default_start(&self) -> StartTime {
        self.config.as_ref().map(|c| c.global.default_start).unwrap_or(StartTime::NINE)
    }
    pub fn quick_stage_seconds(&self) -> u64 {
        self.config.as_ref().map(|c| c.global.quick_stage_seconds).unwrap_or(3600)
    }
    pub fn auto_watch(&self) -> bool {
        self.config.as_ref().map(|c| c.global.auto_watch).unwrap_or(true)
    }
    pub fn lookback_weeks(&self) -> u32 {
        self.config.as_ref().map(|c| c.global.lookback_weeks).unwrap_or(3)
    }
    /// Workdays, holidays and targets from config (defaults when not set up).
    pub fn calendar(&self) -> WorkCalendar {
        self.config.as_ref().map(|c| c.calendar()).unwrap_or_default()
    }

    // ---- status -------------------------------------------------------

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.status = Some(Status { text: text.into(), kind: StatusKind::Info });
    }
    pub fn set_error(&mut self, text: impl Into<String>) {
        self.status = Some(Status { text: text.into(), kind: StatusKind::Error });
    }
    pub fn set_busy(&mut self, text: impl Into<String>) {
        self.status = Some(Status { text: text.into(), kind: StatusKind::Busy });
    }

    // ---- persistence --------------------------------------------------

    pub fn save_ledger(&mut self) {
        let Some(profile) = self.profile.clone() else { return };
        if let Err(e) = self.deps.state_store.save(&profile, &self.ledger) {
            self.set_error(format!("could not save state: {e}"));
        }
    }

    /// Save `config` and start using it: write it, reconnect when the
    /// account in use (or its credentials) changed, swap to that account's
    /// own ledger, and sync. Returns whether this switched away from another
    /// account (not on first setup, not for edits that keep the account).
    pub fn apply_config(&mut self, config: Config) -> Result<bool, String> {
        self.deps.config_store.save(&config).map_err(|e| format!("could not save config: {e}"))?;
        let reconnect = self.gateway.is_none() || self.config.as_ref().map(|c| &c.credentials) != Some(&config.credentials);
        if reconnect {
            self.gateway = Some((self.deps.gateway_factory)(&config.credentials).map_err(|e| format!("gateway: {e}"))?);
        }
        let had_profile = self.profile.is_some();
        self.config = Some(config);
        let switched = self.switch_profile() && had_profile;
        if reconnect {
            self.start_sync();
        }
        Ok(switched)
    }

    /// Point the app at the connection in `self.config`. When that is a
    /// different site or account, the current ledger is saved under the old
    /// one, the new one's ledger is loaded, everything fetched for the old
    /// account is dropped, and so is every reply still in flight for it (a
    /// fresh worker channel: the old threads' sends go nowhere). Returns
    /// whether the account changed.
    pub fn switch_profile(&mut self) -> bool {
        let next = self.config.as_ref().map(|c| c.credentials.profile_key());
        if next == self.profile {
            return false;
        }
        // A PAT connection saved before account ids were recorded ("…#pat")
        // getting its id is the same account, not a switch: keep its data.
        if let (Some(old), Some(new)) = (&self.profile, &next)
            && let Some(site) = old.strip_suffix("#pat")
            && new.strip_prefix(site).is_some_and(|rest| rest.starts_with("#id:"))
        {
            self.profile = next;
            self.save_ledger();
            return false;
        }
        self.save_ledger();
        self.profile = next;
        let loaded = self.profile.as_deref().map(|p| self.deps.state_store.load(p));
        self.ledger = match loaded {
            None => Ledger::default(),
            Some(Ok(l)) => l,
            Some(Err(e)) => {
                self.set_error(format!("state unreadable for this account, starting empty: {e}"));
                Ledger::default()
            }
        };
        self.remote = RemoteCache::default();
        self.worker = Worker::default();
        self.push = None;
        self.search_req += 1;
        true
    }

    // ---- navigation ---------------------------------------------------

    pub fn go_connect(&mut self, banner: Option<String>) {
        self.overlay = None;
        self.screen = Screen::Connect(connect::Model::current(self.config.as_ref(), banner));
    }
    /// The saved accounts, on the one in use. Without any config yet there
    /// is nothing to list: the Connect screen instead.
    pub fn go_accounts(&mut self, from_settings: bool) {
        self.overlay = None;
        let Some(cfg) = &self.config else { return self.go_connect(None) };
        let selected = cfg.accounts().iter().position(|a| a.name == cfg.account).unwrap_or(0);
        self.screen = Screen::Accounts(accounts::Model::new(selected, from_settings));
    }
    pub fn go_settings(&mut self) {
        self.overlay = None;
        match &self.config {
            Some(cfg) => {
                let year = chrono::Datelike::year(&self.visible_week().monday());
                self.screen = Screen::Settings(settings::Model::from_config(cfg, year));
            }
            None => self.go_connect(None),
        }
    }
    pub fn go_week(&mut self, week: Week, selected: NaiveDate) {
        self.overlay = None;
        self.main_tab = MainTab::Worklog;
        let mut m = week::Model::new(self.today);
        m.week = week;
        m.select_date(selected);
        self.screen = Screen::Week(m);
    }
    pub fn go_tasks(&mut self) {
        self.overlay = None;
        self.main_tab = MainTab::Tasks;
        self.screen = Screen::Tasks(tasks::Model::new());
    }
    /// Open one of the two main-screen tabs, rebuilding its model.
    pub fn set_main_tab(&mut self, tab: MainTab) {
        match tab {
            MainTab::Tasks => self.go_tasks(),
            MainTab::Worklog => self.go_week(Week::containing(self.today), self.today),
        }
    }
    pub fn go_day(&mut self, date: NaiveDate) {
        self.overlay = None;
        self.screen = Screen::Day(day::Model::new(date));
    }
    pub fn open_form(&mut self, model: entry_form::Model) {
        self.overlay = Some(Overlay::Form(Box::new(model)));
    }
    pub fn open_day_off(&mut self, model: day_off::Model) {
        self.overlay = Some(Overlay::DayOff(model));
    }
    pub fn confirm(&mut self, text: impl Into<String>, yes: Action) {
        self.overlay = Some(Overlay::Confirm(Confirm { text: text.into(), yes }));
    }
    pub fn close_overlay(&mut self) {
        self.overlay = None;
    }

    /// Issues the user can pick from without a network call.
    pub fn local_issues(&self) -> Vec<Issue> {
        let mut out: Vec<Issue> = Vec::new();
        for key in self.ledger.watchlist() {
            out.push(self.remote.issue(key).cloned().unwrap_or_else(|| Issue::new(key.clone(), "", "")));
        }
        for i in self.remote.mine.iter().chain(self.remote.history.iter()) {
            if !out.iter().any(|o| o.key == i.key) {
                out.push(i.clone());
            }
        }
        out
    }

    // ---- sync -----------------------------------------------------------

    /// The week the user is looking at (main or day view).
    pub fn visible_week(&self) -> Week {
        match &self.screen {
            Screen::Week(m) => m.week,
            Screen::Day(m) => Week::containing(m.date),
            Screen::Connect(_) | Screen::Accounts(_) | Screen::Settings(_) | Screen::Tasks(_) => Week::containing(self.today),
        }
    }

    /// Worklog window worth fetching: the visible week, this week, and three
    /// weeks of history before the earlier of the two.
    fn wanted_window(&self) -> Window {
        let visible = self.visible_week();
        let current = Week::containing(self.today);
        let from = visible.monday().min(current.monday()) - Days::new(7 * self.lookback_weeks() as u64);
        let to = visible.sunday().max(current.sunday());
        Window { from, to }
    }

    /// What a sync actually fetches: the wanted window padded so that a few
    /// weeks of browsing don't each trigger a round trip.
    fn fetch_window(&self) -> Window {
        let w = self.wanted_window();
        Window { from: w.from - Days::new(35), to: w.to + Days::new(7) }
    }

    /// Re-sync when the user navigates outside what was fetched.
    pub fn ensure_window(&mut self) {
        let wanted = self.wanted_window();
        let covered = self.remote.window.is_some_and(|w| w.covers(&wanted));
        if !covered && !self.remote.syncing {
            self.start_sync();
        }
    }

    pub fn start_sync(&mut self) {
        let Some(gateway) = self.gateway.clone() else { return };
        let Some(jql) = self.config.as_ref().map(|c| c.jql().to_string()) else { return };
        if self.remote.syncing {
            return;
        }
        self.remote.syncing = true;
        self.set_busy("syncing…");
        let window = self.fetch_window();
        let pushed = self.ledger.pushed_issues_between(window.from, window.to);
        let input = SyncInput { jql, watchlist: self.ledger.watchlist().to_vec(), window, pushed };
        self.worker.spawn_streaming(move |tx| {
            let mut progress = |p: SyncProgress| {
                let SyncProgress::Mine { account_id, display_name, mine } = p;
                let _ = tx.send(Msg::SyncMine { account_id, display_name, mine });
            };
            let result = sync::run_with(gateway.as_ref(), &input, &mut progress);
            let _ = tx.send(Msg::Synced(result.map_err(|e| SyncError {
                kind: crate::application::ports::classify(&e),
                message: e.to_string(),
            })));
        });
    }

    // ---- messages from workers ----------------------------------------

    pub fn on_msg(&mut self, msg: Msg) {
        match msg {
            Msg::ConnectionTested { creds, outcome } => connect::on_tested(self, creds, outcome),
            Msg::SyncMine { account_id, display_name, mine } => {
                self.remote.account_id = Some(account_id);
                self.remote.display_name = display_name;
                self.remote.mine = mine;
            }
            Msg::Synced(Ok(out)) => {
                self.remote.syncing = false;
                self.remote.offline = false;
                self.remote.account_id = Some(out.account_id);
                self.remote.display_name = out.display_name;
                let covered: Vec<IssueKey> =
                    out.mine.iter().chain(out.watched.iter()).chain(out.history.iter()).map(|i| i.key.clone()).chain(out.verified.iter().cloned()).collect();
                self.ledger.reconcile(&out.worklogs, &covered);
                self.remote.mine = out.mine;
                self.remote.watched = out.watched;
                self.remote.history = out.history;
                self.remote.worklogs = out.worklogs;
                self.remote.window = Some(out.window);
                self.save_ledger();
                // user may have navigated further while we were fetching
                self.ensure_window();
                self.set_status(format!(
                    "synced · {} issues · {} worklogs",
                    self.remote.mine.len() + self.remote.watched.len() + self.remote.history.len(),
                    self.remote.worklogs.len()
                ));
            }
            Msg::Synced(Err(e)) => {
                self.remote.syncing = false;
                match e.kind {
                    GatewayErrorKind::Unauthorized => self.go_connect(Some("✗ 401 token rejected — create a new one and paste below".into())),
                    GatewayErrorKind::Network => {
                        self.remote.offline = true;
                        self.set_error(format!("offline: {}", e.message));
                    }
                    _ => self.set_error(format!("sync failed: {}", e.message)),
                }
            }
            Msg::SearchDone { req_id, query, result } => day::on_search_done(self, req_id, query, result),
            Msg::PushProgress { id, result } => push::on_progress(self, id, result),
            Msg::PushDone { ok, failed } => push::on_done(self, ok, failed),
        }
    }

    // ---- input ----------------------------------------------------------

    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press && key.kind != KeyEventKind::Repeat {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            // Two Ctrl+C within 2 s quit without any confirm; one just warns.
            let now = Instant::now();
            if self.ctrl_c_at.is_some_and(|t| now.duration_since(t) < CTRL_C_WINDOW) {
                self.dispatch(Action::ForceQuit);
            } else {
                self.ctrl_c_at = Some(now);
                let n = self.ledger.staged_count();
                self.set_error(if n > 0 { format!("{n} staged not pushed — press Ctrl+C again to quit anyway") } else { "press Ctrl+C again to quit".into() });
            }
            return;
        }
        self.ctrl_c_at = None;
        let action = match &self.overlay {
            Some(Overlay::Confirm(_)) => match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => Some(Action::ConfirmYes),
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => Some(Action::ConfirmNo),
                _ => None,
            },
            Some(Overlay::Form(m)) => entry_form::keys(m, &key),
            Some(Overlay::DayOff(_)) => day_off::keys(&key),
            None => match &self.screen {
                Screen::Connect(m) => connect::keys(m, &key),
                Screen::Accounts(m) => accounts::keys(m, &key),
                Screen::Settings(m) => settings::keys(m, &key),
                Screen::Week(m) => week::keys(m, &key),
                Screen::Tasks(m) => tasks::keys(m, &key),
                Screen::Day(m) => day::keys(m, &key),
            },
        };
        if let Some(a) = action {
            self.dispatch(a);
        }
    }

    pub fn on_paste(&mut self, text: String) {
        let action = match &self.overlay {
            Some(Overlay::Form(_)) => Some(Action::Form(entry_form::Action::Paste(text))),
            Some(Overlay::DayOff(_)) => Some(Action::DayOff(day_off::Action::Paste(text))),
            Some(Overlay::Confirm(_)) => None,
            None => match &self.screen {
                Screen::Connect(_) => Some(Action::Connect(connect::Action::Paste(text))),
                Screen::Settings(_) => Some(Action::Settings(settings::Action::Paste(text))),
                Screen::Day(_) => Some(Action::Day(day::Action::Paste(text))),
                Screen::Week(_) | Screen::Tasks(_) | Screen::Accounts(_) => None,
            },
        };
        if let Some(a) = action {
            self.dispatch(a);
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position { x: m.column, y: m.row };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let now = Instant::now();
                let is_double = matches!(self.last_click, Some((t, p)) if now.duration_since(t) < DOUBLE_CLICK && p == pos);
                self.last_click = Some((now, pos));
                let Some(area) = self.hits.at(pos) else { return };
                self.drag = area.drag.clone().map(|k| (k, pos));
                let action = if is_double && area.double.is_some() {
                    area.double.clone()
                } else if let Some(f) = &area.click_at {
                    Some(f(pos.x.saturating_sub(area.rect.x)))
                } else {
                    area.click.clone()
                };
                if let Some(a) = action {
                    self.dispatch(a);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if let Some((key, from)) = self.drag.take()
                    && from != pos && self.hits.find(pos, |a| a.drop_target).is_some() {
                        self.dispatch(Action::Day(day::Action::StageKey(key)));
                    }
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let up = matches!(m.kind, MouseEventKind::ScrollUp);
                let action = self
                    .hits
                    .find(pos, |a| if up { a.scroll_up.is_some() } else { a.scroll_down.is_some() })
                    .and_then(|a| if up { a.scroll_up.clone() } else { a.scroll_down.clone() });
                if let Some(a) = action {
                    self.dispatch(a);
                }
            }
            _ => {}
        }
    }

    // ---- dispatch -------------------------------------------------------

    pub fn dispatch(&mut self, action: Action) {
        match action {
            Action::Nop => {}
            Action::ForceQuit => self.quit = true,
            Action::Quit => {
                let n = self.ledger.staged_count();
                if n > 0 {
                    self.confirm(format!("{n} staged entr{} not pushed, quit? [y/n]", if n == 1 { "y" } else { "ies" }), Action::ForceQuit);
                } else {
                    self.quit = true;
                }
            }
            Action::Refresh => self.start_sync(),
            Action::OpenSettings => self.go_settings(),
            Action::OpenAccounts => self.go_accounts(false),
            Action::SwitchMainTab => {
                let next = match self.main_tab {
                    MainTab::Worklog => MainTab::Tasks,
                    MainTab::Tasks => MainTab::Worklog,
                };
                self.set_main_tab(next);
            }
            Action::SetMainTab(t) => self.set_main_tab(t),
            Action::ConfirmYes => {
                if let Some(Overlay::Confirm(c)) = self.overlay.take() {
                    self.dispatch(c.yes);
                }
            }
            Action::ConfirmNo => {
                if matches!(self.overlay, Some(Overlay::Confirm(_))) {
                    self.overlay = None;
                }
            }
            Action::PushRequest(scope) => push::request(self, scope),
            Action::PushConfirmed(scope) => push::confirmed(self, scope),
            Action::Connect(a) => connect::update(self, a),
            Action::Accounts(a) => accounts::update(self, a),
            Action::Settings(a) => settings::update(self, a),
            Action::Week(a) => week::update(self, a),
            Action::Tasks(a) => tasks::update(self, a),
            Action::Day(a) => day::update(self, a),
            Action::Form(a) => entry_form::update(self, a),
            Action::DayOff(a) => day_off::update(self, a),
        }
    }

    pub fn push_scope_label(&self, scope: PushScope) -> String {
        match scope {
            PushScope::Day(d) => d.format("%a %d %b").to_string(),
            PushScope::Week(w) => format!("week {} → {}", w.monday().format("%d %b"), w.sunday().format("%d %b")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::test_support::{issue, key};
    use crate::domain::ParentRef;

    /// R2/R4: a sub-task that is only reachable through its parent's
    /// `subtasks` field (never assigned to me, so it has no row of its own)
    /// must still be found by key, parent and all.
    #[test]
    fn remote_issue_finds_nested_subtask() {
        let mut parent = issue("KAN-6");
        let mut child = issue("KAN-7");
        child.parent = Some(ParentRef { key: key("KAN-6"), summary: parent.summary.clone() });
        parent.subtasks = vec![child];

        let remote = RemoteCache { mine: vec![parent], ..Default::default() };

        let found = remote.issue(&key("KAN-7")).expect("nested sub-task is found");
        assert_eq!(found.key, key("KAN-7"));
        assert_eq!(found.parent.as_ref().map(|p| &p.key), Some(&key("KAN-6")));
    }

    /// R2 phase 1c: the watchlist nests a watched card's own open sub-tasks
    /// too, so a staged entry on one must be found the same way as a mine one.
    #[test]
    fn remote_issue_finds_subtask_of_watched_card() {
        let mut parent = issue("OPS-7");
        let mut child = issue("OPS-8");
        child.parent = Some(ParentRef { key: key("OPS-7"), summary: parent.summary.clone() });
        parent.subtasks = vec![child];

        let remote = RemoteCache { watched: vec![parent], ..Default::default() };

        let found = remote.issue(&key("OPS-8")).expect("nested sub-task is found");
        assert_eq!(found.key, key("OPS-8"));
        assert_eq!(found.parent.as_ref().map(|p| &p.key), Some(&key("OPS-7")));
    }
}
