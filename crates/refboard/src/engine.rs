//! RefBoard — Core moodboard engine: 5-card Sci-Fi showcase initialization,
//! 24-level undo/redo, pan/zoom, card transforms, auto-arrange layouts,
//! eyedropper sampling, palette auto-extraction, image import, and exports.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{decode_image, FsBackend, RgbaImage};

use crate::layout::{
    card_body_screen_rect, card_resize_handle_rect, card_screen_rect, screen_to_world,
    DEFAULT_CAM_X, DEFAULT_CAM_Y, MAX_VISIBLE_CARD_LIST,
};
use crate::model::{
    default_fallback_palette, export_palette_gpl, export_palette_hex, parse_palette_gpl,
    parse_palette_hex, rgb_to_luma, sample_card_image_pixel, xrgb_to_grayscale, BoardSnapshot,
    CardKind, FocusField, NoteTone, RefCard, StudyPreset, SwatchColor, Tool, BOARD_TITLE_DEFAULT,
    CARD_SCALE_STEP, DEFAULT_BOARD_PATH, DEFAULT_GPL_EXPORT_PATH, DEFAULT_HEX_EXPORT_PATH,
    DEFAULT_PNG_EXPORT_PATH, MAX_CARD_SCALE, MIN_CARD_SCALE, PALETTE_SLOTS, ZOOM_STEPS,
};
use crate::persist::{
    deserialize_board_json, encode_flattened_moodboard_png, serialize_board_json,
};
use crate::studies::{extract_board_palette, fit_imported_image, generate_study};

pub const MAX_UNDO: usize = 24;
pub const MAX_CARDS: usize = 32;
pub const PAN_KEY_STEP: i32 = 40;

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragState {
    Pan {
        last_sx: i32,
        last_sy: i32,
    },
    MoveCard {
        card_id: u32,
        orig_x: i32,
        orig_y: i32,
        start_wx: i32,
        start_wy: i32,
        pushed_undo: bool,
    },
    ResizeCard {
        card_id: u32,
        orig_scale: i32,
        start_sx: i32,
        pushed_undo: bool,
    },
}

pub struct RefBoardDoc {
    pub board_title: String,
    pub cards: Vec<RefCard>,
    pub images: Vec<RgbaImage>,
    pub selected_id: Option<u32>,
    pub palette: [SwatchColor; PALETTE_SLOTS],
    pub active_swatch: usize,
    pub sampled_rgb: (u8, u8, u8),
    pub tool: Tool,
    pub focus: FocusField,
    pub global_grayscale: bool,
    pub cam_x: i32,
    pub cam_y: i32,
    pub zoom_pct: i32,
    pub file_path: String,
    pub status: String,
    pub dirty: bool,
    pub next_card_id: u32,
    pub next_z: u32,
    pub next_study_idx: usize,
    pub next_note_tone_idx: usize,
    pub next_home_img_idx: usize,
    pub drag: Option<DragState>,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<BoardSnapshot>,
    redo_stack: Vec<BoardSnapshot>,
}

impl RefBoardDoc {
    /// Open with the curated 5-card "Sci-Fi Character & Lighting Board" showcase
    /// and an auto-extracted 8-color board palette bar.
    pub fn new() -> Self {
        let mut doc = Self {
            board_title: String::from(BOARD_TITLE_DEFAULT),
            cards: Vec::new(),
            images: Vec::new(),
            selected_id: None,
            palette: default_fallback_palette(),
            active_swatch: 0,
            sampled_rgb: (44, 232, 245),
            tool: Tool::Select,
            focus: FocusField::None,
            global_grayscale: false,
            cam_x: DEFAULT_CAM_X,
            cam_y: DEFAULT_CAM_Y,
            zoom_pct: 100,
            file_path: String::from(DEFAULT_BOARD_PATH),
            status: String::from("Ready — Sci-Fi Character & Lighting Board (5 cards, 8-color palette)"),
            dirty: false,
            next_card_id: 1,
            next_z: 1,
            next_study_idx: 4, // Next +Study adds Color Wheel Harmony
            next_note_tone_idx: 1,
            next_home_img_idx: 0,
            drag: None,
            sem_log: SemanticLogger::new("refboard"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.init_showcase_board();
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "refboard",
            &format!("cards={} zoom={}%", doc.cards.len(), doc.zoom_pct),
        );
        doc
    }

    fn init_showcase_board(&mut self) {
        self.board_title = String::from(BOARD_TITLE_DEFAULT);
        self.cards.clear();
        self.images.clear();
        self.next_card_id = 1;
        self.next_z = 1;
        self.next_study_idx = 4;
        self.next_note_tone_idx = 1;
        self.global_grayscale = false;
        self.cam_x = DEFAULT_CAM_X;
        self.cam_y = DEFAULT_CAM_Y;
        self.zoom_pct = 100;
        self.tool = Tool::Select;
        self.focus = FocusField::None;
        self.drag = None;
        self.undo_stack.clear();
        self.redo_stack.clear();

        // 4 vibrant procedural study cards laid out cleanly inside the 668x432 canvas
        let placements: [(StudyPreset, i32, i32); 4] = [
            (StudyPreset::RimLightingSphere, 46, 36),
            (StudyPreset::SunsetSkyPalette, 248, 36),
            (StudyPreset::MechSilhouette, 462, 36),
            (StudyPreset::MaterialRoughness, 74, 224),
        ];

        for (preset, x, y) in placements {
            let img = generate_study(preset);
            let w = img.width as i32;
            let h = img.height as i32;
            let image_id = self.images.len();
            self.images.push(img);
            let id = self.alloc_card_id();
            let z = self.alloc_z();
            self.cards.push(RefCard {
                id,
                title: String::from(preset.title()),
                kind: CardKind::Study { preset, image_id },
                x,
                y,
                base_w: w,
                base_h: h,
                scale_pct: 100,
                flip_h: false,
                flip_v: false,
                grayscale: false,
                locked: false,
                z_order: z,
            });
        }

        // 5th card: Editable sticky critique note
        let note_id = self.alloc_card_id();
        let note_z = self.alloc_z();
        self.cards.push(RefCard {
            id: note_id,
            title: String::from("Critique Note"),
            kind: CardKind::StickyNote {
                text: String::from("Keep key light warm 4200K, rim cyan!"),
                tone: NoteTone::Amber,
            },
            x: 274,
            y: 200,
            base_w: 178,
            base_h: 118,
            scale_pct: 100,
            flip_h: false,
            flip_v: false,
            grayscale: false,
            locked: false,
            z_order: note_z,
        });

        self.selected_id = self.cards.first().map(|c| c.id);
        self.recompute_palette_internal();
        let first_sw = &self.palette[self.active_swatch];
        self.sampled_rgb = (first_sw.r, first_sw.g, first_sw.b);
        self.dirty = false;
        self.status = String::from("Sci-Fi Character & Lighting Board — 5 cards, 8-color palette extracted");
    }

    pub fn reload_showcase(&mut self) {
        self.init_showcase_board();
    }

    fn alloc_card_id(&mut self) -> u32 {
        let id = self.next_card_id;
        self.next_card_id = self.next_card_id.saturating_add(1);
        id
    }

    fn alloc_z(&mut self) -> u32 {
        let z = self.next_z;
        self.next_z = self.next_z.saturating_add(1);
        z
    }

    // ========================================================================
    // 24-Level Snapshot Undo / Redo
    // ========================================================================

    fn snapshot(&self) -> BoardSnapshot {
        BoardSnapshot {
            cards: self.cards.clone(),
            selected_id: self.selected_id,
            palette: self.palette.clone(),
            active_swatch: self.active_swatch,
            global_grayscale: self.global_grayscale,
            pan_x: self.cam_x,
            pan_y: self.cam_y,
            zoom_pct: self.zoom_pct,
            next_card_id: self.next_card_id,
            next_z: self.next_z,
        }
    }

    fn restore_snapshot(&mut self, snap: BoardSnapshot) {
        self.cards = snap.cards;
        self.selected_id = snap.selected_id;
        self.palette = snap.palette;
        self.active_swatch = snap.active_swatch.min(PALETTE_SLOTS - 1);
        self.global_grayscale = snap.global_grayscale;
        self.cam_x = snap.pan_x;
        self.cam_y = snap.pan_y;
        self.zoom_pct = snap.zoom_pct;
        self.next_card_id = snap.next_card_id;
        self.next_z = snap.next_z;
        self.dirty = true;
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    #[cfg(test)]
    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} remaining)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(next);
        self.status = format!("Redo ({} remaining)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Card Queries & Ordering
    // ========================================================================

    pub fn selected_card(&self) -> Option<&RefCard> {
        let sid = self.selected_id?;
        self.cards.iter().find(|c| c.id == sid)
    }

    pub fn selected_card_mut(&mut self) -> Option<&mut RefCard> {
        let sid = self.selected_id?;
        self.cards.iter_mut().find(|c| c.id == sid)
    }

    /// Indices into `self.cards` sorted ascending by `(z_order, id)` (draw order).
    pub fn cards_z_ascending(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.cards.len()).collect();
        order.sort_by_key(|&i| (self.cards[i].z_order, self.cards[i].id));
        order
    }

    /// Up to `MAX_VISIBLE_CARD_LIST` card indices (topmost Z-order first) for the inspector list.
    pub fn visible_card_list_indices(&self) -> Vec<usize> {
        let mut order = self.cards_z_ascending();
        order.reverse();
        if order.len() <= MAX_VISIBLE_CARD_LIST {
            return order;
        }
        // Ensure selected card is always visible in the top-5 window
        if let Some(sid) = self.selected_id {
            if let Some(pos) = order.iter().position(|&idx| self.cards[idx].id == sid) {
                if pos >= MAX_VISIBLE_CARD_LIST {
                    let start = pos + 1 - MAX_VISIBLE_CARD_LIST;
                    return order[start..start + MAX_VISIBLE_CARD_LIST].to_vec();
                }
            }
        }
        order.truncate(MAX_VISIBLE_CARD_LIST);
        order
    }

    /// Active sticky note card index: selected card if it's a note, otherwise topmost note on board.
    pub fn target_note_card_index(&self) -> Option<usize> {
        if let Some(sid) = self.selected_id {
            if let Some(i) = self.cards.iter().position(|c| c.id == sid && c.is_note()) {
                return Some(i);
            }
        }
        self.cards_z_ascending()
            .into_iter()
            .rev()
            .find(|&i| self.cards[i].is_note())
    }

    pub fn active_note_text(&self) -> &str {
        self.target_note_card_index()
            .and_then(|i| self.cards[i].note_text())
            .unwrap_or("")
    }

    pub fn select_card_by_id(&mut self, id: u32) -> bool {
        if let Some(card) = self.cards.iter().find(|c| c.id == id) {
            let title = card.title.clone();
            self.selected_id = Some(id);
            self.status = format!("Selected: {title}");
            true
        } else {
            false
        }
    }

    pub fn select_visible_list_row(&mut self, row: usize) -> bool {
        let rows = self.visible_card_list_indices();
        if let Some(&idx) = rows.get(row) {
            let id = self.cards[idx].id;
            return self.select_card_by_id(id);
        }
        false
    }

    pub fn cycle_selected_card(&mut self) {
        if self.cards.is_empty() {
            self.selected_id = None;
            return;
        }
        let order = self.cards_z_ascending();
        let next_idx = match self
            .selected_id
            .and_then(|sid| order.iter().position(|&i| self.cards[i].id == sid))
        {
            Some(pos) => order[(pos + 1) % order.len()],
            None => order[0],
        };
        let id = self.cards[next_idx].id;
        self.select_card_by_id(id);
    }

    /// Scroll selection through the Z-ordered card stack (topmost = 0).
    pub fn scroll_card_selection(&mut self, dir: &str) -> bool {
        let mut order = self.cards_z_ascending();
        order.reverse();
        if order.is_empty() {
            return false;
        }
        let cur_pos = self
            .selected_id
            .and_then(|sid| order.iter().position(|&i| self.cards[i].id == sid))
            .unwrap_or(0);
        let last = order.len() - 1;
        let s = dir.trim();
        let next_pos = if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
            cur_pos.saturating_sub(1)
        } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
            (cur_pos + 1).min(last)
        } else if s.eq_ignore_ascii_case("page_up") || s.eq_ignore_ascii_case("pageup") {
            cur_pos.saturating_sub(MAX_VISIBLE_CARD_LIST)
        } else if s.eq_ignore_ascii_case("page_down") || s.eq_ignore_ascii_case("pagedown") {
            (cur_pos + MAX_VISIBLE_CARD_LIST).min(last)
        } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("first") {
            0
        } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") || s.eq_ignore_ascii_case("last") {
            last
        } else if let Some(v) = app_semantic::parse_adjust_delta(s, cur_pos as i32, 1, 0, last as i32) {
            v.max(0) as usize
        } else {
            return false;
        };
        let id = self.cards[order[next_pos]].id;
        self.select_card_by_id(id)
    }

    /// Hit-test topmost card at screen coordinates `(sx, sy)`.
    pub fn hit_card_at_screen(&self, sx: i32, sy: i32) -> Option<u32> {
        let order = self.cards_z_ascending();
        for &idx in order.iter().rev() {
            let card = &self.cards[idx];
            if card_screen_rect(card, self.cam_x, self.cam_y, self.zoom_pct).contains_point(sx, sy) {
                return Some(card.id);
            }
        }
        None
    }

    // ========================================================================
    // Camera Pan & Zoom (`50% / 75% / 100% / 125% / 150%`)
    // ========================================================================

    pub fn pan_by(&mut self, dx_world: i32, dy_world: i32) {
        self.cam_x = (self.cam_x + dx_world).clamp(-4000, 4000);
        self.cam_y = (self.cam_y + dy_world).clamp(-4000, 4000);
        self.status = format!("Pan: ({}, {}) @ {}%", self.cam_x, self.cam_y, self.zoom_pct);
    }

    pub fn set_zoom_pct(&mut self, target_pct: i32) {
        let snapped = ZOOM_STEPS
            .iter()
            .copied()
            .min_by_key(|&z| (z - target_pct).abs())
            .unwrap_or(100);
        self.zoom_pct = snapped;
        self.status = format!("Zoom: {}%", self.zoom_pct);
    }

    pub fn zoom_step(&mut self, dir: i32) {
        let idx = ZOOM_STEPS
            .iter()
            .position(|&z| z == self.zoom_pct)
            .unwrap_or(2) as i32;
        let next = (idx + dir).clamp(0, (ZOOM_STEPS.len() - 1) as i32) as usize;
        self.zoom_pct = ZOOM_STEPS[next];
        self.status = format!("Zoom: {}%", self.zoom_pct);
    }

    pub fn cycle_zoom(&mut self) {
        let idx = ZOOM_STEPS
            .iter()
            .position(|&z| z == self.zoom_pct)
            .unwrap_or(2);
        self.zoom_pct = ZOOM_STEPS[(idx + 1) % ZOOM_STEPS.len()];
        self.status = format!("Zoom: {}%", self.zoom_pct);
    }

    pub fn center_canvas(&mut self) {
        if self.cards.is_empty() {
            self.cam_x = DEFAULT_CAM_X;
            self.cam_y = DEFAULT_CAM_Y;
            self.zoom_pct = 100;
            self.status = String::from("Canvas centered");
            return;
        }
        let mut x0 = i32::MAX;
        let mut y0 = i32::MAX;
        let mut x1 = i32::MIN;
        let mut y1 = i32::MIN;
        for c in &self.cards {
            x0 = x0.min(c.x);
            y0 = y0.min(c.y);
            x1 = x1.max(c.x + c.world_w());
            y1 = y1.max(c.y + c.world_total_h());
        }
        self.cam_x = (x0 + x1) / 2;
        self.cam_y = (y0 + y1) / 2;
        self.zoom_pct = 100;
        self.status = format!("Centered board at ({}, {}) @ 100%", self.cam_x, self.cam_y);
    }

    pub fn focus_selected(&mut self) -> bool {
        let Some(card) = self.selected_card().cloned() else {
            self.status = String::from("No card selected to focus");
            return false;
        };
        self.cam_x = card.x + card.world_w() / 2;
        self.cam_y = card.y + card.world_total_h() / 2;
        self.zoom_pct = 125;
        self.status = format!("Focused '{}' @ 125%", card.title);
        true
    }

    // ========================================================================
    // Card Manipulation (Move, Scale, Flip H/V, Grayscale, Front, Lock, Delete)
    // ========================================================================

    pub fn move_selected_by(&mut self, dx: i32, dy: i32) -> bool {
        let Some(card) = self.selected_card() else {
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked — unlock (L) to move", card.title);
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.x = (c.x + dx).clamp(-3600, 3600);
            c.y = (c.y + dy).clamp(-3600, 3600);
            let title = c.title.clone();
            let (nx, ny) = (c.x, c.y);
            self.status = format!("Moved '{title}' to ({nx}, {ny})");
            return true;
        }
        false
    }

    pub fn move_selected_to(&mut self, x: i32, y: i32) -> bool {
        let Some(card) = self.selected_card() else {
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked — unlock (L) to move", card.title);
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.x = x.clamp(-3600, 3600);
            c.y = y.clamp(-3600, 3600);
            let title = c.title.clone();
            let (nx, ny) = (c.x, c.y);
            self.status = format!("Moved '{title}' to ({nx}, {ny})");
            return true;
        }
        false
    }

    pub fn scale_selected_by(&mut self, delta_pct: i32) -> bool {
        let Some(card) = self.selected_card() else {
            self.status = String::from("Select a card to scale");
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked — unlock (L) to scale", card.title);
            return false;
        }
        let target = (card.scale_pct + delta_pct).clamp(MIN_CARD_SCALE, MAX_CARD_SCALE);
        if target == card.scale_pct {
            self.status = format!("Card scale at limit ({target}%)");
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.scale_pct = target;
            let title = c.title.clone();
            self.status = format!("Scaled '{title}' to {target}%");
            return true;
        }
        false
    }

    pub fn set_selected_scale_pct(&mut self, target_pct: i32) -> bool {
        let Some(card) = self.selected_card() else {
            self.status = String::from("Select a card to scale");
            return false;
        };
        if card.locked {
            let title = card.title.clone();
            self.status = format!("'{title}' is locked — unlock (L) to scale");
            self.sem_log.log_error(now_ms(), 0, "card.scale", &title, "card is locked");
            return false;
        }
        let target = target_pct.clamp(MIN_CARD_SCALE, MAX_CARD_SCALE);
        if target == card.scale_pct {
            self.status = format!("Card scale at {target}%");
            return true;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.scale_pct = target;
            let title = c.title.clone();
            self.status = format!("Scaled '{title}' to {target}%");
            return true;
        }
        false
    }

    pub fn reset_selected_scale(&mut self) -> bool {
        let Some(card) = self.selected_card() else {
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked", card.title);
            return false;
        }
        if card.scale_pct == 100 {
            self.status = format!("'{}' already at 100%", card.title);
            return true;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.scale_pct = 100;
            let title = c.title.clone();
            self.status = format!("Reset '{title}' scale to 100%");
            return true;
        }
        false
    }

    pub fn toggle_flip_h(&mut self) -> bool {
        let Some(card) = self.selected_card() else {
            self.status = String::from("Select a card to flip");
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked", card.title);
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.flip_h = !c.flip_h;
            let st = if c.flip_h { "ON" } else { "OFF" };
            let title = c.title.clone();
            self.status = format!("Flip Horizontal {st}: {title}");
            return true;
        }
        false
    }

    pub fn toggle_flip_v(&mut self) -> bool {
        let Some(card) = self.selected_card() else {
            self.status = String::from("Select a card to flip");
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked", card.title);
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.flip_v = !c.flip_v;
            let st = if c.flip_v { "ON" } else { "OFF" };
            let title = c.title.clone();
            self.status = format!("Flip Vertical {st}: {title}");
            return true;
        }
        false
    }

    pub fn toggle_card_grayscale(&mut self) -> bool {
        let Some(card) = self.selected_card() else {
            self.status = String::from("Select a card for value-check");
            return false;
        };
        if card.locked {
            self.status = format!("'{}' is locked", card.title);
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.grayscale = !c.grayscale;
            let st = if c.grayscale { "ON" } else { "OFF" };
            let title = c.title.clone();
            self.status = format!("Card Grayscale Value-Check {st}: {title}");
            return true;
        }
        false
    }

    pub fn toggle_global_grayscale(&mut self) {
        self.push_undo();
        self.global_grayscale = !self.global_grayscale;
        self.status = if self.global_grayscale {
            String::from("Global Board Grayscale Value-Check: ON")
        } else {
            String::from("Global Board Grayscale Value-Check: OFF")
        };
    }

    pub fn bring_selected_to_front(&mut self) -> bool {
        let Some(sid) = self.selected_id else {
            return false;
        };
        let top_z = self.cards.iter().map(|c| c.z_order).max().unwrap_or(0);
        let cur_z = self
            .cards
            .iter()
            .find(|c| c.id == sid)
            .map(|c| c.z_order)
            .unwrap_or(0);
        if cur_z >= top_z && self.cards.len() > 1 {
            self.status = String::from("Card is already in front");
            return true;
        }
        self.push_undo();
        let new_z = self.alloc_z().max(top_z + 1);
        if let Some(c) = self.cards.iter_mut().find(|c| c.id == sid) {
            c.z_order = new_z;
            let title = c.title.clone();
            self.status = format!("Brought '{title}' to front");
            return true;
        }
        false
    }

    pub fn toggle_card_lock(&mut self) -> bool {
        if self.selected_id.is_none() {
            return false;
        }
        self.push_undo();
        if let Some(c) = self.selected_card_mut() {
            c.locked = !c.locked;
            let st = if c.locked { "Locked" } else { "Unlocked" };
            let title = c.title.clone();
            self.status = format!("{st}: {title}");
            return true;
        }
        false
    }

    pub fn delete_selected_card(&mut self) -> bool {
        let Some(sid) = self.selected_id else {
            self.status = String::from("No card selected to delete");
            return false;
        };
        let Some(pos) = self.cards.iter().position(|c| c.id == sid) else {
            return false;
        };
        if self.cards[pos].locked {
            let title = self.cards[pos].title.clone();
            self.status = format!("'{title}' is locked — unlock (L) before deleting");
            return false;
        }
        self.push_undo();
        let removed = self.cards.remove(pos);
        self.selected_id = self
            .cards_z_ascending()
            .last()
            .map(|&i| self.cards[i].id);
        self.status = format!("Deleted card '{}' ({} left)", removed.title, self.cards.len());
        true
    }

    // ========================================================================
    // Auto-Arrange Layouts: Pack Grid & Row Strip
    // ========================================================================

    pub fn arrange_pack_grid(&mut self) {
        if self.cards.is_empty() {
            self.status = String::from("Board is empty");
            return;
        }
        self.push_undo();
        let gap = 16i32;
        let max_row_w = 600i32;
        let mut cursor_x = 28i32;
        let mut cursor_y = 28i32;
        let mut row_h = 0i32;

        // Sort unlocked cards deterministically by id for tidy grid packing
        let mut ids: Vec<u32> = self.cards.iter().map(|c| c.id).collect();
        ids.sort_unstable();

        for id in ids {
            if let Some(c) = self.cards.iter_mut().find(|c| c.id == id) {
                if c.locked {
                    continue;
                }
                let cw = c.world_w();
                let ch = c.world_total_h();
                if cursor_x > 28 && cursor_x + cw > 28 + max_row_w {
                    cursor_x = 28;
                    cursor_y += row_h + gap;
                    row_h = 0;
                }
                c.x = cursor_x;
                c.y = cursor_y;
                cursor_x += cw + gap;
                if ch > row_h {
                    row_h = ch;
                }
            }
        }
        self.center_canvas();
        self.status = format!("Auto-Arranged Pack Grid ({} cards)", self.cards.len());
    }

    pub fn arrange_row_strip(&mut self) {
        if self.cards.is_empty() {
            self.status = String::from("Board is empty");
            return;
        }
        self.push_undo();
        let gap = 16i32;
        let mut cursor_x = 24i32;
        let center_y = 200i32;

        let mut ids: Vec<u32> = self.cards.iter().map(|c| c.id).collect();
        ids.sort_unstable();

        for id in ids {
            if let Some(c) = self.cards.iter_mut().find(|c| c.id == id) {
                if c.locked {
                    continue;
                }
                let cw = c.world_w();
                let ch = c.world_total_h();
                c.x = cursor_x;
                c.y = center_y - ch / 2;
                cursor_x += cw + gap;
            }
        }
        self.center_canvas();
        self.status = format!("Auto-Arranged Row Strip ({} cards)", self.cards.len());
    }

    // ========================================================================
    // Adding Cards: Real `/home` Images, Sticky Notes, Built-in Study Cards
    // ========================================================================

    pub fn add_sticky_note(&mut self, initial_text: Option<&str>) -> u32 {
        if self.cards.len() >= MAX_CARDS {
            self.status = format!("Board limit reached ({MAX_CARDS} cards)");
            return self.selected_id.unwrap_or(0);
        }
        self.push_undo();
        let id = self.alloc_card_id();
        let z = self.alloc_z();
        let tone = NoteTone::ALL[self.next_note_tone_idx % NoteTone::ALL.len()];
        self.next_note_tone_idx += 1;
        let text = initial_text.unwrap_or("Check silhouette readability & value contrast!");
        let offset = ((self.cards.len() as i32) % 6) * 20;
        let nx = self.cam_x - 88 + offset;
        let ny = self.cam_y - 60 + offset;
        let note_num = self.cards.iter().filter(|c| c.is_note()).count() + 1;
        self.cards.push(RefCard {
            id,
            title: format!("Note #{note_num}"),
            kind: CardKind::StickyNote {
                text: String::from(text),
                tone,
            },
            x: nx,
            y: ny,
            base_w: 178,
            base_h: 112,
            scale_pct: 100,
            flip_h: false,
            flip_v: false,
            grayscale: false,
            locked: false,
            z_order: z,
        });
        self.selected_id = Some(id);
        self.focus = FocusField::NoteText;
        self.status = format!("Added sticky note #{note_num} — type to edit");
        id
    }

    pub fn add_study_card(&mut self, explicit: Option<StudyPreset>) -> u32 {
        if self.cards.len() >= MAX_CARDS {
            self.status = format!("Board limit reached ({MAX_CARDS} cards)");
            return self.selected_id.unwrap_or(0);
        }
        self.push_undo();
        let preset = explicit.unwrap_or_else(|| {
            let p = StudyPreset::ALL[self.next_study_idx % StudyPreset::ALL.len()];
            self.next_study_idx += 1;
            p
        });
        let img = generate_study(preset);
        let w = img.width as i32;
        let h = img.height as i32;
        let image_id = self.images.len();
        self.images.push(img);
        let id = self.alloc_card_id();
        let z = self.alloc_z();
        let offset = ((self.cards.len() as i32) % 6) * 22;
        self.cards.push(RefCard {
            id,
            title: String::from(preset.title()),
            kind: CardKind::Study { preset, image_id },
            x: self.cam_x - w / 2 + offset,
            y: self.cam_y - h / 2 + offset,
            base_w: w,
            base_h: h,
            scale_pct: 100,
            flip_h: false,
            flip_v: false,
            grayscale: false,
            locked: false,
            z_order: z,
        });
        self.selected_id = Some(id);
        self.status = format!("Added study card: {}", preset.title());
        id
    }

    fn is_supported_image_ext(path: &str) -> bool {
        let lower = path.to_ascii_lowercase();
        lower.ends_with(".png")
            || lower.ends_with(".bmp")
            || lower.ends_with(".ppm")
            || lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
    }

    /// Import a real PNG/BMP/PPM/JPEG image from `/home` (uses explicit `path_override`,
    /// or `self.file_path` if it has an image extension, or discovers image files in `/home`).
    pub fn add_image_from_fs(
        &mut self,
        fs: &dyn FsBackend,
        path_override: Option<&str>,
    ) -> Result<u32, String> {
        if self.cards.len() >= MAX_CARDS {
            return Err(format!("Board limit reached ({MAX_CARDS} cards)"));
        }

        let target_path = if let Some(p) = path_override {
            String::from(p)
        } else if Self::is_supported_image_ext(&self.file_path) {
            self.file_path.clone()
        } else {
            // Scan `/home` for PNG/BMP/PPM/JPEG files
            let mut entries = fs.list_dir("/home")?;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            let img_files: Vec<String> = entries
                .into_iter()
                .filter(|e| !e.is_dir && Self::is_supported_image_ext(&e.name))
                .map(|e| format!("/home/{}", e.name))
                .collect();
            if img_files.is_empty() {
                return Err(String::from(
                    "No PNG/BMP/PPM/JPEG found in /home — export PNG or enter image path",
                ));
            }
            let chosen = img_files[self.next_home_img_idx % img_files.len()].clone();
            self.next_home_img_idx += 1;
            chosen
        };

        let bytes = match fs.read_file(&target_path, 4 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "image.import", &target_path, &e);
                return Err(e);
            }
        };
        let decoded = match decode_image(&bytes) {
            Ok(d) => d,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "image.decode", &target_path, &e);
                return Err(e);
            }
        };
        let fitted = fit_imported_image(&decoded, 220);
        let w = fitted.width as i32;
        let h = fitted.height as i32;

        self.push_undo();
        let image_id = self.images.len();
        self.images.push(fitted);
        let id = self.alloc_card_id();
        let z = self.alloc_z();
        let title = target_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Imported Image");
        let offset = ((self.cards.len() as i32) % 6) * 20;

        self.cards.push(RefCard {
            id,
            title: String::from(title),
            kind: CardKind::Image {
                source_path: target_path.clone(),
                image_id,
            },
            x: self.cam_x - w / 2 + offset,
            y: self.cam_y - h / 2 + offset,
            base_w: w,
            base_h: h,
            scale_pct: 100,
            flip_h: false,
            flip_v: false,
            grayscale: false,
            locked: false,
            z_order: z,
        });
        self.selected_id = Some(id);
        self.status = format!(
            "Imported {} ({}x{} -> {}x{})",
            target_path, decoded.width, decoded.height, w, h
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "image.import",
            &target_path,
            &format!("{}x{} -> {}x{}", decoded.width, decoded.height, w, h),
        );
        Ok(id)
    }

    // ========================================================================
    // Sticky Note Text Editing (Keyboard & Semantic `SetValue`)
    // ========================================================================

    pub fn set_active_note_text(&mut self, new_text: &str) -> bool {
        let trimmed: String = new_text.chars().take(180).collect();
        let idx = match self.target_note_card_index() {
            Some(i) => i,
            None => {
                self.add_sticky_note(Some(&trimmed));
                return true;
            }
        };
        if self.cards[idx].locked {
            self.status = format!("'{}' is locked", self.cards[idx].title);
            return false;
        }
        self.push_undo();
        if let CardKind::StickyNote { text, .. } = &mut self.cards[idx].kind {
            *text = trimmed;
        }
        self.selected_id = Some(self.cards[idx].id);
        self.status = format!("Updated note '{}'", self.cards[idx].title);
        true
    }

    pub fn push_note_char(&mut self, ch: char) -> bool {
        let Some(idx) = self.target_note_card_index() else {
            return false;
        };
        if self.cards[idx].locked {
            return false;
        }
        if let CardKind::StickyNote { text, .. } = &mut self.cards[idx].kind {
            if text.len() + ch.len_utf8() <= 180 {
                text.push(ch);
                self.dirty = true;
                return true;
            }
        }
        false
    }

    pub fn pop_note_char(&mut self) -> bool {
        let Some(idx) = self.target_note_card_index() else {
            return false;
        };
        if self.cards[idx].locked {
            return false;
        }
        if let CardKind::StickyNote { text, .. } = &mut self.cards[idx].kind {
            if text.pop().is_some() {
                self.dirty = true;
                return true;
            }
        }
        false
    }

    // ========================================================================
    // Eyedropper Color Sampling & 8-Color Board Palette Extraction
    // ========================================================================

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.focus = FocusField::None;
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn select_swatch(&mut self, idx: usize) {
        if idx < PALETTE_SLOTS {
            self.active_swatch = idx;
            let sw = &self.palette[idx];
            self.sampled_rgb = (sw.r, sw.g, sw.b);
            let luma_pct = (rgb_to_luma(sw.r, sw.g, sw.b) as u32 * 100) / 255;
            self.status = format!(
                "Palette Slot {}: {}  RGB({},{},{})  Val {}%",
                idx + 1,
                sw.hex_upper(),
                sw.r,
                sw.g,
                sw.b,
                luma_pct
            );
        }
    }

    pub fn pin_sampled_to_active_slot(&mut self) {
        self.push_undo();
        let (r, g, b) = self.sampled_rgb;
        let idx = self.active_swatch;
        self.palette[idx] = SwatchColor::new(
            r,
            g,
            b,
            format!("Picked #{:02X}{:02X}{:02X}", r, g, b),
        );
        self.status = format!(
            "Pinned #{:02X}{:02X}{:02X} RGB({r},{g},{b}) to Palette Slot {}",
            r,
            g,
            b,
            idx + 1
        );
    }

    /// Sample the exact pixel under screen coordinate `(sx, sy)` on any reference card
    /// and immediately pin it into the active slot of the 8-color Board Palette!
    pub fn sample_pixel_at_screen(&mut self, sx: i32, sy: i32) -> Option<(u8, u8, u8)> {
        let order = self.cards_z_ascending();
        for &idx in order.iter().rev() {
            let card = &self.cards[idx];
            let body = card_body_screen_rect(card, self.cam_x, self.cam_y, self.zoom_pct);
            if !body.contains_point(sx, sy) {
                continue;
            }
            let use_gray = self.global_grayscale || card.grayscale;
            let rgb = match &card.kind {
                CardKind::Study { image_id, .. } | CardKind::Image { image_id, .. } => {
                    let img = self.images.get(*image_id)?;
                    let px = sample_card_image_pixel(
                        img,
                        sx - body.left,
                        sy - body.top,
                        body.width(),
                        body.height(),
                        card.flip_h,
                        card.flip_v,
                        use_gray,
                    );
                    let (r, g, b, _) = RgbaImage::unpack(px);
                    (r, g, b)
                }
                CardKind::StickyNote { tone, .. } => {
                    let (mut body_rgb, _, _, _) = tone.colors();
                    if use_gray {
                        body_rgb = xrgb_to_grayscale(body_rgb);
                    }
                    (
                        ((body_rgb >> 16) & 0xFF) as u8,
                        ((body_rgb >> 8) & 0xFF) as u8,
                        (body_rgb & 0xFF) as u8,
                    )
                }
            };
            self.push_undo();
            self.sampled_rgb = rgb;
            let slot = self.active_swatch;
            self.palette[slot] = SwatchColor::new(
                rgb.0,
                rgb.1,
                rgb.2,
                format!("Sample #{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2),
            );
            let luma_pct = (rgb_to_luma(rgb.0, rgb.1, rgb.2) as u32 * 100) / 255;
            self.status = format!(
                "Sampled #{:02X}{:02X}{:02X} RGB({},{},{}) Val {}% -> Slot {}",
                rgb.0,
                rgb.1,
                rgb.2,
                rgb.0,
                rgb.1,
                rgb.2,
                luma_pct,
                slot + 1
            );
            return Some(rgb);
        }
        self.status = String::from("Eyedropper: click inside a reference card to sample");
        None
    }

    fn recompute_palette_internal(&mut self) {
        let mut refs: Vec<&RgbaImage> = Vec::new();
        let mut note_cols: Vec<u32> = Vec::new();
        for card in &self.cards {
            match &card.kind {
                CardKind::Study { image_id, .. } | CardKind::Image { image_id, .. } => {
                    if let Some(img) = self.images.get(*image_id) {
                        refs.push(img);
                    }
                }
                CardKind::StickyNote { tone, .. } => {
                    note_cols.push(tone.colors().0);
                }
            }
        }
        self.palette = extract_board_palette(&refs, &note_cols);
    }

    pub fn auto_extract_palette(&mut self) {
        self.push_undo();
        self.recompute_palette_internal();
        let sw = &self.palette[self.active_swatch];
        self.sampled_rgb = (sw.r, sw.g, sw.b);
        self.status = format!(
            "Auto-extracted 8 dominant colors across {} cards",
            self.cards.len()
        );
    }

    pub fn sort_palette_by_luma(&mut self) {
        self.push_undo();
        self.palette.sort_by_key(|c| c.luma_u8());
        let sw = &self.palette[self.active_swatch];
        self.sampled_rgb = (sw.r, sw.g, sw.b);
        self.status = String::from("Sorted 8-color board palette by perceptual luminance");
    }

    // ========================================================================
    // Pointer Drag Interactions on Canvas
    // ========================================================================

    pub fn begin_canvas_press(&mut self, sx: i32, sy: i32, secondary: bool) -> bool {
        self.focus = FocusField::None;
        if secondary {
            self.drag = Some(DragState::Pan {
                last_sx: sx,
                last_sy: sy,
            });
            return true;
        }
        if self.tool == Tool::Eyedropper {
            return self.sample_pixel_at_screen(sx, sy).is_some();
        }

        // Check resize handle on currently selected unlocked card first
        if let Some(sel) = self.selected_card().cloned() {
            if !sel.locked
                && card_resize_handle_rect(&sel, self.cam_x, self.cam_y, self.zoom_pct)
                    .contains_point(sx, sy)
            {
                self.drag = Some(DragState::ResizeCard {
                    card_id: sel.id,
                    orig_scale: sel.scale_pct,
                    start_sx: sx,
                    pushed_undo: false,
                });
                return true;
            }
        }

        if let Some(cid) = self.hit_card_at_screen(sx, sy) {
            self.selected_id = Some(cid);
            if let Some(card) = self.cards.iter().find(|c| c.id == cid).cloned() {
                if card.locked {
                    self.status = format!("Selected locked card: {}", card.title);
                    return true;
                }
                let (wx, wy) = screen_to_world(sx, sy, self.cam_x, self.cam_y, self.zoom_pct);
                self.drag = Some(DragState::MoveCard {
                    card_id: cid,
                    orig_x: card.x,
                    orig_y: card.y,
                    start_wx: wx,
                    start_wy: wy,
                    pushed_undo: false,
                });
                self.status = format!("Selected: {}", card.title);
                return true;
            }
        }

        // Background click drags to pan infinite canvas
        self.drag = Some(DragState::Pan {
            last_sx: sx,
            last_sy: sy,
        });
        true
    }

    pub fn update_canvas_drag(&mut self, sx: i32, sy: i32) -> bool {
        let Some(state) = self.drag else {
            return false;
        };
        match state {
            DragState::Pan { last_sx, last_sy } => {
                let dx_s = sx - last_sx;
                let dy_s = sy - last_sy;
                if dx_s == 0 && dy_s == 0 {
                    return false;
                }
                let z = self.zoom_pct.max(25);
                let dx_w = (dx_s * 100) / z;
                let dy_w = (dy_s * 100) / z;
                self.cam_x = (self.cam_x - dx_w).clamp(-4000, 4000);
                self.cam_y = (self.cam_y - dy_w).clamp(-4000, 4000);
                self.drag = Some(DragState::Pan {
                    last_sx: sx,
                    last_sy: sy,
                });
                true
            }
            DragState::MoveCard {
                card_id,
                orig_x,
                orig_y,
                start_wx,
                start_wy,
                pushed_undo,
            } => {
                let (wx, wy) = screen_to_world(sx, sy, self.cam_x, self.cam_y, self.zoom_pct);
                let nx = (orig_x + (wx - start_wx)).clamp(-3600, 3600);
                let ny = (orig_y + (wy - start_wy)).clamp(-3600, 3600);
                let changed = self
                    .cards
                    .iter()
                    .find(|c| c.id == card_id)
                    .map(|c| c.x != nx || c.y != ny)
                    .unwrap_or(false);
                if !changed {
                    return false;
                }
                if !pushed_undo {
                    self.push_undo();
                    self.drag = Some(DragState::MoveCard {
                        card_id,
                        orig_x,
                        orig_y,
                        start_wx,
                        start_wy,
                        pushed_undo: true,
                    });
                }
                if let Some(c) = self.cards.iter_mut().find(|c| c.id == card_id) {
                    c.x = nx;
                    c.y = ny;
                }
                true
            }
            DragState::ResizeCard {
                card_id,
                orig_scale,
                start_sx,
                pushed_undo,
            } => {
                let delta = (sx - start_sx) / 2;
                let ns = (orig_scale + delta).clamp(MIN_CARD_SCALE, MAX_CARD_SCALE);
                let changed = self
                    .cards
                    .iter()
                    .find(|c| c.id == card_id)
                    .map(|c| c.scale_pct != ns)
                    .unwrap_or(false);
                if !changed {
                    return false;
                }
                if !pushed_undo {
                    self.push_undo();
                    self.drag = Some(DragState::ResizeCard {
                        card_id,
                        orig_scale,
                        start_sx,
                        pushed_undo: true,
                    });
                }
                if let Some(c) = self.cards.iter_mut().find(|c| c.id == card_id) {
                    c.scale_pct = ns;
                    self.status = format!("Resized '{}' to {}%", c.title, ns);
                }
                true
            }
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    // ========================================================================
    // Real Industry Exports & `.refboard.json` Persistence
    // ========================================================================

    pub fn export_moodboard_png(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let png = encode_flattened_moodboard_png(
            &self.cards,
            &self.images,
            &self.palette,
            self.global_grayscale,
        );
        let len = png.len();
        if let Err(e) = fs.write_file(DEFAULT_PNG_EXPORT_PATH, &png) {
            self.sem_log.log_error(ts, 0, "export.png", DEFAULT_PNG_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", DEFAULT_PNG_EXPORT_PATH, len);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.png",
            DEFAULT_PNG_EXPORT_PATH,
            &format!("{} B", len),
        );
        Ok(len)
    }

    pub fn export_palette_gpl_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let gpl = export_palette_gpl(&self.board_title, &self.palette);
        let len = gpl.len();
        if let Err(e) = fs.write_file(DEFAULT_GPL_EXPORT_PATH, gpl.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.gpl", DEFAULT_GPL_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported GIMP palette {} ({} B)", DEFAULT_GPL_EXPORT_PATH, len);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.gpl",
            DEFAULT_GPL_EXPORT_PATH,
            &format!("{} B", len),
        );
        Ok(len)
    }

    pub fn export_palette_hex_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let hex = export_palette_hex(&self.palette);
        let len = hex.len();
        if let Err(e) = fs.write_file(DEFAULT_HEX_EXPORT_PATH, hex.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.hex", DEFAULT_HEX_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported Hex palette {} ({} B)", DEFAULT_HEX_EXPORT_PATH, len);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.hex",
            DEFAULT_HEX_EXPORT_PATH,
            &format!("{} B", len),
        );
        Ok(len)
    }

    pub fn board_json_path(&self) -> String {
        let p = self.file_path.trim();
        if p.ends_with(".refboard.json") || p.ends_with(".json") {
            String::from(p)
        } else {
            String::from(DEFAULT_BOARD_PATH)
        }
    }

    pub fn save_board_json(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let path = self.board_json_path();
        let json = serialize_board_json(
            &self.board_title,
            self.cam_x,
            self.cam_y,
            self.zoom_pct,
            self.global_grayscale,
            &self.palette,
            &self.cards,
        );
        let len = json.len();
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(ts, 0, "board.save", &path, &e);
            return Err(e);
        }
        self.dirty = false;
        self.status = format!("Saved {} ({} cards, {} B)", path, self.cards.len(), len);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "board.save",
            &path,
            &format!("{} B ({} cards)", len, self.cards.len()),
        );
        Ok(len)
    }

    pub fn load_board_json(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let trimmed = String::from(self.file_path.trim());
        let lower = trimmed.to_ascii_lowercase();
        // Also support loading `.gpl` or `.hex` palettes directly into the 8-slot Board Palette
        if lower.ends_with(".gpl") || lower.ends_with(".hex") {
            let bytes = match fs.read_file(&trimmed, 256 * 1024) {
                Ok(b) => b,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "palette.load", &trimmed, &e);
                    return Err(e);
                }
            };
            let text = match core::str::from_utf8(&bytes) {
                Ok(t) => t,
                Err(_) => {
                    let err = String::from("Invalid UTF-8 palette file");
                    self.sem_log.log_error(ts, 0, "palette.load", &trimmed, &err);
                    return Err(err);
                }
            };
            let parsed = if lower.ends_with(".gpl") {
                parse_palette_gpl(text)
            } else {
                parse_palette_hex(text)
            };
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    self.sem_log.log_error(ts, 0, "palette.load", &trimmed, &e);
                    return Err(e);
                }
            };
            self.push_undo();
            let count = parsed.len().min(PALETTE_SLOTS);
            for (i, sw) in parsed.into_iter().take(PALETTE_SLOTS).enumerate() {
                self.palette[i] = sw;
            }
            let sw = &self.palette[self.active_swatch];
            self.sampled_rgb = (sw.r, sw.g, sw.b);
            self.status = format!("Loaded {count} swatches from {trimmed}");
            self.sem_log.log_file(
                ts,
                LogActor::App,
                "palette.load",
                &trimmed,
                &format!("{} swatches", count),
            );
            return Ok(count);
        }

        let path = self.board_json_path();
        let bytes = match fs.read_file(&path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "board.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 JSON");
                self.sem_log.log_error(ts, 0, "board.load", &path, &err);
                return Err(err);
            }
        };
        let loaded = match deserialize_board_json(text, fs) {
            Ok(l) => l,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "board.load", &path, &e);
                return Err(e);
            }
        };
        self.board_title = loaded.board_title;
        self.cam_x = loaded.cam_x;
        self.cam_y = loaded.cam_y;
        self.zoom_pct = loaded.zoom_pct;
        self.global_grayscale = loaded.global_grayscale;
        self.palette = loaded.palette;
        self.cards = loaded.cards;
        self.images = loaded.images;
        self.next_card_id = self.cards.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.next_z = self.cards.iter().map(|c| c.z_order).max().unwrap_or(0) + 1;
        self.selected_id = self.cards.first().map(|c| c.id);
        let sw = &self.palette[self.active_swatch];
        self.sampled_rgb = (sw.r, sw.g, sw.b);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.dirty = false;
        let count = self.cards.len();
        self.status = format!("Loaded {} ({} cards)", path, count);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "board.load",
            &path,
            &format!("{} cards", count),
        );
        Ok(count)
    }
}

pub fn scale_step_up() -> i32 {
    CARD_SCALE_STEP
}

pub fn scale_step_down() -> i32 {
    -CARD_SCALE_STEP
}
