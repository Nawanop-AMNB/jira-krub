//! Connect screen: site, Cloud / Server kind, email or username, token, test,
//! save. First run, 401, or from Settings.

mod model;
mod update;
mod view;

pub use model::{Action, Model};
#[cfg(test)]
pub use model::{Focus, Login, Target, TestState};
pub use update::{keys, on_tested, update};
pub use view::view;
