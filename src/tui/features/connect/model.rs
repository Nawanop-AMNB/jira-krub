use crate::application::{Config, Credentials};
use crate::domain::{Deployment, SiteUrl};
use crate::tui::widgets::TextInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The account's name (empty = keep it / derive one from the site).
    Name,
    Site,
    /// The `Sign in ‹ … ›` selector (not a text field: ←/→, Enter or a
    /// click on an arrow cycles it).
    Login,
    User,
    Token,
    TestBtn,
    SaveBtn,
    QuitBtn,
}

impl Focus {
    pub const ORDER: [Focus; 8] = [Focus::Name, Focus::Site, Focus::Login, Focus::User, Focus::Token, Focus::TestBtn, Focus::SaveBtn, Focus::QuitBtn];
    fn step(self, delta: i32) -> Self {
        let n = Self::ORDER.len() as i32;
        let i = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0) as i32;
        Self::ORDER[(i + delta).rem_euclid(n) as usize]
    }
    pub fn is_field(self) -> bool {
        matches!(self, Focus::Name | Focus::Site | Focus::User | Focus::Token)
    }
}

/// How to sign in: the product and the credential in one choice, so the form
/// only ever shows the fields that choice needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Login {
    /// Jira Cloud: email + API token.
    Cloud,
    /// Server / Data Center: personal access token alone (Bearer).
    ServerPat,
    /// Server / Data Center: username + password (Basic).
    ServerPassword,
}

impl Login {
    pub const ALL: [Login; 3] = [Login::Cloud, Login::ServerPat, Login::ServerPassword];

    pub fn deployment(self) -> Deployment {
        match self {
            Login::Cloud => Deployment::Cloud,
            Login::ServerPat | Login::ServerPassword => Deployment::Server,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Login::Cloud => "Jira Cloud · API token",
            Login::ServerPat => "Server / DC · Personal access token",
            Login::ServerPassword => "Server / DC · Username + password",
        }
    }

    /// Next / previous choice, wrapping.
    pub fn cycled(self, delta: i32) -> Self {
        let n = Self::ALL.len() as i32;
        let i = Self::ALL.iter().position(|l| *l == self).unwrap_or(0) as i32;
        Self::ALL[(i + delta).rem_euclid(n) as usize]
    }

    /// What a saved connection was made with.
    pub fn of(c: &Credentials) -> Self {
        match c.deployment {
            Deployment::Cloud => Login::Cloud,
            Deployment::Server if c.uses_bearer() => Login::ServerPat,
            Deployment::Server => Login::ServerPassword,
        }
    }

    /// Whether the form shows the email / username row at all.
    pub fn needs_user(self) -> bool {
        self != Login::ServerPat
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestState {
    Idle,
    Testing,
    /// `account_id` is who `/myself` said: saved with the connection.
    Ok { display_name: String, account_id: String, creds: Credentials },
    Err(String),
}

/// What `Save` does with the tested connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The account in use: first setup, a rejected token, or editing it.
    Current,
    /// A new saved account, used from now on.
    Add,
    /// The saved account with this name (in use or not), keeping which one
    /// is in use.
    Edit(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub target: Target,
    pub name: TextInput,
    pub name_err: Option<String>,
    pub site: TextInput,
    pub login: Login,
    /// The user picked `login` by hand: stop guessing it from the site.
    pub login_manual: bool,
    /// Cloud: email. Server / DC with a password: username. Hidden (and
    /// ignored, but kept for switching back) for a personal access token.
    pub user: TextInput,
    pub token: TextInput,
    /// True when editing an existing config: token field shows •••• until retyped.
    pub token_kept: bool,
    pub kept_token: Option<String>,
    pub focus: Focus,
    pub test: TestState,
    pub site_err: Option<String>,
    pub user_err: Option<String>,
    pub token_err: Option<String>,
    pub banner: Option<String>,
    pub save_after_test: bool,
    pub had_config: bool,
    /// Opened from Settings; Esc/Save return there (via Accounts when
    /// `from_accounts`).
    pub from_settings: bool,
    /// Opened from the Accounts screen (add / edit); Esc/Save return there.
    pub from_accounts: bool,
    /// EDIT mode: the focused field is open for typing.
    pub editing: bool,
    /// Value to restore on Esc.
    pub backup: String,
}

impl Model {
    pub fn new(existing: Option<&Credentials>, banner: Option<String>) -> Self {
        let (site, login, user, kept) = match existing {
            Some(c) => (c.site.as_str().to_string(), Login::of(c), c.username.clone(), Some(c.api_token.clone())),
            None => (String::new(), Login::Cloud, String::new(), None),
        };
        let focus = if existing.is_some() && banner.is_some() { Focus::Token } else { Focus::Site };
        Self {
            target: Target::Current,
            name: TextInput::default(),
            name_err: None,
            site: TextInput::with(site),
            login,
            // A saved config already says which it is.
            login_manual: existing.is_some(),
            user: TextInput::with(user),
            token: TextInput::default(),
            token_kept: kept.is_some() && banner.is_none(),
            kept_token: kept,
            focus,
            test: TestState::Idle,
            site_err: None,
            user_err: None,
            token_err: None,
            banner,
            save_after_test: false,
            had_config: existing.is_some(),
            from_settings: false,
            from_accounts: false,
            editing: false,
            backup: String::new(),
        }
    }

    /// The account in use (or first setup when there is no config yet).
    pub fn current(config: Option<&Config>, banner: Option<String>) -> Self {
        let mut m = Self::new(config.map(|c| &c.credentials), banner);
        if let Some(c) = config {
            m.name = TextInput::with(c.account.clone());
        }
        m
    }

    /// A blank form for a new saved account.
    pub fn adding() -> Self {
        Self { target: Target::Add, ..Self::new(None, None) }
    }

    /// A saved account's form, its token kept until retyped.
    pub fn editing(name: &str, creds: &Credentials) -> Self {
        Self { target: Target::Edit(name.to_string()), name: TextInput::with(name.to_string()), ..Self::new(Some(creds), None) }
    }

    pub fn field_mut(&mut self) -> Option<&mut TextInput> {
        match self.focus {
            Focus::Name => Some(&mut self.name),
            Focus::Site => Some(&mut self.site),
            Focus::User => Some(&mut self.user),
            Focus::Token => Some(&mut self.token),
            _ => None,
        }
    }

    /// Follow the site's host until the user picks a sign-in by hand:
    /// `*.atlassian.net` = Cloud, anything else = Server / DC with a PAT.
    pub fn guess_login(&mut self) {
        if self.login_manual {
            return;
        }
        if let Ok(site) = SiteUrl::parse(self.site.text()) {
            self.login = match site.likely_deployment() {
                Deployment::Cloud => Login::Cloud,
                Deployment::Server => Login::ServerPat,
            };
        }
    }

    pub fn cycle_login(&mut self, delta: i32) {
        self.login = self.login.cycled(delta);
        self.login_manual = true;
        self.user_err = None;
        self.token_err = None;
        self.test = TestState::Idle;
    }

    /// Focus order with the hidden username row left out.
    pub fn step_focus(&self, from: Focus, delta: i32) -> Focus {
        let mut f = from.step(delta);
        if f == Focus::User && !self.login.needs_user() {
            f = f.step(delta);
        }
        f
    }

    /// Effective token: typed, or the kept one.
    pub fn token_value(&self) -> String {
        if !self.token.is_empty() {
            self.token.text().to_string()
        } else if self.token_kept {
            self.kept_token.clone().unwrap_or_default()
        } else {
            String::new()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    FocusNext,
    FocusPrev,
    Focus(Focus),
    Char(char),
    Paste(String),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    ClearField,
    /// Enter in NAV: open the focused field, or activate the focused button.
    Activate,
    /// Commit the open field and move focus by delta (walk: +1 opens the next field).
    Commit(i32),
    /// Esc in EDIT: restore the field, back to NAV.
    Revert,
    /// Move the `Sign in` choice by delta (←/→ on that row, or its arrows).
    Cycle(i32),
    Test,
    Save,
    Quit,
}
