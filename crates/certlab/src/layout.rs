//! Deterministic pure-integer `880 x 580` at `(68, 46)` workbench layout for CertLab.
//! Shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.
//! Every interactive and semantic rect is strictly inside `(0..880, 32..580)` with ZERO overlaps.
#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

use crate::engine::Tab;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const TOPBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 38);
pub const SIDEBAR_RECT: Rect = Rect::from_xywh(0, 70, 236, 482);
pub const WORKSPACE_RECT: Rect = Rect::from_xywh(236, 70, WIN_W - 236, 482);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 28, WIN_W, 28);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top bar
    TabX509,
    TabJwt,
    TabSshPwd,
    ResetDemo,
    ExportMd,
    ExportPdf,
    ExportJson,

    // Persistent Left Vault
    CertPreset(usize),
    CertPathInput,
    LoadCertFile,
    ScanHomeCerts,
    JwtPreset(usize),
    SshPreset(usize),
    GenDemoSsh,
    PwdPreset(usize),
    LoadDemoSecret,
    WipeSecrets,

    // Tab 1: X.509 / PEM
    CertScrollArea,
    CertViewFields,
    CertViewDer,
    CertViewPem,
    CertVerifyChain,
    CertCopySha256,
    CertSavePem,
    CertRow(usize),
    CertScrollUp,
    CertScrollDown,
    CertCheckExpiry,
    CertExportMd,
    CertPrev,
    CertNext,

    // Tab 2: JWT / HS256
    JwtTokenInput,
    JwtDecodeBtn,
    JwtTamperBtn,
    JwtSecretInput,
    JwtVerifyBtn,
    JwtDemoKeyBtn,
    JwtClearKeyBtn,
    JwtViewDecoded,
    JwtViewAudit,
    JwtSignBtn,
    JwtScrollUp,
    JwtScrollDown,
    JwtCopyClaims,
    JwtJsonScroll,
    JwtHeaderRow(usize),
    JwtClaimRow(usize),

    // Tab 3: SSH & Password
    SshKeyInput,
    SshParseBtn,
    SshGenBtn,
    SshRow(usize),
    SshLoadEd25519,
    SshLoadRsa2048,
    SshCopySha256,
    SshCopyMd5,
    SshSavePub,
    PwdInput,
    PwdAuditBtn,
    PwdClearBtn,
    PwdGenStrongBtn,
    PwdCheckRow(usize),
    PwdSampleWeak,
    PwdSampleFair,
    PwdSampleStrong,
    PwdWipeBtn,
}

// ============================================================================
// Top Navigation & Export Bar (`y = 38..64`, `h = 26`, inside `0..880`)
// ============================================================================

pub fn tab_x509_rect() -> Rect { Rect::from_xywh(10, 38, 122, 26) }
pub fn tab_jwt_rect() -> Rect { Rect::from_xywh(138, 38, 122, 26) }
pub fn tab_ssh_pwd_rect() -> Rect { Rect::from_xywh(266, 38, 138, 26) }
pub fn shield_pill_rect() -> Rect { Rect::from_xywh(410, 38, 70, 26) }
pub fn reset_demo_rect() -> Rect { Rect::from_xywh(486, 38, 86, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(578, 38, 92, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(676, 38, 94, 26) }
pub fn export_json_rect() -> Rect { Rect::from_xywh(776, 38, 94, 26) }

// ============================================================================
// Persistent Left Security Vault (`x = 0..236`, `y = 70..552`)
// ============================================================================

pub fn cert_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(10, 92 + (idx as i32) * 29, 216, 26)
}
pub fn cert_path_input_rect() -> Rect { Rect::from_xywh(10, 181, 216, 24) }
pub fn load_cert_btn_rect() -> Rect { Rect::from_xywh(10, 209, 105, 24) }
pub fn scan_home_btn_rect() -> Rect { Rect::from_xywh(121, 209, 105, 24) }

pub fn jwt_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(10, 262 + (idx as i32) * 29, 216, 26)
}

pub fn ssh_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(10, 376 + (idx as i32) * 29, 216, 26)
}
pub fn gen_demo_ssh_rect() -> Rect { Rect::from_xywh(10, 435, 216, 24) }

pub fn pwd_preset_rect(idx: usize) -> Rect {
    let widths = [69, 69, 70];
    let xs = [10, 83, 156];
    let i = idx.min(2);
    Rect::from_xywh(xs[i], 483, widths[i], 24)
}
pub fn load_demo_secret_rect() -> Rect { Rect::from_xywh(10, 513, 105, 24) }
pub fn wipe_secrets_rect() -> Rect { Rect::from_xywh(121, 513, 105, 24) }

// ============================================================================
// Tab 1: X.509 / PEM Certificate Inspector (`x = 236..880`, `y = 70..552`)
// ============================================================================

pub fn cert_banner_rect() -> Rect { Rect::from_xywh(246, 78, 624, 62) }

pub fn cert_view_fields_rect() -> Rect { Rect::from_xywh(246, 148, 76, 26) }
pub fn cert_view_der_rect() -> Rect { Rect::from_xywh(328, 148, 94, 26) }
pub fn cert_view_pem_rect() -> Rect { Rect::from_xywh(428, 148, 94, 26) }
pub fn cert_verify_chain_rect() -> Rect { Rect::from_xywh(528, 148, 106, 26) }
pub fn cert_copy_sha256_rect() -> Rect { Rect::from_xywh(640, 148, 114, 26) }
pub fn cert_save_pem_rect() -> Rect { Rect::from_xywh(760, 148, 110, 26) }

pub const CERT_VISIBLE_ROWS: usize = 10;

pub fn cert_table_card_rect() -> Rect { Rect::from_xywh(246, 180, 624, 238) }
pub fn cert_row_rect(row: usize) -> Rect {
    Rect::from_xywh(252, 184 + (row as i32) * 23, 612, 21)
}

pub fn cert_scroll_up_rect() -> Rect { Rect::from_xywh(246, 424, 86, 26) }
pub fn cert_scroll_down_rect() -> Rect { Rect::from_xywh(338, 424, 94, 26) }
pub fn cert_check_expiry_rect() -> Rect { Rect::from_xywh(438, 424, 110, 26) }
pub fn cert_export_md_rect() -> Rect { Rect::from_xywh(554, 424, 122, 26) }
pub fn cert_prev_rect() -> Rect { Rect::from_xywh(682, 424, 91, 26) }
pub fn cert_next_rect() -> Rect { Rect::from_xywh(779, 424, 91, 26) }

pub fn cert_detail_box_rect() -> Rect { Rect::from_xywh(246, 456, 624, 88) }

// ============================================================================
// Tab 2: JWT Decoder & HS256 Verifier (`x = 236..880`, `y = 70..552`)
// ============================================================================

pub fn jwt_banner_rect() -> Rect { Rect::from_xywh(246, 78, 624, 56) }

pub fn jwt_token_input_rect() -> Rect { Rect::from_xywh(294, 142, 396, 26) }
pub fn jwt_decode_btn_rect() -> Rect { Rect::from_xywh(696, 142, 82, 26) }
pub fn jwt_tamper_btn_rect() -> Rect { Rect::from_xywh(784, 142, 86, 26) }

pub fn jwt_secret_input_rect() -> Rect { Rect::from_xywh(306, 174, 294, 26) }
pub fn jwt_verify_btn_rect() -> Rect { Rect::from_xywh(606, 174, 108, 26) }
pub fn jwt_demo_key_btn_rect() -> Rect { Rect::from_xywh(720, 174, 78, 26) }
pub fn jwt_clear_key_btn_rect() -> Rect { Rect::from_xywh(804, 174, 66, 26) }

pub fn jwt_view_decoded_rect() -> Rect { Rect::from_xywh(246, 208, 114, 24) }
pub fn jwt_view_audit_rect() -> Rect { Rect::from_xywh(366, 208, 116, 24) }
pub fn jwt_sign_btn_rect() -> Rect { Rect::from_xywh(488, 208, 98, 24) }
pub fn jwt_scroll_up_rect() -> Rect { Rect::from_xywh(592, 208, 82, 24) }
pub fn jwt_scroll_down_rect() -> Rect { Rect::from_xywh(680, 208, 92, 24) }
pub fn jwt_copy_claims_rect() -> Rect { Rect::from_xywh(778, 208, 92, 24) }

pub fn jwt_left_card_rect() -> Rect { Rect::from_xywh(246, 238, 302, 224) }
pub fn jwt_right_card_rect() -> Rect { Rect::from_xywh(556, 238, 314, 224) }
pub fn jwt_hdr_list_rect() -> Rect { Rect::from_xywh(252, 240, 290, 22) }
pub fn jwt_claims_list_rect() -> Rect { Rect::from_xywh(562, 240, 302, 22) }

pub fn jwt_header_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(252, 264 + (idx as i32) * 23, 290, 21)
}
pub fn jwt_header_json_rect() -> Rect { Rect::from_xywh(252, 360, 290, 96) }

pub fn jwt_claim_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(562, 264 + (idx as i32) * 24, 302, 22)
}

pub fn jwt_detail_box_rect() -> Rect { Rect::from_xywh(246, 468, 624, 76) }

// ============================================================================
// Tab 3: SSH Key Fingerprint & Password Entropy Auditor (`x = 236..880`, `y = 70..552`)
// ============================================================================

pub fn ssh_card_rect() -> Rect { Rect::from_xywh(246, 78, 624, 224) }
pub fn ssh_list_hdr_rect() -> Rect { Rect::from_xywh(254, 80, 608, 22) }
pub fn ssh_key_input_rect() -> Rect { Rect::from_xywh(254, 104, 404, 26) }
pub fn ssh_parse_btn_rect() -> Rect { Rect::from_xywh(664, 104, 92, 26) }
pub fn ssh_gen_btn_rect() -> Rect { Rect::from_xywh(762, 104, 100, 26) }

pub fn ssh_row_rect(idx: usize) -> Rect {
    Rect::from_xywh(254, 136 + (idx as i32) * 25, 608, 23)
}

pub fn ssh_load_ed25519_rect() -> Rect { Rect::from_xywh(254, 266, 110, 26) }
pub fn ssh_load_rsa2048_rect() -> Rect { Rect::from_xywh(370, 266, 114, 26) }
pub fn ssh_copy_sha256_rect() -> Rect { Rect::from_xywh(490, 266, 114, 26) }
pub fn ssh_copy_md5_rect() -> Rect { Rect::from_xywh(610, 266, 104, 26) }
pub fn ssh_save_pub_rect() -> Rect { Rect::from_xywh(720, 266, 142, 26) }

pub fn pwd_card_rect() -> Rect { Rect::from_xywh(246, 310, 624, 234) }
pub fn pwd_list_hdr_rect() -> Rect { Rect::from_xywh(254, 312, 608, 22) }
pub fn pwd_input_rect() -> Rect { Rect::from_xywh(330, 336, 306, 26) }
pub fn pwd_audit_btn_rect() -> Rect { Rect::from_xywh(642, 336, 66, 26) }
pub fn pwd_clear_btn_rect() -> Rect { Rect::from_xywh(714, 336, 64, 26) }
pub fn pwd_gen_strong_btn_rect() -> Rect { Rect::from_xywh(784, 336, 78, 26) }

pub fn pwd_meter_rect() -> Rect { Rect::from_xywh(254, 368, 608, 26) }

pub fn pwd_check_row_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(254 + col * 308, 400 + row * 25, 300, 23)
}

pub fn pwd_sample_weak_rect() -> Rect { Rect::from_xywh(254, 480, 146, 26) }
pub fn pwd_sample_fair_rect() -> Rect { Rect::from_xywh(406, 480, 152, 26) }
pub fn pwd_sample_strong_rect() -> Rect { Rect::from_xywh(564, 480, 152, 26) }
pub fn pwd_wipe_btn_rect() -> Rect { Rect::from_xywh(722, 480, 140, 26) }

pub fn pwd_shield_banner_rect() -> Rect { Rect::from_xywh(254, 512, 608, 24) }

// ============================================================================
// Pointer Hit-Testing (strictly mirrors semantic & rendered rects)
// ============================================================================

pub fn hit_ui(x: i32, y: i32, tab: Tab) -> Option<UiTarget> {
    // 1. Top bar
    let top_pairs = [
        (tab_x509_rect(), UiTarget::TabX509),
        (tab_jwt_rect(), UiTarget::TabJwt),
        (tab_ssh_pwd_rect(), UiTarget::TabSshPwd),
        (reset_demo_rect(), UiTarget::ResetDemo),
        (export_md_rect(), UiTarget::ExportMd),
        (export_pdf_rect(), UiTarget::ExportPdf),
        (export_json_rect(), UiTarget::ExportJson),
    ];
    for &(r, t) in &top_pairs {
        if r.contains_point(x, y) {
            return Some(t);
        }
    }

    // 2. Left Vault
    for i in 0..3 {
        if cert_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::CertPreset(i));
        }
        if jwt_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::JwtPreset(i));
        }
        if pwd_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::PwdPreset(i));
        }
    }
    for i in 0..2 {
        if ssh_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::SshPreset(i));
        }
    }
    let side_pairs = [
        (cert_path_input_rect(), UiTarget::CertPathInput),
        (load_cert_btn_rect(), UiTarget::LoadCertFile),
        (scan_home_btn_rect(), UiTarget::ScanHomeCerts),
        (gen_demo_ssh_rect(), UiTarget::GenDemoSsh),
        (load_demo_secret_rect(), UiTarget::LoadDemoSecret),
        (wipe_secrets_rect(), UiTarget::WipeSecrets),
    ];
    for &(r, t) in &side_pairs {
        if r.contains_point(x, y) {
            return Some(t);
        }
    }

    // 3. Active Tab Workspace
    match tab {
        Tab::X509 => {
            let btns = [
                (cert_banner_rect(), UiTarget::CertScrollArea),
                (cert_view_fields_rect(), UiTarget::CertViewFields),
                (cert_view_der_rect(), UiTarget::CertViewDer),
                (cert_view_pem_rect(), UiTarget::CertViewPem),
                (cert_verify_chain_rect(), UiTarget::CertVerifyChain),
                (cert_copy_sha256_rect(), UiTarget::CertCopySha256),
                (cert_save_pem_rect(), UiTarget::CertSavePem),
                (cert_scroll_up_rect(), UiTarget::CertScrollUp),
                (cert_scroll_down_rect(), UiTarget::CertScrollDown),
                (cert_check_expiry_rect(), UiTarget::CertCheckExpiry),
                (cert_export_md_rect(), UiTarget::CertExportMd),
                (cert_prev_rect(), UiTarget::CertPrev),
                (cert_next_rect(), UiTarget::CertNext),
            ];
            for &(r, t) in &btns {
                if r.contains_point(x, y) {
                    return Some(t);
                }
            }
            for i in 0..CERT_VISIBLE_ROWS {
                if cert_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::CertRow(i));
                }
            }
        }
        Tab::Jwt => {
            let btns = [
                (jwt_token_input_rect(), UiTarget::JwtTokenInput),
                (jwt_decode_btn_rect(), UiTarget::JwtDecodeBtn),
                (jwt_tamper_btn_rect(), UiTarget::JwtTamperBtn),
                (jwt_secret_input_rect(), UiTarget::JwtSecretInput),
                (jwt_verify_btn_rect(), UiTarget::JwtVerifyBtn),
                (jwt_demo_key_btn_rect(), UiTarget::JwtDemoKeyBtn),
                (jwt_clear_key_btn_rect(), UiTarget::JwtClearKeyBtn),
                (jwt_view_decoded_rect(), UiTarget::JwtViewDecoded),
                (jwt_view_audit_rect(), UiTarget::JwtViewAudit),
                (jwt_sign_btn_rect(), UiTarget::JwtSignBtn),
                (jwt_scroll_up_rect(), UiTarget::JwtScrollUp),
                (jwt_scroll_down_rect(), UiTarget::JwtScrollDown),
                (jwt_copy_claims_rect(), UiTarget::JwtCopyClaims),
                (jwt_header_json_rect(), UiTarget::JwtJsonScroll),
            ];
            for &(r, t) in &btns {
                if r.contains_point(x, y) {
                    return Some(t);
                }
            }
            for i in 0..4 {
                if jwt_header_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::JwtHeaderRow(i));
                }
            }
            for i in 0..8 {
                if jwt_claim_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::JwtClaimRow(i));
                }
            }
        }
        Tab::SshPwd => {
            let btns = [
                (ssh_key_input_rect(), UiTarget::SshKeyInput),
                (ssh_parse_btn_rect(), UiTarget::SshParseBtn),
                (ssh_gen_btn_rect(), UiTarget::SshGenBtn),
                (ssh_load_ed25519_rect(), UiTarget::SshLoadEd25519),
                (ssh_load_rsa2048_rect(), UiTarget::SshLoadRsa2048),
                (ssh_copy_sha256_rect(), UiTarget::SshCopySha256),
                (ssh_copy_md5_rect(), UiTarget::SshCopyMd5),
                (ssh_save_pub_rect(), UiTarget::SshSavePub),
                (pwd_input_rect(), UiTarget::PwdInput),
                (pwd_audit_btn_rect(), UiTarget::PwdAuditBtn),
                (pwd_clear_btn_rect(), UiTarget::PwdClearBtn),
                (pwd_gen_strong_btn_rect(), UiTarget::PwdGenStrongBtn),
                (pwd_sample_weak_rect(), UiTarget::PwdSampleWeak),
                (pwd_sample_fair_rect(), UiTarget::PwdSampleFair),
                (pwd_sample_strong_rect(), UiTarget::PwdSampleStrong),
                (pwd_wipe_btn_rect(), UiTarget::PwdWipeBtn),
            ];
            for &(r, t) in &btns {
                if r.contains_point(x, y) {
                    return Some(t);
                }
            }
            for i in 0..5 {
                if ssh_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::SshRow(i));
                }
            }
            for i in 0..6 {
                if pwd_check_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::PwdCheckRow(i));
                }
            }
        }
    }

    None
}
