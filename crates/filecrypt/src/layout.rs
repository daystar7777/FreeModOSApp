//! FileCrypt — Deterministic pure-integer `880 x 580` at `(68, 46)` window layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.
//! Every interactive rect is mathematically non-overlapping and strictly inside `WIN_W x WIN_H`.

use gui_core::Rect;

use crate::model::Tab;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOPBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 38);
pub const SIDEBAR_RECT: Rect = Rect::from_xywh(0, 70, 268, 484);
pub const MAIN_RECT: Rect = Rect::from_xywh(268, 70, WIN_W - 268, 484);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const VISIBLE_FILE_ROWS: usize = 8;
pub const VISIBLE_AUDIT_ROWS: usize = 6;

pub const fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

// ============================================================================
// Top Bar (y = 37..65)
// ============================================================================

pub const fn tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(10, 37, 138, 28),
        1 => Rect::from_xywh(154, 37, 114, 28),
        _ => Rect::from_xywh(274, 37, 152, 28),
    }
}

pub const fn kdf_fast_rect() -> Rect { Rect::from_xywh(438, 37, 80, 28) }
pub const fn kdf_high_rect() -> Rect { Rect::from_xywh(522, 37, 80, 28) }
pub const fn refresh_home_rect() -> Rect { Rect::from_xywh(610, 37, 94, 28) }
pub const fn clear_keys_rect() -> Rect { Rect::from_xywh(708, 37, 80, 28) }
pub const fn reset_demo_rect() -> Rect { Rect::from_xywh(792, 37, 78, 28) }

// ============================================================================
// Left Sidebar (x = 0..268, y = 70..554)
// ============================================================================

pub const fn sidebar_heading_rect() -> Rect { Rect::from_xywh(8, 76, 252, 18) }

pub const fn scope_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 98, 52, 24),
        1 => Rect::from_xywh(64, 98, 60, 24),
        2 => Rect::from_xywh(128, 98, 60, 24),
        _ => Rect::from_xywh(192, 98, 68, 24),
    }
}

pub const fn filter_input_rect() -> Rect { Rect::from_xywh(8, 128, 212, 26) }
pub const fn filter_clear_rect() -> Rect { Rect::from_xywh(224, 128, 36, 26) }

pub const fn file_list_rect() -> Rect {
    Rect::from_xywh(8, 160, 252, (VISIBLE_FILE_ROWS as i32) * 33 - 2)
}

pub const fn file_row_rect(row: usize) -> Rect {
    Rect::from_xywh(8, 160 + (row as i32) * 33, 252, 31)
}

pub const fn file_prev_rect() -> Rect { Rect::from_xywh(8, 428, 58, 24) }
pub const fn file_page_label_rect() -> Rect { Rect::from_xywh(70, 428, 128, 24) }
pub const fn file_next_rect() -> Rect { Rect::from_xywh(202, 428, 58, 24) }

pub const fn target_path_rect() -> Rect { Rect::from_xywh(8, 476, 252, 26) }
pub const fn open_path_rect() -> Rect { Rect::from_xywh(8, 508, 80, 26) }
pub const fn sync_home_rect() -> Rect { Rect::from_xywh(92, 508, 86, 26) }
pub const fn new_note_rect() -> Rect { Rect::from_xywh(182, 508, 78, 26) }

// ============================================================================
// Tab 0: Encrypt / Decrypt (x = 278..870, y = 78..546)
// ============================================================================

pub const ENC_TARGET_CARD: Rect = Rect::from_xywh(278, 78, 592, 70);
pub const fn enc_target_info_rect() -> Rect { Rect::from_xywh(288, 84, 466, 58) }
pub const fn enc_verify_tag_rect() -> Rect { Rect::from_xywh(762, 84, 98, 26) }
pub const fn enc_tamper_test_rect() -> Rect { Rect::from_xywh(762, 114, 98, 26) }

pub const ENC_PASS_CARD: Rect = Rect::from_xywh(278, 154, 592, 158);
pub const fn passphrase_input_rect() -> Rect { Rect::from_xywh(372, 180, 320, 26) }
pub const fn gen_pass_rect() -> Rect { Rect::from_xywh(698, 180, 80, 26) }
pub const fn clear_pass_rect() -> Rect { Rect::from_xywh(784, 180, 76, 26) }
pub const fn confirm_input_rect() -> Rect { Rect::from_xywh(372, 212, 320, 26) }
pub const fn demo_key_rect() -> Rect { Rect::from_xywh(698, 212, 80, 26) }
pub const fn zeroize_all_rect() -> Rect { Rect::from_xywh(784, 212, 76, 26) }
pub const fn strength_label_rect() -> Rect { Rect::from_xywh(288, 244, 572, 24) }

pub const fn opt_require_confirm_rect() -> Rect { Rect::from_xywh(288, 274, 156, 26) }
pub const fn opt_bind_aad_rect() -> Rect { Rect::from_xywh(450, 274, 132, 26) }
pub const fn opt_save_home_rect() -> Rect { Rect::from_xywh(588, 274, 148, 26) }
pub const fn opt_auto_verify_rect() -> Rect { Rect::from_xywh(742, 274, 118, 26) }

pub const fn encrypt_btn_rect() -> Rect { Rect::from_xywh(278, 320, 152, 32) }
pub const fn decrypt_btn_rect() -> Rect { Rect::from_xywh(436, 320, 138, 32) }
pub const fn roundtrip_btn_rect() -> Rect { Rect::from_xywh(580, 320, 144, 32) }
pub const fn enc_export_audit_rect() -> Rect { Rect::from_xywh(730, 320, 140, 32) }

pub const ENC_INSPECTOR_CARD: Rect = Rect::from_xywh(278, 360, 592, 186);
pub const fn aead_inspector_label_rect() -> Rect { Rect::from_xywh(288, 384, 572, 120) }
pub const fn inspect_btn_rect() -> Rect { Rect::from_xywh(288, 512, 118, 26) }
pub const fn select_output_rect() -> Rect { Rect::from_xywh(412, 512, 120, 26) }
pub const fn goto_hash_rect() -> Rect { Rect::from_xywh(538, 512, 110, 26) }
pub const fn goto_shred_rect() -> Rect { Rect::from_xywh(654, 512, 112, 26) }
pub const fn copy_tag_rect() -> Rect { Rect::from_xywh(772, 512, 88, 26) }

// ============================================================================
// Tab 1: Hash & Sign (x = 278..870, y = 78..546)
// ============================================================================

pub const HASH_DIGEST_CARD: Rect = Rect::from_xywh(278, 78, 592, 136);
pub const fn hash_algo_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(288, 102, 92, 24),
        1 => Rect::from_xywh(386, 102, 108, 24),
        2 => Rect::from_xywh(500, 102, 82, 24),
        _ => Rect::from_xywh(588, 102, 118, 24),
    }
}
pub const fn recompute_hash_rect() -> Rect { Rect::from_xywh(712, 102, 148, 24) }
pub const fn digest_sha256_label_rect() -> Rect { Rect::from_xywh(288, 134, 506, 22) }
pub const fn copy_sha256_rect() -> Rect { Rect::from_xywh(800, 134, 60, 22) }
pub const fn digest_sha512_label_rect() -> Rect { Rect::from_xywh(288, 159, 506, 22) }
pub const fn copy_sha512_rect() -> Rect { Rect::from_xywh(800, 159, 60, 22) }
pub const fn digest_crc32_label_rect() -> Rect { Rect::from_xywh(288, 184, 506, 22) }
pub const fn copy_crc32_rect() -> Rect { Rect::from_xywh(800, 184, 60, 22) }

pub const HASH_COMPARE_CARD: Rect = Rect::from_xywh(278, 222, 592, 106);
pub const fn expected_hash_input_rect() -> Rect { Rect::from_xywh(288, 248, 398, 26) }
pub const fn fill_expected_rect() -> Rect { Rect::from_xywh(692, 248, 86, 26) }
pub const fn clear_expected_rect() -> Rect { Rect::from_xywh(784, 248, 76, 26) }
pub const fn compare_hash_rect() -> Rect { Rect::from_xywh(288, 282, 126, 28) }
pub const fn export_manifest_rect() -> Rect { Rect::from_xywh(420, 282, 174, 28) }
pub const fn verify_manifest_rect() -> Rect { Rect::from_xywh(600, 282, 126, 28) }
pub const fn mutate_expected_rect() -> Rect { Rect::from_xywh(732, 282, 128, 28) }

pub const HASH_HMAC_CARD: Rect = Rect::from_xywh(278, 336, 592, 210);
pub const fn hmac_key_input_rect() -> Rect { Rect::from_xywh(366, 364, 310, 26) }
pub const fn hmac_demo_key_rect() -> Rect { Rect::from_xywh(682, 364, 96, 26) }
pub const fn hmac_clear_key_rect() -> Rect { Rect::from_xywh(784, 364, 76, 26) }
pub const fn sign_mac_rect() -> Rect { Rect::from_xywh(288, 398, 120, 28) }
pub const fn verify_mac_rect() -> Rect { Rect::from_xywh(414, 398, 114, 28) }
pub const fn load_mac_rect() -> Rect { Rect::from_xywh(534, 398, 116, 28) }
pub const fn opt_hmac_fallback_rect() -> Rect { Rect::from_xywh(656, 398, 204, 28) }
pub const fn mac_inspector_label_rect() -> Rect { Rect::from_xywh(288, 432, 572, 72) }
pub const fn copy_mac_rect() -> Rect { Rect::from_xywh(288, 512, 116, 26) }
pub const fn hash_goto_enc_rect() -> Rect { Rect::from_xywh(410, 512, 134, 26) }
pub const fn hash_goto_shred_rect() -> Rect { Rect::from_xywh(550, 512, 146, 26) }
pub const fn hash_export_audit_rect() -> Rect { Rect::from_xywh(702, 512, 158, 26) }

// ============================================================================
// Tab 2: Secure Shred & Audit (x = 278..870, y = 78..546)
// ============================================================================

pub const SHRED_CARD: Rect = Rect::from_xywh(278, 78, 592, 194);
pub const fn shred_target_label_rect() -> Rect { Rect::from_xywh(288, 102, 572, 64) }
pub const fn shred_confirm_cb_rect() -> Rect { Rect::from_xywh(288, 172, 246, 26) }
pub const fn shred_unlink_cb_rect() -> Rect { Rect::from_xywh(540, 172, 174, 26) }
pub const fn shred_verify_cb_rect() -> Rect { Rect::from_xywh(720, 172, 140, 26) }
pub const fn stage_shred_rect() -> Rect { Rect::from_xywh(288, 204, 152, 28) }
pub const fn exec_shred_rect() -> Rect { Rect::from_xywh(446, 204, 166, 28) }
pub const fn verify_shred_rect() -> Rect { Rect::from_xywh(618, 204, 128, 28) }
pub const fn disarm_shred_rect() -> Rect { Rect::from_xywh(752, 204, 108, 28) }
pub const fn shred_receipt_label_rect() -> Rect { Rect::from_xywh(288, 240, 572, 24) }

pub const AUDIT_CARD: Rect = Rect::from_xywh(278, 280, 592, 266);
pub const fn audit_filter_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(288, 306, 48, 26),
        1 => Rect::from_xywh(340, 306, 56, 26),
        2 => Rect::from_xywh(400, 306, 78, 26),
        _ => Rect::from_xywh(482, 306, 58, 26),
    }
}
pub const fn audit_prev_rect() -> Rect { Rect::from_xywh(546, 306, 60, 26) }
pub const fn audit_next_rect() -> Rect { Rect::from_xywh(610, 306, 60, 26) }
pub const fn audit_clear_rect() -> Rect { Rect::from_xywh(674, 306, 74, 26) }
pub const fn audit_export_top_rect() -> Rect { Rect::from_xywh(752, 306, 108, 26) }

pub const fn audit_list_rect() -> Rect {
    Rect::from_xywh(288, 338, 572, (VISIBLE_AUDIT_ROWS as i32) * 28 - 2)
}

pub const fn audit_row_rect(row: usize) -> Rect {
    Rect::from_xywh(288, 338 + (row as i32) * 28, 572, 26)
}

pub const fn audit_path_input_rect() -> Rect { Rect::from_xywh(288, 512, 310, 26) }
pub const fn write_audit_btn_rect() -> Rect { Rect::from_xywh(604, 512, 132, 26) }
pub const fn audit_goto_enc_rect() -> Rect { Rect::from_xywh(742, 512, 118, 26) }

// ============================================================================
// Interactive Hit-Test Targets
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top bar
    Tab(usize),
    KdfFast,
    KdfHigh,
    RefreshHome,
    ClearKeys,
    ResetDemo,

    // Sidebar
    Scope(usize),
    FilterInput,
    FilterClear,
    FileRow(usize),
    FilePrev,
    FileNext,
    TargetPathInput,
    OpenPath,
    SyncHome,
    NewNote,

    // Tab 0: Encrypt / Decrypt
    EncVerifyTag,
    EncTamperTest,
    PassphraseInput,
    GenPass,
    ClearPass,
    ConfirmInput,
    DemoKey,
    ZeroizeAll,
    OptRequireConfirm,
    OptBindAad,
    OptSaveHome,
    OptAutoVerify,
    EncryptBtn,
    DecryptBtn,
    RoundTripBtn,
    EncExportAudit,
    InspectBtn,
    SelectOutputBtn,
    GotoHashBtn,
    GotoShredBtn,
    CopyTagBtn,

    // Tab 1: Hash & Sign
    HashAlgo(usize),
    RecomputeHash,
    CopySha256,
    CopySha512,
    CopyCrc32,
    ExpectedHashInput,
    FillExpected,
    ClearExpected,
    CompareHash,
    ExportManifest,
    VerifyManifest,
    MutateExpected,
    HmacKeyInput,
    HmacDemoKey,
    HmacClearKey,
    SignMac,
    VerifyMac,
    LoadMac,
    OptHmacFallback,
    CopyMac,
    HashGotoEnc,
    HashGotoShred,
    HashExportAudit,

    // Tab 2: Secure Shred & Audit
    ShredConfirmCb,
    ShredUnlinkCb,
    ShredVerifyCb,
    StageShredBtn,
    ExecShredBtn,
    VerifyShredBtn,
    DisarmShredBtn,
    AuditFilter(usize),
    AuditPrev,
    AuditNext,
    AuditClear,
    AuditExportTop,
    AuditRow(usize),
    AuditPathInput,
    WriteAuditBtn,
    AuditGotoEnc,
}

pub fn hit_ui(
    x: i32,
    y: i32,
    tab: Tab,
    visible_files: usize,
    visible_audit: usize,
) -> Option<UiTarget> {
    // Top bar
    for i in 0..3 {
        if tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tab(i));
        }
    }
    if kdf_fast_rect().contains_point(x, y) { return Some(UiTarget::KdfFast); }
    if kdf_high_rect().contains_point(x, y) { return Some(UiTarget::KdfHigh); }
    if refresh_home_rect().contains_point(x, y) { return Some(UiTarget::RefreshHome); }
    if clear_keys_rect().contains_point(x, y) { return Some(UiTarget::ClearKeys); }
    if reset_demo_rect().contains_point(x, y) { return Some(UiTarget::ResetDemo); }

    // Sidebar
    for i in 0..4 {
        if scope_rect(i).contains_point(x, y) {
            return Some(UiTarget::Scope(i));
        }
    }
    if filter_input_rect().contains_point(x, y) { return Some(UiTarget::FilterInput); }
    if filter_clear_rect().contains_point(x, y) { return Some(UiTarget::FilterClear); }
    for row in 0..visible_files.min(VISIBLE_FILE_ROWS) {
        if file_row_rect(row).contains_point(x, y) {
            return Some(UiTarget::FileRow(row));
        }
    }
    if file_prev_rect().contains_point(x, y) { return Some(UiTarget::FilePrev); }
    if file_next_rect().contains_point(x, y) { return Some(UiTarget::FileNext); }
    if target_path_rect().contains_point(x, y) { return Some(UiTarget::TargetPathInput); }
    if open_path_rect().contains_point(x, y) { return Some(UiTarget::OpenPath); }
    if sync_home_rect().contains_point(x, y) { return Some(UiTarget::SyncHome); }
    if new_note_rect().contains_point(x, y) { return Some(UiTarget::NewNote); }

    // Tab-specific main pane
    match tab {
        Tab::EncryptDecrypt => {
            if enc_verify_tag_rect().contains_point(x, y) { return Some(UiTarget::EncVerifyTag); }
            if enc_tamper_test_rect().contains_point(x, y) { return Some(UiTarget::EncTamperTest); }
            if passphrase_input_rect().contains_point(x, y) { return Some(UiTarget::PassphraseInput); }
            if gen_pass_rect().contains_point(x, y) { return Some(UiTarget::GenPass); }
            if clear_pass_rect().contains_point(x, y) { return Some(UiTarget::ClearPass); }
            if confirm_input_rect().contains_point(x, y) { return Some(UiTarget::ConfirmInput); }
            if demo_key_rect().contains_point(x, y) { return Some(UiTarget::DemoKey); }
            if zeroize_all_rect().contains_point(x, y) { return Some(UiTarget::ZeroizeAll); }
            if opt_require_confirm_rect().contains_point(x, y) { return Some(UiTarget::OptRequireConfirm); }
            if opt_bind_aad_rect().contains_point(x, y) { return Some(UiTarget::OptBindAad); }
            if opt_save_home_rect().contains_point(x, y) { return Some(UiTarget::OptSaveHome); }
            if opt_auto_verify_rect().contains_point(x, y) { return Some(UiTarget::OptAutoVerify); }
            if encrypt_btn_rect().contains_point(x, y) { return Some(UiTarget::EncryptBtn); }
            if decrypt_btn_rect().contains_point(x, y) { return Some(UiTarget::DecryptBtn); }
            if roundtrip_btn_rect().contains_point(x, y) { return Some(UiTarget::RoundTripBtn); }
            if enc_export_audit_rect().contains_point(x, y) { return Some(UiTarget::EncExportAudit); }
            if inspect_btn_rect().contains_point(x, y) { return Some(UiTarget::InspectBtn); }
            if select_output_rect().contains_point(x, y) { return Some(UiTarget::SelectOutputBtn); }
            if goto_hash_rect().contains_point(x, y) { return Some(UiTarget::GotoHashBtn); }
            if goto_shred_rect().contains_point(x, y) { return Some(UiTarget::GotoShredBtn); }
            if copy_tag_rect().contains_point(x, y) { return Some(UiTarget::CopyTagBtn); }
        }
        Tab::HashSign => {
            for i in 0..4 {
                if hash_algo_rect(i).contains_point(x, y) {
                    return Some(UiTarget::HashAlgo(i));
                }
            }
            if recompute_hash_rect().contains_point(x, y) { return Some(UiTarget::RecomputeHash); }
            if copy_sha256_rect().contains_point(x, y) { return Some(UiTarget::CopySha256); }
            if copy_sha512_rect().contains_point(x, y) { return Some(UiTarget::CopySha512); }
            if copy_crc32_rect().contains_point(x, y) { return Some(UiTarget::CopyCrc32); }
            if expected_hash_input_rect().contains_point(x, y) { return Some(UiTarget::ExpectedHashInput); }
            if fill_expected_rect().contains_point(x, y) { return Some(UiTarget::FillExpected); }
            if clear_expected_rect().contains_point(x, y) { return Some(UiTarget::ClearExpected); }
            if compare_hash_rect().contains_point(x, y) { return Some(UiTarget::CompareHash); }
            if export_manifest_rect().contains_point(x, y) { return Some(UiTarget::ExportManifest); }
            if verify_manifest_rect().contains_point(x, y) { return Some(UiTarget::VerifyManifest); }
            if mutate_expected_rect().contains_point(x, y) { return Some(UiTarget::MutateExpected); }
            if hmac_key_input_rect().contains_point(x, y) { return Some(UiTarget::HmacKeyInput); }
            if hmac_demo_key_rect().contains_point(x, y) { return Some(UiTarget::HmacDemoKey); }
            if hmac_clear_key_rect().contains_point(x, y) { return Some(UiTarget::HmacClearKey); }
            if sign_mac_rect().contains_point(x, y) { return Some(UiTarget::SignMac); }
            if verify_mac_rect().contains_point(x, y) { return Some(UiTarget::VerifyMac); }
            if load_mac_rect().contains_point(x, y) { return Some(UiTarget::LoadMac); }
            if opt_hmac_fallback_rect().contains_point(x, y) { return Some(UiTarget::OptHmacFallback); }
            if copy_mac_rect().contains_point(x, y) { return Some(UiTarget::CopyMac); }
            if hash_goto_enc_rect().contains_point(x, y) { return Some(UiTarget::HashGotoEnc); }
            if hash_goto_shred_rect().contains_point(x, y) { return Some(UiTarget::HashGotoShred); }
            if hash_export_audit_rect().contains_point(x, y) { return Some(UiTarget::HashExportAudit); }
        }
        Tab::ShredAudit => {
            if shred_confirm_cb_rect().contains_point(x, y) { return Some(UiTarget::ShredConfirmCb); }
            if shred_unlink_cb_rect().contains_point(x, y) { return Some(UiTarget::ShredUnlinkCb); }
            if shred_verify_cb_rect().contains_point(x, y) { return Some(UiTarget::ShredVerifyCb); }
            if stage_shred_rect().contains_point(x, y) { return Some(UiTarget::StageShredBtn); }
            if exec_shred_rect().contains_point(x, y) { return Some(UiTarget::ExecShredBtn); }
            if verify_shred_rect().contains_point(x, y) { return Some(UiTarget::VerifyShredBtn); }
            if disarm_shred_rect().contains_point(x, y) { return Some(UiTarget::DisarmShredBtn); }
            for i in 0..4 {
                if audit_filter_rect(i).contains_point(x, y) {
                    return Some(UiTarget::AuditFilter(i));
                }
            }
            if audit_prev_rect().contains_point(x, y) { return Some(UiTarget::AuditPrev); }
            if audit_next_rect().contains_point(x, y) { return Some(UiTarget::AuditNext); }
            if audit_clear_rect().contains_point(x, y) { return Some(UiTarget::AuditClear); }
            if audit_export_top_rect().contains_point(x, y) { return Some(UiTarget::AuditExportTop); }
            for row in 0..visible_audit.min(VISIBLE_AUDIT_ROWS) {
                if audit_row_rect(row).contains_point(x, y) {
                    return Some(UiTarget::AuditRow(row));
                }
            }
            if audit_path_input_rect().contains_point(x, y) { return Some(UiTarget::AuditPathInput); }
            if write_audit_btn_rect().contains_point(x, y) { return Some(UiTarget::WriteAuditBtn); }
            if audit_goto_enc_rect().contains_point(x, y) { return Some(UiTarget::AuditGotoEnc); }
        }
    }

    None
}
