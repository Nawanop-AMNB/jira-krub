//! Accounts screen: several saved Jira connections, switched without
//! retyping tokens, each with its own staged entries and watchlist.

use super::action::Action;
use super::app::{App, Screen};
use super::features::{accounts, connect};
use super::test_support::{drain_until_nonempty, harness, render, script_with_issues, settle};
use crate::application::test_support::key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn acc(app: &mut App, a: accounts::Action) {
    app.dispatch(Action::Accounts(a));
}

fn con(app: &mut App, a: connect::Action) {
    app.dispatch(Action::Connect(a));
}

fn set_field(app: &mut App, f: connect::Focus, text: &str) {
    con(app, connect::Action::Focus(f));
    con(app, connect::Action::ClearField);
    if !text.is_empty() {
        con(app, connect::Action::Paste(text.into()));
    }
    con(app, connect::Action::Commit(1));
    con(app, connect::Action::Revert);
}

fn test_and_save(app: &mut App) {
    con(app, connect::Action::Test);
    for m in drain_until_nonempty(app) {
        app.on_msg(m);
    }
    con(app, connect::Action::Save);
    settle(app);
}

/// From the Accounts screen: `a`, fill the form, test, save.
fn add_account(app: &mut App, name: &str, site: &str, email: &str) {
    acc(app, accounts::Action::Add);
    assert!(matches!(&app.screen, Screen::Connect(m) if m.target == connect::Target::Add));
    set_field(app, connect::Focus::Name, name);
    set_field(app, connect::Focus::Site, site);
    set_field(app, connect::Focus::User, email);
    set_field(app, connect::Focus::Token, "tok-2");
    test_and_save(app);
}

fn names(app: &App) -> Vec<String> {
    app.config.as_ref().unwrap().accounts().into_iter().map(|a| a.name).collect()
}

fn in_use(app: &App) -> String {
    app.config.as_ref().unwrap().account.clone()
}

fn watchlist(app: &App) -> Vec<String> {
    app.ledger.watchlist().iter().map(|k| k.as_str().to_string()).collect()
}

fn select(app: &mut App, name: &str) {
    let i = names(app).iter().position(|n| n == name).expect("listed");
    acc(app, accounts::Action::Select(i));
}

fn config_text(app: &App) -> String {
    std::fs::read_to_string(app.deps.config_store.location()).unwrap()
}

#[test]
fn shift_a_opens_accounts_on_the_one_in_use() {
    let mut h = harness("acct-open", script_with_issues(Vec::new()));
    press(&mut h.app, KeyCode::Char('A'));
    match &h.app.screen {
        Screen::Accounts(m) => assert_eq!(m.selected, 0),
        _ => panic!("expected the accounts screen"),
    }
    assert_eq!(names(&h.app), vec!["acme"], "an older config's account is named after its site");
    let screen = render(&mut h.app).join("\n");
    assert!(screen.contains("● acme"), "{screen}");
    assert!(screen.contains("acme.atlassian.net · me@example.com"), "{screen}");
}

#[test]
fn adding_an_account_uses_it_with_its_own_watchlist_and_switching_back_needs_no_token() {
    let mut h = harness("acct-add-switch", script_with_issues(Vec::new()));
    h.app.ledger.watch(&key("KAN-1"));
    h.app.save_ledger();
    h.app.dispatch(Action::OpenAccounts);

    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    assert!(matches!(h.app.screen, Screen::Accounts(_)), "saving returns to the list");
    assert_eq!(in_use(&h.app), "corp");
    assert_eq!(names(&h.app), vec!["acme", "corp"]);
    assert!(watchlist(&h.app).is_empty(), "the new account starts with its own watchlist");
    let text = config_text(&h.app);
    assert!(text.contains("name = \"corp\"") && text.contains("[accounts.acme]"), "{text}");
    assert!(text.contains("api_token = \"test-token\""), "acme's token is kept for switching back: {text}");
    h.app.ledger.watch(&key("OPS-2"));
    h.app.save_ledger();

    // Back to acme: Enter on its row, no form, no token.
    select(&mut h.app, "acme");
    press(&mut h.app, KeyCode::Enter);
    settle(&mut h.app);
    assert_eq!(in_use(&h.app), "acme");
    assert_eq!(watchlist(&h.app), vec!["KAN-1"]);
    assert_eq!(h.app.config.as_ref().unwrap().credentials.api_token, "test-token");
    assert!(!matches!(h.app.screen, Screen::Accounts(_)), "switching goes back to work");

    // …and to corp again.
    h.app.dispatch(Action::OpenAccounts);
    select(&mut h.app, "corp");
    acc(&mut h.app, accounts::Action::Switch);
    settle(&mut h.app);
    assert_eq!(watchlist(&h.app), vec!["OPS-2"]);
}

#[test]
fn the_main_screen_says_which_account_once_there_are_several() {
    let mut h = harness("acct-header", script_with_issues(Vec::new()));
    let before = render(&mut h.app).join("\n");
    assert!(!before.contains("A accounts"), "nothing to switch to yet");
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    acc(&mut h.app, accounts::Action::Back);
    let after = render(&mut h.app).join("\n");
    assert!(after.contains("· corp"), "{after}");
    assert!(after.contains("A accounts"), "{after}");
}

#[test]
fn a_taken_name_is_refused_and_nothing_is_saved() {
    let mut h = harness("acct-dup", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "ACME", "https://corp.atlassian.net", "me@corp.com");
    match &h.app.screen {
        Screen::Connect(m) => assert_eq!(m.name_err.as_deref(), Some("\"ACME\" is taken")),
        _ => panic!("the form stays open"),
    }
    assert_eq!(names(&h.app), vec!["acme"]);
}

#[test]
fn an_empty_name_is_taken_from_the_site() {
    let mut h = harness("acct-default-name", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "", "https://jira.corp.com", "");
    assert_eq!(in_use(&h.app), "corp");
}

#[test]
fn editing_a_saved_account_renames_it_without_switching() {
    let mut h = harness("acct-edit", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    select(&mut h.app, "acme");
    acc(&mut h.app, accounts::Action::Edit);
    set_field(&mut h.app, connect::Focus::Name, "old-acme");
    test_and_save(&mut h.app);
    assert_eq!(names(&h.app), vec!["corp", "old-acme"]);
    assert_eq!(in_use(&h.app), "corp", "editing another account doesn't switch to it");
}

#[test]
fn the_account_in_use_cannot_be_deleted_another_one_can_after_confirming() {
    let mut h = harness("acct-delete", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");

    select(&mut h.app, "corp");
    acc(&mut h.app, accounts::Action::Delete);
    assert!(h.app.overlay.is_none(), "no confirm for the account in use");
    assert_eq!(names(&h.app).len(), 2);

    select(&mut h.app, "acme");
    press(&mut h.app, KeyCode::Char('d'));
    assert!(h.app.overlay.is_some(), "asks first");
    press(&mut h.app, KeyCode::Char('y'));
    assert_eq!(names(&h.app), vec!["corp"]);
    assert!(!config_text(&h.app).contains("[accounts.acme]"));
}

#[test]
fn switching_is_refused_while_a_push_runs() {
    let mut h = harness("acct-push", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    h.app.push = Some(super::app::PushProgress { total: 1, done: 0 });
    select(&mut h.app, "acme");
    acc(&mut h.app, accounts::Action::Switch);
    assert_eq!(in_use(&h.app), "corp");
}

// ---- the buttons take the cursor too ------------------------------------------

fn focused_button(app: &App) -> Option<accounts::Button> {
    match &app.screen {
        Screen::Accounts(m) => m.button,
        _ => None,
    }
}

#[test]
fn down_past_the_last_row_walks_onto_the_buttons_and_arrows_move_between_them() {
    let mut h = harness("acct-buttons-walk", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    select(&mut h.app, "acme");

    press(&mut h.app, KeyCode::Down); // acme → corp
    assert_eq!(focused_button(&h.app), None);
    press(&mut h.app, KeyCode::Down); // past the last row
    assert_eq!(focused_button(&h.app), Some(accounts::Button::Use));
    press(&mut h.app, KeyCode::Right);
    press(&mut h.app, KeyCode::Right);
    assert_eq!(focused_button(&h.app), Some(accounts::Button::Edit));
    press(&mut h.app, KeyCode::Right);
    press(&mut h.app, KeyCode::Right);
    assert_eq!(focused_button(&h.app), Some(accounts::Button::Delete), "stops at the last button");
    press(&mut h.app, KeyCode::Left);
    assert_eq!(focused_button(&h.app), Some(accounts::Button::Edit));
    press(&mut h.app, KeyCode::Up);
    assert_eq!(focused_button(&h.app), None, "↑ returns to the list, on the same row");
    assert!(matches!(&h.app.screen, Screen::Accounts(m) if m.selected == 1));

    let screen = render(&mut h.app).join("\n");
    assert!(screen.contains("[ + Add ]"), "{screen}");
}

#[test]
fn enter_presses_the_focused_button_on_the_selected_account() {
    let mut h = harness("acct-buttons-enter", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");

    // Edit on acme, reached by arrows only.
    select(&mut h.app, "acme");
    press(&mut h.app, KeyCode::Right); // list → [ Use ]
    press(&mut h.app, KeyCode::Right); // [ + Add ]
    press(&mut h.app, KeyCode::Right); // [ Edit ]
    press(&mut h.app, KeyCode::Enter);
    assert!(matches!(&h.app.screen, Screen::Connect(m) if m.target == connect::Target::Edit("acme".into())));
    con(&mut h.app, connect::Action::Quit);

    // [ + Add ] opens a blank form.
    acc(&mut h.app, accounts::Action::Right);
    acc(&mut h.app, accounts::Action::Right);
    press(&mut h.app, KeyCode::Enter);
    assert!(matches!(&h.app.screen, Screen::Connect(m) if m.target == connect::Target::Add));
    con(&mut h.app, connect::Action::Quit);

    // [ Use ] switches to the selected account.
    select(&mut h.app, "acme");
    acc(&mut h.app, accounts::Action::Right);
    press(&mut h.app, KeyCode::Enter);
    settle(&mut h.app);
    assert_eq!(in_use(&h.app), "acme");
}

#[test]
fn enter_on_the_delete_button_asks_first() {
    let mut h = harness("acct-buttons-delete", script_with_issues(Vec::new()));
    h.app.dispatch(Action::OpenAccounts);
    add_account(&mut h.app, "corp", "https://corp.atlassian.net", "me@corp.com");
    select(&mut h.app, "acme");
    for _ in 0..4 {
        press(&mut h.app, KeyCode::Right);
    }
    assert_eq!(focused_button(&h.app), Some(accounts::Button::Delete));
    press(&mut h.app, KeyCode::Enter);
    assert!(h.app.overlay.is_some(), "the confirm, not an instant delete");
    press(&mut h.app, KeyCode::Char('n'));
    assert_eq!(names(&h.app).len(), 2);
}
