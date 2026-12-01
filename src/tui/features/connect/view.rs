use super::model::{Action, Focus, Login, Model, Target, TestState};
use crate::tui::action::Action as Global;
use crate::tui::app::App;
use crate::tui::hit::{HitArea, HitRegistry};
use crate::tui::theme;
use crate::tui::view::{Hint, button, centered};
use crate::tui::widgets::TextInput;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

const TOKEN_URL: &str = "id.atlassian.com/manage-profile/security/api-tokens";

pub fn view(frame: &mut Frame, app: &App, m: &Model, body: Rect, hits: &mut HitRegistry) -> Vec<Hint> {
    let area = centered(74.min(body.width), 17.min(body.height), body);
    let title = match &m.target {
        Target::Add => " jira-krub · add account ".to_string(),
        Target::Edit(n) => format!(" jira-krub · edit account · {n} "),
        Target::Current => " jira-krub · connect ".to_string(),
    };
    let block = Block::bordered().title(title).border_style(theme::accent());
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut y = inner.y;
    if let Some(b) = &m.banner {
        frame.render_widget(Paragraph::new(Span::styled(format!("  {b}"), theme::bad())), Rect { x: inner.x, y, width: inner.width, height: 1 });
        y += 1;
    } else {
        y += 1;
    }

    let ed = m.editing;
    // What an empty name becomes: the current name, or one from the site.
    let name_placeholder = match (&m.target, app.config.as_ref(), crate::domain::SiteUrl::parse(m.site.text())) {
        (Target::Edit(n), _, _) => format!("{n} (unchanged)"),
        (Target::Current, Some(c), _) => format!("{} (unchanged)", c.account),
        (_, Some(c), Ok(site)) => format!("{} (from site)", c.new_account_name(&site)),
        (_, None, Ok(site)) => format!("{} (from site)", crate::application::config::default_account_name(&site, |_| false)),
        (_, _, Err(_)) => "named after the site".to_string(),
    };
    y = field(frame, hits, inner, y, "Account", &m.name, (m.focus == Focus::Name, ed), Focus::Name, false, &name_placeholder, m.name_err.as_deref());
    y = field(frame, hits, inner, y, "Jira site", &m.site, (m.focus == Focus::Site, ed), Focus::Site, false, "https://company.atlassian.net", m.site_err.as_deref());
    hint_line(frame, inner, y, "e.g. company.atlassian.net · jira.corp.com · corp.com/jira");
    y += 1;
    y = login_row(frame, hits, inner, y, m);
    // Only the fields the chosen sign-in needs; a PAT has no username row,
    // and its slot stays blank so the box doesn't jump when cycling.
    let (user_label, user_placeholder, token_label, token_placeholder, token_hint) = match m.login {
        Login::Cloud => ("Email", "you@company.com", "API token", "paste token", TOKEN_URL),
        Login::ServerPat => ("", "", "Token", "paste personal access token", "Jira → Profile → Personal Access Tokens → Create token"),
        Login::ServerPassword => ("Username", "your Jira login, e.g. jdoe", "Password", "password", "the one you sign in to Jira with"),
    };
    if m.login.needs_user() {
        y = field(frame, hits, inner, y, user_label, &m.user, (m.focus == Focus::User, ed), Focus::User, false, user_placeholder, m.user_err.as_deref());
    }
    let token_placeholder = if m.token_kept { "•••••••••••••••• (kept, type to replace)" } else { token_placeholder };
    y = field(frame, hits, inner, y, token_label, &m.token, (m.focus == Focus::Token, ed), Focus::Token, true, token_placeholder, m.token_err.as_deref());
    hint_line(frame, inner, y, token_hint);
    y += if m.login.needs_user() { 2 } else { 3 };

    let (text, style) = match &m.test {
        TestState::Idle => (String::from("  not tested yet"), theme::dim()),
        TestState::Testing => (String::from("  ⟳ testing…"), theme::warn()),
        TestState::Ok { display_name, .. } => (format!("  ✓ signed in as {display_name}"), theme::good()),
        TestState::Err(e) => (format!("  ✗ {e}"), theme::bad()),
    };
    frame.render_widget(Paragraph::new(Span::styled(text, style)), Rect { x: inner.x, y, width: inner.width, height: 1 });
    y += 2;

    let mut x = inner.x + 14;
    x += button(frame, x, y, "Test connection", m.focus == Focus::TestBtn, Global::Connect(Action::Test), hits) + 3;
    x += button(frame, x, y, "Save & start", m.focus == Focus::SaveBtn, Global::Connect(Action::Save), hits) + 3;
    let quit_label = if app.gateway.is_some() { "Back" } else { "Quit" };
    button(frame, x, y, quit_label, m.focus == Focus::QuitBtn, Global::Connect(Action::Quit), hits);
    y += 2;
    if y < inner.y + inner.height {
        hint_line(frame, inner, y, &format!("saved to {} (mode 600)", app.deps.config_store.location()));
    }

    if m.editing {
        return vec![
            Hint::new("Enter", "next field", Global::Connect(Action::Commit(1))),
            Hint::new("Esc", "revert", Global::Connect(Action::Revert)),
        ];
    }
    if m.focus == Focus::Login {
        return vec![
            Hint::new("←→", "sign-in method", Global::Connect(Action::Cycle(1))),
            Hint::new("↑↓", "field", Global::Connect(Action::FocusNext)),
            Hint::new("Esc", if app.gateway.is_some() { "back" } else { "quit" }, Global::Connect(Action::Quit)),
        ];
    }
    vec![
        Hint::new("↑↓", "field", Global::Connect(Action::FocusNext)),
        Hint::new("Enter", "edit / activate", Global::Connect(Action::Activate)),
        Hint::new("Esc", if app.gateway.is_some() { "back" } else { "quit" }, Global::Connect(Action::Quit)),
    ]
}

#[allow(clippy::too_many_arguments)]
fn field(
    frame: &mut Frame,
    hits: &mut HitRegistry,
    inner: Rect,
    y: u16,
    label: &str,
    input: &TextInput,
    (focused, editing): (bool, bool),
    focus: Focus,
    masked: bool,
    placeholder: &str,
    err: Option<&str>,
) -> u16 {
    let label_w = 13u16;
    let label_style = if focused { theme::accent() } else { theme::dim() };
    frame.render_widget(
        Paragraph::new(Span::styled(format!("  {label:<11}"), label_style)),
        Rect { x: inner.x, y, width: label_w, height: 1 },
    );
    let box_w = inner.width.saturating_sub(label_w + 3);
    let box_rect = Rect { x: inner.x + label_w, y, width: box_w, height: 1 };
    frame.render_widget(Paragraph::new("["), Rect { x: box_rect.x - 1, y, width: 1, height: 1 });
    frame.render_widget(Paragraph::new("]"), Rect { x: box_rect.x + box_w, y, width: 1, height: 1 });
    let open = focused && editing;
    let style = if err.is_some() { theme::bad() } else if open { theme::editing() } else { ratatui::style::Style::new() };
    input.render(frame, box_rect, style, masked, open, placeholder);
    hits.add(HitArea {
        rect: box_rect,
        click: Some(Global::Connect(Action::Focus(focus))),
        ..Default::default()
    });
    if let Some(e) = err {
        let ex = box_rect.x + box_w + 2;
        if ex < inner.x + inner.width {
            frame.render_widget(
                Paragraph::new(Span::styled(e.to_string(), theme::bad())),
                Rect { x: ex, y, width: (inner.x + inner.width).saturating_sub(ex), height: 1 },
            );
        }
    }
    y + 1
}

/// `Sign in    ‹ Server / DC · Personal access token ›`. Each arrow is its
/// own click target; ←/→ (or Enter) cycle it while it has focus.
fn login_row(frame: &mut Frame, hits: &mut HitRegistry, inner: Rect, y: u16, m: &Model) -> u16 {
    use ratatui::style::Modifier;
    let focused = m.focus == Focus::Login;
    let label_style = if focused { theme::accent() } else { theme::dim() };
    frame.render_widget(Paragraph::new(Span::styled(format!("  {:<11}", "Sign in"), label_style)), Rect { x: inner.x, y, width: 13, height: 1 });

    let arrow_style = if focused { theme::accent() } else { theme::dim() };
    let value_style = if focused { theme::accent().add_modifier(Modifier::BOLD | Modifier::REVERSED) } else { theme::accent().add_modifier(Modifier::BOLD) };
    let value = format!(" {} ", m.login.label());
    let value_w = value.chars().count() as u16;
    let left = inner.x + 12;
    let mid = left + 1;
    let right = mid + value_w;
    let mut spans = vec![Span::styled("‹", arrow_style), Span::styled(value, value_style), Span::styled("›", arrow_style)];
    if !m.login_manual {
        spans.push(Span::styled("  (from site)", theme::dim()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), Rect { x: left, y, width: (inner.x + inner.width).saturating_sub(left), height: 1 });

    hits.add(HitArea { rect: Rect { x: inner.x, y, width: 12, height: 1 }, click: Some(Global::Connect(Action::Focus(Focus::Login))), ..Default::default() });
    hits.add(HitArea { rect: Rect { x: left, y, width: 1, height: 1 }, click: Some(Global::Connect(Action::Cycle(-1))), ..Default::default() });
    hits.add(HitArea { rect: Rect { x: mid, y, width: value_w, height: 1 }, click: Some(Global::Connect(Action::Cycle(1))), ..Default::default() });
    hits.add(HitArea { rect: Rect { x: right, y, width: 1, height: 1 }, click: Some(Global::Connect(Action::Cycle(1))), ..Default::default() });
    y + 1
}

fn hint_line(frame: &mut Frame, inner: Rect, y: u16, text: &str) {
    if y >= inner.y + inner.height {
        return;
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(format!("{:13}{text}", ""), theme::dim()))),
        Rect { x: inner.x, y, width: inner.width, height: 1 },
    );
}
