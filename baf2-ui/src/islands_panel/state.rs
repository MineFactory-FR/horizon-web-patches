//! Interactive state, isolated text inputs, 5-second destructive confirmation & action
//! dispatcher for the revamped native In-Game Islands Console (`ModalKind::Islands`, `B`, `ADR-0021`).

use horizon_baf2_proto::{
    DEFAULT_ISLAND_ICON_ITEM, ISLAND_NAME_MAX_CHARS, ISLAND_TAGLINE_MAX_CHARS, IslandAccessMode,
    UiAction, sanitize_island_icon,
};

/// Active editable text field inside `ModalKind::Islands` (isolated per drawer/tab so WASD
/// remains completely free whenever `None`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IslandInputField {
    #[default]
    None,
    CreateName,
    CreateTagline,
    EditName,
    EditTagline,
    JoinCode,
    PlayerSearch,
}

/// Interactive button actions scoped exclusively to `ModalKind::Islands` V2.
#[derive(Clone, Debug)]
pub enum IslandPanelAction {
    SelectTab(u8),
    FocusInput(IslandInputField),
    ClearInput(IslandInputField),
    ToggleCreateDrawer,
    SetCreateAccess(IslandAccessMode),
    SetCreateIcon(String),
    SubmitCreate,
    OpenEditDrawer {
        island_id: String,
        name: String,
        icon_item: String,
        tagline: String,
    },
    CloseEditDrawer,
    SetEditIcon(String),
    SubmitEditMeta,
    SubmitJoinCode,
    RequestConfirm {
        label: String,
        action: UiAction,
    },
    ExecuteConfirm,
    CancelConfirm,
}

/// Persistent client UI state for the revamped `(B)` Multi-Island Console.
#[derive(Clone, Debug)]
pub struct IslandPanelState {
    /// Active left-rail tab: `0 = Mon Île`, `1 = Mes Îles`, `2 = Équipe & Accès`, `3 = Voyages`.
    pub tab: u8,
    pub focused: IslandInputField,
    pub create_open: bool,
    pub create_name: String,
    pub create_tagline: String,
    pub create_access: IslandAccessMode,
    pub create_icon: String,
    pub edit_open: bool,
    pub edit_island_id: String,
    pub edit_name: String,
    pub edit_tagline: String,
    pub edit_icon: String,
    pub join_code: String,
    pub player_search: String,
    /// Inline 5-second destructive confirmation banner `(label, action, ticks_left)`.
    pub confirm_pending: Option<(String, UiAction, u16)>,
}

impl Default for IslandPanelState {
    fn default() -> Self {
        Self {
            tab: 0,
            focused: IslandInputField::None,
            create_open: false,
            create_name: String::new(),
            create_tagline: String::new(),
            create_access: IslandAccessMode::Request,
            create_icon: DEFAULT_ISLAND_ICON_ITEM.to_owned(),
            edit_open: false,
            edit_island_id: String::new(),
            edit_name: String::new(),
            edit_tagline: String::new(),
            edit_icon: DEFAULT_ISLAND_ICON_ITEM.to_owned(),
            join_code: String::new(),
            player_search: String::new(),
            confirm_pending: None,
        }
    }
}

impl IslandPanelState {
    /// Returns `true` when any text field inside `(B)` holds keyboard focus.
    pub fn is_typing(&self) -> bool {
        self.focused != IslandInputField::None
    }

    pub fn unfocus(&mut self) {
        self.focused = IslandInputField::None;
    }

    pub fn reset_transient_on_close(&mut self) {
        self.focused = IslandInputField::None;
        self.confirm_pending = None;
    }

    /// Ticks the inline 5-second confirmation countdown at 20 Hz.
    pub fn tick(&mut self) {
        if let Some((_, _, ref mut rem)) = self.confirm_pending {
            *rem = rem.saturating_sub(1);
            if *rem == 0 {
                self.confirm_pending = None;
            }
        }
    }

    fn text_mut_and_cap(&mut self, field: IslandInputField) -> Option<(&mut String, usize)> {
        match field {
            IslandInputField::None => None,
            IslandInputField::CreateName => Some((&mut self.create_name, ISLAND_NAME_MAX_CHARS)),
            IslandInputField::CreateTagline => {
                Some((&mut self.create_tagline, ISLAND_TAGLINE_MAX_CHARS))
            }
            IslandInputField::EditName => Some((&mut self.edit_name, ISLAND_NAME_MAX_CHARS)),
            IslandInputField::EditTagline => {
                Some((&mut self.edit_tagline, ISLAND_TAGLINE_MAX_CHARS))
            }
            IslandInputField::JoinCode => Some((&mut self.join_code, 16)),
            IslandInputField::PlayerSearch => Some((&mut self.player_search, 24)),
        }
    }

    /// Handles a typed character while `ModalKind::Islands` is active.
    pub fn handle_char(&mut self, c: char, modal_scroll: &mut f32) -> bool {
        if !self.is_typing() || c.is_control() {
            return false;
        }
        let field = self.focused;
        if let Some((buf, cap)) = self.text_mut_and_cap(field) {
            let next_char = if field == IslandInputField::JoinCode {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c.to_ascii_uppercase()
                } else {
                    return true;
                }
            } else {
                c
            };
            if buf.chars().count() < cap {
                buf.push(next_char);
                if field == IslandInputField::PlayerSearch {
                    *modal_scroll = 0.0;
                }
            }
            return true;
        }
        false
    }

    /// Handles special keys (Backspace, Enter, Escape) while `ModalKind::Islands` is active.
    pub fn handle_key(
        &mut self,
        key: &str,
        modal_scroll: &mut f32,
        out: &mut Vec<UiAction>,
    ) -> bool {
        if key == "key.keyboard.escape" {
            if self.is_typing() {
                self.focused = IslandInputField::None;
                return true;
            }
            if self.confirm_pending.is_some() {
                self.confirm_pending = None;
                return true;
            }
            if self.create_open {
                self.create_open = false;
                return true;
            }
            if self.edit_open {
                self.edit_open = false;
                return true;
            }
            return false;
        }
        if !self.is_typing() {
            return false;
        }
        match key {
            "key.keyboard.backspace" => {
                let field = self.focused;
                if let Some((buf, _)) = self.text_mut_and_cap(field) {
                    buf.pop();
                    if field == IslandInputField::PlayerSearch {
                        *modal_scroll = 0.0;
                    }
                }
                true
            }
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
                match self.focused {
                    IslandInputField::CreateName | IslandInputField::CreateTagline => {
                        self.submit_create(out);
                    }
                    IslandInputField::EditName | IslandInputField::EditTagline => {
                        self.submit_edit_meta(out);
                    }
                    IslandInputField::JoinCode => {
                        self.submit_join_code(out);
                    }
                    IslandInputField::PlayerSearch | IslandInputField::None => {
                        self.focused = IslandInputField::None;
                    }
                }
                true
            }
            _ => true,
        }
    }

    fn submit_create(&mut self, out: &mut Vec<UiAction>) {
        let name = self.create_name.trim().to_owned();
        if name.chars().count() < 2 {
            self.focused = IslandInputField::CreateName;
            return;
        }
        out.push(UiAction::CreateNewIsland {
            name,
            access_mode: self.create_access,
            icon_item: sanitize_island_icon(&self.create_icon).to_owned(),
            tagline: self.create_tagline.trim().to_owned(),
        });
        self.create_open = false;
        self.create_name.clear();
        self.create_tagline.clear();
        self.create_access = IslandAccessMode::Request;
        self.create_icon = DEFAULT_ISLAND_ICON_ITEM.to_owned();
        self.focused = IslandInputField::None;
    }

    fn submit_edit_meta(&mut self, out: &mut Vec<UiAction>) {
        let island_id = self.edit_island_id.trim().to_owned();
        let name = self.edit_name.trim().to_owned();
        if island_id.is_empty() || name.chars().count() < 2 {
            self.focused = IslandInputField::EditName;
            return;
        }
        out.push(UiAction::UpdateIslandMeta {
            island_id,
            name,
            icon_item: sanitize_island_icon(&self.edit_icon).to_owned(),
            tagline: self.edit_tagline.trim().to_owned(),
        });
        self.edit_open = false;
        self.focused = IslandInputField::None;
    }

    fn submit_join_code(&mut self, out: &mut Vec<UiAction>) {
        let code = self.join_code.trim().to_ascii_uppercase();
        if code.len() < 4 {
            self.focused = IslandInputField::JoinCode;
            return;
        }
        out.push(UiAction::JoinCoopCode { code });
        self.join_code.clear();
        self.focused = IslandInputField::None;
    }

    /// Dispatches an interactive button action inside `(B)`.
    pub fn handle_action(
        &mut self,
        action: IslandPanelAction,
        modal_scroll: &mut f32,
        out: &mut Vec<UiAction>,
    ) {
        match action {
            IslandPanelAction::SelectTab(t) => {
                self.tab = t.min(3);
                self.focused = IslandInputField::None;
                self.confirm_pending = None;
                *modal_scroll = 0.0;
                out.push(UiAction::RequestIslandHub);
            }
            IslandPanelAction::FocusInput(field) => {
                self.focused = if self.focused == field {
                    IslandInputField::None
                } else {
                    field
                };
            }
            IslandPanelAction::ClearInput(field) => {
                if let Some((buf, _)) = self.text_mut_and_cap(field) {
                    buf.clear();
                }
                if field == IslandInputField::PlayerSearch {
                    *modal_scroll = 0.0;
                }
            }
            IslandPanelAction::ToggleCreateDrawer => {
                self.create_open = !self.create_open;
                self.edit_open = false;
                self.confirm_pending = None;
                self.focused = if self.create_open {
                    IslandInputField::CreateName
                } else {
                    IslandInputField::None
                };
                *modal_scroll = 0.0;
            }
            IslandPanelAction::SetCreateAccess(mode) => {
                self.create_access = mode;
            }
            IslandPanelAction::SetCreateIcon(item) => {
                self.create_icon = sanitize_island_icon(&item).to_owned();
            }
            IslandPanelAction::SubmitCreate => {
                self.submit_create(out);
            }
            IslandPanelAction::OpenEditDrawer {
                island_id,
                name,
                icon_item,
                tagline,
            } => {
                self.edit_island_id = island_id;
                self.edit_name = name;
                self.edit_icon = sanitize_island_icon(&icon_item).to_owned();
                self.edit_tagline = tagline;
                self.edit_open = true;
                self.create_open = false;
                self.confirm_pending = None;
                self.focused = IslandInputField::EditName;
                *modal_scroll = 0.0;
            }
            IslandPanelAction::CloseEditDrawer => {
                self.edit_open = false;
                self.focused = IslandInputField::None;
            }
            IslandPanelAction::SetEditIcon(item) => {
                self.edit_icon = sanitize_island_icon(&item).to_owned();
            }
            IslandPanelAction::SubmitEditMeta => {
                self.submit_edit_meta(out);
            }
            IslandPanelAction::SubmitJoinCode => {
                self.submit_join_code(out);
            }
            IslandPanelAction::RequestConfirm { label, action } => {
                self.confirm_pending = Some((label, action, 100)); // 5 seconds at 20 Hz
            }
            IslandPanelAction::ExecuteConfirm => {
                if let Some((_, act, _)) = self.confirm_pending.take() {
                    out.push(act);
                }
            }
            IslandPanelAction::CancelConfirm => {
                self.confirm_pending = None;
            }
        }
    }
}
