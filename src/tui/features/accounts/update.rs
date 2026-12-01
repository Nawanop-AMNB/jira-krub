use super::model::{Action, Button, Model};
use crate::tui::action::Action as Global;
use crate::tui::app::{App, Screen};
use crate::tui::features::connect;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn keys(_m: &Model, key: &KeyEvent) -> Option<Global> {
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return None;
    }
    let a = match key.code {
        KeyCode::Up | KeyCode::Char('k') => Action::Up,
        KeyCode::Down | KeyCode::Char('j') => Action::Down,
        KeyCode::Left | KeyCode::Char('h') => Action::Left,
        KeyCode::Right | KeyCode::Char('l') => Action::Right,
        KeyCode::Enter => Action::Activate,
        KeyCode::Char('a') => Action::Add,
        KeyCode::Char('e') => Action::Edit,
        KeyCode::Char('d') | KeyCode::Delete => Action::Delete,
        KeyCode::Esc | KeyCode::Char('q') => Action::Back,
        _ => return None,
    };
    Some(Global::Accounts(a))
}

fn model(app: &mut App) -> Option<&mut Model> {
    match &mut app.screen {
        Screen::Accounts(m) => Some(m),
        _ => None,
    }
}

/// The name of the selected row, if any.
fn selected_name(app: &App) -> Option<String> {
    let Screen::Accounts(m) = &app.screen else { return None };
    let cfg = app.config.as_ref()?;
    cfg.accounts().get(m.selected).map(|a| a.name.clone())
}

pub fn update(app: &mut App, action: Action) {
    let count = app.config.as_ref().map(|c| c.accounts().len()).unwrap_or(0);
    match action {
        // ↑ from the buttons returns to the list; ↓ past the last row
        // walks onto the buttons.
        Action::Up => {
            if let Some(m) = model(app) {
                if m.button.is_some() {
                    m.button = None;
                } else {
                    m.selected = m.selected.saturating_sub(1);
                }
            }
        }
        Action::Down => {
            if let Some(m) = model(app) {
                if m.button.is_none() && m.selected + 1 >= count {
                    m.button = Some(Button::Use);
                } else if m.button.is_none() {
                    m.selected += 1;
                }
            }
        }
        Action::Left | Action::Right => {
            if let Some(m) = model(app) {
                let step: i32 = if action == Action::Left { -1 } else { 1 };
                m.button = Some(match m.button {
                    // From the list, → lands on the first button.
                    None => Button::Use,
                    Some(b) => {
                        let i = Button::ALL.iter().position(|x| *x == b).unwrap_or(0) as i32;
                        Button::ALL[(i + step).clamp(0, Button::ALL.len() as i32 - 1) as usize]
                    }
                });
            }
        }
        Action::Activate => {
            let next = model(app).and_then(|m| m.button).map(Button::action).unwrap_or(Action::Switch);
            update(app, next);
        }
        Action::Select(i) => {
            if let Some(m) = model(app)
                && i < count
            {
                m.selected = i;
                m.button = None;
            }
        }
        Action::Switch => switch(app),
        Action::Add => {
            let from_settings = model(app).is_some_and(|m| m.from_settings);
            let mut c = connect::Model::adding();
            c.from_accounts = true;
            c.from_settings = from_settings;
            app.screen = Screen::Connect(c);
        }
        Action::Edit => {
            let Some(name) = selected_name(app) else { return };
            let Some(acct) = app.config.as_ref().and_then(|c| c.accounts().into_iter().find(|a| a.name == name)) else { return };
            let from_settings = model(app).is_some_and(|m| m.from_settings);
            let mut c = connect::Model::editing(&acct.name, &acct.credentials);
            c.from_accounts = true;
            c.from_settings = from_settings;
            app.screen = Screen::Connect(c);
        }
        Action::Delete => {
            let Some(name) = selected_name(app) else { return };
            if app.config.as_ref().is_some_and(|c| c.account == name) {
                app.set_error("that account is in use — switch to another one first");
                return;
            }
            app.confirm(format!("delete account \"{name}\"? its staged entries stay on disk [y/n]"), Global::Accounts(Action::DeleteConfirmed(name)));
        }
        Action::DeleteConfirmed(name) => {
            let Some(mut cfg) = app.config.clone() else { return };
            if !cfg.remove_account(&name) {
                return;
            }
            if let Err(e) = app.deps.config_store.save(&cfg) {
                app.set_error(format!("could not save config: {e}"));
                return;
            }
            let left = cfg.accounts().len();
            app.config = Some(cfg);
            if let Some(m) = model(app) {
                m.selected = m.selected.min(left.saturating_sub(1));
            }
            app.set_status(format!("deleted account \"{name}\""));
        }
        Action::Back => leave(app),
    }
}

/// Back to where the screen was opened from.
pub fn leave(app: &mut App) {
    if model(app).is_some_and(|m| m.from_settings) {
        app.go_settings();
    } else {
        app.set_main_tab(app.main_tab);
    }
}

fn switch(app: &mut App) {
    let Some(name) = selected_name(app) else { return };
    let Some(mut cfg) = app.config.clone() else { return };
    if cfg.account == name {
        app.set_status(format!("already using \"{name}\""));
        leave(app);
        return;
    }
    // A push in flight belongs to the current account's ledger.
    if app.push.is_some() {
        app.set_error("a push is still running — switch accounts when it finishes");
        return;
    }
    if !cfg.switch_to(&name) {
        return;
    }
    let who = cfg.credentials.who();
    match app.apply_config(cfg) {
        Ok(_) => {
            leave(app);
            app.set_status(format!("using \"{name}\" ({who}) — its own staged entries and watchlist"));
        }
        Err(e) => app.set_error(e),
    }
}
