use super::model::{Action, Focus as F, Login, Model, Target, TestState};
use crate::application::use_cases::test_connection::{self, Outcome};
use crate::application::{Config, Credentials};
use crate::domain::{Deployment, SiteUrl};
use crate::tui::action::Action as Global;
use crate::tui::app::{App, Screen};
use crate::tui::msg::Msg;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn keys(m: &Model, key: &KeyEvent) -> Option<Global> {
    use Action::*;
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let a = if m.editing {
        match key.code {
            KeyCode::Esc => Revert,
            KeyCode::Enter => Commit(1),
            KeyCode::Down => Commit(1),
            KeyCode::Up => Commit(-1),
            KeyCode::Char('u') if ctrl => ClearField,
            KeyCode::Backspace => Backspace,
            KeyCode::Delete => Delete,
            KeyCode::Left => Left,
            KeyCode::Right => Right,
            KeyCode::Home => Home,
            KeyCode::End => End,
            KeyCode::Char(c) if !ctrl => Char(c),
            _ => return None,
        }
    } else {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => Quit,
            // On the sign-in row ←/→ change the choice instead of moving.
            KeyCode::Right if m.focus == F::Login => Cycle(1),
            KeyCode::Left if m.focus == F::Login => Cycle(-1),
            KeyCode::Down | KeyCode::Right => FocusNext,
            KeyCode::Up | KeyCode::Left => FocusPrev,
            KeyCode::Enter => Activate,
            _ => return None,
        }
    };
    Some(Global::Connect(a))
}

/// Open the focused field for typing (no-op on buttons).
fn open_field(m: &mut Model) {
    if !m.focus.is_field() {
        return;
    }
    m.backup = match m.focus {
        F::Name => m.name.text().to_string(),
        F::Site => m.site.text().to_string(),
        F::User => m.user.text().to_string(),
        _ => m.token.text().to_string(),
    };
    m.editing = true;
    if let Some(f) = m.field_mut() {
        f.end();
    }
}

fn model(app: &mut App) -> Option<&mut Model> {
    match &mut app.screen {
        Screen::Connect(m) => Some(m),
        _ => None,
    }
}

fn validate(m: &mut Model) -> Option<Credentials> {
    m.site_err = None;
    m.user_err = None;
    m.token_err = None;
    let site = match SiteUrl::parse(m.site.text()) {
        Ok(s) => Some(s),
        Err(e) => {
            m.site_err = Some(e.to_string());
            None
        }
    };
    let login = m.login;
    let deployment = login.deployment();
    // Cloud signs in with the account email; Server / DC with any login name
    // (often not an email at all), or none at all for a personal access token.
    let username = if login.needs_user() { m.user.text().trim().to_string() } else { String::new() };
    let user_err = match login {
        Login::Cloud => {
            let parts: Vec<&str> = username.split('@').collect();
            let ok = parts.len() == 2 && !parts[0].is_empty() && parts[1].contains('.') && !parts[1].starts_with('.');
            (!ok).then_some("enter a valid email")
        }
        Login::ServerPassword if username.is_empty() => Some("username is required"),
        Login::ServerPassword if username.chars().any(char::is_whitespace) => Some("no spaces in a username"),
        Login::ServerPassword | Login::ServerPat => None,
    };
    m.user_err = user_err.map(String::from);
    let user_ok = user_err.is_none();
    let token = m.token_value();
    if token.trim().is_empty() {
        m.token_err = Some(
            match login {
                Login::Cloud => "API token is required",
                Login::ServerPat => "personal access token is required",
                Login::ServerPassword => "password is required",
            }
            .into(),
        );
    }
    match (site, user_ok, m.token_err.is_none()) {
        (Some(site), true, true) => Some(Credentials { site, deployment, username, api_token: token, account_id: None }),
        _ => {
            m.focus = if m.site_err.is_some() {
                F::Site
            } else if m.user_err.is_some() {
                F::User
            } else {
                F::Token
            };
            None
        }
    }
}

fn start_test(app: &mut App) {
    let Some(m) = model(app) else { return };
    let Some(creds) = validate(m) else {
        m.save_after_test = false;
        return;
    };
    m.test = TestState::Testing;
    let factory = app.deps.gateway_factory.clone();
    app.worker.spawn(move || {
        let outcome = match factory(&creds) {
            Ok(g) => test_connection::run(g.as_ref()),
            Err(e) => Outcome::Other(e.to_string()),
        };
        Msg::ConnectionTested { creds, outcome }
    });
}

fn save(app: &mut App) {
    // A push in flight belongs to the current account's ledger.
    if app.push.is_some() {
        app.set_error("a push is still running — save the connection when it finishes");
        return;
    }
    let Some(m) = model(app) else { return };
    let tested = match &m.test {
        TestState::Ok { creds, account_id, .. } => Some((creds.clone(), account_id.clone())),
        _ => None,
    };
    // Only save what was tested.
    let current = validate(m);
    let creds = match (tested, current) {
        (Some((t, account_id)), Some(c)) if t == c => Credentials { account_id: Some(account_id), ..c },
        _ => {
            m.save_after_test = true;
            start_test(app);
            return;
        }
    };
    let Some(config) = next_config(app, creds) else { return };
    let name = config.account.clone();
    let (from_accounts, from_settings) = model(app).map(|m| (m.from_accounts, m.from_settings)).unwrap_or_default();
    let switched = match app.apply_config(config) {
        Ok(s) => s,
        Err(e) => return app.set_error(e),
    };
    if from_accounts {
        app.go_accounts(from_settings);
    } else if from_settings {
        app.go_settings();
    } else {
        app.set_main_tab(app.main_tab);
    }
    let who = app.config.as_ref().map(|c| c.credentials.who()).unwrap_or_default();
    app.set_status(if switched {
        format!("using \"{name}\" ({who}) — its own staged entries and watchlist")
    } else {
        format!("saved to {}", app.deps.config_store.location())
    });
}

/// The config `Save` writes for this form's target, or `None` (with the
/// name field marked) when the account name is already taken.
fn next_config(app: &mut App, creds: Credentials) -> Option<Config> {
    let current = app.config.clone();
    let m = model(app)?;
    m.name_err = None;
    let typed = m.name.text().trim().to_string();
    let original = match (&m.target, &current) {
        (Target::Edit(n), _) => Some(n.clone()),
        (Target::Current, Some(c)) => Some(c.account.clone()),
        _ => None,
    };
    let name = match (&current, typed.is_empty()) {
        (_, false) => typed,
        (Some(c), true) => original.clone().unwrap_or_else(|| c.new_account_name(&creds.site)),
        (None, true) => crate::application::config::default_account_name(&creds.site, |_| false),
    };
    if current.as_ref().is_some_and(|c| c.name_taken(&name, original.as_deref())) {
        m.name_err = Some(format!("\"{name}\" is taken"));
        m.focus = F::Name;
        return None;
    }
    Some(match (current, &m.target) {
        (None, _) => Config { account: name, ..Config::with_defaults(creds) },
        (Some(mut c), Target::Add) => {
            c.add_and_use(name, creds);
            c
        }
        (Some(mut c), _) => {
            let old = original.unwrap_or_else(|| c.account.clone());
            c.update_account(&old, name, creds);
            c
        }
    })
}

pub fn on_tested(app: &mut App, creds: Credentials, outcome: Outcome) {
    let Some(m) = model(app) else { return };
    let save_after = m.save_after_test;
    m.save_after_test = false;
    match outcome {
        Outcome::Ok(me) => {
            m.test = TestState::Ok { display_name: me.display_name, account_id: me.account_id, creds };
            m.banner = None;
            if save_after {
                save(app);
            }
        }
        Outcome::Unauthorized => {
            let hint = match creds.deployment {
                Deployment::Cloud => "check email and API token",
                Deployment::Server if creds.uses_bearer() => "personal access token rejected or expired",
                Deployment::Server => "check username and password",
            };
            m.test = TestState::Err(format!("401 unauthorized — {hint}"));
            m.token_err = Some("rejected".into());
            m.focus = F::Token;
        }
        Outcome::NotJira => {
            let (msg, err, focus) = match creds.deployment {
                // A self-hosted Jira has no REST v3: the likeliest fix is the kind.
                Deployment::Cloud if creds.site.likely_deployment() == Deployment::Server => {
                    ("404 — no Jira Cloud API here; self-hosted? pick Server / DC in Sign in", "not Jira Cloud", F::Login)
                }
                Deployment::Cloud => ("404 — site reachable but not a Jira Cloud API, check URL", "not a Jira Cloud API", F::Site),
                Deployment::Server => ("404 — no Jira REST API here; check the URL (and context path, e.g. /jira)", "no Jira REST API", F::Site),
            };
            m.test = TestState::Err(msg.into());
            m.site_err = Some(err.into());
            m.focus = focus;
        }
        Outcome::Network(e) => {
            m.test = TestState::Err(format!("site not found / network: {e}"));
            m.site_err = Some("unreachable".into());
            m.focus = F::Site;
        }
        Outcome::Other(e) => m.test = TestState::Err(e),
    }
}

pub fn update(app: &mut App, action: Action) {
    apply(app, action);
    // Typing the site keeps the Cloud / Server guess in step with it.
    if let Some(m) = model(app) {
        m.guess_login();
    }
}

fn apply(app: &mut App, action: Action) {
    use Action::*;
    match action {
        Quit => {
            // From Accounts / Settings → back there. From main (401) → main. First run → exit.
            let (from_accounts, from_settings) = model(app).map(|m| (m.from_accounts, m.from_settings)).unwrap_or_default();
            if from_accounts {
                app.go_accounts(from_settings);
            } else if from_settings {
                app.go_settings();
            } else if app.gateway.is_some() {
                app.set_main_tab(app.main_tab);
            } else {
                app.quit = true;
            }
        }
        Test => start_test(app),
        Save => save(app),
        Activate => {
            let focus = model(app).map(|m| m.focus);
            match focus {
                Some(F::Login) => {
                    if let Some(m) = model(app) {
                        m.cycle_login(1);
                    }
                }
                Some(F::SaveBtn) => save(app),
                Some(F::QuitBtn) => update(app, Quit),
                Some(F::TestBtn) => start_test(app),
                Some(_) => {
                    if let Some(m) = model(app) {
                        open_field(m);
                    }
                }
                None => {}
            }
        }
        Commit(delta) => {
            let Some(m) = model(app) else { return };
            m.editing = false;
            let step = if delta < 0 { -1 } else { 1 };
            m.focus = m.step_focus(m.focus, step);
            // The sign-in selector isn't typed into: walk past it.
            if m.focus == F::Login {
                m.focus = m.step_focus(m.focus, step);
            }
            // walking forward through the fields keeps typing; buttons stop the walk
            if delta > 0 && m.focus.is_field() {
                open_field(m);
            }
        }
        Revert => {
            let Some(m) = model(app) else { return };
            let backup = m.backup.clone();
            let was_kept = m.kept_token.is_some() && m.focus == F::Token && backup.is_empty();
            if let Some(f) = m.field_mut() {
                f.set(backup);
            }
            if was_kept {
                m.token_kept = true;
            }
            m.editing = false;
        }
        other => {
            let Some(m) = model(app) else { return };
            match other {
                FocusNext => m.focus = m.step_focus(m.focus, 1),
                FocusPrev => m.focus = m.step_focus(m.focus, -1),
                Cycle(delta) => {
                    m.editing = false;
                    m.focus = F::Login;
                    m.cycle_login(delta);
                }
                // click = focus and open (click is Enter)
                Focus(f) => {
                    m.editing = false;
                    m.focus = f;
                    open_field(m);
                }
                ClearField => {
                    if m.focus == self::F::Token {
                        m.token_kept = false;
                    }
                    if let Some(f) = m.field_mut() {
                        f.clear();
                    }
                }
                Char(c) => {
                    if m.focus == self::F::Token {
                        m.token_kept = false;
                    }
                    if let Some(f) = m.field_mut() {
                        f.insert(c);
                    }
                    m.test = TestState::Idle;
                }
                Paste(s) => {
                    if !m.editing {
                        open_field(m);
                    }
                    if m.focus == self::F::Token {
                        m.token_kept = false;
                    }
                    if let Some(f) = m.field_mut() {
                        f.insert_str(s.trim());
                    }
                    m.test = TestState::Idle;
                }
                Backspace => {
                    if m.focus == self::F::Token && m.token_kept {
                        m.token_kept = false;
                    } else if let Some(f) = m.field_mut() {
                        f.backspace();
                    }
                    m.test = TestState::Idle;
                }
                Delete => {
                    if let Some(f) = m.field_mut() {
                        f.delete();
                    }
                }
                Left => {
                    if let Some(f) = m.field_mut() {
                        f.left();
                    }
                }
                Right => {
                    if let Some(f) = m.field_mut() {
                        f.right();
                    }
                }
                Home => {
                    if let Some(f) = m.field_mut() {
                        f.home();
                    }
                }
                End => {
                    if let Some(f) = m.field_mut() {
                        f.end();
                    }
                }
                Quit | Test | Save | Activate | Commit(_) | Revert => {}
            }
        }
    }
}
