//! Accounts screen: every saved Jira connection; Enter switches to one
//! (its own staged entries and watchlist come with it), `a` adds, `e` edits,
//! `d` deletes. Opened from Settings → `Jira accounts…` or `A` on the main
//! screen.

mod model;
mod update;
mod view;

pub use model::{Action, Model};
#[cfg(test)]
pub use model::Button;
pub use update::{keys, update};
pub use view::view;
