//! State, isolated text inputs, Anti-Reset Vault toggles, inline 5-second destructive
//! confirmation & action dispatcher for the native In-Game Admin Console (`ModalKind::AdminPanel`, `V`).

use horizon_baf2_proto::{AdminUiAction, StaffVaultSummary, UiAction};

/// Active editable text field inside `ModalKind::AdminPanel` (strictly isolated per tab/context).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdminInputField {
    #[default]
    None,
    EditOverrideReason,
    PlayerSearch,
    SanctionReason,
    ReportNote,
    StaffChat,
    LabGuest,
    IslandSearch,
    IslandReason,
    SpawnerSearch,
    RecoveryReason,
    ProgSearch,
    Broadcast,
}

/// Interactive button actions scoped exclusively to `ModalKind::AdminPanel`.
#[derive(Clone, Debug)]
pub enum AdminAction {
    FocusInput(AdminInputField),
    ClearInput(AdminInputField),
    SetContextReason {
        field: AdminInputField,
        value: String,
    },
    ToggleVaultOpt(u8),
    SaveAdminVaultNow,
    SelectPlayer(String),
    ClearSelectedPlayer,
    OpenRecoveryForSelectedPlayer,
    SetSanctionKind(String),
    SetSanctionDuration(Option<u64>),
    SubmitSanction,
    SetReportFilter(u8),
    ToggleReportEvidence(i64),
    SanctionFromReport {
        target: String,
        reason: String,
    },
    SendStaffChatNow,
    InviteLabGuestNow,
    SelectIsland(String),
    CloseIslandDetail,
    SetSpawnerMode(bool),
    SetSpawnerCategory(u8),
    SetSpawnerQty(u32),
    SpawnerClickItem(String),
    SetBroadcastUrgent(bool),
    SendBroadcastNow,
    RequestConfirm {
        label: String,
        action: AdminUiAction,
    },
    ExecuteConfirm,
    CancelConfirm,
}

/// Persistent UI state for the In-Game Admin Console while the session is active.
#[derive(Clone, Debug)]
pub struct AdminConsoleState {
    pub focused: AdminInputField,
    pub edit_override_reason: String,
    pub player_search: String,
    pub sanction_reason: String,
    pub report_note: String,
    pub staff_chat_input: String,
    pub lab_guest_input: String,
    pub island_search: String,
    pub island_reason: String,
    pub spawner_search: String,
    pub recovery_reason: String,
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
    /// When `true`, tab `5: Îles` renders the dedicated embedded Detail sub-panel instead of the list (`ADR-0021`).
    pub island_detail_open: bool,
    /// `false` = Spawner Lab (quarantine), `true` = Recovery Chest Grant (audited)
    pub spawner_recovery_mode: bool,
    /// `0=Tous, 1=Machines, 2=Logistique, 3=Énergie, 4=Outils, 5=Ressources, 6=Vanilla`
    pub spawner_category: u8,
    pub spawner_qty: u32,
    /// Anti-Reset Vault toggles in `Moi` tab
    pub vault_save_username: bool,
    pub vault_save_skin: bool,
    pub vault_save_settings: bool,
    pub vault_save_passkeys: bool,
    pub vault_save_island: bool,
    pub vault_save_inventory: bool,
    pub vault_toggles_synced: bool,
    /// Inline 5-second destructive confirmation banner `(label, action, ticks_left)`.
    pub confirm_pending: Option<(String, AdminUiAction, u16)>,
}

impl Default for AdminConsoleState {
    fn default() -> Self {
        Self {
            focused: AdminInputField::None,
            edit_override_reason: String::new(),
            player_search: String::new(),
            sanction_reason: String::new(),
            report_note: String::new(),
            staff_chat_input: String::new(),
            lab_guest_input: String::new(),
            island_search: String::new(),
            island_reason: String::new(),
            spawner_search: String::new(),
            recovery_reason: String::new(),
            prog_search: String::new(),
            broadcast_input: String::new(),
            broadcast_urgent: false,
            selected_player: None,
            sanction_kind: "warn".into(),
            sanction_duration_secs: Some(3600),
            report_filter: 1, // Open by default
            expanded_report_id: None,
            selected_island_id: None,
            island_detail_open: false,
            spawner_recovery_mode: false,
            spawner_category: 0,
            spawner_qty: 1,
            vault_save_username: true,
            vault_save_skin: true,
            vault_save_settings: true,
            vault_save_passkeys: true,
            vault_save_island: true,
            vault_save_inventory: true,
            vault_toggles_synced: false,
            confirm_pending: None,
        }
    }
}

impl AdminConsoleState {
    /// Synchronizes the 6 Anti-Reset Vault toggles once from the server's saved summary.
    pub fn sync_vault_toggles_once(&mut self, summary: &StaffVaultSummary) {
        if self.vault_toggles_synced || !summary.has_saved_profile {
            return;
        }
        self.vault_save_username = summary.save_username;
        self.vault_save_skin = summary.save_skin;
        self.vault_save_settings = summary.save_settings;
        self.vault_save_passkeys = summary.save_passkeys;
        self.vault_save_island = summary.save_island;
        self.vault_save_inventory = summary.save_inventory;
        self.vault_toggles_synced = true;
    }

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
            AdminInputField::EditOverrideReason => &self.edit_override_reason,
            AdminInputField::PlayerSearch => &self.player_search,
            AdminInputField::SanctionReason => &self.sanction_reason,
            AdminInputField::ReportNote => &self.report_note,
            AdminInputField::StaffChat => &self.staff_chat_input,
            AdminInputField::LabGuest => &self.lab_guest_input,
            AdminInputField::IslandSearch => &self.island_search,
            AdminInputField::IslandReason => &self.island_reason,
            AdminInputField::SpawnerSearch => &self.spawner_search,
            AdminInputField::RecoveryReason => &self.recovery_reason,
            AdminInputField::ProgSearch => &self.prog_search,
            AdminInputField::Broadcast => &self.broadcast_input,
        }
    }

    fn text_mut_and_cap(&mut self, field: AdminInputField) -> Option<(&mut String, usize)> {
        match field {
            AdminInputField::None => None,
            AdminInputField::EditOverrideReason => Some((&mut self.edit_override_reason, 120)),
            AdminInputField::PlayerSearch => Some((&mut self.player_search, 32)),
            AdminInputField::SanctionReason => Some((&mut self.sanction_reason, 120)),
            AdminInputField::ReportNote => Some((&mut self.report_note, 120)),
            AdminInputField::StaffChat => Some((&mut self.staff_chat_input, 160)),
            AdminInputField::LabGuest => Some((&mut self.lab_guest_input, 32)),
            AdminInputField::IslandSearch => Some((&mut self.island_search, 40)),
            AdminInputField::IslandReason => Some((&mut self.island_reason, 120)),
            AdminInputField::SpawnerSearch => Some((&mut self.spawner_search, 36)),
            AdminInputField::RecoveryReason => Some((&mut self.recovery_reason, 120)),
            AdminInputField::ProgSearch => Some((&mut self.prog_search, 36)),
            AdminInputField::Broadcast => Some((&mut self.broadcast_input, 180)),
        }
    }

    fn effective_text(raw: &str, fallback: &str) -> String {
        let r = raw.trim();
        if r.len() >= 3 {
            r.to_owned()
        } else {
            fallback.to_owned()
        }
    }

    pub fn effective_edit_reason(&self, fallback: &str) -> String {
        Self::effective_text(&self.edit_override_reason, fallback)
    }

    pub fn effective_sanction_reason(&self, fallback: &str) -> String {
        Self::effective_text(&self.sanction_reason, fallback)
    }

    pub fn effective_report_note(&self, fallback: &str) -> String {
        Self::effective_text(&self.report_note, fallback)
    }

    pub fn effective_island_reason(&self, fallback: &str) -> String {
        Self::effective_text(&self.island_reason, fallback)
    }

    pub fn effective_recovery_reason(&self, fallback: &str) -> String {
        Self::effective_text(&self.recovery_reason, fallback)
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
            AdminAction::SetContextReason { field, value } => {
                if let Some((buf, cap)) = self.text_mut_and_cap(field) {
                    *buf = value.chars().take(cap).collect();
                }
            }
            AdminAction::ToggleVaultOpt(oid) => {
                self.vault_toggles_synced = true;
                match oid {
                    0 => self.vault_save_username = !self.vault_save_username,
                    1 => self.vault_save_skin = !self.vault_save_skin,
                    2 => self.vault_save_settings = !self.vault_save_settings,
                    3 => self.vault_save_passkeys = !self.vault_save_passkeys,
                    4 => self.vault_save_island = !self.vault_save_island,
                    5 => self.vault_save_inventory = !self.vault_save_inventory,
                    _ => {}
                }
            }
            AdminAction::SaveAdminVaultNow => {
                pending_actions.push(UiAction::Admin(AdminUiAction::SaveAdminVault {
                    save_username: self.vault_save_username,
                    save_skin: self.vault_save_skin,
                    save_settings: self.vault_save_settings,
                    save_passkeys: self.vault_save_passkeys,
                    save_island: self.vault_save_island,
                    save_inventory: self.vault_save_inventory,
                }));
            }
            AdminAction::SelectPlayer(name) => {
                self.selected_player = Some(name);
            }
            AdminAction::ClearSelectedPlayer => {
                self.selected_player = None;
            }
            AdminAction::OpenRecoveryForSelectedPlayer => {
                self.spawner_recovery_mode = true;
                *admin_tab = 4; // Spawner tab
                *modal_scroll = 0.0;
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
                let reason = self.effective_sanction_reason("Modération Staff en jeu");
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
                self.sanction_reason = reason;
                self.sanction_kind = "warn".into();
                *admin_tab = 1; // Joueurs tab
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
                self.island_detail_open = true;
                *modal_scroll = 0.0;
                pending_actions.push(UiAction::Admin(AdminUiAction::RequestIslandSnapshots(island_id)));
            }
            AdminAction::CloseIslandDetail => {
                self.island_detail_open = false;
                *modal_scroll = 0.0;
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
                    let reason = self.effective_recovery_reason("Support Staff (Recovery)");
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
