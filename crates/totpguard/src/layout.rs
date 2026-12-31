//! TotpGuard — Deterministic pure-integer `880 x 580` at `(68, 46)` layout & hit-testing,
//! shared by both `ui.rs` (rendering + pointer dispatch) and `semantic.rs` (OS-Native Semantic UI).
//! Every interactive and informational rect is strictly in-bounds and non-overlapping.

use gui_core::Rect;

use crate::model::VISIBLE_ACCOUNTS;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_COL_RECT: Rect = Rect::from_xywh(0, 68, 296, 486);
pub const CENTER_COL_RECT: Rect = Rect::from_xywh(296, 68, 312, 486);
pub const RIGHT_COL_RECT: Rect = Rect::from_xywh(608, 68, WIN_W - 608, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

/// Reserved non-overlapping titlebar rect for root `NID_APP_CTL` (`Role::Command`).
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}

/// Scrollable account vault list container enclosing `account_row_rect(0..6)`.
pub fn account_list_rect() -> Rect {
    Rect::from_xywh(8, 136, 280, 370)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    SaveVault,
    LoadVault,
    ExportJson,
    Undo,
    Redo,
    LiveClock,
    Step10s,
    Step30s,
    PassInput,
    LockUnlock,

    // Locked Overlay
    UnlockMain,

    // Left Vault List
    SearchInput,
    ClearSearch,
    CatAll,
    CatWork,
    CatCloud,
    CatPersonal,
    AccountRow(usize),
    ListPrev,
    ListNext,
    NewForm,
    DupAccount,
    DelAccount,

    // Center Token Stage & QR
    CopyCode,
    CounterOrNext,
    ShowQr,

    // Right Account Editor & Provisioning
    EditIssuer,
    EditAccount,
    EditSecret,
    GenSeed,
    ImportUri,
    TypeTotp,
    TypeHotp,
    AlgoSha1,
    AlgoSha256,
    Digits6,
    Digits8,
    Period30,
    Period60,
    FormCatWork,
    FormCatCloud,
    FormCatPersonal,
    AddAccount,
    UpdateAccount,
    ClearForm,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, `x = 8..872`)
// ============================================================================

pub fn save_vault_rect() -> Rect { Rect::from_xywh(8, 37, 76, 26) }
pub fn load_vault_rect() -> Rect { Rect::from_xywh(88, 37, 76, 26) }
pub fn export_json_rect() -> Rect { Rect::from_xywh(168, 37, 84, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(264, 37, 48, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(316, 37, 48, 26) }

pub fn live_clock_rect() -> Rect { Rect::from_xywh(376, 37, 78, 26) }
pub fn step_10s_rect() -> Rect { Rect::from_xywh(458, 37, 44, 26) }
pub fn step_30s_rect() -> Rect { Rect::from_xywh(506, 37, 44, 26) }

pub fn pass_input_rect() -> Rect { Rect::from_xywh(562, 37, 178, 26) }
pub fn lock_unlock_rect() -> Rect { Rect::from_xywh(746, 37, 126, 26) }

// ============================================================================
// Locked Vault Overlay (`y = 68..554`)
// ============================================================================

pub fn locked_card_rect() -> Rect { Rect::from_xywh(210, 144, 460, 296) }
pub fn locked_info_rect() -> Rect { Rect::from_xywh(226, 158, 428, 206) }
pub fn unlock_main_rect() -> Rect { Rect::from_xywh(340, 380, 200, 36) }

// ============================================================================
// Left Column — Account Vault List (`x = 10..286`, `y = 76..544`)
// ============================================================================

pub fn search_input_rect() -> Rect { Rect::from_xywh(10, 76, 232, 26) }
pub fn clear_search_rect() -> Rect { Rect::from_xywh(246, 76, 40, 26) }

pub fn cat_all_rect() -> Rect { Rect::from_xywh(10, 108, 56, 24) }
pub fn cat_work_rect() -> Rect { Rect::from_xywh(70, 108, 66, 24) }
pub fn cat_cloud_rect() -> Rect { Rect::from_xywh(140, 108, 68, 24) }
pub fn cat_personal_rect() -> Rect { Rect::from_xywh(212, 108, 74, 24) }

pub fn account_row_rect(row: usize) -> Rect {
    Rect::from_xywh(10, 138 + (row as i32) * 61, 276, 58)
}

pub fn list_prev_rect() -> Rect { Rect::from_xywh(10, 514, 56, 26) }
pub fn list_next_rect() -> Rect { Rect::from_xywh(70, 514, 56, 26) }
pub fn new_form_rect() -> Rect { Rect::from_xywh(134, 514, 56, 26) }
pub fn dup_account_rect() -> Rect { Rect::from_xywh(194, 514, 44, 26) }
pub fn del_account_rect() -> Rect { Rect::from_xywh(242, 514, 44, 26) }

// ============================================================================
// Center Column — Active Token Stage & QR Card (`x = 304..600`, `y = 76..544`)
// ============================================================================

pub fn hero_card_rect() -> Rect { Rect::from_xywh(304, 76, 296, 214) }
/// Non-overlapping semantic readout sub-rect (above Copy / Counter buttons)
pub fn active_code_panel_rect() -> Rect { Rect::from_xywh(312, 82, 280, 162) }
pub fn ring_center() -> (i32, i32) { (552, 198) }
pub const RING_RADIUS: i32 = 32;

pub fn copy_code_rect() -> Rect { Rect::from_xywh(314, 252, 134, 28) }
pub fn counter_or_next_rect() -> Rect { Rect::from_xywh(454, 252, 136, 28) }

pub fn qr_card_rect() -> Rect { Rect::from_xywh(304, 298, 296, 244) }
pub fn show_qr_rect() -> Rect { Rect::from_xywh(494, 306, 96, 24) }
/// Non-overlapping QR display area (strictly below `show_qr_rect`)
pub fn qr_display_rect() -> Rect { Rect::from_xywh(316, 336, 272, 198) }

// ============================================================================
// Right Column — Account Editor & Provisioning (`x = 618..868`, `y = 76..544`)
// ============================================================================

pub fn edit_issuer_rect() -> Rect { Rect::from_xywh(618, 118, 250, 26) }
pub fn edit_account_rect() -> Rect { Rect::from_xywh(618, 166, 250, 26) }
pub fn edit_secret_rect() -> Rect { Rect::from_xywh(618, 214, 250, 26) }

pub fn gen_seed_rect() -> Rect { Rect::from_xywh(618, 246, 122, 24) }
pub fn import_uri_rect() -> Rect { Rect::from_xywh(746, 246, 122, 24) }

pub fn type_totp_rect() -> Rect { Rect::from_xywh(618, 286, 122, 24) }
pub fn type_hotp_rect() -> Rect { Rect::from_xywh(746, 286, 122, 24) }

pub fn algo_sha1_rect() -> Rect { Rect::from_xywh(618, 316, 122, 24) }
pub fn algo_sha256_rect() -> Rect { Rect::from_xywh(746, 316, 122, 24) }

pub fn digits_6_rect() -> Rect { Rect::from_xywh(618, 346, 122, 24) }
pub fn digits_8_rect() -> Rect { Rect::from_xywh(746, 346, 122, 24) }

pub fn period_30_rect() -> Rect { Rect::from_xywh(618, 376, 122, 24) }
pub fn period_60_rect() -> Rect { Rect::from_xywh(746, 376, 122, 24) }

pub fn form_cat_work_rect() -> Rect { Rect::from_xywh(618, 406, 80, 24) }
pub fn form_cat_cloud_rect() -> Rect { Rect::from_xywh(702, 406, 80, 24) }
pub fn form_cat_personal_rect() -> Rect { Rect::from_xywh(786, 406, 82, 24) }

pub fn add_account_rect() -> Rect { Rect::from_xywh(618, 444, 250, 28) }
pub fn update_account_rect() -> Rect { Rect::from_xywh(618, 478, 122, 26) }
pub fn clear_form_rect() -> Rect { Rect::from_xywh(746, 478, 122, 26) }
pub fn security_badge_rect() -> Rect { Rect::from_xywh(618, 512, 250, 30) }

// ============================================================================
// Pointer Hit-Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, locked: bool, visible_rows: usize) -> Option<UiTarget> {
    // Top toolbar
    if pass_input_rect().contains_point(x, y) {
        return Some(UiTarget::PassInput);
    }
    if lock_unlock_rect().contains_point(x, y) {
        return Some(UiTarget::LockUnlock);
    }
    if load_vault_rect().contains_point(x, y) {
        return Some(UiTarget::LoadVault);
    }

    if locked {
        if unlock_main_rect().contains_point(x, y) {
            return Some(UiTarget::UnlockMain);
        }
        return None;
    }

    let checks: &[(Rect, UiTarget)] = &[
        (save_vault_rect(), UiTarget::SaveVault),
        (export_json_rect(), UiTarget::ExportJson),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
        (live_clock_rect(), UiTarget::LiveClock),
        (step_10s_rect(), UiTarget::Step10s),
        (step_30s_rect(), UiTarget::Step30s),
        // Left column
        (search_input_rect(), UiTarget::SearchInput),
        (clear_search_rect(), UiTarget::ClearSearch),
        (cat_all_rect(), UiTarget::CatAll),
        (cat_work_rect(), UiTarget::CatWork),
        (cat_cloud_rect(), UiTarget::CatCloud),
        (cat_personal_rect(), UiTarget::CatPersonal),
        (list_prev_rect(), UiTarget::ListPrev),
        (list_next_rect(), UiTarget::ListNext),
        (new_form_rect(), UiTarget::NewForm),
        (dup_account_rect(), UiTarget::DupAccount),
        (del_account_rect(), UiTarget::DelAccount),
        // Center column
        (copy_code_rect(), UiTarget::CopyCode),
        (counter_or_next_rect(), UiTarget::CounterOrNext),
        (show_qr_rect(), UiTarget::ShowQr),
        // Right column
        (edit_issuer_rect(), UiTarget::EditIssuer),
        (edit_account_rect(), UiTarget::EditAccount),
        (edit_secret_rect(), UiTarget::EditSecret),
        (gen_seed_rect(), UiTarget::GenSeed),
        (import_uri_rect(), UiTarget::ImportUri),
        (type_totp_rect(), UiTarget::TypeTotp),
        (type_hotp_rect(), UiTarget::TypeHotp),
        (algo_sha1_rect(), UiTarget::AlgoSha1),
        (algo_sha256_rect(), UiTarget::AlgoSha256),
        (digits_6_rect(), UiTarget::Digits6),
        (digits_8_rect(), UiTarget::Digits8),
        (period_30_rect(), UiTarget::Period30),
        (period_60_rect(), UiTarget::Period60),
        (form_cat_work_rect(), UiTarget::FormCatWork),
        (form_cat_cloud_rect(), UiTarget::FormCatCloud),
        (form_cat_personal_rect(), UiTarget::FormCatPersonal),
        (add_account_rect(), UiTarget::AddAccount),
        (update_account_rect(), UiTarget::UpdateAccount),
        (clear_form_rect(), UiTarget::ClearForm),
    ];

    for &(rect, target) in checks {
        if rect.contains_point(x, y) {
            return Some(target);
        }
    }

    let rows = visible_rows.min(VISIBLE_ACCOUNTS);
    for row in 0..rows {
        if account_row_rect(row).contains_point(x, y) {
            return Some(UiTarget::AccountRow(row));
        }
    }

    None
}
