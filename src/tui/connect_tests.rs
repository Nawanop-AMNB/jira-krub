//! Connect screen: one `Sign in ‹ … ›` choice — Jira Cloud (email + API
//! token), Server / DC personal access token, or Server / DC username +
//! password — follows the site until picked by hand, and the form shows only
//! the fields that choice needs.

use super::action::Action;
use super::app::{App, Screen};
use super::features::connect::{self, Focus, Login, Model, TestState};
use super::test_support::{drain_until_nonempty, harness, render, script_with_issues, settle};
use crate::domain::Deployment;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn act(app: &mut App, a: connect::Action) {
    app.dispatch(Action::Connect(a));
}

fn model(app: &App) -> &Model {
    match &app.screen {
        Screen::Connect(m) => m,
        _ => panic!("expected the connect screen"),
    }
}

/// A first-run connect screen (no saved credentials).
fn first_run(name: &str) -> super::test_support::Harness {
    let mut h = harness(name, script_with_issues(Vec::new()));
    h.app.screen = Screen::Connect(Model::new(None, None));
    h
}

/// Click a field, replace its text, then Enter (which opens the next field)
/// and Esc out of that one untouched.
fn set_field(app: &mut App, f: Focus, text: &str) {
    act(app, connect::Action::Focus(f));
    act(app, connect::Action::ClearField);
    if !text.is_empty() {
        act(app, connect::Action::Paste(text.into()));
    }
    act(app, connect::Action::Commit(1));
    act(app, connect::Action::Revert);
}

fn test_now(app: &mut App) {
    act(app, connect::Action::Test);
    for m in drain_until_nonempty(app) {
        app.on_msg(m);
    }
}

#[test]
fn the_sign_in_follows_the_site_until_picked_by_hand() {
    let mut h = first_run("connect-login-guess");
    assert_eq!(model(&h.app).login, Login::Cloud);
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    assert_eq!(model(&h.app).login, Login::ServerPat, "self-hosted defaults to a personal access token");
    set_field(&mut h.app, Focus::Site, "acme.atlassian.net");
    assert_eq!(model(&h.app).login, Login::Cloud, "still guessing: nothing was picked by hand");

    act(&mut h.app, connect::Action::Cycle(-1));
    assert_eq!(model(&h.app).login, Login::ServerPassword, "← wraps to the last choice");
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    assert_eq!(model(&h.app).login, Login::ServerPassword, "a hand-picked sign-in is kept");
}

#[test]
fn left_and_right_cycle_only_on_the_sign_in_row() {
    let mut h = first_run("connect-login-keys");
    act(&mut h.app, connect::Action::Focus(Focus::Site));
    act(&mut h.app, connect::Action::Revert);
    press(&mut h.app, KeyCode::Down);
    assert_eq!(model(&h.app).focus, Focus::Login);
    press(&mut h.app, KeyCode::Right);
    assert_eq!(model(&h.app).login, Login::ServerPat);
    press(&mut h.app, KeyCode::Right);
    assert_eq!(model(&h.app).login, Login::ServerPassword);
    press(&mut h.app, KeyCode::Enter);
    assert_eq!(model(&h.app).login, Login::Cloud, "Enter cycles too, wrapping");
    assert_eq!(model(&h.app).focus, Focus::Login, "cycling never moves focus");
}

#[test]
fn a_pat_hides_the_username_row_from_the_screen_and_the_focus_walk() {
    let mut h = first_run("connect-pat-hidden");
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    let screen = render(&mut h.app).join("\n");
    assert!(screen.contains("‹ Server / DC · Personal access token ›"), "{screen}");
    assert!(!screen.contains("Username"), "{screen}");

    act(&mut h.app, connect::Action::Focus(Focus::Site));
    act(&mut h.app, connect::Action::Commit(1));
    assert_eq!(model(&h.app).focus, Focus::Token, "the walk goes site → token");
    act(&mut h.app, connect::Action::Revert);
    act(&mut h.app, connect::Action::FocusPrev);
    assert_eq!(model(&h.app).focus, Focus::Login, "↑ from the token skips the hidden row");
}

#[test]
fn walking_the_fields_skips_the_sign_in_selector() {
    let mut h = first_run("connect-walk");
    act(&mut h.app, connect::Action::Focus(Focus::Site));
    act(&mut h.app, connect::Action::Commit(1));
    let m = model(&h.app);
    assert_eq!(m.focus, Focus::User);
    assert!(m.editing, "the walk keeps typing into the next text field");
}

#[test]
fn cloud_still_wants_an_email() {
    let mut h = first_run("connect-cloud-email");
    set_field(&mut h.app, Focus::Site, "acme.atlassian.net");
    set_field(&mut h.app, Focus::User, "jdoe");
    set_field(&mut h.app, Focus::Token, "tok");
    act(&mut h.app, connect::Action::Test);
    let m = model(&h.app);
    assert_eq!(m.user_err.as_deref(), Some("enter a valid email"));
    assert_eq!(m.focus, Focus::User);
    assert_eq!(m.test, TestState::Idle, "nothing was sent");
}

#[test]
fn username_and_password_needs_a_username() {
    let mut h = first_run("connect-server-pw-empty");
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    act(&mut h.app, connect::Action::Cycle(1));
    assert_eq!(model(&h.app).login, Login::ServerPassword);
    set_field(&mut h.app, Focus::Token, "secret");
    act(&mut h.app, connect::Action::Test);
    assert_eq!(model(&h.app).user_err.as_deref(), Some("username is required"));
}

#[test]
fn username_and_password_accepts_a_plain_username() {
    let mut h = first_run("connect-server-user");
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    act(&mut h.app, connect::Action::Cycle(1));
    set_field(&mut h.app, Focus::User, "jdoe");
    set_field(&mut h.app, Focus::Token, "secret");
    test_now(&mut h.app);
    match &model(&h.app).test {
        TestState::Ok { creds, .. } => {
            assert_eq!(creds.deployment, Deployment::Server);
            assert_eq!(creds.username, "jdoe");
            assert!(!creds.uses_bearer());
        }
        other => panic!("expected a passed test, got {other:?}"),
    }
}

#[test]
fn a_pat_ignores_a_username_typed_earlier_and_saves_without_one() {
    let mut h = first_run("connect-server-pat");
    set_field(&mut h.app, Focus::Site, "https://corp.com/jira/browse/OPS-1");
    act(&mut h.app, connect::Action::Cycle(1)); // username + password
    set_field(&mut h.app, Focus::User, "jdoe");
    act(&mut h.app, connect::Action::Cycle(-1)); // back to PAT
    set_field(&mut h.app, Focus::Token, "pat-123");

    test_now(&mut h.app);
    assert!(matches!(model(&h.app).test, TestState::Ok { .. }), "{:?}", model(&h.app).test);
    act(&mut h.app, connect::Action::Save);
    settle(&mut h.app);

    let creds = &h.app.config.as_ref().expect("saved").credentials;
    assert_eq!(creds.site.as_str(), "https://corp.com/jira", "the context path is kept, the pasted link is not");
    assert_eq!(creds.username, "", "the hidden username is not sent");
    assert!(creds.uses_bearer());
    let text = std::fs::read_to_string(h.app.deps.config_store.location()).unwrap();
    assert!(text.contains("deployment = \"server\""), "{text}");
}

#[test]
fn reopening_a_saved_pat_connection_shows_pat() {
    let creds = crate::application::Credentials {
        site: crate::domain::SiteUrl::parse("https://jira.corp.com").unwrap(),
        deployment: Deployment::Server,
        username: String::new(),
        api_token: "pat".into(),

        account_id: None,
    };
    let m = Model::new(Some(&creds), None);
    assert_eq!(m.login, Login::ServerPat);
    assert!(m.login_manual, "a saved choice is not re-guessed");
}

// ---- switching accounts keeps each one's own state ---------------------------

fn watchlist(app: &App) -> Vec<String> {
    app.ledger.watchlist().iter().map(|k| k.as_str().to_string()).collect()
}

/// Fill the connect form from scratch (Cloud) and save it.
fn connect_cloud(app: &mut App, site: &str, email: &str) {
    app.screen = Screen::Connect(Model::new(None, None));
    set_field(app, Focus::Site, site);
    set_field(app, Focus::User, email);
    set_field(app, Focus::Token, "tok");
    test_now(app);
    act(app, connect::Action::Save);
    settle(app);
}

#[test]
fn switching_account_swaps_the_watchlist_and_switching_back_restores_it() {
    let mut h = harness("switch-account", script_with_issues(Vec::new()));
    let first = h.app.profile.clone().expect("configured");
    h.app.ledger.watch(&crate::application::test_support::key("KAN-1"));
    h.app.save_ledger();

    connect_cloud(&mut h.app, "other.atlassian.net", "you@other.com");
    assert_ne!(h.app.profile.as_ref(), Some(&first));
    assert!(watchlist(&h.app).is_empty(), "the other account starts with its own, empty watchlist");
    h.app.ledger.watch(&crate::application::test_support::key("OPS-9"));
    h.app.save_ledger();

    connect_cloud(&mut h.app, "acme.atlassian.net", "me@example.com");
    assert_eq!(h.app.profile.as_ref(), Some(&first));
    assert_eq!(watchlist(&h.app), vec!["KAN-1"], "back to the first account: its watchlist is back");
}

#[test]
fn a_reply_from_the_old_account_never_lands_in_the_new_one() {
    let mut h = harness("switch-stale", script_with_issues(Vec::new()));
    {
        // The old account's next sync is slow and would bring KAN-5.
        let mut s = h.gateway.script();
        s.searches = [Ok(vec![crate::application::test_support::issue("KAN-5")]), Ok(Vec::new())].into();
        s.delay = std::time::Duration::from_millis(60);
    }
    h.app.start_sync();
    let mut cfg = h.app.config.clone().expect("configured");
    cfg.credentials.site = crate::domain::SiteUrl::parse("other.atlassian.net").unwrap();
    h.app.config = Some(cfg);
    assert!(h.app.switch_profile(), "a different site is a different account");

    std::thread::sleep(std::time::Duration::from_millis(600)); // the old sync finishes meanwhile
    let late = h.app.worker.drain();
    assert!(late.is_empty(), "the old account's replies go nowhere: {} arrived", late.len());
    assert!(h.app.remote.mine.is_empty());
    assert!(!h.app.remote.syncing, "the new account isn't left waiting on the old sync");
}

#[test]
fn a_pat_saved_without_an_account_id_keeps_its_data_once_it_gets_one() {
    const PAT_TOML: &str = "[connection]\nbase_url = \"https://jira.corp.com\"\ndeployment = \"server\"\napi_token = \"pat\"\n";
    let mut h = super::test_support::harness_with_config("pat-upgrade", script_with_issues(Vec::new()), PAT_TOML);
    assert_eq!(h.app.profile.as_deref(), Some("https://jira.corp.com#pat"));
    h.app.ledger.watch(&crate::application::test_support::key("OPS-7"));
    h.app.save_ledger();

    // Re-save the same PAT connection: the test now records the account id.
    h.app.screen = Screen::Connect(Model::new(h.app.config.as_ref().map(|c| &c.credentials), None));
    test_now(&mut h.app);
    act(&mut h.app, connect::Action::Save);
    settle(&mut h.app);
    assert_eq!(h.app.profile.as_deref(), Some("https://jira.corp.com#id:acc-1"));
    assert_eq!(watchlist(&h.app), vec!["OPS-7"], "same account, same watchlist");
}
