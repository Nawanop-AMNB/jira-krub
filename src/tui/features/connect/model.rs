use crate::application::Credentials;
use crate::domain::{Deployment, SiteUrl};
use crate::tui::widgets::TextInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Site,
    /// Cloud / Server toggle (not a text field: Enter or a click flips it).
    Kind,
    User,
    Token,
    TestBtn,
    SaveBtn,
    QuitBtn,
}

impl Focus {
    pub const ORDER: [Focus; 7] = [Focus::Site, Focus::Kind, Focus::User, Focus::Token, Focus::TestBtn, Focus::SaveBtn, Focus::QuitBtn];
    pub fn next(self) -> Self {
        let i = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        Self::ORDER[(i + 1) % Self::ORDER.len()]
    }
    pub fn prev(self) -> Self {
        let i = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        Self::ORDER[(i + Self::ORDER.len() - 1) % Self::ORDER.len()]
    }
    pub fn is_field(self) -> bool {
        matches!(self, Focus::Site | Focus::User | Focus::Token)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestState {
    Idle,
    Testing,
    Ok { display_name: String, creds: Credentials },
    Err(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub site: TextInput,
    pub deployment: Deployment,
    /// The user flipped `deployment` by hand: stop guessing it from the site.
    pub deployment_manual: bool,
    /// Cloud: email. Server / DC: username, empty for a personal access token.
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
    /// Opened from Settings → `Jira connection…`; Esc/Save return there.
    pub from_settings: bool,
    /// EDIT mode: the focused field is open for typing.
    pub editing: bool,
    /// Value to restore on Esc.
    pub backup: String,
}

impl Model {
    pub fn new(existing: Option<&Credentials>, banner: Option<String>) -> Self {
        let (site, deployment, user, kept) = match existing {
            Some(c) => (c.site.as_str().to_string(), c.deployment, c.username.clone(), Some(c.api_token.clone())),
            None => (String::new(), Deployment::Cloud, String::new(), None),
        };
        let focus = if existing.is_some() && banner.is_some() { Focus::Token } else { Focus::Site };
        Self {
            site: TextInput::with(site),
            deployment,
            // A saved config already says which it is.
            deployment_manual: existing.is_some(),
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
            editing: false,
            backup: String::new(),
        }
    }

    pub fn field_mut(&mut self) -> Option<&mut TextInput> {
        match self.focus {
            Focus::Site => Some(&mut self.site),
            Focus::User => Some(&mut self.user),
            Focus::Token => Some(&mut self.token),
            _ => None,
        }
    }

    /// Follow the site's host (`*.atlassian.net` = Cloud, else Server) until
    /// the user picks a kind by hand.
    pub fn guess_deployment(&mut self) {
        if self.deployment_manual {
            return;
        }
        if let Ok(site) = SiteUrl::parse(self.site.text()) {
            self.deployment = site.likely_deployment();
        }
    }

    pub fn toggle_deployment(&mut self) {
        self.deployment = self.deployment.toggled();
        self.deployment_manual = true;
        self.user_err = None;
        self.test = TestState::Idle;
    }

    /// Server / DC with the username left empty: the token is a PAT.
    pub fn uses_pat(&self) -> bool {
        self.deployment == Deployment::Server && self.user.text().trim().is_empty()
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
    Test,
    Save,
    Quit,
}
