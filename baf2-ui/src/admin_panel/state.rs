//! State, text inputs, inline 5-second destructive confirmation & action dispatcher for
//! the full-frame native In-Game Admin Console V2 (`ModalKind::AdminPanel`, default `V`).

use horizon_baf2_proto::{AdminUiAction, UiAction};

/// Active editable text field inside `ModalKind::AdminPanel`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdminInputField {
    #[default]
    None,
    PlayerSearch,
    Reason,
    StaffChat,
    LabGuest,
    IslandSearch,
    SpawnerSearch,
    ProgSearch,
    Broadcast,
}

/// Interactive button actions scoped exclusively to `ModalKind::AdminPanel`.
#[derive(Clone, Debug)]
pub enum AdminAction {
    FocusInput(AdminInputField),
    ClearInput(AdminInputField),
    SetReason(String),
    SelectPlayer(String),
    ClearSelectedPlayer,
    SetSanctionKind(String),
    SetSanctionDuration(Option<u64>),
    SubmitSanction,
    SetReportFilter(u8),
    ToggleReportEvidence(i64),
    SanctionFromReport { target: String, reason: String },
    SendStaffChatNow,
    InviteLabGuestNow,
    SelectIsland(String),
    SetSpawnerMode(bool),
    SetSpawnerCategory(u8),
    SetSpawnerQty(u32),
    SpawnerClickItem(String),
    SetBroadcastUrgent(bool),
    SendBroadcastNow,
    RequestConfirm { label: String, action: AdminUiAction },
    ExecuteConfirm,
    CancelConfirm,
}

/// Persistent UI state for the In-Game Admin Console V2 while the session is active.
#[derive(Clone, Debug)]
pub struct AdminConsoleState {
    pub focused: AdminInputField,
    pub player_search: String,
    pub reason_input: String,
    pub staff_chat_input: String,
    pub lab_guest_input: String,
    pub island_search: String,
    pub spawner_search: String,
    pub prog_search: String,
    pub broadcast_input: String,
    pub broadcast_urgent: bool,
    pub selected_player: Option<String>,
    pub sanction_kind: String,
    pub sanction_duration_secs: Option<u64>,
    /// `0 = Tous`, `1 = Ouverts`, `2 = Pris`, `3 = Résolus`, `4 = Classés`
    pub report_filter: u8,
    pub expanded_report_id: Option<i64>,
    pub selected_island_id: Option<String>,
    /// `false` = Spawner Lab (quarantine), `true` = Recovery Chest Grant (audited)
    pub spawner_recovery_mode: bool,
    /// `0=Tous, 1=Machines, 2=Logistique, 3=Énergie, 4=Outils, 5=Ressources, 6=Vanilla`
    pub spawner_category: u8,
    pub spawner_qty: u32,
    /// Inline 5-second destructive confirmation banner `(label, action, ticks_left)`.
    pub confirm_pending: Option<(String, AdminUiAction, u16)>,
}

impl Default for AdminConsoleState {
    fn default() -> Self {
        Self {
            focused: AdminInputField::None,
            player_search: String::new(),
            reason_input: String::new(),
            staff_chat_input: String::new(),
            lab_guest_input: String::new(),
            island_search: String::new(),
            spawner_search: String::new(),
            prog_search: String::new(),
            broadcast_input: String::new(),
            broadcast_urgent: false,
            selected_player: None,
            sanction_kind: "warn".into(),
            sanction_duration_secs: Some(3600),
            report_filter: 1, // Open by default
            expanded_report_id: None,
            selected_island_id: None,
            spawner_recovery_mode: false,
            spawner_category: 0,
            spawner_qty: 1,
            confirm_pending: None,
        }
    }
}

impl AdminConsoleState {
    /// Whether any Admin Console text field currently holds keyboard focus.
    pub fn is_typing(&self) -> bool {
        self.focused != AdminInputField::None
    }

    pub fn unfocus(&mut self) {
        self.focused = AdminInputField::None;
    }

    pub fn tick(&mut self) {
        if let Some((_, _, ref mut rem)) = self.confirm_pending {
            *rem = rem.saturating_sub(1);
            if *rem == 0 {
                self.confirm_pending = None;
            }
        }
    }

    pub fn text_for(&self, field: AdminInputField) -> &str {
        match field {
            AdminInputField::None => "",
            AdminInputField::PlayerSearch => &self.player_search,
            AdminInputField::Reason => &self.reason_input,
            AdminInputField::StaffChat => &self.staff_chat_input,
            AdminInputField::LabGuest => &self.lab_guest_input,
            AdminInputField::IslandSearch => &self.island_search,
            AdminInputField::SpawnerSearch => &self.spawner_search,
            AdminInputField::ProgSearch => &self.prog_search,
            AdminInputField::Broadcast => &self.broadcast_input,
        }
    }

    fn text_mut_and_cap(&mut self, field: AdminInputField) -> Option<(&mut String, usize)> {
        match field {
            AdminInputField::None => None,
            AdminInputField::PlayerSearch => Some((&mut self.player_search, 32)),
            AdminInputField::Reason => Some((&mut self.reason_input, 120)),
            AdminInputField::StaffChat => Some((&mut self.staff_chat_input, 160)),
            AdminInputField::LabGuest => Some((&mut self.lab_guest_input, 32)),
            AdminInputField::IslandSearch => Some((&mut self.island_search, 40)),
            AdminInputField::SpawnerSearch => Some((&mut self.spawner_search, 36)),
            AdminInputField::ProgSearch => Some((&mut self.prog_search, 36)),
            AdminInputField::Broadcast => Some((&mut self.broadcast_input, 180)),
        }
    }

    /// Returns effective audit reason trimmed, or the supplied fallback.
    pub fn effective_reason(&self, fallback: &str) -> String {
        let r = self.reason_input.trim();
        if r.len() >= 3 {
            r.to_owned()
        } else {
            fallback.to_owned()
        }
    }

    /// Handles a typed character while `ModalKind::AdminPanel` is active.
    pub fn handle_char(&mut self, c: char, modal_scroll: &mut f32) -> bool {
        if !self.is_typing() || c.is_control() {
            return false;
        }
        let field = self.focused;
        if let Some((buf, cap)) = self.text_mut_and_cap(field)
            && buf.chars().count() < cap
        {
            buf.push(c);
            if matches!(
                field,
                AdminInputField::PlayerSearch
                    | AdminInputField::IslandSearch
                    | AdminInputField::SpawnerSearch
                    | AdminInputField::ProgSearch
            ) {
                *modal_scroll = 0.0;
            }
            return true;
        }
        true
    }

    /// Handles special keys (Backspace, Enter, Escape) while `ModalKind::AdminPanel` is active.
    /// Returns `true` if handled (cancels propagation).
    pub fn handle_key(
        &mut self,
        key: &str,
        modal_scroll: &mut f32,
        pending_actions: &mut Vec<UiAction>,
    ) -> bool {
        if !self.is_typing() {
            if key == "key.keyboard.escape" && self.confirm_pending.is_some() {
                self.confirm_pending = None;
                return true;
            }
            return false;
        }
        match key {
            "key.keyboard.backspace" => {
                let field = self.focused;
                if let Some((buf, _)) = self.text_mut_and_cap(field) {
                    buf.pop();
                }
                if matches!(
                    field,
                    AdminInputField::PlayerSearch
                        | AdminInputField::IslandSearch
                        | AdminInputField::SpawnerSearch
                        | AdminInputField::ProgSearch
                ) {
                    *modal_scroll = 0.0;
                }
                true
            }
            "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
                match self.focused {
                    AdminInputField::StaffChat => {
                        let msg = self.staff_chat_input.trim().to_owned();
                        if !msg.is_empty() {
                            pending_actions.push(UiAction::Admin(AdminUiAction::SendStaffChat(msg)));
                            self.staff_chat_input.clear();
                        }
                    }
                    AdminInputField::LabGuest => {
                        let target = self.lab_guest_input.trim().to_owned();
                        if !target.is_empty() {
                            pending_actions.push(UiAction::Admin(AdminUiAction::LabInviteGuest(target)));
                            self.lab_guest_input.clear();
                        }
                    }
                    AdminInputField::Broadcast => {
                        let msg = self.broadcast_input.trim().to_owned();
                        if !msg.is_empty() {
                            pending_actions.push(UiAction::Admin(AdminUiAction::BroadcastMaintenance {
                                message: msg,
                                urgent: self.broadcast_urgent,
                            }));
                            self.broadcast_input.clear();
                        }
                    }
                    _ => {}
                }
                self.focused = AdminInputField::None;
                true
            }
            "key.keyboard.escape" => {
                self.focused = AdminInputField::None;
                true
            }
            _ => true,
        }
    }

    /// Queues a destructive action behind the inline 5-second confirmation bar when
    /// `confirm_required` is enabled, or dispatches immediately when disabled in Options.
    pub fn request_or_send_destructive(
        &mut self,
        label: String,
        action: AdminUiAction,
        confirm_required: bool,
        pending_actions: &mut Vec<UiAction>,
    ) {
        if !confirm_required {
            self.confirm_pending = None;
            pending_actions.push(UiAction::Admin(action));
        } else {
            self.confirm_pending = Some((label, action, 100));
        }
    }

    /// Dispatches an `AdminAction` click cleanly without bloating `baf2-ui/src/lib.rs`.
    pub fn handle_action(
        &mut self,
        act: AdminAction,
        admin_tab: &mut u8,
        modal_scroll: &mut f32,
        pending_actions: &mut Vec<UiAction>,
    ) {
        let confirm_required = horizon_os::minefactory_options().staff_confirm_destructive;
        if !matches!(act, AdminAction::FocusInput(_)) {
            self.focused = AdminInputField::None;
        }
        if !matches!(act, AdminAction::RequestConfirm { .. } | AdminAction::ExecuteConfirm) {
            self.confirm_pending = None;
        }
        match act {
            AdminAction::FocusInput(field) => {
                self.focused = field;
            }
            AdminAction::ClearInput(field) => {
                if let Some((buf, _)) = self.text_mut_and_cap(field) {
                    buf.clear();
                }
                *modal_scroll = 0.0;
            }
            AdminAction::SetReason(r) => {
                self.reason_input = r;
            }
            AdminAction::SelectPlayer(name) => {
                self.selected_player = Some(name);
            }
            AdminAction::ClearSelectedPlayer => {
                self.selected_player = None;
            }
            AdminAction::SetSanctionKind(kind) => {
                self.sanction_kind = kind;
                if matches!(self.sanction_kind.as_str(), "warn" | "kick") {
                    self.sanction_duration_secs = None;
                } else if self.sanction_duration_secs.is_none() {
                    self.sanction_duration_secs = Some(3600);
                }
            }
            AdminAction::SetSanctionDuration(secs) => {
                self.sanction_duration_secs = secs;
            }
            AdminAction::SubmitSanction => {
                let Some(target) = self.selected_player.clone() else {
                    return;
                };
                let kind = self.sanction_kind.clone();
                let dur = if matches!(kind.as_str(), "mute" | "ban_account") {
                    self.sanction_duration_secs.or(Some(3600))
                } else {
                    None
                };
                let reason = self.effective_reason("Modération Staff en jeu");
                let action = AdminUiAction::ApplyInGameSanction {
                    target: target.clone(),
                    kind: kind.clone(),
                    duration_secs: dur,
                    reason,
                };
                if matches!(kind.as_str(), "kick" | "ban_account") {
                    let lbl = format!("{} sur {}", kind.to_uppercase(), target);
                    self.request_or_send_destructive(lbl, action, confirm_required, pending_actions);
                } else {
                    pending_actions.push(UiAction::Admin(action));
                }
            }
            AdminAction::SetReportFilter(f) => {
                self.report_filter = f.min(4);
                *modal_scroll = 0.0;
            }
            AdminAction::ToggleReportEvidence(id) => {
                if self.expanded_report_id == Some(id) {
                    self.expanded_report_id = None;
                } else {
                    self.expanded_report_id = Some(id);
                }
            }
            AdminAction::SanctionFromReport { target, reason } => {
                self.selected_player = Some(target);
                self.reason_input = reason;
                self.sanction_kind = "warn".into();
                *admin_tab = 0;
                *modal_scroll = 0.0;
            }
            AdminAction::SendStaffChatNow => {
                let msg = self.staff_chat_input.trim().to_owned();
                if !msg.is_empty() {
                    pending_actions.push(UiAction::Admin(AdminUiAction::SendStaffChat(msg)));
                    self.staff_chat_input.clear();
                }
            }
            AdminAction::InviteLabGuestNow => {
                let target = self.lab_guest_input.trim().to_owned();
                if !target.is_empty() {
                    pending_actions.push(UiAction::Admin(AdminUiAction::LabInviteGuest(target)));
                    self.lab_guest_input.clear();
                }
            }
            AdminAction::SelectIsland(island_id) => {
                self.selected_island_id = Some(island_id.clone());
                pending_actions.push(UiAction::Admin(AdminUiAction::RequestIslandSnapshots(island_id)));
            }
            AdminAction::SetSpawnerMode(recovery) => {
                self.spawner_recovery_mode = recovery;
                *modal_scroll = 0.0;
            }
            AdminAction::SetSpawnerCategory(cat) => {
                self.spawner_category = cat.min(6);
                *modal_scroll = 0.0;
            }
            AdminAction::SetSpawnerQty(qty) => {
                self.spawner_qty = qty.clamp(1, 64);
            }
            AdminAction::SpawnerClickItem(item_id) => {
                let qty = self.spawner_qty.clamp(1, 64);
                if self.spawner_recovery_mode {
                    let Some(target) = self.selected_player.clone() else {
                        return;
                    };
                    let reason = self.effective_reason("Support Staff (Recovery)");
                    let lbl = format!("Donner ×{qty} {} à {target}", item_id);
                    let action = AdminUiAction::GrantRecoveryItem {
                        target,
                        item_id,
                        count: qty,
                        reason,
                    };
                    self.request_or_send_destructive(lbl, action, confirm_required, pending_actions);
                } else {
                    pending_actions.push(UiAction::Admin(AdminUiAction::LabSpawnItem {
                        item_id,
                        count: qty,
                    }));
                }
            }
            AdminAction::SetBroadcastUrgent(u) => {
                self.broadcast_urgent = u;
            }
            AdminAction::SendBroadcastNow => {
                let msg = self.broadcast_input.trim().to_owned();
                if !msg.is_empty() {
                    let action = AdminUiAction::BroadcastMaintenance {
                        message: msg,
                        urgent: self.broadcast_urgent,
                    };
                    if self.broadcast_urgent {
                        self.request_or_send_destructive(
                            "Diffuser Alerte ROUGE Urgente".into(),
                            action,
                            confirm_required,
                            pending_actions,
                        );
                    } else {
                        pending_actions.push(UiAction::Admin(action));
                        self.broadcast_input.clear();
                    }
                }
            }
            AdminAction::RequestConfirm { label, action } => {
                self.request_or_send_destructive(label, action, confirm_required, pending_actions);
            }
            AdminAction::ExecuteConfirm => {
                if let Some((_, action, _)) = self.confirm_pending.take() {
                    if matches!(action, AdminUiAction::BroadcastMaintenance { .. }) {
                        self.broadcast_input.clear();
                    }
                    pending_actions.push(UiAction::Admin(action));
                }
            }
            AdminAction::CancelConfirm => {
                self.confirm_pending = None;
            }
        }
    }
}
