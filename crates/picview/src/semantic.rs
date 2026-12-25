//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for PicView.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};

use crate::decode::ScaleFilter;
use crate::engine::{AppState, FocusArea, Layout, ZoomMode, FILMSTRIP_VISIBLE};

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

pub const NID_PREV: u32 = 10;
pub const NID_NEXT: u32 = 11;
pub const NID_ZOOM_OUT: u32 = 12;
pub const NID_ZOOM_FIT: u32 = 13;
pub const NID_ZOOM_100: u32 = 14;
pub const NID_ZOOM_IN: u32 = 15;
pub const NID_ROTATE_CCW: u32 = 16;
pub const NID_ROTATE_CW: u32 = 17;
pub const NID_FLIP_H: u32 = 18;
pub const NID_FLIP_V: u32 = 19;
pub const NID_FILTER_MODE: u32 = 20;
pub const NID_INFO_HUD: u32 = 21;
pub const NID_SCAN_HOME: u32 = 22;

pub const NID_CANVAS: u32 = 30;
pub const NID_HUD_PANEL: u32 = 31;

pub const NID_STRIP_PREV: u32 = 40;
pub const NID_STRIP_NEXT: u32 = 41;
pub const NID_FILMSTRIP_LIST: u32 = 42;
pub const NID_GALLERY_ITEM_BASE: u32 = 50;

pub const NID_STATUS: u32 = 60;

/// Side effect requested by a semantic action (e.g. scanning `/home` on FreeModOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    ScanHome,
}

/// Build the complete, deterministic OS-native `SemanticTree` for PicView.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_images = !state.gallery.is_empty();
    let zoom_pct = state.effective_zoom_pct(l.canvas);

    // 1. Top Toolbar controls (10..=22)
    tree.button(NID_PREV, l.btn_prev, "Prev", state.gallery.len() > 1, false);
    tree.button(NID_NEXT, l.btn_next, "Next", state.gallery.len() > 1, false);
    tree.button(
        NID_ZOOM_OUT,
        l.btn_zoom_out,
        "Zoom -",
        has_images && zoom_pct > 25,
        false,
    );
    tree.button(
        NID_ZOOM_FIT,
        l.btn_zoom_fit,
        "Fit",
        has_images,
        state.zoom_mode == ZoomMode::Fit,
    );
    tree.button(
        NID_ZOOM_100,
        l.btn_zoom_100,
        "100%",
        has_images,
        state.zoom_mode == ZoomMode::Manual(100),
    );
    tree.button(
        NID_ZOOM_IN,
        l.btn_zoom_in,
        "Zoom +",
        has_images && zoom_pct < 400,
        false,
    );
    tree.button(NID_ROTATE_CCW, l.btn_rot_ccw, "Rotate CCW", has_images, false);
    {
        let rot_val = format!("{} deg", state.rotation_deg);
        let mut st = ST_VISIBLE | ST_INTERACTIVE;
        if has_images {
            st |= ST_ENABLED;
        }
        if state.rotation_deg != 0 {
            st |= ST_SELECTED;
        }
        tree.push(NID_ROTATE_CW, Role::Button, st, l.btn_rot_cw, "Rotate", &rot_val);
    }
    tree.checkbox(NID_FLIP_H, l.btn_flip_h, "Flip H", state.flip_h, has_images);
    tree.checkbox(NID_FLIP_V, l.btn_flip_v, "Flip V", state.flip_v, has_images);
    tree.checkbox(
        NID_FILTER_MODE,
        l.btn_filter,
        "Bilinear",
        state.filter == ScaleFilter::Bilinear,
        has_images,
    );
    tree.checkbox(NID_INFO_HUD, l.chk_hud, "Info HUD", state.show_hud, true);
    tree.button(NID_SCAN_HOME, l.btn_scan, "Scan /home", true, false);

    // 2. Active Image Canvas panel (30) & optional Info/Histogram HUD panel (31)
    let canvas_val = if let Some(item) = state.active_item() {
        let mode_s = match state.zoom_mode {
            ZoomMode::Fit => "Fit",
            ZoomMode::Manual(_) => "Manual",
        };
        format!(
            "{} | {}x{} | {} | {}% {} | {} | R{}",
            item.name,
            state.view_image.width,
            state.view_image.height,
            item.format.label(),
            zoom_pct,
            mode_s,
            state.filter.label(),
            state.rotation_deg
        )
    } else {
        format!("Empty | 0x0 | {}%", zoom_pct)
    };
    {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if state.focus == FocusArea::Canvas {
            st |= ST_FOCUSED;
        }
        tree.push(
            NID_CANVAS,
            Role::Panel,
            st,
            l.canvas,
            "Active Image Canvas",
            &canvas_val,
        );
    }

    if state.show_hud {
        let fmt_lbl = state
            .active_item()
            .map(|i| i.format.label())
            .unwrap_or("NONE");
        let hud_val = format!(
            "{}x{} {} | Zoom {}% | RGB {}/{}/{} Luma {}",
            state.view_image.width,
            state.view_image.height,
            fmt_lbl,
            zoom_pct,
            state.histogram.mean_r,
            state.histogram.mean_g,
            state.histogram.mean_b,
            state.histogram.mean_luma
        );
        tree.panel(NID_HUD_PANEL, l.hud_rect, "Info & Histogram HUD", &hud_val);
    }

    // 3. Filmstrip navigation, list container, and visible gallery image items (40..=55)
    tree.button(
        NID_STRIP_PREV,
        l.strip_prev,
        "Scroll Filmstrip Left",
        state.strip_scroll > 0,
        false,
    );
    tree.button(
        NID_STRIP_NEXT,
        l.strip_next,
        "Scroll Filmstrip Right",
        state.strip_scroll + FILMSTRIP_VISIBLE < state.gallery.len(),
        false,
    );
    let list_val = format!(
        "{}/{} images",
        if has_images { state.selected + 1 } else { 0 },
        state.gallery.len()
    );
    tree.list(NID_FILMSTRIP_LIST, l.filmstrip, "Gallery Filmstrip", &list_val);

    for (slot, rect) in l.strip_cards.iter().enumerate() {
        let idx = state.strip_scroll + slot;
        let Some(item) = state.gallery.get(idx) else {
            break;
        };
        let val = format!("{}x{} {}", item.original.width, item.original.height, item.format.label());
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if idx == state.selected {
            st |= ST_SELECTED;
            if state.focus == FocusArea::Filmstrip {
                st |= ST_FOCUSED;
            }
        }
        tree.push(
            NID_GALLERY_ITEM_BASE + slot as u32,
            Role::ListItem,
            st,
            *rect,
            &item.name,
            &val,
        );
    }

    // 4. Status Bar (60)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);

    tree
}

/// Handle a direct `OP_SEMANTIC_ACT` action and return `(SemanticOutcome, SemanticEffect)`.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    l: &Layout,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    match node_id {
        NID_PREV => match action {
            SemanticAction::Invoke => {
                state.prev_image(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_NEXT => match action {
            SemanticAction::Invoke => {
                state.next_image(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                state.zoom_out(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_fit(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_100 => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_100(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                state.zoom_in(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ROTATE_CCW => match action {
            SemanticAction::Invoke => {
                state.rotate_ccw(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ROTATE_CW => match action {
            SemanticAction::Invoke => {
                state.rotate_cw(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FLIP_H => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_flip_h(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FLIP_V => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_flip_v(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FILTER_MODE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_filter(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_INFO_HUD => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_hud(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SCAN_HOME => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::ScanHome),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CANVAS => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Canvas;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                state.focus = FocusArea::Canvas;
                state.reset_pan();
                state.refresh_status(l.canvas);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STRIP_PREV => match action {
            SemanticAction::Invoke => {
                state.scroll_strip(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STRIP_NEXT => match action {
            SemanticAction::Invoke => {
                state.scroll_strip(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_HUD_PANEL => {
            if state.show_hud {
                (SemanticOutcome::Unsupported, SemanticEffect::None)
            } else {
                (SemanticOutcome::NotFound, SemanticEffect::None)
            }
        }
        NID_FILMSTRIP_LIST => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Filmstrip;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_STATUS => (SemanticOutcome::Unsupported, SemanticEffect::None),
        id if (NID_GALLERY_ITEM_BASE..NID_GALLERY_ITEM_BASE + FILMSTRIP_VISIBLE as u32)
            .contains(&id) =>
        {
            let slot = (id - NID_GALLERY_ITEM_BASE) as usize;
            let idx = state.strip_scroll + slot;
            if idx >= state.gallery.len() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke => {
                    state.focus = FocusArea::Filmstrip;
                    state.select_index(idx, l.canvas);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    state.focus = FocusArea::Filmstrip;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Pure host-testable semantic action dispatcher without filesystem side effects.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, l, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{ST_CHECKED, ST_SECRET};
    use crate::engine::{layout, WIN_H, WIN_W};

    #[test]
    fn semantic_tree_is_valid_within_window_and_has_no_secrets() {
        let l = layout();
        let st = AppState::new();
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 22);

        // Verify key nodes exist with rich semantic metadata
        let canvas = tree.find(NID_CANVAS).expect("canvas panel");
        assert!(canvas.value.contains("480x320"));
        assert!(canvas.value.contains("GEN"));
        assert!(canvas.value.contains("Fit"));

        let hud_chk = tree.find(NID_INFO_HUD).expect("info hud checkbox");
        assert_eq!(hud_chk.role, Role::Checkbox);
        assert_ne!(hud_chk.states & ST_CHECKED, 0);
        assert!(tree.find(NID_HUD_PANEL).is_some());

        let status = tree.find(NID_STATUS).expect("status bar");
        assert!(status.value.contains("FreeModOS Sunset Landscape"));

        // Ensure zero secret leaks across all nodes
        for n in tree.nodes() {
            assert_eq!(n.states & ST_SECRET, 0);
        }
    }

    #[test]
    fn semantic_act_invoke_select_toggle_and_focus_transitions() {
        let l = layout();
        let mut st = AppState::new();

        // Select gallery item 2 directly
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 2);
        assert_eq!(st.focus, FocusArea::Filmstrip);

        // Focus canvas directly
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_CANVAS, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusArea::Canvas);

        // Zoom 100% -> Zoom + -> Fit
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_100, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(100));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Manual(125));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ZOOM_FIT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_mode, ZoomMode::Fit);

        // Rotate CW & Flip H/V & Filter toggle
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_ROTATE_CW, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rotation_deg, 90);
        assert_eq!((st.view_image.width, st.view_image.height), (320, 480));
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FLIP_H, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.flip_h);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FLIP_V, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.flip_v);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_FILTER_MODE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, ScaleFilter::Nearest);

        // Verify updated semantic tree remains valid and reflects new state
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 22);
        let canvas = tree.find(NID_CANVAS).unwrap();
        assert!(canvas.value.contains("320x480"));
        assert!(canvas.value.contains("Nearest"));
        assert!(canvas.value.contains("R90"));
    }

    #[test]
    fn semantic_act_toggles_hud_visibility_and_handles_errors() {
        let l = layout();
        let mut st = AppState::new();
        assert!(st.show_hud);

        // Toggle HUD off
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_INFO_HUD, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.show_hud);
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 21);
        assert!(tree.find(NID_HUD_PANEL).is_none());
        assert_eq!(tree.find(NID_INFO_HUD).unwrap().states & ST_CHECKED, 0);

        // Scan /home returns ScanHome side effect
        let (outcome, effect) =
            handle_semantic_act_with_effect(&mut st, &l, NID_SCAN_HOME, SemanticAction::Invoke);
        assert_eq!(outcome, SemanticOutcome::Ok);
        assert_eq!(effect, SemanticEffect::ScanHome);

        // Unsupported action on known node vs unknown node ID
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_PREV, SemanticAction::SetValue("abc")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 5, SemanticAction::Select),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn semantic_fingerprint_changes_on_state_mutation() {
        let l = layout();
        let mut st = AppState::new();
        let fp1 = build_semantic_tree(&st, &l).fingerprint();
        st.next_image(l.canvas);
        let fp2 = build_semantic_tree(&st, &l).fingerprint();
        assert_ne!(fp1, fp2);
        st.toggle_hud(l.canvas);
        let fp3 = build_semantic_tree(&st, &l).fingerprint();
        assert_ne!(fp2, fp3);
    }

    #[test]
    fn semantic_filmstrip_scroll_and_selection_with_overflow_gallery() {
        use crate::decode::{Image, ImageFormat};
        let l = layout();
        let mut st = AppState::new();
        for i in 0..5 {
            let img = Image::new_solid(16, 16, (i * 50) as u8, 120, 200, 255).unwrap();
            st.add_loaded_file(
                format!("icon_{}.png", i),
                format!("/home/apps/a{}/icon.png", i),
                ImageFormat::Png,
                128,
                img,
            );
        }
        assert_eq!(st.gallery.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STRIP_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_GALLERY_ITEM_BASE + 5, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 6);
        assert_eq!(
            handle_semantic_act(&mut st, &l, NID_STRIP_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.strip_scroll, 0);
        let tree = build_semantic_tree(&st, &l);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.len(), 25);
    }
}
