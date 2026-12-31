#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! Deterministic pixel layout and hit-testing for KeyVault Password Manager (820x560 window).
//! Compiles on both host (`cargo test`) and FreeModOS (`target_os = "none"`).

use gui_core::Rect;

use crate::engine::{ActiveView, Category, VaultState};

pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_ROWS: usize = 7;

/// Reserved root `NID_APP_CTL` (`id=1`) semantic command controller rect in the titlebar band.
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, (WIN_W as i32) - 88, 24);

// Bottom status bar (y = 530..559)
pub const STATUS_BAR: Rect = Rect::new(1, 530, WIN_W as i32 - 1, WIN_H as i32 - 1);
pub const STATUS_LEFT_RECT: Rect = Rect::new(12, 534, 540, 555);
pub const STATUS_RIGHT_RECT: Rect = Rect::new(548, 534, 808, 555);

// ---------------------------------------------------------------------------
// Left Sidebar (x = 1..174, y = 32..530) — visible whenever unlocked
// ---------------------------------------------------------------------------
pub const SIDEBAR_PANEL: Rect = Rect::new(1, TITLEBAR_H, 174, 530);
pub const SIDEBAR_BRAND: Rect = Rect::from_xywh(12, 42, 150, 40);
pub const SIDEBAR_GEN_TAB: Rect = Rect::from_xywh(10, 326, 154, 34);
pub const SIDEBAR_VAULT_BADGE: Rect = Rect::from_xywh(10, 418, 154, 52);
pub const SIDEBAR_LOCK_BTN: Rect = Rect::from_xywh(10, 480, 154, 36);

pub const fn category_tab_rect(cat: Category) -> Rect {
    let idx = match cat {
        Category::All => 0,
        Category::Logins => 1,
        Category::Developer => 2,
        Category::Network => 3,
        Category::Notes => 4,
    };
    Rect::from_xywh(10, 112 + idx * 36, 154, 32)
}

// ---------------------------------------------------------------------------
// Middle Credential List Pane (x = 175..434, y = 32..530) — Vault View
// ---------------------------------------------------------------------------
pub const LIST_COLUMN: Rect = Rect::new(175, TITLEBAR_H, 434, 530);
pub const SEARCH_BOX: Rect = Rect::from_xywh(184, 42, 240, 32);
pub const SEARCH_CLEAR_BTN: Rect = Rect::from_xywh(398, 46, 22, 24);
pub const LIST_HEADER_RECT: Rect = Rect::from_xywh(184, 80, 240, 20);
pub const LIST_PANEL: Rect = Rect::from_xywh(184, 104, 240, 414);
pub const LIST_SCROLLBAR: Rect = Rect::new(416, 110, 423, 512);

pub const fn list_row_rect(slot: usize) -> Rect {
    Rect::from_xywh(188, 110 + (slot as i32) * 58, 224, 54)
}

// ---------------------------------------------------------------------------
// Right Inspector Pane (x = 435..819, y = 32..530) — Vault View
// ---------------------------------------------------------------------------
pub const BTN_NEW_ENTRY: Rect = Rect::from_xywh(446, 42, 108, 32);
pub const BTN_SAVE_VAULT: Rect = Rect::from_xywh(562, 42, 116, 32);
pub const BTN_DELETE_ENTRY: Rect = Rect::from_xywh(686, 42, 120, 32);

pub const INSPECTOR_CARD: Rect = Rect::from_xywh(446, 84, 360, 434);
pub const BTN_ENTRY_CATEGORY: Rect = Rect::from_xywh(690, 91, 106, 22);
pub const INPUT_TITLE: Rect = Rect::from_xywh(456, 116, 340, 32);

pub const INPUT_USERNAME: Rect = Rect::from_xywh(456, 174, 244, 32);
pub const BTN_COPY_USER: Rect = Rect::from_xywh(706, 174, 90, 32);

pub const STRENGTH_BADGE_RECT: Rect = Rect::from_xywh(636, 212, 160, 18);
pub const INPUT_PASSWORD: Rect = Rect::from_xywh(456, 232, 180, 32);
pub const BTN_REVEAL: Rect = Rect::from_xywh(642, 232, 66, 32);
pub const BTN_COPY_PASS: Rect = Rect::from_xywh(714, 232, 82, 32);

pub const INPUT_URL: Rect = Rect::from_xywh(456, 290, 340, 32);
pub const INPUT_NOTES: Rect = Rect::from_xywh(456, 348, 340, 112);

pub const INSPECTOR_HINT_RECT: Rect = Rect::from_xywh(456, 474, 200, 30);
pub const BTN_FILL_STRONG: Rect = Rect::from_xywh(662, 474, 134, 30);

// ---------------------------------------------------------------------------
// Generator View (x = 175..819, y = 32..530)
// ---------------------------------------------------------------------------
pub const GEN_HEADER_RECT: Rect = Rect::from_xywh(196, 42, 602, 42);
pub const GEN_PREVIEW_CARD: Rect = Rect::from_xywh(196, 92, 602, 108);
pub const GEN_PREVIEW_BOX: Rect = Rect::from_xywh(212, 106, 480, 44);
pub const GEN_BTN_MASK: Rect = Rect::from_xywh(700, 110, 82, 36);
pub const GEN_STRENGTH_BAR: Rect = Rect::from_xywh(212, 160, 570, 8);
pub const GEN_STRENGTH_LABEL: Rect = Rect::from_xywh(212, 174, 570, 20);

pub const GEN_CONFIG_CARD: Rect = Rect::from_xywh(196, 212, 602, 224);
pub const GEN_BTN_LEN_DEC: Rect = Rect::from_xywh(556, 230, 42, 32);
pub const GEN_LEN_READOUT: Rect = Rect::from_xywh(606, 230, 74, 32);
pub const GEN_BTN_LEN_INC: Rect = Rect::from_xywh(688, 230, 42, 32);

pub const GEN_CHK_UPPER: Rect = Rect::from_xywh(212, 308, 276, 46);
pub const GEN_CHK_LOWER: Rect = Rect::from_xywh(506, 308, 276, 46);
pub const GEN_CHK_DIGITS: Rect = Rect::from_xywh(212, 366, 276, 46);
pub const GEN_CHK_SYMBOLS: Rect = Rect::from_xywh(506, 366, 276, 46);

pub const GEN_BTN_REGENERATE: Rect = Rect::from_xywh(196, 454, 184, 40);
pub const GEN_BTN_COPY: Rect = Rect::from_xywh(392, 454, 184, 40);
pub const GEN_BTN_USE: Rect = Rect::from_xywh(588, 454, 210, 40);

// ---------------------------------------------------------------------------
// Locked View (x = 1..819, y = 32..530)
// ---------------------------------------------------------------------------
pub const LOCK_CARD: Rect = Rect::from_xywh(190, 92, 440, 352);
pub const LOCK_HEADING: Rect = Rect::from_xywh(214, 182, 392, 28);
pub const LOCK_SUBTITLE: Rect = Rect::from_xywh(214, 212, 392, 26);
pub const LOCK_INPUT_PASS: Rect = Rect::from_xywh(224, 272, 372, 36);
pub const LOCK_BTN_UNLOCK: Rect = Rect::from_xywh(224, 322, 372, 38);
pub const LOCK_INFO: Rect = Rect::from_xywh(224, 374, 372, 46);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    // Locked screen
    LockPassInput,
    LockUnlockBtn,
    // Sidebar
    CategoryTab(Category),
    GeneratorTab,
    LockVaultBtn,
    // Vault list
    SearchClear,
    SearchBox,
    ListScrollbar,
    EntryRow(usize),
    // Inspector
    NewEntryBtn,
    SaveVaultBtn,
    DeleteEntryBtn,
    EntryCategoryBtn,
    InputTitle,
    InputUsername,
    CopyUserBtn,
    InputPassword,
    RevealBtn,
    CopyPassBtn,
    InputUrl,
    InputNotes,
    FillStrongBtn,
    // Generator
    GenMaskBtn,
    GenLenDec,
    GenLenInc,
    GenChkUpper,
    GenChkLower,
    GenChkDigits,
    GenChkSymbols,
    GenRegenerate,
    GenCopy,
    GenUseInEntry,
}

pub fn hit_test(state: &VaultState, x: i32, y: i32) -> Option<HitTarget> {
    if state.locked {
        if LOCK_INPUT_PASS.contains_point(x, y) {
            return Some(HitTarget::LockPassInput);
        }
        if LOCK_BTN_UNLOCK.contains_point(x, y) {
            return Some(HitTarget::LockUnlockBtn);
        }
        return None;
    }

    // Sidebar
    for cat in Category::ALL {
        if category_tab_rect(cat).contains_point(x, y) {
            return Some(HitTarget::CategoryTab(cat));
        }
    }
    if SIDEBAR_GEN_TAB.contains_point(x, y) {
        return Some(HitTarget::GeneratorTab);
    }
    if SIDEBAR_LOCK_BTN.contains_point(x, y) {
        return Some(HitTarget::LockVaultBtn);
    }

    match state.view {
        ActiveView::Vault => {
            if !state.search_query.is_empty() && SEARCH_CLEAR_BTN.contains_point(x, y) {
                return Some(HitTarget::SearchClear);
            }
            if SEARCH_BOX.contains_point(x, y) {
                return Some(HitTarget::SearchBox);
            }
            if LIST_SCROLLBAR.contains_point(x, y) {
                return Some(HitTarget::ListScrollbar);
            }
            let filtered = state.filtered_ids();
            let visible = filtered
                .len()
                .saturating_sub(state.list_scroll)
                .min(VISIBLE_ROWS);
            for slot in 0..visible {
                if list_row_rect(slot).contains_point(x, y) {
                    return Some(HitTarget::EntryRow(slot));
                }
            }

            if BTN_NEW_ENTRY.contains_point(x, y) {
                return Some(HitTarget::NewEntryBtn);
            }
            if BTN_SAVE_VAULT.contains_point(x, y) {
                return Some(HitTarget::SaveVaultBtn);
            }
            if state.selected_entry().is_some() {
                if BTN_DELETE_ENTRY.contains_point(x, y) {
                    return Some(HitTarget::DeleteEntryBtn);
                }
                if BTN_ENTRY_CATEGORY.contains_point(x, y) {
                    return Some(HitTarget::EntryCategoryBtn);
                }
                if INPUT_TITLE.contains_point(x, y) {
                    return Some(HitTarget::InputTitle);
                }
                if INPUT_USERNAME.contains_point(x, y) {
                    return Some(HitTarget::InputUsername);
                }
                if BTN_COPY_USER.contains_point(x, y) {
                    return Some(HitTarget::CopyUserBtn);
                }
                if INPUT_PASSWORD.contains_point(x, y) {
                    return Some(HitTarget::InputPassword);
                }
                if BTN_REVEAL.contains_point(x, y) {
                    return Some(HitTarget::RevealBtn);
                }
                if BTN_COPY_PASS.contains_point(x, y) {
                    return Some(HitTarget::CopyPassBtn);
                }
                if INPUT_URL.contains_point(x, y) {
                    return Some(HitTarget::InputUrl);
                }
                if INPUT_NOTES.contains_point(x, y) {
                    return Some(HitTarget::InputNotes);
                }
                if BTN_FILL_STRONG.contains_point(x, y) {
                    return Some(HitTarget::FillStrongBtn);
                }
            }
            None
        }
        ActiveView::Generator => {
            if GEN_BTN_MASK.contains_point(x, y) {
                return Some(HitTarget::GenMaskBtn);
            }
            if GEN_BTN_LEN_DEC.contains_point(x, y) {
                return Some(HitTarget::GenLenDec);
            }
            if GEN_BTN_LEN_INC.contains_point(x, y) {
                return Some(HitTarget::GenLenInc);
            }
            if GEN_CHK_UPPER.contains_point(x, y) {
                return Some(HitTarget::GenChkUpper);
            }
            if GEN_CHK_LOWER.contains_point(x, y) {
                return Some(HitTarget::GenChkLower);
            }
            if GEN_CHK_DIGITS.contains_point(x, y) {
                return Some(HitTarget::GenChkDigits);
            }
            if GEN_CHK_SYMBOLS.contains_point(x, y) {
                return Some(HitTarget::GenChkSymbols);
            }
            if GEN_BTN_REGENERATE.contains_point(x, y) {
                return Some(HitTarget::GenRegenerate);
            }
            if GEN_BTN_COPY.contains_point(x, y) {
                return Some(HitTarget::GenCopy);
            }
            if GEN_BTN_USE.contains_point(x, y) && state.selected_entry().is_some() {
                return Some(HitTarget::GenUseInEntry);
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::VaultState;

    fn center(r: Rect) -> (i32, i32) {
        ((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    }

    #[test]
    fn hit_test_covers_unlocked_generator_and_locked_views() {
        let mut st = VaultState::new_demo([0x55u8; 32]);
        st.pbkdf2_iters = 200;

        let (x, y) = center(BTN_REVEAL);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::RevealBtn));
        let (x, y) = center(list_row_rect(0));
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::EntryRow(0)));
        let (x, y) = center(SIDEBAR_LOCK_BTN);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::LockVaultBtn));

        // Out-of-bounds clicks never panic and return None
        assert_eq!(hit_test(&st, -50, -50), None);
        assert_eq!(hit_test(&st, 9999, 9999), None);

        // Generator view
        st.open_generator();
        let (x, y) = center(GEN_BTN_REGENERATE);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::GenRegenerate));
        let (x, y) = center(GEN_CHK_SYMBOLS);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::GenChkSymbols));

        // Locked view blocks vault controls and hits only lock controls
        st.lock_vault();
        let (x, y) = center(BTN_NEW_ENTRY);
        assert_eq!(hit_test(&st, x, y), None);
        let (x, y) = center(LOCK_INPUT_PASS);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::LockPassInput));
        let (x, y) = center(LOCK_BTN_UNLOCK);
        assert_eq!(hit_test(&st, x, y), Some(HitTarget::LockUnlockBtn));
    }
}
