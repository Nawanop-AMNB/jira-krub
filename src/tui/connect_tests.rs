//! Connect screen: Jira Cloud vs self-hosted Server / Data Center. The kind
//! follows the site until picked by hand; Server takes any username, or none
//! at all for a personal access token.

use super::action::Action;
use super::app::{App, Screen};
use super::features::connect::{self, Focus, Model, TestState};
use super::test_support::{drain_until_nonempty, harness, render, script_with_issues, settle};
use crate::domain::Deployment;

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
fn a_self_hosted_site_switches_the_form_to_server() {
    let mut h = first_run("connect-kind-guess");
    assert_eq!(model(&h.app).deployment, Deployment::Cloud);
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
    assert_eq!(model(&h.app).deployment, Deployment::Server);
    set_field(&mut h.app, Focus::Site, "acme.atlassian.net");
    assert_eq!(model(&h.app).deployment, Deployment::Cloud, "still guessing: nothing was picked by hand");
}

#[test]
fn picking_the_kind_by_hand_stops_the_guess() {
    let mut h = first_run("connect-kind-manual");
    act(&mut h.app, connect::Action::Focus(Focus::Kind));
    assert_eq!(model(&h.app).deployment, Deployment::Server, "a click flips it");
    set_field(&mut h.app, Focus::Site, "acme.atlassian.net");
    assert_eq!(model(&h.app).deployment, Deployment::Server, "a hand-picked kind is kept");
    act(&mut h.app, connect::Action::Focus(Focus::Kind));
    assert_eq!(model(&h.app).deployment, Deployment::Cloud);
}

#[test]
fn walking_the_fields_skips_the_kind_toggle() {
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
fn server_accepts_a_plain_username() {
    let mut h = first_run("connect-server-user");
    set_field(&mut h.app, Focus::Site, "https://jira.corp.com");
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
fn server_with_no_username_is_a_pat_and_saves_without_one() {
    let mut h = first_run("connect-server-pat");
    set_field(&mut h.app, Focus::Site, "https://corp.com/jira/browse/OPS-1");
    set_field(&mut h.app, Focus::User, "");
    set_field(&mut h.app, Focus::Token, "pat-123");
    assert!(model(&h.app).uses_pat());
    let screen = render(&mut h.app).join("\n");
    assert!(screen.contains("Username"), "{screen}");
    assert!(screen.contains("PAT  "), "{screen}");
    assert!(screen.contains("Server / Data Center"), "{screen}");

    test_now(&mut h.app);
    assert!(matches!(model(&h.app).test, TestState::Ok { .. }), "{:?}", model(&h.app).test);
    act(&mut h.app, connect::Action::Save);
    settle(&mut h.app);

    let creds = &h.app.config.as_ref().expect("saved").credentials;
    assert_eq!(creds.site.as_str(), "https://corp.com/jira", "the context path is kept, the pasted link is not");
    assert!(creds.uses_bearer());
    let text = std::fs::read_to_string(h.app.deps.config_store.location()).unwrap();
    assert!(text.contains("deployment = \"server\""), "{text}");
}

