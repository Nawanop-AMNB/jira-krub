use super::model::{Action, Button, Model};
use crate::domain::Deployment;
use crate::tui::action::Action as Global;
use crate::tui::app::App;
use crate::tui::hit::{HitArea, HitRegistry};
use crate::tui::theme;
use crate::tui::view::{Hint, button, centered};
use crate::tui::widgets::text::{display_width, pad_to_width, truncate_to_width};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

/// `  ● work     acme.atlassian.net · me@acme.com          Cloud` — one row
/// per saved account, the one in use marked `●`.
pub fn view(frame: &mut Frame, app: &App, m: &Model, body: Rect, hits: &mut HitRegistry) -> Vec<Hint> {
    let accounts = app.config.as_ref().map(|c| c.accounts()).unwrap_or_default();
    let in_use = app.config.as_ref().map(|c| c.account.as_str()).unwrap_or("");
    let height = (accounts.len() as u16 + 7).min(body.height);
    let area = centered(80.min(body.width), height, body);
    let block = Block::bordered().title(" jira-krub · accounts ").border_style(theme::accent());
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let name_w = accounts.iter().map(|a| display_width(&a.name)).max().unwrap_or(4).clamp(4, 16);
    let kind_w = 11; // "Server / DC"
    let mut y = inner.y + 1;
    for (i, a) in accounts.iter().enumerate() {
        if y >= inner.y + inner.height {
            break;
        }
        let selected = i == m.selected;
        let using = a.name == in_use;
        let c = &a.credentials;
        let site = c.site.as_str().trim_start_matches("https://").trim_start_matches("http://");
        let kind = match c.deployment {
            Deployment::Cloud => "Cloud",
            Deployment::Server => "Server / DC",
        };
        let fixed = 4 + name_w + 2 + 2 + kind_w + 1;
        let where_w = (inner.width as usize).saturating_sub(fixed);
        let place = truncate_to_width(&format!("{site} · {}", c.who()), where_w);

        let base = if using { theme::accent().add_modifier(Modifier::BOLD) } else { ratatui::style::Style::new() };
        // The selected row stays marked while the cursor is on the buttons
        // (they act on it), just not inverted.
        let style = if selected && m.button.is_none() { base.add_modifier(Modifier::REVERSED) } else { base };
        let spans = vec![
            Span::styled(if selected { " ▶" } else { "  " }, theme::accent()),
            Span::styled(if using { "● " } else { "○ " }, if using { theme::good() } else { theme::dim() }),
            Span::styled(pad_to_width(&truncate_to_width(&a.name, name_w), name_w), style),
            Span::raw("  "),
            Span::styled(pad_to_width(&place, where_w), if selected && m.button.is_none() { style } else { theme::dim() }),
            Span::raw("  "),
            Span::styled(format!("{kind:<kind_w$}"), theme::dim()),
        ];
        let rect = Rect { x: inner.x, y, width: inner.width, height: 1 };
        frame.render_widget(Paragraph::new(Line::from(spans)), rect);
        hits.add(HitArea {
            rect,
            click: Some(Global::Accounts(Action::Select(i))),
            double: Some(Global::Accounts(Action::Switch)),
            ..Default::default()
        });
        y += 1;
    }

    y += 1;
    if y < inner.y + inner.height {
        let mut x = inner.x + 2;
        for b in Button::ALL {
            x += button(frame, x, y, b.label(), m.button == Some(b), Global::Accounts(b.action()), hits) + 2;
        }
    }
    y += 2;
    if y < inner.y + inner.height {
        let note = "each account keeps its own staged entries and watchlist";
        frame.render_widget(Paragraph::new(Span::styled(format!("  {note}"), theme::dim())), Rect { x: inner.x, y, width: inner.width, height: 1 });
    }

    let enter = if m.button.is_some() { "press" } else { "use" };
    vec![
        Hint::new("Enter", enter, Global::Accounts(Action::Activate)),
        Hint::new("a", "add", Global::Accounts(Action::Add)),
        Hint::new("e", "edit", Global::Accounts(Action::Edit)),
        Hint::new("d", "delete", Global::Accounts(Action::Delete)),
        Hint::new("↑↓←→", "move", Global::Accounts(Action::Down)),
        Hint::new("Esc", "back", Global::Accounts(Action::Back)),
    ]
}
