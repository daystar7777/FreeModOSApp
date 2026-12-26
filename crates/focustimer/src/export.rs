//! Industry-standard format exporters & persistent history JSON serialization for FocusTimer:
//! - Timesheet CSV (`/home/timesheet.csv`) — RFC 4180, Excel/GridStudio/Toggl ready
//! - Weekly Productivity Markdown (`/home/focus_report.md`)
//! - A4 Productivity Summary PDF 1.4 (`/home/focus_report.pdf`) via `studio_io::PdfDoc`
//! - Persistent History JSON (`/home/.appdata/focustimer/history.json`) lossless round-trip

use alloc::{format, string::String, vec::Vec};
use studio_io::{FsBackend, PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::engine::{
    FocusDoc, CSV_EXPORT_PATH, HISTORY_JSON_PATH, MD_EXPORT_PATH, PDF_EXPORT_PATH,
};
use crate::model::{
    date_for_day, format_hours_mins, format_hours_tenth, heatmap_level, weekday_name,
    weekday_short, DayArchive, SessionEntry, TimerMode, HEATMAP_DAYS, HEATMAP_WEEKS,
    MAX_DAILY_GOAL, MAX_DURATION_SECS, MIN_DAILY_GOAL, MIN_DURATION_SECS, PROJECTS,
    PROJECT_COUNT, TODAY_IDX,
};

// ============================================================================
// 1. Timesheet CSV (/home/timesheet.csv)
// ============================================================================

fn escape_csv_field(s: &str) -> String {
    let needs_quote = s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r');
    if !needs_quote {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len() + 4);
    out.push('"');
    for ch in s.chars() {
        if ch == '"' {
            out.push_str("\"\"");
        } else if ch != '\n' && ch != '\r' {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

pub fn export_timesheet_csv(doc: &FocusDoc) -> String {
    let mut out = String::with_capacity(512 + doc.sessions.len() * 64);
    out.push_str("Date,Project,Task,Duration Min,Mode\n");
    for s in &doc.sessions {
        let date = date_for_day(s.day_idx).iso_string();
        let project = PROJECTS[s.project_idx.min(PROJECT_COUNT - 1)].name;
        out.push_str(&format!(
            "{},{},{},{},{}\n",
            date,
            escape_csv_field(project),
            escape_csv_field(&s.task),
            s.duration_min,
            escape_csv_field(s.mode.label())
        ));
    }
    out
}

pub fn save_timesheet_csv<F: FsBackend>(doc: &mut FocusDoc, fs: &mut F) -> Result<(), String> {
    let csv = export_timesheet_csv(doc);
    fs.write_file(CSV_EXPORT_PATH, csv.as_bytes())?;
    doc.status = format!(
        "Exported {} rows -> {}",
        doc.sessions.len(),
        CSV_EXPORT_PATH
    );
    Ok(())
}

// ============================================================================
// 2. Weekly Productivity Markdown (/home/focus_report.md)
// ============================================================================

pub fn export_weekly_markdown(doc: &FocusDoc) -> String {
    let start_7 = date_for_day(HEATMAP_DAYS - 7).iso_string();
    let today = date_for_day(TODAY_IDX).iso_string();
    let mut md = String::with_capacity(2048);

    md.push_str("# FocusTimer — Weekly Productivity Report\n\n");
    md.push_str(&format!(
        "- **Report Period**: `{}` to `{}` (12-week window since `{}`)\n",
        start_7,
        today,
        date_for_day(0).iso_string()
    ));
    md.push_str(&format!(
        "- **Active Project**: {} (`{}`)\n\n",
        PROJECTS[doc.active_project].name,
        doc.task_note.trim()
    ));

    md.push_str("## Key Focus Metrics\n\n");
    md.push_str("| Metric | Value |\n|---|---|\n");
    md.push_str(&format!("| Current Streak | {} days |\n", doc.current_streak()));
    md.push_str(&format!("| Best Streak (12w) | {} days |\n", doc.best_streak()));
    md.push_str(&format!(
        "| Daily Goal Progress | {} / {} sessions ({}%) |\n",
        doc.today_focus_sessions(),
        doc.daily_goal,
        doc.daily_goal_pct()
    ));
    md.push_str(&format!(
        "| 7-Day Focus Time | {} ({}) |\n",
        format_hours_mins(doc.seven_day_minutes()),
        format_hours_tenth(doc.seven_day_minutes())
    ));
    md.push_str(&format!("| Total 12-Week Sessions | {} |\n", doc.total_sessions()));
    md.push_str(&format!(
        "| Total 12-Week Focus Time | {} |\n\n",
        format_hours_mins(doc.total_focus_minutes())
    ));

    md.push_str("## Project Time Distribution\n\n");
    md.push_str("| Project | Focus Time | Minutes | Share |\n|---|---:|---:|---:|\n");
    for (i, proj) in PROJECTS.iter().enumerate() {
        let mins = doc.project_minutes(i);
        let pct = doc.project_share_pct(i);
        md.push_str(&format!(
            "| {} | {} | {} min | {}% |\n",
            proj.name,
            format_hours_mins(mins),
            mins,
            pct
        ));
    }

    md.push_str("\n## Last 7 Days Breakdown\n\n");
    md.push_str("| Date | Day | Focus Min | Sessions | Level |\n|---|---|---:|---:|---:|\n");
    for d in (HEATMAP_DAYS - 7)..HEATMAP_DAYS {
        let mins = doc.day_minutes(d);
        let sess = doc.day_sessions(d);
        md.push_str(&format!(
            "| {} | {} | {}m | {} | Lv{} |\n",
            date_for_day(d).iso_string(),
            weekday_name(d),
            mins,
            sess,
            heatmap_level(mins)
        ));
    }

    md.push_str("\n## Recent Session Log\n\n");
    md.push_str("| Date | Time | Project | Task | Duration | Mode |\n|---|---|---|---|---:|---|\n");
    for s in doc.sessions.iter().rev() {
        let safe_task = s.task.replace('|', "/");
        md.push_str(&format!(
            "| {} | {} | {} | {} | {}m | {} |\n",
            date_for_day(s.day_idx).iso_string(),
            s.time_hm,
            PROJECTS[s.project_idx.min(PROJECT_COUNT - 1)].name,
            safe_task,
            s.duration_min,
            s.mode.label()
        ));
    }

    md
}

pub fn save_weekly_markdown<F: FsBackend>(doc: &mut FocusDoc, fs: &mut F) -> Result<(), String> {
    let md = export_weekly_markdown(doc);
    fs.write_file(MD_EXPORT_PATH, md.as_bytes())?;
    doc.status = format!("Exported Markdown report -> {}", MD_EXPORT_PATH);
    Ok(())
}

// ============================================================================
// 3. A4 Productivity Summary PDF 1.4 (/home/focus_report.pdf)
// ============================================================================

const PDF_HEATMAP_COLORS: [PdfColor; 5] = [
    PdfColor::rgb(226, 232, 240), // Level 0 (0m)
    PdfColor::rgb(167, 243, 208), // Level 1 (1..25m)
    PdfColor::rgb(52, 211, 153),  // Level 2 (26..60m)
    PdfColor::rgb(16, 185, 129),  // Level 3 (61..110m)
    PdfColor::rgb(4, 120, 87),    // Level 4 (111+m)
];

pub fn export_summary_pdf(doc: &FocusDoc) -> Vec<u8> {
    let mut pdf = PdfDoc::new("FocusTimer - Productivity Summary");
    pdf.author = String::from("FocusTimer for FreeModOS");

    let mut page = PdfPage::a4(); // 595 x 842 pt
    let white = PdfColor::rgb(255, 255, 255);
    let slate_dark = PdfColor::rgb(15, 23, 42);
    let slate_mid = PdfColor::rgb(71, 85, 105);
    let card_bg = PdfColor::rgb(248, 250, 252);
    let card_border = PdfColor::rgb(203, 213, 225);
    let emerald = PdfColor::rgb(16, 185, 129);

    // Header banner
    page.fill_rect(0, 0, 595, 76, slate_dark);
    page.fill_rect(0, 72, 595, 4, emerald);
    page.draw_text(
        36,
        34,
        20,
        PdfFont::HelveticaBold,
        white,
        "FocusTimer - Productivity & Focus Summary",
    );
    let subtitle = format!(
        "12-Week Window: {} to {}  |  Active Project: {}",
        date_for_day(0).iso_string(),
        date_for_day(TODAY_IDX).iso_string(),
        PROJECTS[doc.active_project].name
    );
    page.draw_text(
        36,
        56,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(148, 163, 184),
        &subtitle,
    );

    // 4 KPI Cards (y = 92..150)
    let kpis = [
        ("CURRENT STREAK", format!("{} days", doc.current_streak()), PdfColor::rgb(5, 150, 105)),
        ("BEST STREAK", format!("{} days", doc.best_streak()), PdfColor::rgb(217, 119, 6)),
        (
            "7-DAY FOCUS",
            format!("{} ({})", format_hours_mins(doc.seven_day_minutes()), format_hours_tenth(doc.seven_day_minutes())),
            PdfColor::rgb(2, 132, 199),
        ),
        (
            "DAILY GOAL",
            format!("{}/{} sess ({}%)", doc.today_focus_sessions(), doc.daily_goal, doc.daily_goal_pct()),
            PdfColor::rgb(124, 58, 237),
        ),
    ];
    for (i, (label, val, accent)) in kpis.iter().enumerate() {
        let x = 36 + (i as i32) * 134;
        page.fill_rect(x, 92, 122, 58, card_bg);
        page.stroke_rect(x, 92, 122, 58, card_border, 8);
        page.fill_rect(x, 92, 122, 4, *accent);
        page.draw_text(x + 10, 112, 8, PdfFont::HelveticaBold, slate_mid, label);
        page.draw_text(x + 10, 136, 13, PdfFont::HelveticaBold, slate_dark, val);
    }

    // Section 1: 12-Week Focus Heatmap (left) & Last 7 Days Bar Chart (right), y = 172..314
    page.draw_text(36, 174, 12, PdfFont::HelveticaBold, slate_dark, "12-Week (84-Day) Focus Heatmap");
    page.fill_rect(36, 184, 304, 130, card_bg);
    page.stroke_rect(36, 184, 304, 130, card_border, 8);

    for (r, lbl) in [(1, "Mon"), (3, "Wed"), (5, "Fri")] {
        page.draw_text(44, 200 + r * 15, 8, PdfFont::Helvetica, slate_mid, lbl);
    }
    for col in 0..HEATMAP_WEEKS {
        for row in 0..7 {
            let day = col * 7 + row;
            let lv = doc.day_level(day) as usize;
            let cx = 72 + (col as i32) * 21;
            let cy = 192 + (row as i32) * 15;
            page.fill_rect(cx, cy, 17, 11, PDF_HEATMAP_COLORS[lv.min(4)]);
        }
    }
    page.draw_text(44, 307, 8, PdfFont::Helvetica, slate_mid, "Less");
    for lv in 0..5 {
        page.fill_rect(68 + (lv as i32) * 16, 299, 12, 8, PDF_HEATMAP_COLORS[lv]);
    }
    page.draw_text(152, 307, 8, PdfFont::Helvetica, slate_mid, "More");

    // Last 7 Days Vertical Bar Chart (x = 354..559)
    page.draw_text(354, 174, 12, PdfFont::HelveticaBold, slate_dark, "Last 7 Days (Minutes)");
    page.fill_rect(354, 184, 205, 130, card_bg);
    page.stroke_rect(354, 184, 205, 130, card_border, 8);

    let max_7 = ((HEATMAP_DAYS - 7)..HEATMAP_DAYS)
        .map(|d| doc.day_minutes(d))
        .max()
        .unwrap_or(60)
        .max(60);
    for i in 0..7 {
        let day = HEATMAP_DAYS - 7 + i;
        let mins = doc.day_minutes(day);
        let bar_h = ((mins as i64 * 82) / max_7 as i64).clamp(2, 82) as i32;
        let bx = 368 + (i as i32) * 26;
        let by = 286 - bar_h;
        let bar_col = if day == TODAY_IDX {
            PdfColor::rgb(5, 150, 105)
        } else {
            PdfColor::rgb(52, 211, 153)
        };
        page.fill_rect(bx, by, 18, bar_h, bar_col);
        page.draw_text(bx + 2, 302, 8, PdfFont::Helvetica, slate_mid, weekday_short(day));
        if mins > 0 {
            page.draw_text(bx, by - 4, 7, PdfFont::Helvetica, slate_dark, &format!("{}", mins));
        }
    }

    // Section 2: Project Time Distribution (y = 336..478)
    page.draw_text(
        36,
        340,
        12,
        PdfFont::HelveticaBold,
        slate_dark,
        &format!(
            "Project Time Distribution (12-Week Total: {}, {} sessions)",
            format_hours_mins(doc.total_focus_minutes()),
            doc.total_sessions()
        ),
    );
    page.fill_rect(36, 350, 523, 126, card_bg);
    page.stroke_rect(36, 350, 523, 126, card_border, 8);

    let max_proj = (0..PROJECT_COUNT)
        .map(|p| doc.project_minutes(p))
        .max()
        .unwrap_or(1)
        .max(1);
    for (i, proj) in PROJECTS.iter().enumerate() {
        let y = 362 + (i as i32) * 22;
        let mins = doc.project_minutes(i);
        let pct = doc.project_share_pct(i);
        let pcol = PdfColor::from_xrgb(proj.color_rgb);
        page.fill_rect(48, y + 2, 8, 8, pcol);
        page.draw_text(64, y + 10, 9, PdfFont::HelveticaBold, slate_dark, proj.name);
        page.fill_rect(176, y + 1, 260, 10, PdfColor::rgb(226, 232, 240));
        let fill_w = ((mins as i64 * 260) / max_proj as i64).clamp(0, 260) as i32;
        if fill_w > 0 {
            page.fill_rect(176, y + 1, fill_w, 10, pcol);
        }
        page.draw_text(
            446,
            y + 10,
            9,
            PdfFont::Helvetica,
            slate_dark,
            &format!("{} ({}%)", format_hours_mins(mins), pct),
        );
    }

    // Section 3: Recent Session History Table (y = 500..788)
    page.draw_text(36, 502, 12, PdfFont::HelveticaBold, slate_dark, "Recent Focus Sessions");
    page.fill_rect(36, 512, 523, 20, slate_dark);
    page.draw_text(44, 525, 8, PdfFont::HelveticaBold, white, "Date / Time");
    page.draw_text(132, 525, 8, PdfFont::HelveticaBold, white, "Project");
    page.draw_text(236, 525, 8, PdfFont::HelveticaBold, white, "Task Note");
    page.draw_text(466, 525, 8, PdfFont::HelveticaBold, white, "Min");
    page.draw_text(506, 525, 8, PdfFont::HelveticaBold, white, "Mode");

    let mut row_y = 532;
    for (ri, s) in doc.sessions.iter().rev().take(13).enumerate() {
        if ri % 2 == 1 {
            page.fill_rect(36, row_y, 523, 19, card_bg);
        }
        page.draw_line(36, row_y + 19, 559, row_y + 19, PdfColor::rgb(226, 232, 240), 5);
        let dt = format!("{} {}", date_for_day(s.day_idx).iso_string(), s.time_hm);
        let proj = PROJECTS[s.project_idx.min(PROJECT_COUNT - 1)].name;
        let task_short = truncate_ascii(&s.task, 38);
        page.draw_text(44, row_y + 13, 8, PdfFont::Courier, slate_dark, &dt);
        page.draw_text(132, row_y + 13, 8, PdfFont::HelveticaBold, slate_dark, proj);
        page.draw_text(236, row_y + 13, 8, PdfFont::Helvetica, slate_mid, &task_short);
        page.draw_text(466, row_y + 13, 8, PdfFont::HelveticaBold, slate_dark, &format!("{}m", s.duration_min));
        page.draw_text(506, row_y + 13, 8, PdfFont::Helvetica, slate_mid, s.mode.short_tag());
        row_y += 19;
    }

    // Footer
    page.draw_line(36, 804, 559, 804, card_border, 6);
    page.draw_text(
        36,
        820,
        8,
        PdfFont::HelveticaOblique,
        slate_mid,
        "Generated natively on FreeModOS by FocusTimer (MIT License, Pure Integer PDF 1.4)",
    );

    pdf.add_page(page);
    pdf.finish()
}

fn truncate_ascii(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    let keep = max_chars.saturating_sub(3);
    for ch in s.chars().take(keep) {
        out.push(ch);
    }
    out.push_str("...");
    out
}

pub fn save_summary_pdf<F: FsBackend>(doc: &mut FocusDoc, fs: &mut F) -> Result<(), String> {
    let bytes = export_summary_pdf(doc);
    fs.write_file(PDF_EXPORT_PATH, &bytes)?;
    doc.status = format!("Exported A4 PDF ({} B) -> {}", bytes.len(), PDF_EXPORT_PATH);
    Ok(())
}

// ============================================================================
// 4. Persistent History JSON (/home/.appdata/focustimer/history.json)
// ============================================================================

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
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
    out
}

pub fn serialize_history_json(doc: &FocusDoc) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str("  \"version\": 1,\n");
    out.push_str(&format!("  \"mode\": {},\n", escape_json_str(doc.mode.id_str())));
    out.push_str(&format!("  \"duration_secs\": {},\n", doc.duration_secs));
    out.push_str(&format!("  \"remaining_secs\": {},\n", doc.remaining_secs));
    out.push_str(&format!("  \"active_project\": {},\n", doc.active_project));
    out.push_str(&format!("  \"daily_goal\": {},\n", doc.daily_goal));
    out.push_str(&format!("  \"task_note\": {},\n", escape_json_str(&doc.task_note)));
    out.push_str(&format!("  \"next_session_id\": {},\n", doc.next_session_id));

    out.push_str("  \"archive_days\": [\n");
    for (i, d) in doc.archive_days.iter().enumerate() {
        let comma = if i + 1 < doc.archive_days.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"s\":{},\"p\":[{},{},{},{},{}]}}{}\n",
            d.sessions,
            d.proj_minutes[0],
            d.proj_minutes[1],
            d.proj_minutes[2],
            d.proj_minutes[3],
            d.proj_minutes[4],
            comma
        ));
    }
    out.push_str("  ],\n");

    out.push_str("  \"sessions\": [\n");
    for (i, s) in doc.sessions.iter().enumerate() {
        let comma = if i + 1 < doc.sessions.len() { "," } else { "" };
        out.push_str(&format!(
            "    {{\"id\":{},\"day\":{},\"hm\":{},\"proj\":{},\"min\":{},\"mode\":{},\"task\":{}}}{}\n",
            s.id,
            s.day_idx,
            escape_json_str(&s.time_hm),
            s.project_idx,
            s.duration_min,
            escape_json_str(s.mode.id_str()),
            escape_json_str(&s.task),
            comma
        ));
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Minimal pure-integer zero-dependency JSON parser for `history.json`.
struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(s: &'a str) -> Self {
        Self { bytes: s.as_bytes(), pos: 0 }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&ch) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("Expected '{}' at byte {}", ch as char, self.pos))
        }
    }

    fn parse_u32(&mut self) -> Result<u32, String> {
        self.skip_ws();
        let start = self.pos;
        let mut val: u64 = 0;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            val = val
                .saturating_mul(10)
                .saturating_add((self.bytes[self.pos] - b'0') as u64);
            self.pos += 1;
        }
        if self.pos == start {
            return Err(format!("Expected integer at byte {}", self.pos));
        }
        Ok(val.min(u32::MAX as u64) as u32)
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            if b == b'"' {
                return Ok(out);
            }
            if b == b'\\' {
                if self.pos >= self.bytes.len() {
                    return Err(String::from("Unterminated escape in JSON string"));
                }
                let esc = self.bytes[self.pos];
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    _ => out.push(esc as char),
                }
            } else {
                // Handle multi-byte UTF-8 safely
                let start = self.pos - 1;
                let rest = core::str::from_utf8(&self.bytes[start..])
                    .map_err(|_| String::from("Invalid UTF-8 in JSON string"))?;
                let ch = rest.chars().next().ok_or_else(|| String::from("EOF in string"))?;
                out.push(ch);
                self.pos = start + ch.len_utf8();
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn skip_value(&mut self) -> Result<(), String> {
        match self.peek() {
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(())
            }
            Some(b'{') => {
                self.pos += 1;
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect(b':')?;
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON object")),
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    self.skip_value()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(String::from("Malformed JSON array")),
                    }
                }
            }
            Some(_) => {
                while self.pos < self.bytes.len()
                    && !matches!(self.bytes[self.pos], b',' | b'}' | b']')
                    && !self.bytes[self.pos].is_ascii_whitespace()
                {
                    self.pos += 1;
                }
                Ok(())
            }
            None => Err(String::from("Unexpected EOF in JSON")),
        }
    }

    fn parse_archive_days(&mut self) -> Result<Vec<DayArchive>, String> {
        self.expect(b'[')?;
        let mut days = Vec::with_capacity(HEATMAP_DAYS);
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(days);
        }
        loop {
            self.expect(b'{')?;
            let mut item = DayArchive::EMPTY;
            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "s" => item.sessions = self.parse_u32()?.min(u16::MAX as u32) as u16,
                        "p" => {
                            self.expect(b'[')?;
                            for slot in 0..PROJECT_COUNT {
                                item.proj_minutes[slot] = self.parse_u32()?;
                                if slot + 1 < PROJECT_COUNT {
                                    self.expect(b',')?;
                                }
                            }
                            self.expect(b']')?;
                        }
                        _ => self.skip_value()?,
                    }
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => break,
                        _ => return Err(String::from("Malformed archive day object")),
                    }
                }
            }
            self.expect(b'}')?;
            if days.len() < HEATMAP_DAYS {
                days.push(item);
            }
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("Malformed archive_days array")),
            }
        }
        days.resize(HEATMAP_DAYS, DayArchive::EMPTY);
        Ok(days)
    }

    fn parse_sessions(&mut self) -> Result<Vec<SessionEntry>, String> {
        self.expect(b'[')?;
        let mut out = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            self.expect(b'{')?;
            let mut id = 1u32;
            let mut day_idx = TODAY_IDX;
            let mut time_hm = String::from("09:00");
            let mut project_idx = 0usize;
            let mut duration_min = 25u32;
            let mut mode = TimerMode::Focus;
            let mut task = String::new();

            if self.peek() != Some(b'}') {
                loop {
                    let k = self.parse_string()?;
                    self.expect(b':')?;
                    match k.as_str() {
                        "id" => id = self.parse_u32()?.max(1),
                        "day" => day_idx = (self.parse_u32()? as usize).min(TODAY_IDX),
                        "hm" => time_hm = self.parse_string()?,
                        "proj" => project_idx = (self.parse_u32()? as usize).min(PROJECT_COUNT - 1),
                        "min" => duration_min = self.parse_u32()?.clamp(1, 360),
                        "mode" => {
                            let ms = self.parse_string()?;
                            mode = TimerMode::from_id_str(&ms).unwrap_or(TimerMode::Focus);
                        }
                        "task" => task = self.parse_string()?,
                        _ => self.skip_value()?,
                    }
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => break,
                        _ => return Err(String::from("Malformed session object")),
                    }
                }
            }
            self.expect(b'}')?;
            if out.len() < 512 {
                out.push(SessionEntry {
                    id,
                    day_idx,
                    time_hm,
                    project_idx,
                    task,
                    duration_min,
                    mode,
                });
            }
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(String::from("Malformed sessions array")),
            }
        }
        Ok(out)
    }
}

pub fn apply_history_json(doc: &mut FocusDoc, text: &str) -> Result<(), String> {
    let mut cur = JsonCursor::new(text);
    cur.expect(b'{')?;

    let mut mode = doc.mode;
    let mut duration_secs = doc.duration_secs;
    let mut remaining_secs = doc.remaining_secs;
    let mut active_project = doc.active_project;
    let mut daily_goal = doc.daily_goal;
    let mut task_note = doc.task_note.clone();
    let mut next_session_id = doc.next_session_id;
    let mut archive_days: Option<Vec<DayArchive>> = None;
    let mut sessions: Option<Vec<SessionEntry>> = None;

    if cur.peek() != Some(b'}') {
        loop {
            let key = cur.parse_string()?;
            cur.expect(b':')?;
            match key.as_str() {
                "mode" => {
                    let s = cur.parse_string()?;
                    mode = TimerMode::from_id_str(&s).unwrap_or(TimerMode::Focus);
                }
                "duration_secs" => {
                    duration_secs = cur.parse_u32()?.clamp(MIN_DURATION_SECS, MAX_DURATION_SECS);
                }
                "remaining_secs" => {
                    remaining_secs = cur.parse_u32()?;
                }
                "active_project" => {
                    active_project = (cur.parse_u32()? as usize).min(PROJECT_COUNT - 1);
                }
                "daily_goal" => {
                    daily_goal = cur.parse_u32()?.clamp(MIN_DAILY_GOAL, MAX_DAILY_GOAL);
                }
                "task_note" => {
                    task_note = cur.parse_string()?;
                }
                "next_session_id" => {
                    next_session_id = cur.parse_u32()?.max(1);
                }
                "archive_days" => {
                    archive_days = Some(cur.parse_archive_days()?);
                }
                "sessions" => {
                    sessions = Some(cur.parse_sessions()?);
                }
                _ => cur.skip_value()?,
            }
            match cur.peek() {
                Some(b',') => cur.pos += 1,
                Some(b'}') => break,
                _ => return Err(String::from("Expected ',' or '}' in history JSON")),
            }
        }
    }
    cur.expect(b'}')?;

    doc.push_undo();
    doc.mode = mode;
    doc.duration_secs = duration_secs;
    doc.remaining_secs = remaining_secs.min(duration_secs);
    doc.running = false;
    doc.active_project = active_project;
    doc.daily_goal = daily_goal;
    doc.task_note = task_note;
    if let Some(a) = archive_days {
        doc.archive_days = a;
    }
    if let Some(s) = sessions {
        let max_id = s.iter().map(|e| e.id).max().unwrap_or(0);
        doc.sessions = s;
        doc.next_session_id = next_session_id.max(max_id + 1);
    } else {
        doc.next_session_id = next_session_id;
    }
    doc.selected_day = TODAY_IDX;
    doc.selected_session_id = None;
    doc.session_scroll = 0;
    doc.dirty = false;
    Ok(())
}

pub fn save_history_json<F: FsBackend>(doc: &mut FocusDoc, fs: &mut F) -> Result<(), String> {
    let json = serialize_history_json(doc);
    fs.write_file(HISTORY_JSON_PATH, json.as_bytes())?;
    doc.dirty = false;
    doc.status = format!("Saved history ({} B) -> {}", json.len(), HISTORY_JSON_PATH);
    Ok(())
}

pub fn load_history_json<F: FsBackend>(doc: &mut FocusDoc, fs: &F) -> Result<(), String> {
    let bytes = fs.read_file(HISTORY_JSON_PATH, 256 * 1024)?;
    let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 in history.json"))?;
    apply_history_json(doc, text)?;
    doc.status = format!(
        "Loaded {} sessions from {}",
        doc.sessions.len(),
        HISTORY_JSON_PATH
    );
    Ok(())
}
