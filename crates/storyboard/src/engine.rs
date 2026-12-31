//! StoryBoard Pro — Core pure-integer storyboard document engine:
//! board sequence management, 24-level Undo/Redo, drawing strokes, animatic timing,
//! and industry format I/O via `studio_io::FsBackend`.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{FsBackend, RgbaImage};

use crate::export::{
    deserialize_project_json, export_animatic_gif, export_cmx3600_edl, export_pdf_storyboard,
    export_png_contact_sheet, serialize_project_json, ProjectData,
};
use crate::layout::MAX_VISIBLE_BOARDS;
use crate::model::{
    format_runtime_ds, format_seconds_ds, render_board_image, AspectRatio, Board, CameraMove,
    FocusField, Point, ShotType, Stroke, StrokeKind, Tool, BRUSH_SIZES, CANVAS_H, CANVAS_W,
    MAX_DURATION_DS, MIN_DURATION_DS, SWATCHES, SWATCH_CHARCOAL, SWATCH_COUNT,
};
use crate::showcase::{build_dawn_signal_showcase, SHOWCASE_TITLE};

pub const MAX_UNDO: usize = 24;
pub const MAX_BOARDS: usize = 48;

pub const DEFAULT_PROJECT_PATH: &str = "/home/dawn_signal.sboard.json";
pub const DEFAULT_PDF_PATH: &str = "/home/storyboard.pdf";
pub const DEFAULT_GIF_PATH: &str = "/home/animatic.gif";
pub const DEFAULT_EDL_PATH: &str = "/home/storyboard.edl";
pub const DEFAULT_SHEET_PATH: &str = "/home/storyboard_sheet.png";

#[derive(Debug, Clone)]
struct UndoSnapshot {
    title: String,
    aspect: AspectRatio,
    boards: Vec<Board>,
    current_board: usize,
}

pub struct StoryboardDocument {
    pub title: String,
    pub aspect: AspectRatio,
    pub boards: Vec<Board>,
    pub current_board: usize,
    pub strip_scroll: usize,

    pub tool: Tool,
    pub color_idx: u8,
    pub thickness_idx: usize,
    pub rule_of_thirds: bool,
    pub onion_skin: bool,

    pub playing: bool,
    pub loop_playback: bool,

    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub dirty: bool,
    pub cursor_pos: (i16, i16),

    pub active_stroke: Option<Stroke>,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl StoryboardDocument {
    /// Open PAUSED on Board #2 (index 1) of the 6-board "Ep01 - Dawn Signal" showcase
    /// with Rule-of-Thirds ON and bold directional camera-move arrow visible.
    pub fn new() -> Self {
        let boards = build_dawn_signal_showcase();
        let total = boards.iter().map(|b| b.duration_ds as u32).sum();
        Self {
            title: String::from(SHOWCASE_TITLE),
            aspect: AspectRatio::Widescreen16x9,
            boards,
            current_board: 1, // Opens on Board #2 (CU · Dolly · Mira visor)
            strip_scroll: 0,
            tool: Tool::Pencil,
            color_idx: SWATCH_CHARCOAL,
            thickness_idx: 1, // 4px
            rule_of_thirds: true,
            onion_skin: false,
            playing: false,
            loop_playback: true,
            focus: FocusField::None,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            status: format!(
                "Loaded {} (6 boards, {}) - Paused on Board #2",
                SHOWCASE_TITLE,
                format_runtime_ds(total)
            ),
            dirty: false,
            cursor_pos: (192, 108),
            active_stroke: None,
            sem_log: SemanticLogger::new("storyboard"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn current(&self) -> &Board {
        &self.boards[self.current_board]
    }

    pub fn prev_board_ref(&self) -> Option<&Board> {
        if self.current_board > 0 {
            self.boards.get(self.current_board - 1)
        } else {
            None
        }
    }

    pub fn brush_thickness(&self) -> u8 {
        BRUSH_SIZES[self.thickness_idx.min(BRUSH_SIZES.len() - 1)]
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn total_duration_ds(&self) -> u32 {
        self.boards.iter().map(|b| b.duration_ds as u32).sum()
    }

    /// Start timestamp (in deciseconds) of the currently selected board in the sequence.
    pub fn playhead_offset_ds(&self) -> u32 {
        self.boards
            .iter()
            .take(self.current_board)
            .map(|b| b.duration_ds as u32)
            .sum()
    }

    pub fn visible_board_count(&self) -> usize {
        self.boards
            .len()
            .saturating_sub(self.strip_scroll)
            .min(MAX_VISIBLE_BOARDS)
    }

    fn snapshot(&self) -> UndoSnapshot {
        UndoSnapshot {
            title: self.title.clone(),
            aspect: self.aspect,
            boards: self.boards.clone(),
            current_board: self.current_board,
        }
    }

    fn push_undo(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.dirty = true;
    }

    fn ensure_current_visible(&mut self) {
        if self.current_board < self.strip_scroll {
            self.strip_scroll = self.current_board;
        } else if self.current_board >= self.strip_scroll + MAX_VISIBLE_BOARDS {
            self.strip_scroll = self.current_board + 1 - MAX_VISIBLE_BOARDS;
        }
        let max_scroll = self.boards.len().saturating_sub(MAX_VISIBLE_BOARDS);
        if self.strip_scroll > max_scroll {
            self.strip_scroll = max_scroll;
        }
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
        self.title = prev.title;
        self.aspect = prev.aspect;
        self.boards = prev.boards;
        self.current_board = prev.current_board.min(self.boards.len().saturating_sub(1));
        self.active_stroke = None;
        self.ensure_current_visible();
        self.dirty = true;
        self.status = format!("Undo (remaining: {})", self.undo_stack.len());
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
        self.title = next.title;
        self.aspect = next.aspect;
        self.boards = next.boards;
        self.current_board = next.current_board.min(self.boards.len().saturating_sub(1));
        self.active_stroke = None;
        self.ensure_current_visible();
        self.dirty = true;
        self.status = format!("Redo (remaining: {})", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Project & Showcase Reset
    // ========================================================================

    pub fn new_blank_project(&mut self) {
        self.push_undo();
        self.title = String::from("Untitled Sequence");
        self.aspect = AspectRatio::Widescreen16x9;
        self.boards = vec![Board::blank()];
        self.current_board = 0;
        self.strip_scroll = 0;
        self.playing = false;
        self.active_stroke = None;
        self.focus = FocusField::None;
        self.status = String::from("Created new blank storyboard (1 board)");
    }

    pub fn reload_showcase(&mut self) {
        self.push_undo();
        self.title = String::from(SHOWCASE_TITLE);
        self.aspect = AspectRatio::Widescreen16x9;
        self.boards = build_dawn_signal_showcase();
        self.current_board = 1;
        self.strip_scroll = 0;
        self.rule_of_thirds = true;
        self.playing = false;
        self.active_stroke = None;
        self.focus = FocusField::None;
        self.status = format!("Reloaded {} showcase (Board #2)", SHOWCASE_TITLE);
    }

    pub fn clear_current_board(&mut self) {
        if self.boards[self.current_board].strokes.is_empty() {
            self.status = format!("Board #{} is already blank", self.current_board + 1);
            return;
        }
        self.push_undo();
        self.boards[self.current_board].strokes.clear();
        self.active_stroke = None;
        self.status = format!("Cleared artwork on Board #{}", self.current_board + 1);
    }

    // ========================================================================
    // Tool, Brush, Swatch, Aspect & Overlay Settings
    // ========================================================================

    pub fn set_tool(&mut self, tool: Tool) {
        self.tool = tool;
        self.focus = FocusField::None;
        self.status = format!("Tool: {} ({})", tool.name(), tool.shortcut());
    }

    pub fn set_swatch(&mut self, idx: usize) {
        let clamped = idx.min(SWATCH_COUNT - 1);
        self.color_idx = clamped as u8;
        self.status = format!("Ink: {}", SWATCHES[clamped].name);
    }

    pub fn set_thickness_idx(&mut self, idx: usize) {
        let clamped = idx.min(BRUSH_SIZES.len() - 1);
        self.thickness_idx = clamped;
        self.status = format!("Brush thickness: {}px", BRUSH_SIZES[clamped]);
    }

    pub fn step_thickness(&mut self, delta: i32) {
        let next = (self.thickness_idx as i32 + delta).clamp(0, (BRUSH_SIZES.len() - 1) as i32);
        self.set_thickness_idx(next as usize);
    }

    pub fn set_aspect(&mut self, aspect: AspectRatio) {
        if self.aspect != aspect {
            self.push_undo();
            self.aspect = aspect;
            self.status = format!("Aspect ratio: {}", aspect.label());
        }
    }

    pub fn toggle_rule_of_thirds(&mut self) {
        self.rule_of_thirds = !self.rule_of_thirds;
        self.status = format!(
            "Rule-of-Thirds Grid: {}",
            if self.rule_of_thirds { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_onion_skin(&mut self) {
        self.onion_skin = !self.onion_skin;
        self.status = format!(
            "Onion Skin Prev Board: {}",
            if self.onion_skin { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_loop(&mut self) {
        self.loop_playback = !self.loop_playback;
        self.status = format!(
            "Animatic Loop: {}",
            if self.loop_playback { "ON" } else { "OFF" }
        );
    }

    // ========================================================================
    // Drawing Interaction (Mouse/Pointer + Semantic Canvas Commands)
    // ========================================================================

    pub fn begin_canvas_press(&mut self, x: i16, y: i16) -> bool {
        self.focus = FocusField::None;
        let pt = Point::new(
            x.clamp(0, CANVAS_W as i16 - 1),
            y.clamp(0, CANVAS_H as i16 - 1),
        );
        self.cursor_pos = (pt.x, pt.y);
        let pts = if self.tool.is_two_point_shape() {
            vec![pt, pt]
        } else {
            vec![pt]
        };
        self.active_stroke = Some(Stroke::new(
            self.tool.to_stroke_kind(),
            self.color_idx,
            self.brush_thickness(),
            pts,
        ));
        true
    }

    pub fn update_canvas_drag(&mut self, x: i16, y: i16) -> bool {
        let pt = Point::new(
            x.clamp(0, CANVAS_W as i16 - 1),
            y.clamp(0, CANVAS_H as i16 - 1),
        );
        self.cursor_pos = (pt.x, pt.y);
        let Some(ref mut stroke) = self.active_stroke else {
            return false;
        };
        if self.tool.is_two_point_shape() {
            if stroke.points.len() >= 2 {
                if stroke.points[1] == pt {
                    return false;
                }
                stroke.points[1] = pt;
            } else {
                stroke.points.push(pt);
            }
            return true;
        }
        // Freehand polyline (Pencil / Marker / Eraser): decimate points closer than 2px
        if let Some(last) = stroke.points.last() {
            let dx = (pt.x - last.x).abs();
            let dy = (pt.y - last.y).abs();
            if dx < 2 && dy < 2 {
                return false;
            }
        }
        if stroke.points.len() < 1024 {
            stroke.points.push(pt);
        }
        true
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(stroke) = self.active_stroke.take() else {
            return false;
        };
        self.push_undo();
        let kind_name = stroke.kind.code();
        self.boards[self.current_board].strokes.push(stroke);
        self.status = format!(
            "Drew {} on Board #{} ({} strokes)",
            kind_name,
            self.current_board + 1,
            self.boards[self.current_board].strokes.len()
        );
        true
    }

    /// Execute a concise semantic drawing command on the active board:
    /// e.g. `"line 20 40 300 180"`, `"arrow 40 120 260 80"`, `"rect 50 50 180 140"`,
    /// `"ellipse 100 40 240 170"`, `"pencil 20 20 60 40 100 30"`, `"marker ..."`, `"erase ..."`, `"clear"`.
    pub fn apply_canvas_command(&mut self, cmd: &str) -> Result<String, String> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        if parts.is_empty() {
            return Err(String::from("Empty canvas command"));
        }
        let op = parts[0].to_ascii_lowercase();
        if op == "clear" {
            self.clear_current_board();
            return Ok(String::from("Cleared board"));
        }
        let kind = match op.as_str() {
            "pencil" | "stroke" => StrokeKind::Pencil,
            "marker" | "wash" => StrokeKind::Marker,
            "line" => StrokeKind::Line,
            "rect" => StrokeKind::Rect,
            "ellipse" | "circle" => StrokeKind::Ellipse,
            "arrow" | "camarrow" => StrokeKind::CameraArrow,
            "erase" | "eraser" => StrokeKind::Erase,
            _ => return Err(format!("Unknown canvas op '{op}'")),
        };
        let coords: Result<Vec<i16>, _> = parts[1..].iter().map(|s| s.parse::<i16>()).collect();
        let coords = coords.map_err(|_| String::from("Invalid integer coordinates"))?;
        if coords.len() < 4 || coords.len() % 2 != 0 {
            return Err(String::from("Expected even number of coordinates (>= 4)"));
        }
        let mut points = Vec::with_capacity(coords.len() / 2);
        for pair in coords.chunks_exact(2) {
            points.push(Point::new(
                pair[0].clamp(0, CANVAS_W as i16 - 1),
                pair[1].clamp(0, CANVAS_H as i16 - 1),
            ));
        }
        self.push_undo();
        let thick = self.brush_thickness();
        let col = self.color_idx;
        self.boards[self.current_board].strokes.push(Stroke::new(
            kind,
            col,
            thick,
            points,
        ));
        let msg = format!(
            "Added {} stroke to Board #{}",
            kind.code(),
            self.current_board + 1
        );
        self.status = msg.clone();
        Ok(msg)
    }

    // ========================================================================
    // Shot Metadata & Directing Controls
    // ========================================================================

    pub fn set_shot_type(&mut self, st: ShotType) {
        if self.boards[self.current_board].shot_type != st {
            self.push_undo();
            self.boards[self.current_board].shot_type = st;
            self.status = format!(
                "Board #{} Shot Type: {} ({})",
                self.current_board + 1,
                st.code(),
                st.full_name()
            );
        }
    }

    pub fn set_camera_move(&mut self, cm: CameraMove) {
        if self.boards[self.current_board].camera_move != cm {
            self.push_undo();
            self.boards[self.current_board].camera_move = cm;
            self.status = format!(
                "Board #{} Camera Move: {}",
                self.current_board + 1,
                cm.label()
            );
        }
    }

    pub fn adjust_duration_ds(&mut self, delta_ds: i32) {
        let cur = self.boards[self.current_board].duration_ds as i32;
        let next = (cur + delta_ds).clamp(MIN_DURATION_DS as i32, MAX_DURATION_DS as i32) as u16;
        self.set_duration_ds(next);
    }

    pub fn set_duration_ds(&mut self, ds: u16) {
        let clamped = ds.clamp(MIN_DURATION_DS, MAX_DURATION_DS);
        if self.boards[self.current_board].duration_ds != clamped {
            self.push_undo();
            self.boards[self.current_board].duration_ds = clamped;
            self.status = format!(
                "Board #{} duration: {} (Total {})",
                self.current_board + 1,
                format_seconds_ds(clamped),
                format_runtime_ds(self.total_duration_ds())
            );
        }
    }

    /// Parse human duration strings like `"2.5"`, `"2.5s"`, `"3"`, or `"25ds"` in pure integer math.
    pub fn parse_duration_str(raw: &str) -> Option<u16> {
        let s = raw.trim().to_ascii_lowercase();
        if let Some(ds_str) = s.strip_suffix("ds") {
            let v = ds_str.trim().parse::<u16>().ok()?;
            return Some(v.clamp(MIN_DURATION_DS, MAX_DURATION_DS));
        }
        let s = s.strip_suffix('s').unwrap_or(&s).trim();
        if let Some((whole, frac)) = s.split_once('.') {
            let w: u16 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
            let f_char = frac.chars().next().unwrap_or('0');
            let f = f_char.to_digit(10)? as u16;
            Some((w.saturating_mul(10).saturating_add(f)).clamp(MIN_DURATION_DS, MAX_DURATION_DS))
        } else {
            let w: u16 = s.parse().ok()?;
            Some(w.saturating_mul(10).clamp(MIN_DURATION_DS, MAX_DURATION_DS))
        }
    }

    pub fn set_title(&mut self, title: &str) {
        let clean: String = title.trim().chars().take(64).collect();
        if !clean.is_empty() && self.title != clean {
            self.push_undo();
            self.title = clean;
            self.status = format!("Sequence title: {}", self.title);
        }
    }

    pub fn set_action_text(&mut self, text: &str) {
        let trimmed: String = text.chars().take(160).collect();
        if self.boards[self.current_board].action != trimmed {
            self.push_undo();
            self.boards[self.current_board].action = trimmed;
            self.status = format!("Updated Action note on Board #{}", self.current_board + 1);
        }
    }

    pub fn set_dialogue_text(&mut self, text: &str) {
        let trimmed: String = text.chars().take(160).collect();
        if self.boards[self.current_board].dialogue != trimmed {
            self.push_undo();
            self.boards[self.current_board].dialogue = trimmed;
            self.status = format!("Updated Dialogue note on Board #{}", self.current_board + 1);
        }
    }

    // ========================================================================
    // Board Strip Timeline & Live Animatic Playback
    // ========================================================================

    pub fn select_board(&mut self, idx: usize) {
        if idx < self.boards.len() {
            self.current_board = idx;
            self.active_stroke = None;
            self.ensure_current_visible();
            let b = &self.boards[self.current_board];
            self.status = format!(
                "Board #{}/{} [{} · {} · {}]",
                self.current_board + 1,
                self.boards.len(),
                b.shot_type.code(),
                b.camera_move.label(),
                b.duration_text()
            );
        }
    }

    pub fn prev_board(&mut self) {
        if self.boards.len() <= 1 {
            return;
        }
        let target = if self.current_board == 0 {
            self.boards.len() - 1
        } else {
            self.current_board - 1
        };
        self.select_board(target);
    }

    pub fn next_board(&mut self) {
        if self.boards.len() <= 1 {
            return;
        }
        let target = (self.current_board + 1) % self.boards.len();
        self.select_board(target);
    }

    pub fn add_board(&mut self) {
        if self.boards.len() >= MAX_BOARDS {
            self.status = format!("Board limit reached ({MAX_BOARDS})");
            return;
        }
        self.push_undo();
        let insert_at = self.current_board + 1;
        let mut b = Board::blank();
        b.action = format!("Shot #{} blocking notes", insert_at + 1);
        self.boards.insert(insert_at, b);
        self.current_board = insert_at;
        self.ensure_current_visible();
        self.status = format!(
            "Added Board #{} (total {} boards, {})",
            self.current_board + 1,
            self.boards.len(),
            format_runtime_ds(self.total_duration_ds())
        );
    }

    pub fn duplicate_board(&mut self) {
        if self.boards.len() >= MAX_BOARDS {
            self.status = format!("Board limit reached ({MAX_BOARDS})");
            return;
        }
        self.push_undo();
        let cloned = self.boards[self.current_board].clone();
        let insert_at = self.current_board + 1;
        self.boards.insert(insert_at, cloned);
        self.current_board = insert_at;
        self.ensure_current_visible();
        self.status = format!(
            "Duplicated to Board #{} (total {} boards)",
            self.current_board + 1,
            self.boards.len()
        );
    }

    pub fn move_board_left(&mut self) -> bool {
        if self.current_board == 0 {
            return false;
        }
        self.push_undo();
        self.boards.swap(self.current_board - 1, self.current_board);
        self.current_board -= 1;
        self.ensure_current_visible();
        self.status = format!("Moved board left to #{}", self.current_board + 1);
        true
    }

    pub fn move_board_right(&mut self) -> bool {
        if self.current_board + 1 >= self.boards.len() {
            return false;
        }
        self.push_undo();
        self.boards.swap(self.current_board, self.current_board + 1);
        self.current_board += 1;
        self.ensure_current_visible();
        self.status = format!("Moved board right to #{}", self.current_board + 1);
        true
    }

    pub fn delete_board(&mut self) -> bool {
        if self.boards.len() <= 1 {
            self.status = String::from("Cannot delete the last remaining board");
            return false;
        }
        self.push_undo();
        let removed = self.current_board;
        self.boards.remove(removed);
        if self.current_board >= self.boards.len() {
            self.current_board = self.boards.len() - 1;
        }
        self.active_stroke = None;
        self.ensure_current_visible();
        self.status = format!(
            "Deleted Board #{} ({} boards remaining)",
            removed + 1,
            self.boards.len()
        );
        true
    }

    pub fn scroll_strip(&mut self, delta: i32) {
        let max_scroll = self.boards.len().saturating_sub(MAX_VISIBLE_BOARDS);
        let next = (self.strip_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.strip_scroll = next;
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.focus = FocusField::None;
        self.status = if self.playing {
            format!(
                "Playing animatic ({} boards, {})",
                self.boards.len(),
                format_runtime_ds(self.total_duration_ds())
            )
        } else {
            format!("Paused on Board #{}", self.current_board + 1)
        };
    }

    /// Advance animatic playhead to the next board when current board's duration elapses.
    pub fn step_playback(&mut self) -> bool {
        if !self.playing || self.boards.is_empty() {
            return false;
        }
        if self.current_board + 1 < self.boards.len() {
            self.current_board += 1;
            self.ensure_current_visible();
            return true;
        }
        if self.loop_playback {
            self.current_board = 0;
            self.ensure_current_visible();
            true
        } else {
            self.playing = false;
            self.status = String::from("Animatic playback finished");
            true
        }
    }

    /// Render the currently active board (with optional onion skin, grid, aspect matte, and live stroke preview).
    pub fn render_active_canvas(&self) -> RgbaImage {
        render_board_image(
            self.current(),
            self.prev_board_ref(),
            self.aspect,
            self.rule_of_thirds,
            self.onion_skin,
            true,
            self.active_stroke.as_ref(),
        )
    }

    // ========================================================================
    // File Persistence & Industry Format Exports (`FsBackend`)
    // ========================================================================

    pub fn to_project_data(&self) -> ProjectData {
        ProjectData {
            title: self.title.clone(),
            aspect: self.aspect,
            current_board: self.current_board,
            rule_of_thirds: self.rule_of_thirds,
            onion_skin: self.onion_skin,
            boards: self.boards.clone(),
        }
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        let json = serialize_project_json(&self.to_project_data());
        fs.write_file(&path, json.as_bytes())?;
        self.file_path = path.clone();
        self.dirty = false;
        self.status = format!("Saved {} ({} bytes)", path, json.len());
        Ok(json.len())
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        let bytes = fs.read_file(&path, 2 * 1024 * 1024)?;
        let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 file"))?;
        let data = deserialize_project_json(text)?;
        self.push_undo();
        self.title = data.title;
        self.aspect = data.aspect;
        self.boards = data.boards;
        self.current_board = data.current_board;
        self.rule_of_thirds = data.rule_of_thirds;
        self.onion_skin = data.onion_skin;
        self.playing = false;
        self.active_stroke = None;
        self.dirty = false;
        self.ensure_current_visible();
        let n = self.boards.len();
        self.status = format!("Loaded {} ({n} boards)", path);
        Ok(n)
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export_pdf_storyboard(&self.title, self.aspect, &self.boards);
        fs.write_file(DEFAULT_PDF_PATH, &bytes)?;
        self.status = format!("Exported PDF {} ({} bytes)", DEFAULT_PDF_PATH, bytes.len());
        Ok(bytes.len())
    }

    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export_animatic_gif(self.aspect, &self.boards);
        fs.write_file(DEFAULT_GIF_PATH, &bytes)?;
        self.status = format!("Exported GIF89a {} ({} bytes)", DEFAULT_GIF_PATH, bytes.len());
        Ok(bytes.len())
    }

    pub fn export_edl_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let edl = export_cmx3600_edl(&self.title, &self.boards);
        fs.write_file(DEFAULT_EDL_PATH, edl.as_bytes())?;
        self.status = format!(
            "Exported CMX 3600 EDL {} ({} bytes)",
            DEFAULT_EDL_PATH,
            edl.len()
        );
        Ok(edl.len())
    }

    pub fn export_sheet_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let bytes = export_png_contact_sheet(&self.title, self.aspect, &self.boards);
        fs.write_file(DEFAULT_SHEET_PATH, &bytes)?;
        self.status = format!(
            "Exported PNG Sheet {} ({} bytes)",
            DEFAULT_SHEET_PATH,
            bytes.len()
        );
        Ok(bytes.len())
    }
}
