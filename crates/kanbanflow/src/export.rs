//! KanbanFlow — Industry-standard exporters and lossless `.kanban.json` round-trip codec.
//! Pure integer (`no_std + alloc`, zero floats):
//! - Markdown Board (`/home/sprint_board.md`) with `## Column` sections & `- [x]`/`- [ ]` checkboxes
//! - RFC 4180 CSV Issue Table (`/home/sprint_issues.csv`) importable by Excel / GridStudio / Jira
//! - A4 Sprint Status Report PDF 1.4 (`/home/sprint_report.pdf`) via `studio_io::PdfDoc`
//! - Lossless `.kanban.json` (`/home/sprint_board.kanban.json`) serializer & parser

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::model::{
    compute_metrics, sanitize_story_points, Card, Column, Priority, Subtask, Tag, BURNDOWN_DAYS,
    SUBTASK_COUNT, WIP_LIMIT_DEFAULT,
};

pub const DEFAULT_JSON_PATH: &str = "/home/sprint_board.kanban.json";
pub const DEFAULT_MD_PATH: &str = "/home/sprint_board.md";
pub const DEFAULT_CSV_PATH: &str = "/home/sprint_issues.csv";
pub const DEFAULT_PDF_PATH: &str = "/home/sprint_report.pdf";

// ============================================================================
// 1. Markdown Board Export (`/home/sprint_board.md`)
// ============================================================================

pub fn export_markdown(board_name: &str, wip_limit: usize, cards: &[Card]) -> String {
    let m = compute_metrics(cards, cards.len(), wip_limit);
    let mut out = String::with_capacity(2048);

    out.push_str(&format!("# {board_name}\n\n"));
    let wip_note = if m.wip_exceeded {
        format!("WIP {}/{} EXCEEDED", m.in_progress_count, m.wip_limit)
    } else {
        format!("WIP {}/{} OK", m.in_progress_count, m.wip_limit)
    };
    out.push_str(&format!(
        "> **Sprint Progress:** {}/{} pts ({}%) | **Cards:** {} total ({} done) | **Subtasks:** {}/{} | **In Progress:** {}\n\n",
        m.done_points,
        m.total_points,
        m.completion_pct,
        m.total_cards,
        m.done_cards,
        m.subtasks_done,
        m.subtasks_total,
        wip_note
    ));

    for col in Column::ALL {
        let ci = col.index();
        if col == Column::InProgress {
            let warn = if m.wip_exceeded { " (WIP LIMIT EXCEEDED)" } else { "" };
            out.push_str(&format!(
                "## {} ({}/{} WIP, {} pts){}\n\n",
                col.name(),
                m.col_cards[ci],
                wip_limit,
                m.col_points[ci],
                warn
            ));
        } else {
            out.push_str(&format!(
                "## {} ({} cards, {} pts)\n\n",
                col.name(),
                m.col_cards[ci],
                m.col_points[ci]
            ));
        }

        let mut any = false;
        for card in cards.iter().filter(|c| c.column == col) {
            any = true;
            out.push_str(&format!("### [{}] {}\n", card.key, card.title));
            out.push_str(&format!(
                "- **Priority:** {} | **Tag:** {} | **Points:** {} | **Assignee:** {} | **Due:** {}\n",
                card.priority.label(),
                card.tag.name(),
                card.points,
                card.assignee,
                card.due_date
            ));
            if !card.description.trim().is_empty() {
                out.push_str(&format!("- **Notes:** {}\n", card.description.replace('\n', " ")));
            }
            for st in &card.subtasks {
                let mark = if st.done { "x" } else { " " };
                out.push_str(&format!("- [{mark}] {}\n", st.title));
            }
            out.push('\n');
        }
        if !any {
            out.push_str("_No cards in this column._\n\n");
        }
    }

    out
}

// ============================================================================
// 2. RFC 4180 CSV Issue Table Export (`/home/sprint_issues.csv`)
// ============================================================================

pub fn csv_escape(field: &str) -> String {
    let needs_quote = field
        .bytes()
        .any(|b| b == b',' || b == b'"' || b == b'\n' || b == b'\r');
    if !needs_quote {
        return String::from(field);
    }
    let mut out = String::with_capacity(field.len() + 4);
    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

pub fn export_csv(cards: &[Card]) -> String {
    let mut out = String::with_capacity(1536);
    out.push_str(
        "Key,Column,Priority,Tag,StoryPoints,Title,Assignee,DueDate,SubtasksDone,SubtasksTotal,Description\r\n",
    );
    for col in Column::ALL {
        for card in cards.iter().filter(|c| c.column == col) {
            let row = [
                csv_escape(&card.key),
                csv_escape(card.column.name()),
                csv_escape(card.priority.label()),
                csv_escape(card.tag.name()),
                format!("{}", card.points),
                csv_escape(&card.title),
                csv_escape(&card.assignee),
                csv_escape(&card.due_date),
                format!("{}", card.subtasks_done()),
                format!("{}", SUBTASK_COUNT),
                csv_escape(&card.description),
            ];
            out.push_str(&row.join(","));
            out.push_str("\r\n");
        }
    }
    out
}

// ============================================================================
// 3. A4 Sprint Status Report PDF 1.4 (`/home/sprint_report.pdf`)
// ============================================================================

fn pdf_truncate(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let mut out: String = s.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

pub fn export_pdf(board_name: &str, wip_limit: usize, cards: &[Card]) -> Vec<u8> {
    let m = compute_metrics(cards, cards.len(), wip_limit);
    let mut doc = PdfDoc::new(&format!("KanbanFlow - {board_name}"));
    doc.author = String::from("KanbanFlow for FreeModOS");

    let mut p1 = PdfPage::a4();

    // Header Banner (dark slate)
    let navy = PdfColor::rgb(18, 28, 45);
    let slate_bg = PdfColor::rgb(244, 247, 251);
    let border = PdfColor::rgb(203, 213, 225);
    let ink = PdfColor::rgb(15, 23, 42);
    let muted = PdfColor::rgb(100, 116, 139);
    let indigo = PdfColor::rgb(79, 70, 229);
    let emerald = PdfColor::rgb(16, 185, 129);
    let danger = PdfColor::rgb(225, 29, 72);
    let white = PdfColor::rgb(255, 255, 255);

    p1.fill_rect(0, 0, 595, 78, navy);
    p1.fill_rect(0, 74, 595, 4, indigo);
    p1.draw_text(36, 30, 18, PdfFont::HelveticaBold, white, "KanbanFlow Sprint Status Report");
    p1.draw_text(
        36,
        52,
        11,
        PdfFont::Helvetica,
        PdfColor::rgb(186, 204, 226),
        &pdf_truncate(board_name, 64),
    );
    p1.draw_text(
        408,
        30,
        10,
        PdfFont::HelveticaBold,
        PdfColor::rgb(147, 197, 253),
        &format!("Progress: {}% ({}/{} pts)", m.completion_pct, m.done_points, m.total_points),
    );
    p1.draw_text(
        408,
        50,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(203, 213, 225),
        &format!("Cards: {} | Done: {} | WIP: {}/{}", m.total_cards, m.done_cards, m.in_progress_count, m.wip_limit),
    );

    // 4 KPI Cards (y = 92..146)
    let kpis = [
        (
            "COMPLETION",
            format!("{}%", m.completion_pct),
            format!("{} of {} pts burned", m.done_points, m.total_points),
            emerald,
        ),
        (
            "REMAINING",
            format!("{} pts", m.remaining_points),
            format!("{} open cards", m.total_cards.saturating_sub(m.done_cards)),
            indigo,
        ),
        (
            "IN PROGRESS WIP",
            format!("{}/{}", m.in_progress_count, m.wip_limit),
            if m.wip_exceeded {
                String::from("WIP LIMIT EXCEEDED")
            } else {
                String::from("Within WIP limit")
            },
            if m.wip_exceeded { danger } else { PdfColor::rgb(14, 165, 233) },
        ),
        (
            "SUBTASKS",
            format!("{}/{}", m.subtasks_done, m.subtasks_total),
            format!(
                "{}% checklist done",
                if m.subtasks_total == 0 {
                    0
                } else {
                    (m.subtasks_done * 100) / m.subtasks_total
                }
            ),
            PdfColor::rgb(139, 92, 246),
        ),
    ];

    for (i, (title, big, sub, accent)) in kpis.iter().enumerate() {
        let kx = 36 + (i as i32) * 133;
        p1.fill_rect(kx, 92, 124, 54, slate_bg);
        p1.fill_rect(kx, 92, 124, 3, *accent);
        p1.stroke_rect(kx, 92, 124, 54, border, 6);
        p1.draw_text(kx + 8, 108, 7, PdfFont::HelveticaBold, muted, title);
        p1.draw_text(kx + 8, 126, 15, PdfFont::HelveticaBold, ink, big);
        p1.draw_text(kx + 8, 139, 7, PdfFont::Helvetica, *accent, sub);
    }

    // Left Chart Box: Sprint Burndown (x = 36..350, y = 160..286)
    p1.fill_rect(36, 160, 314, 126, white);
    p1.stroke_rect(36, 160, 314, 126, border, 7);
    p1.draw_text(46, 176, 10, PdfFont::HelveticaBold, ink, "Sprint Burndown (8-Day Remaining Points)");
    p1.draw_text(226, 176, 7, PdfFont::Helvetica, muted, "Gray=Ideal  Indigo=Actual");

    let gx = 64;
    let gy = 188;
    let gw = 270;
    let gh = 76;
    let max_pts = m.total_points.max(1) as i32;

    for step in 0..=4 {
        let ly = gy + (gh * step) / 4;
        p1.draw_line(gx, ly, gx + gw, ly, PdfColor::rgb(226, 232, 240), 5);
        let val = (max_pts * (4 - step)) / 4;
        p1.draw_text(42, ly + 3, 7, PdfFont::Courier, muted, &format!("{val:2}"));
    }

    let day_x = |d: usize| -> i32 { gx + ((d as i32) * gw) / ((BURNDOWN_DAYS - 1) as i32) };
    let pts_y = |pts: u32| -> i32 { gy + gh - ((pts as i32) * gh) / max_pts };

    // Ideal diagonal line
    p1.draw_line(
        day_x(0),
        pts_y(m.burndown_ideal[0]),
        day_x(BURNDOWN_DAYS - 1),
        pts_y(m.burndown_ideal[BURNDOWN_DAYS - 1]),
        PdfColor::rgb(148, 163, 184),
        10,
    );

    // Bars + Actual burndown polyline
    for d in 0..BURNDOWN_DAYS {
        let cx = day_x(d);
        let cy = pts_y(m.burndown_actual[d]);
        let bar_h = (gy + gh - cy).max(1);
        let bar_col = if d <= m.current_day_idx {
            PdfColor::rgb(224, 231, 255)
        } else {
            PdfColor::rgb(241, 245, 249)
        };
        p1.fill_rect(cx - 8, cy, 16, bar_h, bar_col);
        p1.draw_text(cx - 5, gy + gh + 12, 7, PdfFont::Courier, muted, &format!("D{}", d + 1));
    }
    for d in 0..(BURNDOWN_DAYS - 1) {
        let col = if d < m.current_day_idx {
            indigo
        } else {
            PdfColor::rgb(129, 140, 248)
        };
        p1.draw_line(
            day_x(d),
            pts_y(m.burndown_actual[d]),
            day_x(d + 1),
            pts_y(m.burndown_actual[d + 1]),
            col,
            18,
        );
    }

    // Right Chart Box: Column Breakdown (x = 360..559, y = 160..286)
    p1.fill_rect(360, 160, 199, 126, white);
    p1.stroke_rect(360, 160, 199, 126, border, 7);
    p1.draw_text(370, 176, 10, PdfFont::HelveticaBold, ink, "Column Load & Points");

    let max_col_pts = m.col_points.iter().copied().max().unwrap_or(1).max(1) as i32;
    for col in Column::ALL {
        let ci = col.index();
        let ry = 192 + (ci as i32) * 23;
        p1.draw_text(370, ry + 8, 8, PdfFont::HelveticaBold, ink, col.name());
        p1.draw_text(
            486,
            ry + 8,
            8,
            PdfFont::Courier,
            muted,
            &format!("{}c / {}p", m.col_cards[ci], m.col_points[ci]),
        );
        p1.fill_rect(370, ry + 12, 178, 6, PdfColor::rgb(226, 232, 240));
        let fill_w = ((m.col_points[ci] as i32) * 178) / max_col_pts;
        let bar_col = if col == Column::InProgress && m.wip_exceeded {
            danger
        } else {
            PdfColor::from_xrgb(col.accent_rgb())
        };
        if fill_w > 0 {
            p1.fill_rect(370, ry + 12, fill_w.max(2), 6, bar_col);
        }
    }

    // Issue Table Header (y = 304)
    let ordered: Vec<&Card> = Column::ALL
        .iter()
        .flat_map(|&col| cards.iter().filter(move |c| c.column == col))
        .collect();

    let draw_table_header = |page: &mut PdfPage, y: i32| {
        page.fill_rect(36, y, 523, 20, navy);
        page.draw_text(42, y + 13, 8, PdfFont::HelveticaBold, white, "Key");
        page.draw_text(86, y + 13, 8, PdfFont::HelveticaBold, white, "Column");
        page.draw_text(146, y + 13, 8, PdfFont::HelveticaBold, white, "Pri");
        page.draw_text(176, y + 13, 8, PdfFont::HelveticaBold, white, "Tag");
        page.draw_text(224, y + 13, 8, PdfFont::HelveticaBold, white, "Pt");
        page.draw_text(244, y + 13, 8, PdfFont::HelveticaBold, white, "Title");
        page.draw_text(432, y + 13, 8, PdfFont::HelveticaBold, white, "Assignee");
        page.draw_text(514, y + 13, 8, PdfFont::HelveticaBold, white, "Tasks");
    };

    draw_table_header(&mut p1, 302);
    let first_page_rows = 21usize;
    let draw_row = |page: &mut PdfPage, y: i32, idx: usize, card: &Card| {
        if idx % 2 == 1 {
            page.fill_rect(36, y, 523, 22, slate_bg);
        }
        page.draw_line(36, y + 22, 559, y + 22, PdfColor::rgb(226, 232, 240), 4);
        page.draw_text(42, y + 14, 8, PdfFont::Courier, ink, &pdf_truncate(&card.key, 8));
        page.draw_text(
            86,
            y + 14,
            8,
            PdfFont::Helvetica,
            PdfColor::from_xrgb(card.column.accent_rgb()),
            card.column.short_name(),
        );
        page.draw_text(
            146,
            y + 14,
            8,
            PdfFont::HelveticaBold,
            PdfColor::from_xrgb(card.priority.color_rgb()),
            card.priority.code(),
        );
        page.draw_text(176, y + 14, 8, PdfFont::Helvetica, muted, card.tag.name());
        page.draw_text(224, y + 14, 8, PdfFont::HelveticaBold, ink, &format!("{}", card.points));
        page.draw_text(
            244,
            y + 14,
            8,
            PdfFont::Helvetica,
            ink,
            &pdf_truncate(&card.title, 36),
        );
        page.draw_text(
            432,
            y + 14,
            8,
            PdfFont::Helvetica,
            muted,
            &pdf_truncate(&card.assignee, 15),
        );
        page.draw_text(
            518,
            y + 14,
            8,
            PdfFont::Courier,
            ink,
            &format!("{}/{}", card.subtasks_done(), SUBTASK_COUNT),
        );
    };

    for (idx, card) in ordered.iter().take(first_page_rows).enumerate() {
        draw_row(&mut p1, 322 + (idx as i32) * 22, idx, card);
    }
    p1.draw_text(
        36,
        822,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Generated by KanbanFlow (FreeModOS Native Rust Studio) - PDF 1.4 Vector Report",
    );
    doc.add_page(p1);

    // Optional overflow pages if > 21 cards
    if ordered.len() > first_page_rows {
        let per_page = 32usize;
        let mut start = first_page_rows;
        let mut page_num = 2usize;
        while start < ordered.len() {
            let mut px = PdfPage::a4();
            px.fill_rect(0, 0, 595, 42, navy);
            px.draw_text(
                36,
                26,
                12,
                PdfFont::HelveticaBold,
                white,
                &format!("{} (Page {})", pdf_truncate(board_name, 52), page_num),
            );
            draw_table_header(&mut px, 56);
            let end = (start + per_page).min(ordered.len());
            for (local_i, card) in ordered[start..end].iter().enumerate() {
                draw_row(&mut px, 76 + (local_i as i32) * 22, local_i, card);
            }
            doc.add_page(px);
            start = end;
            page_num += 1;
        }
    }

    doc.finish()
}

// ============================================================================
// 4. Lossless `.kanban.json` Serializer & Parser
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBoard {
    pub board_name: String,
    pub wip_limit: usize,
    pub next_id: u32,
    pub selected_card_id: Option<u32>,
    pub cards: Vec<Card>,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn serialize_kanban_json(
    board_name: &str,
    wip_limit: usize,
    next_id: u32,
    selected_card_id: Option<u32>,
    cards: &[Card],
) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"format\": \"kanbanflow-v1\",\n");
    out.push_str(&format!("  \"board_name\": {},\n", json_escape(board_name)));
    out.push_str(&format!("  \"wip_limit\": {},\n", wip_limit));
    out.push_str(&format!("  \"next_id\": {},\n", next_id));
    match selected_card_id {
        Some(id) => out.push_str(&format!("  \"selected_card_id\": {},\n", id)),
        None => out.push_str("  \"selected_card_id\": null,\n"),
    }
    out.push_str("  \"cards\": [\n");
    for (ci, card) in cards.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", card.id));
        out.push_str(&format!("      \"key\": {},\n", json_escape(&card.key)));
        out.push_str(&format!("      \"column\": {},\n", json_escape(card.column.name())));
        out.push_str(&format!("      \"title\": {},\n", json_escape(&card.title)));
        out.push_str(&format!("      \"assignee\": {},\n", json_escape(&card.assignee)));
        out.push_str(&format!("      \"due_date\": {},\n", json_escape(&card.due_date)));
        out.push_str(&format!("      \"description\": {},\n", json_escape(&card.description)));
        out.push_str(&format!("      \"priority\": {},\n", json_escape(card.priority.code())));
        out.push_str(&format!("      \"tag\": {},\n", json_escape(card.tag.name())));
        out.push_str(&format!("      \"points\": {},\n", card.points));
        out.push_str("      \"subtasks\": [\n");
        for (si, st) in card.subtasks.iter().enumerate() {
            let comma = if si + 1 < SUBTASK_COUNT { "," } else { "" };
            out.push_str(&format!(
                "        {{\"title\": {}, \"done\": {}}}{comma}\n",
                json_escape(&st.title),
                if st.done { "true" } else { "false" }
            ));
        }
        out.push_str("      ]\n");
        let card_comma = if ci + 1 < cards.len() { "," } else { "" };
        out.push_str(&format!("    }}{card_comma}\n"));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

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
    fn as_int(&self) -> Option<i64> {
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
    fn field(&self, name: &str) -> Option<&JVal> {
        self.as_obj()?.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            bytes: src.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos).copied() == Some(ch) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("JSON expected '{}' at byte {}", ch as char, self.pos))
        }
    }

    fn parse_val(&mut self, depth: usize) -> Result<JVal, String> {
        if depth > 24 {
            return Err(String::from("JSON nesting too deep"));
        }
        match self.peek() {
            Some(b'{') => self.parse_obj(depth + 1),
            Some(b'[') => self.parse_arr(depth + 1),
            Some(b'"') => self.parse_str().map(JVal::Str),
            Some(b't') => self.parse_lit(b"true").map(|_| JVal::Bool(true)),
            Some(b'f') => self.parse_lit(b"false").map(|_| JVal::Bool(false)),
            Some(b'n') => self.parse_lit(b"null").map(|_| JVal::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_int().map(JVal::Int),
            _ => Err(format!("Unexpected JSON token at byte {}", self.pos)),
        }
    }

    fn parse_lit(&mut self, lit: &[u8]) -> Result<(), String> {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("Invalid JSON literal at byte {}", self.pos))
        }
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digit_start {
            return Err(format!("Invalid integer at byte {start}"));
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| String::from("UTF-8 error"))?;
        // Skip optional fractional/exponent digits if external file has numeric formatting
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
        }
        s.parse::<i64>().map_err(|_| format!("Integer overflow: {s}"))
    }

    fn parse_str(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated string escape"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if self.pos + 4 > self.bytes.len() {
                            return Err(String::from("Truncated \\u escape"));
                        }
                        let hex = core::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                            .map_err(|_| String::from("Invalid \\u hex"))?;
                        let code = u32::from_str_radix(hex, 16)
                            .map_err(|_| String::from("Bad \\u hex"))?;
                        self.pos += 4;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    _ => return Err(format!("Unknown escape \\{}", esc as char)),
                }
            } else {
                // Copy full valid UTF-8 scalar from slice
                let rest = core::str::from_utf8(&self.bytes[self.pos..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("EOF in string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_arr(&mut self, depth: usize) -> Result<JVal, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JVal::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth)?);
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JVal::Arr(items));
                }
                _ => return Err(format!("Expected ',' or ']' at byte {}", self.pos)),
            }
        }
    }

    fn parse_obj(&mut self, depth: usize) -> Result<JVal, String> {
        self.expect(b'{')?;
        let mut pairs = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JVal::Obj(pairs));
        }
        loop {
            let k = self.parse_str()?;
            self.expect(b':')?;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JVal::Obj(pairs));
                }
                _ => return Err(format!("Expected ',' or '}}' at byte {}", self.pos)),
            }
        }
    }
}

pub fn parse_kanban_json(src: &str) -> Result<ParsedBoard, String> {
    let mut parser = JsonParser::new(src);
    let root = parser.parse_val(0)?;
    if root.as_obj().is_none() {
        return Err(String::from("Kanban JSON root must be an object"));
    }

    let board_name = root
        .field("board_name")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| String::from("Imported Sprint Board"));

    let wip_limit = root
        .field("wip_limit")
        .and_then(|v| v.as_int())
        .map(|n| n.clamp(1, 20) as usize)
        .unwrap_or(WIP_LIMIT_DEFAULT);

    let selected_card_id = root
        .field("selected_card_id")
        .and_then(|v| v.as_int())
        .and_then(|n| if n > 0 { Some(n as u32) } else { None });

    let cards_arr = root
        .field("cards")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| String::from("Missing 'cards' array in .kanban.json"))?;

    let mut cards = Vec::with_capacity(cards_arr.len());
    let mut max_id = 100u32;

    for (idx, item) in cards_arr.iter().enumerate() {
        let id = item
            .field("id")
            .and_then(|v| v.as_int())
            .map(|n| n.max(1) as u32)
            .unwrap_or(101 + idx as u32);
        if id > max_id {
            max_id = id;
        }
        let key = item
            .field("key")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("FM-{id}"));
        let column = item
            .field("column")
            .and_then(|v| v.as_str())
            .and_then(Column::from_name)
            .unwrap_or(Column::Backlog);
        let title = item
            .field("title")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| String::from("Untitled Card"));
        let assignee = item
            .field("assignee")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| String::from("Unassigned"));
        let due_date = item
            .field("due_date")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| String::from("2026-12-31"));
        let description = item
            .field("description")
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_default();
        let priority = item
            .field("priority")
            .and_then(|v| v.as_str())
            .and_then(Priority::from_code)
            .unwrap_or(Priority::P2);
        let tag = item
            .field("tag")
            .and_then(|v| v.as_str())
            .and_then(Tag::from_name)
            .unwrap_or(Tag::Feature);
        let points = item
            .field("points")
            .and_then(|v| v.as_int())
            .map(|n| sanitize_story_points(n.clamp(1, 8) as u8))
            .unwrap_or(3);

        let mut subtasks = [
            Subtask::new("Define acceptance criteria", false),
            Subtask::new("Implement & self-review", false),
            Subtask::new("Run verification tests", false),
        ];
        if let Some(arr) = item.field("subtasks").and_then(|v| v.as_arr()) {
            for (si, sv) in arr.iter().take(SUBTASK_COUNT).enumerate() {
                if let Some(t) = sv.field("title").and_then(|v| v.as_str()) {
                    subtasks[si].title = String::from(t);
                }
                if let Some(d) = sv.field("done").and_then(|v| v.as_bool()) {
                    subtasks[si].done = d;
                }
            }
        }

        cards.push(Card {
            id,
            key,
            column,
            title,
            assignee,
            due_date,
            description,
            priority,
            tag,
            points,
            subtasks,
        });
    }

    let next_id = root
        .field("next_id")
        .and_then(|v| v.as_int())
        .map(|n| (n.max(1) as u32).max(max_id + 1))
        .unwrap_or(max_id + 1);

    Ok(ParsedBoard {
        board_name,
        wip_limit,
        next_id,
        selected_card_id,
        cards,
    })
}
