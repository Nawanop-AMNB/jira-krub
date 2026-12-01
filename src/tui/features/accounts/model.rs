/// The buttons under the list, left to right. They act on the selected row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Use,
    Add,
    Edit,
    Delete,
}

impl Button {
    pub const ALL: [Button; 4] = [Button::Use, Button::Add, Button::Edit, Button::Delete];

    pub fn label(self) -> &'static str {
        match self {
            Button::Use => "Use",
            Button::Add => "+ Add",
            Button::Edit => "Edit",
            Button::Delete => "Delete",
        }
    }

    pub fn action(self) -> Action {
        match self {
            Button::Use => Action::Switch,
            Button::Add => Action::Add,
            Button::Edit => Action::Edit,
            Button::Delete => Action::Delete,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Row index into `Config::accounts()` (sorted by name).
    pub selected: usize,
    /// The cursor is on this button instead of the list.
    pub button: Option<Button>,
    /// Opened from Settings: Esc goes back there instead of the main screen.
    pub from_settings: bool,
}

impl Model {
    /// Starts on the account in use.
    pub fn new(selected: usize, from_settings: bool) -> Self {
        Self { selected, button: None, from_settings }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Up,
    Down,
    /// On the button row: the next / previous button.
    Left,
    Right,
    /// Enter: the focused button, or `Switch` on the list.
    Activate,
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
