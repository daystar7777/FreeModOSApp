//! StoryBoard Pro — Real industry format exports & lossless `.sboard.json` persistence:
//! 1. Multi-panel Printable PDF 1.4 Storyboard Sheet (`2x3` panels per A4 page)
//! 2. Animated Animatic GIF89a (`NETSCAPE2.0` looping, exact per-board timing)
//! 3. Standard CMX 3600 EDL (`TITLE:`, `FCM: NON-DROP FRAME`, 24fps SMPTE timecodes)
//! 4. 3-Column RGBA PNG Contact Sheet with shot slate headers
//! 5. Lossless `.sboard.json` project serializer & zero-dependency `no_std` parser.

use alloc::{format, string::String, vec::Vec};
use studio_io::{
    encode_animated_gif, encode_png, PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage,
};

use crate::model::{
    downsample_panel_256x144, draw_mini_text, ds_to_frames24, format_runtime_ds,
    frames_to_tc24, render_board_image, AspectRatio, Board, CameraMove, Point, ShotType, Stroke,
    StrokeKind, CANVAS_H, CANVAS_W, MAX_DURATION_DS, MIN_DURATION_DS, SWATCH_COUNT,
};

/// Lightweight parsed representation of a `.sboard.json` project file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectData {
    pub title: String,
    pub aspect: AspectRatio,
    pub current_board: usize,
    pub rule_of_thirds: bool,
    pub onion_skin: bool,
    pub boards: Vec<Board>,
}

// ============================================================================
// 1. Multi-Panel Printable PDF 1.4 Storyboard Sheet (2x3 per A4 page)
// ============================================================================

/// Pure-integer word wrapper returning at most `max_lines` lines of `<= max_chars` ASCII chars.
fn wrap_text_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            if word.len() > max_chars {
                cur.push_str(&word[..max_chars.saturating_sub(1)]);
            } else {
                cur.push_str(word);
            }
        } else if cur.len() + 1 + word.len() <= max_chars {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            if lines.len() >= max_lines {
                return lines;
            }
            cur = String::new();
            if word.len() > max_chars {
                cur.push_str(&word[..max_chars.saturating_sub(1)]);
            } else {
                cur.push_str(word);
            }
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

/// Export a multi-panel printable A4 PDF 1.4 Storyboard Sheet (`2x3` panels per page).
pub fn export_pdf_storyboard(title: &str, aspect: AspectRatio, boards: &[Board]) -> Vec<u8> {
    let mut pdf = PdfDoc::new(title);
    pdf.author = String::from("StoryBoard Pro - FreeModOS");

    let total_ds: u32 = boards.iter().map(|b| b.duration_ds as u32).sum();
    let runtime_str = format_runtime_ds(total_ds);
    let per_page = 6usize;
    let total_pages = boards.len().div_ceil(per_page).max(1);

    for page_idx in 0..total_pages {
        let mut page = PdfPage::a4();
        // Clean paper background
        page.fill_rect(0, 0, 595, 842, PdfColor::rgb(250, 250, 248));

        // Top studio banner
        page.fill_rect(28, 20, 539, 40, PdfColor::rgb(22, 28, 42));
        page.fill_rect(28, 58, 539, 2, PdfColor::rgb(217, 119, 6));
        page.draw_text(
            40,
            40,
            13,
            PdfFont::HelveticaBold,
            PdfColor::rgb(255, 255, 255),
            &format!("STORYBOARD PRO  |  {}", title),
        );
        let sub = format!(
            "Aspect {}  |  {} Boards  |  Runtime {}  |  Page {}/{}",
            aspect.label(),
            boards.len(),
            runtime_str,
            page_idx + 1,
            total_pages
        );
        page.draw_text(
            40,
            53,
            8,
            PdfFont::Helvetica,
            PdfColor::rgb(203, 213, 225),
            &sub,
        );

        let start = page_idx * per_page;
        let end = (start + per_page).min(boards.len());
        for (slot, b_idx) in (start..end).enumerate() {
            let board = &boards[b_idx];
            let col = (slot % 2) as i32;
            let row = (slot / 2) as i32;
            let px = 28 + col * 275;
            let py = 72 + row * 246;
            let pw = 264;
            let ph = 236;

            // Card container
            page.fill_rect(px, py, pw, ph, PdfColor::rgb(255, 255, 255));
            page.stroke_rect(px, py, pw, ph, PdfColor::rgb(185, 192, 204), 8);

            // Panel slate header
            page.fill_rect(px, py, pw, 20, PdfColor::rgb(34, 41, 58));
            let hdr_left = format!(
                "#{:02}  {}  |  {}",
                b_idx + 1,
                board.shot_type.code(),
                board.camera_move.label()
            );
            page.draw_text(
                px + 7,
                py + 13,
                9,
                PdfFont::HelveticaBold,
                PdfColor::rgb(248, 250, 252),
                &hdr_left,
            );
            let dur_lbl = board.duration_text();
            page.draw_text(
                px + pw - 34,
                py + 13,
                9,
                PdfFont::Courier,
                PdfColor::rgb(251, 191, 36),
                &dur_lbl,
            );

            // Render board artwork at 256x144 and embed at 252x142 (16:9)
            let full_img = render_board_image(board, None, aspect, false, false, true, None);
            let panel_img = downsample_panel_256x144(&full_img);
            page.draw_image(px + 6, py + 24, 252, 142, &panel_img);
            page.stroke_rect(px + 6, py + 24, 252, 142, PdfColor::rgb(120, 130, 145), 6);

            // Action notes (up to 2 lines)
            page.draw_text(
                px + 7,
                py + 178,
                7,
                PdfFont::HelveticaBold,
                PdfColor::rgb(51, 65, 85),
                "ACTION:",
            );
            let act_text = if board.action.trim().is_empty() {
                "-"
            } else {
                board.action.as_str()
            };
            let act_lines = wrap_text_lines(act_text, 44, 2);
            for (li, line) in act_lines.iter().enumerate() {
                page.draw_text(
                    px + 44,
                    py + 178 + (li as i32) * 10,
                    8,
                    PdfFont::Helvetica,
                    PdfColor::rgb(30, 41, 59),
                    line,
                );
            }

            // Divider
            page.draw_line(
                px + 6,
                py + 196,
                px + pw - 6,
                py + 196,
                PdfColor::rgb(226, 232, 240),
                5,
            );

            // Dialogue notes (up to 2 lines)
            page.draw_text(
                px + 7,
                py + 208,
                7,
                PdfFont::HelveticaBold,
                PdfColor::rgb(37, 99, 235),
                "DIALOG:",
            );
            let dlg_text = if board.dialogue.trim().is_empty() {
                "(no dialogue)"
            } else {
                board.dialogue.as_str()
            };
            let dlg_lines = wrap_text_lines(dlg_text, 44, 2);
            for (li, line) in dlg_lines.iter().enumerate() {
                page.draw_text(
                    px + 44,
                    py + 208 + (li as i32) * 10,
                    8,
                    PdfFont::HelveticaOblique,
                    PdfColor::rgb(51, 65, 85),
                    line,
                );
            }
        }

        // Page footer
        page.draw_line(28, 816, 567, 816, PdfColor::rgb(203, 213, 225), 5);
        page.draw_text(
            28,
            828,
            8,
            PdfFont::Helvetica,
            PdfColor::rgb(100, 116, 139),
            "FreeModOS StoryBoard Pro  -  Printable Multi-Panel Storyboard Sheet (PDF 1.4)",
        );
        page.draw_text(
            490,
            828,
            8,
            PdfFont::Courier,
            PdfColor::rgb(100, 116, 139),
            &format!("TRT {}", runtime_str),
        );

        pdf.add_page(page);
    }

    pdf.finish()
}

// ============================================================================
// 2. Animated Animatic GIF89a (`studio_io::encode_animated_gif`)
// ============================================================================

/// Export all boards as a looping Animated GIF89a animatic honoring each board's exact duration.
pub fn export_animatic_gif(aspect: AspectRatio, boards: &[Board]) -> Vec<u8> {
    if boards.is_empty() {
        return Vec::new();
    }
    let mut rendered: Vec<(RgbaImage, u16)> = Vec::with_capacity(boards.len());
    for (idx, board) in boards.iter().enumerate() {
        let mut frame = render_board_image(board, None, aspect, false, false, true, None);
        // Subtle lower-left animatic timecode/shot slate burn-in bar
        let slate_h = 15u32;
        let slate_y = CANVAS_H - slate_h;
        for y in slate_y..CANVAS_H {
            for x in 0..176u32 {
                let bg = frame.get(x, y);
                let (r, g, b, _) = RgbaImage::unpack(bg);
                let nr = (r as u32 * 55 + 16 * 200) / 255;
                let ng = (g as u32 * 55 + 20 * 200) / 255;
                let nb = (b as u32 * 55 + 30 * 200) / 255;
                frame.set(x, y, RgbaImage::pack(nr as u8, ng as u8, nb as u8, 255));
            }
        }
        let slate = format!(
            "#{:02} {} {} {}",
            idx + 1,
            board.shot_type.code(),
            board.camera_move.edl_tag(),
            board.duration_text()
        );
        draw_mini_text(
            &mut frame,
            5,
            slate_y as i32 + 4,
            &slate,
            RgbaImage::pack(248, 250, 252, 255),
        );
        // 1 decisecond = 10 centiseconds (GIF delay unit)
        let delay_cs = (board.duration_ds * 10).max(10);
        rendered.push((frame, delay_cs));
    }

    let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|(img, d)| (img, *d)).collect();
    encode_animated_gif(&refs, true)
}

// ============================================================================
// 3. Standard CMX 3600 EDL (24fps Non-Drop-Frame, DaVinci/Premiere/FilmStudio)
// ============================================================================

fn sanitize_edl_note(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            c if (c as u32) >= 0x20 && (c as u32) <= 0x7E => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

/// Export a standard CMX 3600 Edit Decision List (24fps non-drop-frame).
pub fn export_cmx3600_edl(title: &str, boards: &[Board]) -> String {
    let mut out = String::with_capacity(512 + boards.len() * 192);
    out.push_str(&format!("TITLE: {}\n", sanitize_edl_note(title)));
    out.push_str("FCM: NON-DROP FRAME\n\n");

    // Standard broadcast/cinema program timeline start at 01:00:00:00 (24fps)
    let mut rec_cursor: u32 = 24 * 60 * 60;

    for (idx, board) in boards.iter().enumerate() {
        let edit_num = idx + 1;
        let clip_frames = ds_to_frames24(board.duration_ds).max(1);
        let src_in = frames_to_tc24(0);
        let src_out = frames_to_tc24(clip_frames);
        let rec_in = frames_to_tc24(rec_cursor);
        let rec_out = frames_to_tc24(rec_cursor + clip_frames);
        rec_cursor += clip_frames;

        out.push_str(&format!(
            "{:03}  AX       V     C        {} {} {} {}\n",
            edit_num, src_in, src_out, rec_in, rec_out
        ));
        out.push_str(&format!(
            "* FROM CLIP NAME: SHOT_{:02}_{}_{}.PNG\n",
            edit_num,
            board.shot_type.code(),
            board.camera_move.edl_tag()
        ));
        let act = sanitize_edl_note(&board.action);
        let dlg = sanitize_edl_note(&board.dialogue);
        out.push_str(&format!(
            "* COMMENT: [{} | {} | {}] ACT: {} | DLG: {}\n\n",
            board.shot_type.code(),
            board.camera_move.label(),
            board.duration_text(),
            act,
            dlg
        ));
    }

    out
}

// ============================================================================
// 4. 3-Column RGBA PNG Contact Sheet (`studio_io::encode_png`)
// ============================================================================

/// Export a 3-column RGBA PNG Contact Sheet with dark director's slate headers.
pub fn export_png_contact_sheet(title: &str, aspect: AspectRatio, boards: &[Board]) -> Vec<u8> {
    let count = boards.len().max(1);
    let cols = count.min(3) as u32;
    let rows = (count.div_ceil(3) as u32).min(10); // keeps height <= 1850 (< MAX_IMAGE_DIM 2048)

    let pad = 16u32;
    let gap = 12u32;
    let header_h = 34u32;
    let cell_w = 256u32;
    let slate_h = 20u32;
    let panel_h = 144u32;
    let cell_h = slate_h + panel_h + 4;

    let img_w = pad * 2 + cols * cell_w + (cols.saturating_sub(1)) * gap;
    let img_h = header_h + pad + rows * cell_h + (rows.saturating_sub(1)) * gap + pad;

    let bg = RgbaImage::pack(18, 22, 31, 255);
    let mut sheet = RgbaImage::new(img_w, img_h, bg).expect("contact sheet dims valid");

    // Top studio banner
    let bar_col = RgbaImage::pack(28, 35, 50, 255);
    let accent = RgbaImage::pack(217, 119, 6, 255);
    for y in 0..header_h {
        let c = if y + 2 >= header_h { accent } else { bar_col };
        for x in 0..img_w {
            sheet.set(x, y, c);
        }
    }
    let total_ds: u32 = boards.iter().map(|b| b.duration_ds as u32).sum();
    let hdr_txt = format!(
        "STORYBOARD PRO | {} | {} | {} BOARDS | {}",
        title,
        aspect.label(),
        boards.len(),
        format_runtime_ds(total_ds)
    );
    draw_mini_text(&mut sheet, 16, 13, &hdr_txt, RgbaImage::pack(248, 250, 252, 255));

    let max_draw = (cols * rows) as usize;
    for (idx, board) in boards.iter().take(max_draw).enumerate() {
        let c = (idx % cols as usize) as u32;
        let r = (idx / cols as usize) as u32;
        let ox = pad + c * (cell_w + gap);
        let oy = header_h + pad + r * (cell_h + gap);

        // Cell slate header
        let slate_bg = RgbaImage::pack(34, 42, 58, 255);
        for y in oy..(oy + slate_h) {
            for x in ox..(ox + cell_w) {
                sheet.set(x, y, slate_bg);
            }
        }
        let label = format!(
            "#{:02} {} {} {}",
            idx + 1,
            board.shot_type.code(),
            board.camera_move.edl_tag(),
            board.duration_text()
        );
        draw_mini_text(
            &mut sheet,
            ox as i32 + 6,
            oy as i32 + 6,
            &label,
            RgbaImage::pack(241, 245, 249, 255),
        );

        // Rendered 256x144 panel
        let full = render_board_image(board, None, aspect, false, false, true, None);
        let panel = downsample_panel_256x144(&full);
        for py in 0..panel_h {
            for px in 0..cell_w {
                sheet.set(ox + px, oy + slate_h + py, panel.get(px, py));
            }
        }
        // Thin border around cell
        let border = RgbaImage::pack(71, 85, 105, 255);
        for x in ox..(ox + cell_w) {
            sheet.set(x, oy, border);
            sheet.set(x, oy + cell_h - 1, border);
        }
        for y in oy..(oy + cell_h) {
            sheet.set(ox, y, border);
            sheet.set(ox + cell_w - 1, y, border);
        }
    }

    encode_png(&sheet)
}

// ============================================================================
// 5. Lossless `.sboard.json` Project Serializer & Zero-Dep `no_std` Parser
// ============================================================================

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out.push('"');
}

pub fn serialize_project_json(proj: &ProjectData) -> String {
    let mut out = String::with_capacity(2048 + proj.boards.len() * 512);
    out.push_str("{\n  \"format\": \"storyboard-pro\",\n  \"version\": 1,\n  \"title\": ");
    push_json_str(&mut out, &proj.title);
    out.push_str(",\n  \"aspect\": ");
    push_json_str(&mut out, proj.aspect.code());
    out.push_str(&format!(
        ",\n  \"current_board\": {},\n  \"rule_of_thirds\": {},\n  \"onion_skin\": {},\n  \"boards\": [\n",
        proj.current_board, proj.rule_of_thirds, proj.onion_skin
    ));

    for (bi, b) in proj.boards.iter().enumerate() {
        out.push_str("    {\n      \"shot_type\": ");
        push_json_str(&mut out, b.shot_type.code());
        out.push_str(",\n      \"camera_move\": ");
        push_json_str(&mut out, b.camera_move.label());
        out.push_str(&format!(",\n      \"duration_ds\": {},\n      \"action\": ", b.duration_ds));
        push_json_str(&mut out, &b.action);
        out.push_str(",\n      \"dialogue\": ");
        push_json_str(&mut out, &b.dialogue);
        out.push_str(",\n      \"strokes\": [\n");
        for (si, st) in b.strokes.iter().enumerate() {
            out.push_str("        {\"kind\": ");
            push_json_str(&mut out, st.kind.code());
            out.push_str(&format!(
                ", \"color\": {}, \"thickness\": {}, \"points\": [",
                st.color_idx, st.thickness
            ));
            for (pi, pt) in st.points.iter().enumerate() {
                if pi > 0 {
                    out.push(',');
                }
                out.push_str(&format!("[{},{}]", pt.x, pt.y));
            }
            out.push_str("]}");
            if si + 1 < b.strokes.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("      ]\n    }");
        if bi + 1 < proj.boards.len() {
            out.push(',');
        }
        out.push('\n');
    }

    out.push_str("  ]\n}\n");
    out
}

// --- Minimal strict integer-only JSON value & parser (no floats, no external deps) ---

#[derive(Debug, Clone)]
enum JVal {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Arr(Vec<JVal>),
    Obj(Vec<(String, JVal)>),
}

impl JVal {
    fn as_obj(&self) -> Option<&[(String, JVal)]> {
        match self {
            Self::Obj(v) => Some(v),
            _ => None,
        }
    }
    fn as_arr(&self) -> Option<&[JVal]> {
        match self {
            Self::Arr(v) => Some(v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }
    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
    fn field(&self, key: &str) -> Option<&JVal> {
        self.as_obj()?.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", b as char, self.pos))
        }
    }

    fn parse_value(&mut self) -> Result<JVal, String> {
        if self.depth > 32 {
            return Err(String::from("JSON nesting too deep"));
        }
        match self.peek() {
            Some(b'{') => self.parse_obj(),
            Some(b'[') => self.parse_arr(),
            Some(b'"') => self.parse_string().map(JVal::Str),
            Some(b't') => self.parse_lit(b"true", JVal::Bool(true)),
            Some(b'f') => self.parse_lit(b"false", JVal::Bool(false)),
            Some(b'n') => self.parse_lit(b"null", JVal::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_int(),
            _ => Err(format!("JSON unexpected token at byte {}", self.pos)),
        }
    }

    fn parse_lit(&mut self, lit: &[u8], val: JVal) -> Result<JVal, String> {
        self.skip_ws();
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(val)
        } else {
            Err(format!("JSON invalid literal at byte {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<JVal, String> {
        self.skip_ws();
        let start = self.pos;
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(format!("JSON invalid number at byte {}", start));
        }
        let int_str = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("JSON utf8 error"))?;
        let val = int_str
            .parse::<i64>()
            .map_err(|_| format!("JSON integer overflow at byte {}", start))?;
        // Gracefully skip any fractional/exponent tail without float arithmetic
        if self.bytes.get(self.pos) == Some(&b'.') {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        Ok(JVal::Int(val))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| String::from("JSON unterminated escape"))?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.pos + 4 <= self.bytes.len() {
                                let hex = core::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                    .unwrap_or("003F");
                                let cp = u32::from_str_radix(hex, 16).unwrap_or(0x3F);
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                                self.pos += 4;
                            }
                        }
                        other => out.push(other as char),
                    }
                }
                _ => {
                    // Preserve multi-byte UTF-8 sequences cleanly
                    let start = self.pos - 1;
                    let width = if b < 0x80 {
                        1
                    } else if (b & 0xE0) == 0xC0 {
                        2
                    } else if (b & 0xF0) == 0xE0 {
                        3
                    } else {
                        4
                    };
                    let end = (start + width).min(self.bytes.len());
                    if let Ok(s) = core::str::from_utf8(&self.bytes[start..end]) {
                        out.push_str(s);
                        self.pos = end;
                    }
                }
            }
        }
        Err(String::from("JSON unterminated string"))
    }

    fn parse_arr(&mut self) -> Result<JVal, String> {
        self.expect(b'[')?;
        self.depth += 1;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("JSON expected ',' or ']' at byte {}", self.pos)),
            }
        }
        self.depth -= 1;
        Ok(JVal::Arr(items))
    }

    fn parse_obj(&mut self) -> Result<JVal, String> {
        self.expect(b'{')?;
        self.depth += 1;
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            let key = self.parse_string()?;
            self.expect(b':')?;
            let val = self.parse_value()?;
            pairs.push((key, val));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("JSON expected ',' or '}}' at byte {}", self.pos)),
            }
        }
        self.depth -= 1;
        Ok(JVal::Obj(pairs))
    }
}

/// Parse a `.sboard.json` file back into lossless `ProjectData`.
pub fn deserialize_project_json(input: &str) -> Result<ProjectData, String> {
    let mut parser = JsonParser::new(input);
    let root = parser.parse_value()?;

    let title = root
        .field("title")
        .and_then(|v| v.as_str())
        .unwrap_or("Untitled Storyboard");
    let aspect = root
        .field("aspect")
        .and_then(|v| v.as_str())
        .map(AspectRatio::from_code)
        .unwrap_or(AspectRatio::Widescreen16x9);
    let rule_of_thirds = root
        .field("rule_of_thirds")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let onion_skin = root
        .field("onion_skin")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let boards_arr = root
        .field("boards")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'boards' array in .sboard.json"))?;
    if boards_arr.is_empty() {
        return Err(String::from("Project has zero boards"));
    }

    let mut boards = Vec::with_capacity(boards_arr.len());
    for bv in boards_arr.iter().take(48) {
        let shot_type = bv
            .field("shot_type")
            .and_then(|v| v.as_str())
            .map(ShotType::from_code)
            .unwrap_or(ShotType::Ms);
        let camera_move = bv
            .field("camera_move")
            .and_then(|v| v.as_str())
            .map(CameraMove::from_code)
            .unwrap_or(CameraMove::Static);
        let duration_ds = bv
            .field("duration_ds")
            .and_then(|v| v.as_i64())
            .unwrap_or(20)
            .clamp(MIN_DURATION_DS as i64, MAX_DURATION_DS as i64) as u16;
        let action = String::from(bv.field("action").and_then(|v| v.as_str()).unwrap_or(""));
        let dialogue = String::from(bv.field("dialogue").and_then(|v| v.as_str()).unwrap_or(""));

        let mut strokes = Vec::new();
        if let Some(s_arr) = bv.field("strokes").and_then(|v| v.as_arr()) {
            for sv in s_arr.iter().take(512) {
                let kind = sv
                    .field("kind")
                    .and_then(|v| v.as_str())
                    .map(StrokeKind::from_code)
                    .unwrap_or(StrokeKind::Pencil);
                let color_idx = sv
                    .field("color")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    .clamp(0, (SWATCH_COUNT - 1) as i64) as u8;
                let thickness = sv
                    .field("thickness")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(4)
                    .clamp(1, 16) as u8;
                let mut points = Vec::new();
                if let Some(p_arr) = sv.field("points").and_then(|v| v.as_arr()) {
                    for pv in p_arr.iter().take(1024) {
                        if let Some(pair) = pv.as_arr() {
                            if pair.len() >= 2 {
                                let x = pair[0]
                                    .as_i64()
                                    .unwrap_or(0)
                                    .clamp(0, CANVAS_W as i64 - 1)
                                    as i16;
                                let y = pair[1]
                                    .as_i64()
                                    .unwrap_or(0)
                                    .clamp(0, CANVAS_H as i64 - 1)
                                    as i16;
                                points.push(Point::new(x, y));
                            }
                        }
                    }
                }
                if !points.is_empty() {
                    strokes.push(Stroke::new(kind, color_idx, thickness, points));
                }
            }
        }

        boards.push(Board {
            shot_type,
            camera_move,
            duration_ds,
            dialogue,
            action,
            strokes,
        });
    }

    let current_board = root
        .field("current_board")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .clamp(0, (boards.len() - 1) as i64) as usize;

    Ok(ProjectData {
        title: String::from(title),
        aspect,
        current_board,
        rule_of_thirds,
        onion_skin,
        boards,
    })
}
