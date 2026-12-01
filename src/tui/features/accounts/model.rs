#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Row index into `Config::accounts()` (sorted by name).
    pub selected: usize,
    /// Opened from Settings: Esc goes back there instead of the main screen.
    pub from_settings: bool,
}

impl Model {
    /// Starts on the account in use.
    pub fn new(selected: usize, from_settings: bool) -> Self {
        Self { selected, from_settings }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Up,
    Down,
    /// Click on a row.
    Select(usize),
    /// Enter / double-click: start using the selected account.
    Switch,
    Add,
    Edit,
    /// Asks first.
    Delete,
    /// The confirm's yes: forget this saved account.
    DeleteConfirmed(String),
    Back,
}
