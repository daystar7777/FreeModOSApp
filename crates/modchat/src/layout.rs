//! Pure window layout geometry, hit-testing, and text/markdown block wrapping.
//! Shared between host unit tests (`cargo test`) and the bare-metal `uitk` renderer.

use alloc::string::String;
use alloc::vec::Vec;
use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TOOLBAR_Y: i32 = 32;
pub const TOOLBAR_H: i32 = 36;
pub const BODY_TOP: i32 = 68;
pub const STATUS_H: i32 = 26;
pub const BODY_BOT: i32 = WIN_H as i32 - STATUS_H; // 534
pub const SIDEBAR_W: i32 = 216;
pub const MAIN_LEFT: i32 = SIDEBAR_W;
pub const MAIN_RIGHT: i32 = WIN_W as i32 - 1; // 819

pub const MAX_VISIBLE_THREADS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Chat,
    Endpoints,
    Inspector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorSubTab {
    Request,
    Response,
    Trace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointField {
    Url,
    Model,
    ApiKey,
    SystemPrompt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    QuickProviderCycle,
    TransportToggle,
    NewChat,
    ThreadPrevPage,
    ThreadNextPage,
    ThreadRow(usize),
    ThreadDelete(usize),
    Preset(usize),
    // Chat tab
    CopyLast,
    ClearChat,
    SaveNow,
    ChatFeed,
    ChatScrollUp,
    ChatScrollDown,
    QuickChip(usize),
    Composer,
    SendBtn,
    // Endpoints tab
    ProviderCard(usize),
    ModeOffline,
    ModeLive,
    InsecureTlsToggle,
    EndpointInput(EndpointField),
    ToggleShowKey,
    TempDec,
    TempInc,
    MaxTokDec,
    MaxTokInc,
    TestEndpoint,
    SaveConfig,
    ResetProvider,
    JumpInspector,
    // Inspector tab
    InspectorSub(InspectorSubTab),
    CopyInspector,
    InspectorScrollUp,
    InspectorScrollDown,
    InspectorBody,
}

pub struct Layout {
    pub toolbar: Rect,
    pub brand_pill: Rect,
    pub tabs: [Rect; 3],
    pub quick_provider: Rect,
    pub transport_toggle: Rect,

    pub sidebar: Rect,
    pub thread_list_box: Rect,
    pub new_chat: Rect,
    pub thread_prev: Rect,
    pub thread_next: Rect,
    pub thread_rows: [Rect; MAX_VISIBLE_THREADS],
    pub thread_deletes: [Rect; MAX_VISIBLE_THREADS],
    pub preset_btns: [Rect; 4],

    // Chat tab
    pub chat_header: Rect,
    pub copy_last: Rect,
    pub clear_chat: Rect,
    pub save_now: Rect,
    pub chat_feed: Rect,
    pub chat_scroll_up: Rect,
    pub chat_scroll_down: Rect,
    pub quick_chips: [Rect; 3],
    pub composer: Rect,
    pub send_btn: Rect,
    pub token_pill: Rect,

    // Endpoints tab
    pub provider_cards: [Rect; 3],
    pub mode_offline: Rect,
    pub mode_live: Rect,
    pub insecure_tls: Rect,
    pub ep_url: Rect,
    pub ep_model: Rect,
    pub ep_key: Rect,
    pub toggle_show_key: Rect,
    pub ep_system: Rect,
    pub temp_dec: Rect,
    pub temp_val: Rect,
    pub temp_inc: Rect,
    pub max_tok_dec: Rect,
    pub max_tok_val: Rect,
    pub max_tok_inc: Rect,
    pub test_endpoint: Rect,
    pub save_config: Rect,
    pub reset_provider: Rect,
    pub jump_inspector: Rect,
    pub diag_card: Rect,

    // Inspector tab
    pub insp_sub_tabs: [Rect; 3],
    pub copy_inspector: Rect,
    pub kpi_cards: [Rect; 4],
    pub insp_body: Rect,
    pub insp_scroll_up: Rect,
    pub insp_scroll_down: Rect,

    pub status_bar: Rect,
}

impl Layout {
    pub const fn compute() -> Self {
        let toolbar = Rect::from_xywh(1, TOOLBAR_Y, WIN_W as i32 - 2, TOOLBAR_H);
        let brand_pill = Rect::from_xywh(10, 38, 30, 24);
        let tabs = [
            Rect::from_xywh(224, 38, 90, 24),
            Rect::from_xywh(320, 38, 108, 24),
            Rect::from_xywh(434, 38, 104, 24),
        ];
        let quick_provider = Rect::from_xywh(556, 38, 134, 24);
        let transport_toggle = Rect::from_xywh(696, 38, 114, 24);

        let sidebar = Rect::from_xywh(1, BODY_TOP, SIDEBAR_W - 1, BODY_BOT - BODY_TOP);
        let thread_list_box = Rect::from_xywh(4, 104, 208, 262);
        let thread_prev = Rect::from_xywh(88, 76, 22, 24);
        let thread_next = Rect::from_xywh(114, 76, 22, 24);
        let new_chat = Rect::from_xywh(142, 76, 66, 24);

        let thread_rows = [
            Rect::from_xywh(8, 108, 200, 46),
            Rect::from_xywh(8, 160, 200, 46),
            Rect::from_xywh(8, 212, 200, 46),
            Rect::from_xywh(8, 264, 200, 46),
            Rect::from_xywh(8, 316, 200, 46),
        ];
        let thread_deletes = [
            Rect::from_xywh(186, 114, 18, 18),
            Rect::from_xywh(186, 166, 18, 18),
            Rect::from_xywh(186, 218, 18, 18),
            Rect::from_xywh(186, 270, 18, 18),
            Rect::from_xywh(186, 322, 18, 18),
        ];
        let preset_btns = [
            Rect::from_xywh(8, 400, 200, 28),
            Rect::from_xywh(8, 432, 200, 28),
            Rect::from_xywh(8, 464, 200, 28),
            Rect::from_xywh(8, 496, 200, 28),
        ];

        // Chat tab
        let chat_header = Rect::from_xywh(MAIN_LEFT, BODY_TOP, MAIN_RIGHT - MAIN_LEFT, 34);
        let copy_last = Rect::from_xywh(584, 73, 72, 24);
        let clear_chat = Rect::from_xywh(662, 73, 68, 24);
        let save_now = Rect::from_xywh(736, 73, 74, 24);
        let chat_feed = Rect::from_xywh(224, 108, 586, 316);
        let chat_scroll_up = Rect::from_xywh(794, 110, 14, 18);
        let chat_scroll_down = Rect::from_xywh(794, 404, 14, 18);
        let quick_chips = [
            Rect::from_xywh(224, 430, 190, 24),
            Rect::from_xywh(420, 430, 190, 24),
            Rect::from_xywh(616, 430, 194, 24),
        ];
        let composer = Rect::from_xywh(224, 462, 492, 60);
        let send_btn = Rect::from_xywh(724, 462, 86, 34);
        let token_pill = Rect::from_xywh(724, 500, 86, 22);

        // Endpoints tab
        let provider_cards = [
            Rect::from_xywh(228, 100, 188, 54),
            Rect::from_xywh(425, 100, 188, 54),
            Rect::from_xywh(622, 100, 188, 54),
        ];
        let mode_offline = Rect::from_xywh(228, 164, 152, 26);
        let mode_live = Rect::from_xywh(388, 164, 168, 26);
        let insecure_tls = Rect::from_xywh(566, 164, 146, 26);
        let ep_url = Rect::from_xywh(342, 202, 468, 28);
        let ep_model = Rect::from_xywh(342, 238, 468, 28);
        let ep_key = Rect::from_xywh(342, 274, 392, 28);
        let toggle_show_key = Rect::from_xywh(742, 274, 68, 28);
        let ep_system = Rect::from_xywh(342, 310, 468, 28);
        let temp_dec = Rect::from_xywh(342, 353, 28, 26);
        let temp_val = Rect::from_xywh(374, 353, 58, 26);
        let temp_inc = Rect::from_xywh(436, 353, 28, 26);
        let max_tok_dec = Rect::from_xywh(594, 353, 28, 26);
        let max_tok_val = Rect::from_xywh(626, 353, 74, 26);
        let max_tok_inc = Rect::from_xywh(704, 353, 28, 26);
        let test_endpoint = Rect::from_xywh(228, 394, 148, 30);
        let save_config = Rect::from_xywh(386, 394, 134, 30);
        let reset_provider = Rect::from_xywh(530, 394, 144, 30);
        let jump_inspector = Rect::from_xywh(684, 394, 126, 30);
        let diag_card = Rect::from_xywh(228, 436, 582, 88);

        // Inspector tab
        let insp_sub_tabs = [
            Rect::from_xywh(228, 74, 124, 24),
            Rect::from_xywh(358, 74, 124, 24),
            Rect::from_xywh(488, 74, 112, 24),
        ];
        let copy_inspector = Rect::from_xywh(714, 74, 96, 24);
        let kpi_cards = [
            Rect::from_xywh(228, 108, 139, 46),
            Rect::from_xywh(375, 108, 139, 46),
            Rect::from_xywh(522, 108, 139, 46),
            Rect::from_xywh(669, 108, 141, 46),
        ];
        let insp_body = Rect::from_xywh(228, 162, 582, 362);
        let insp_scroll_up = Rect::from_xywh(794, 164, 14, 18);
        let insp_scroll_down = Rect::from_xywh(794, 504, 14, 18);

        let status_bar = Rect::from_xywh(1, BODY_BOT, WIN_W as i32 - 2, STATUS_H - 1);

        Self {
            toolbar,
            brand_pill,
            tabs,
            quick_provider,
            transport_toggle,
            sidebar,
            thread_list_box,
            new_chat,
            thread_prev,
            thread_next,
            thread_rows,
            thread_deletes,
            preset_btns,
            chat_header,
            copy_last,
            clear_chat,
            save_now,
            chat_feed,
            chat_scroll_up,
            chat_scroll_down,
            quick_chips,
            composer,
            send_btn,
            token_pill,
            provider_cards,
            mode_offline,
            mode_live,
            insecure_tls,
            ep_url,
            ep_model,
            ep_key,
            toggle_show_key,
            ep_system,
            temp_dec,
            temp_val,
            temp_inc,
            max_tok_dec,
            max_tok_val,
            max_tok_inc,
            test_endpoint,
            save_config,
            reset_provider,
            jump_inspector,
            diag_card,
            insp_sub_tabs,
            copy_inspector,
            kpi_cards,
            insp_body,
            insp_scroll_up,
            insp_scroll_down,
            status_bar,
        }
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        tab: Tab,
        visible_threads: usize,
        active_visible_row: Option<usize>,
    ) -> Option<Hit> {
        let tab_kinds = [Tab::Chat, Tab::Endpoints, Tab::Inspector];
        for (i, r) in self.tabs.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Tab(tab_kinds[i]));
            }
        }
        if self.quick_provider.contains_point(x, y) {
            return Some(Hit::QuickProviderCycle);
        }
        if self.transport_toggle.contains_point(x, y) {
            return Some(Hit::TransportToggle);
        }
        if self.new_chat.contains_point(x, y) {
            return Some(Hit::NewChat);
        }
        if self.thread_prev.contains_point(x, y) {
            return Some(Hit::ThreadPrevPage);
        }
        if self.thread_next.contains_point(x, y) {
            return Some(Hit::ThreadNextPage);
        }
        for i in 0..visible_threads.min(MAX_VISIBLE_THREADS) {
            if active_visible_row == Some(i) && self.thread_deletes[i].contains_point(x, y) {
                return Some(Hit::ThreadDelete(i));
            }
            if self.thread_rows[i].contains_point(x, y) {
                return Some(Hit::ThreadRow(i));
            }
        }
        for (i, r) in self.preset_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Preset(i));
            }
        }

        match tab {
            Tab::Chat => {
                if self.copy_last.contains_point(x, y) {
                    return Some(Hit::CopyLast);
                }
                if self.clear_chat.contains_point(x, y) {
                    return Some(Hit::ClearChat);
                }
                if self.save_now.contains_point(x, y) {
                    return Some(Hit::SaveNow);
                }
                if self.chat_scroll_up.contains_point(x, y) {
                    return Some(Hit::ChatScrollUp);
                }
                if self.chat_scroll_down.contains_point(x, y) {
                    return Some(Hit::ChatScrollDown);
                }
                if self.chat_feed.contains_point(x, y) {
                    return Some(Hit::ChatFeed);
                }
                for (i, r) in self.quick_chips.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::QuickChip(i));
                    }
                }
                if self.composer.contains_point(x, y) {
                    return Some(Hit::Composer);
                }
                if self.send_btn.contains_point(x, y) {
                    return Some(Hit::SendBtn);
                }
            }
            Tab::Endpoints => {
                for (i, r) in self.provider_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::ProviderCard(i));
                    }
                }
                if self.mode_offline.contains_point(x, y) {
                    return Some(Hit::ModeOffline);
                }
                if self.mode_live.contains_point(x, y) {
                    return Some(Hit::ModeLive);
                }
                if self.insecure_tls.contains_point(x, y) {
                    return Some(Hit::InsecureTlsToggle);
                }
                if self.ep_url.contains_point(x, y) {
                    return Some(Hit::EndpointInput(EndpointField::Url));
                }
                if self.ep_model.contains_point(x, y) {
                    return Some(Hit::EndpointInput(EndpointField::Model));
                }
                if self.ep_key.contains_point(x, y) {
                    return Some(Hit::EndpointInput(EndpointField::ApiKey));
                }
                if self.toggle_show_key.contains_point(x, y) {
                    return Some(Hit::ToggleShowKey);
                }
                if self.ep_system.contains_point(x, y) {
                    return Some(Hit::EndpointInput(EndpointField::SystemPrompt));
                }
                if self.temp_dec.contains_point(x, y) {
                    return Some(Hit::TempDec);
                }
                if self.temp_inc.contains_point(x, y) {
                    return Some(Hit::TempInc);
                }
                if self.max_tok_dec.contains_point(x, y) {
                    return Some(Hit::MaxTokDec);
                }
                if self.max_tok_inc.contains_point(x, y) {
                    return Some(Hit::MaxTokInc);
                }
                if self.test_endpoint.contains_point(x, y) {
                    return Some(Hit::TestEndpoint);
                }
                if self.save_config.contains_point(x, y) {
                    return Some(Hit::SaveConfig);
                }
                if self.reset_provider.contains_point(x, y) {
                    return Some(Hit::ResetProvider);
                }
                if self.jump_inspector.contains_point(x, y) {
                    return Some(Hit::JumpInspector);
                }
            }
            Tab::Inspector => {
                let subs = [
                    InspectorSubTab::Request,
                    InspectorSubTab::Response,
                    InspectorSubTab::Trace,
                ];
                for (i, r) in self.insp_sub_tabs.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::InspectorSub(subs[i]));
                    }
                }
                if self.copy_inspector.contains_point(x, y) {
                    return Some(Hit::CopyInspector);
                }
                if self.insp_scroll_up.contains_point(x, y) {
                    return Some(Hit::InspectorScrollUp);
                }
                if self.insp_scroll_down.contains_point(x, y) {
                    return Some(Hit::InspectorScrollDown);
                }
                if self.insp_body.contains_point(x, y) {
                    return Some(Hit::InspectorBody);
                }
            }
        }
        None
    }
}

/// A parsed prose or fenced code block inside a chat bubble.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageBlock {
    Prose(Vec<String>),
    Code { lang: String, lines: Vec<String> },
}

/// Splits a chat message into prose paragraphs and fenced ` ``` ` code blocks,
/// wrapping each line to `max_prose_chars` / `max_code_chars` characters cleanly.
pub fn parse_message_blocks(
    content: &str,
    max_prose_chars: usize,
    max_code_chars: usize,
) -> Vec<MessageBlock> {
    let prose_cap = max_prose_chars.max(12);
    let code_cap = max_code_chars.max(12);
    let mut blocks: Vec<MessageBlock> = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut cur_lines: Vec<String> = Vec::new();

    for raw_line in content.split('\n') {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("```") {
            if !in_code {
                if !cur_lines.is_empty() {
                    blocks.push(MessageBlock::Prose(core::mem::take(&mut cur_lines)));
                }
                in_code = true;
                code_lang = String::from(rest.trim());
            } else {
                blocks.push(MessageBlock::Code {
                    lang: core::mem::take(&mut code_lang),
                    lines: core::mem::take(&mut cur_lines),
                });
                in_code = false;
            }
            continue;
        }
        if in_code {
            for wrapped in wrap_hard(line, code_cap) {
                cur_lines.push(wrapped);
            }
        } else if line.is_empty() {
            cur_lines.push(String::new());
        } else {
            for wrapped in wrap_words(line, prose_cap) {
                cur_lines.push(wrapped);
            }
        }
    }

    if !cur_lines.is_empty() {
        if in_code {
            blocks.push(MessageBlock::Code {
                lang: code_lang,
                lines: cur_lines,
            });
        } else {
            blocks.push(MessageBlock::Prose(cur_lines));
        }
    }
    if blocks.is_empty() {
        blocks.push(MessageBlock::Prose(alloc::vec![String::new()]));
    }
    blocks
}

/// Word-wraps a single line into pieces of at most `max_chars` Unicode characters.
pub fn wrap_words(line: &str, max_chars: usize) -> Vec<String> {
    let cap = max_chars.max(8);
    let mut out = Vec::new();
    let mut current = String::new();
    let mut cur_len = 0usize;

    for word in line.split_whitespace() {
        let wlen = word.chars().count();
        if cur_len == 0 {
            if wlen <= cap {
                current.push_str(word);
                cur_len = wlen;
            } else {
                let mut chunks = wrap_hard(word, cap);
                if let Some(last) = chunks.pop() {
                    out.extend(chunks);
                    cur_len = last.chars().count();
                    current = last;
                }
            }
        } else if cur_len + 1 + wlen <= cap {
            current.push(' ');
            current.push_str(word);
            cur_len += 1 + wlen;
        } else {
            out.push(core::mem::take(&mut current));
            cur_len = 0;
            if wlen <= cap {
                current.push_str(word);
                cur_len = wlen;
            } else {
                let mut chunks = wrap_hard(word, cap);
                if let Some(last) = chunks.pop() {
                    out.extend(chunks);
                    cur_len = last.chars().count();
                    current = last;
                }
            }
        }
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

/// Hard-wraps a line preserving leading spaces (for code and JSON lines).
pub fn wrap_hard(line: &str, max_chars: usize) -> Vec<String> {
    let cap = max_chars.max(8);
    if line.is_empty() {
        return alloc::vec![String::new()];
    }
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut count = 0usize;
    for ch in line.chars() {
        if count >= cap {
            out.push(core::mem::take(&mut buf));
            count = 0;
        }
        buf.push(ch);
        count += 1;
    }
    if !buf.is_empty() {
        out.push(buf);
    }
    out
}

/// Wraps interactive composer text preserving spaces and returning
/// `(lines, caret_line, caret_col)` for exact cursor rendering.
pub fn wrap_composer_with_caret(
    text: &str,
    max_chars: usize,
    cursor_char: usize,
) -> (Vec<String>, usize, usize) {
    let cap = max_chars.max(8);
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor_char.min(chars.len());
    if chars.is_empty() {
        return (alloc::vec![String::new()], 0, 0);
    }

    let mut lines: Vec<String> = Vec::new();
    let mut line_starts: Vec<usize> = Vec::new();
    let mut i = 0usize;

    while i < chars.len() {
        let start = i;
        let remaining = chars.len() - i;
        let end = if remaining <= cap {
            chars.len()
        } else {
            let limit = i + cap;
            // Prefer breaking right after the last space within [start..limit].
            let mut break_at = None;
            let mut k = limit;
            while k > start {
                k -= 1;
                if chars[k] == ' ' {
                    break_at = Some(k + 1);
                    break;
                }
            }
            match break_at {
                Some(pos) if pos > start => pos,
                _ => limit,
            }
        };
        let piece: String = chars[start..end].iter().collect();
        lines.push(piece);
        line_starts.push(start);
        i = end;
    }

    // Locate caret line and column.
    let mut caret_line = lines.len().saturating_sub(1);
    let mut caret_col = lines[caret_line].chars().count();
    for (idx, &start) in line_starts.iter().enumerate() {
        let len = lines[idx].chars().count();
        let end = start + len;
        let is_last = idx + 1 == lines.len();
        if cursor >= start && (cursor < end || (is_last && cursor <= end)) {
            caret_line = idx;
            caret_col = cursor - start;
            break;
        }
    }

    (lines, caret_line, caret_col)
}

/// Wraps a single inspector line (JSON / HTTP trace) to fit within `max_w` pixels,
/// preserving leading indentation and preferring word-boundary splits before falling
/// back to hard splits on unbroken tokens.
pub fn wrap_inspector_line(
    line: &str,
    max_w: i32,
    measure: impl Fn(&str) -> i32,
) -> Vec<String> {
    if line.is_empty() || max_w <= 0 || measure(line) <= max_w {
        return alloc::vec![String::from(line)];
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let mut buf = String::new();
        let mut end = start;
        while end < chars.len() {
            buf.push(chars[end]);
            if end > start && measure(&buf) > max_w {
                buf.pop();
                break;
            }
            end += 1;
        }
        if end == start {
            end = start + 1;
        }
        if end >= chars.len() {
            out.push(chars[start..].iter().collect());
            break;
        }
        if chars[end] == ' ' || chars[end] == '\t' {
            out.push(chars[start..end].iter().collect());
            start = end + 1;
            continue;
        }
        let first_non_ws = (start..end).find(|&i| chars[i] != ' ' && chars[i] != '\t');
        let mut break_ws = None;
        if let Some(min_pos) = first_non_ws {
            let mut k = end;
            while k > min_pos {
                k -= 1;
                if chars[k] == ' ' || chars[k] == '\t' {
                    break_ws = Some(k);
                    break;
                }
            }
        }
        if let Some(ws) = break_ws {
            out.push(chars[start..ws].iter().collect());
            start = ws + 1;
        } else {
            out.push(chars[start..end].iter().collect());
            start = end;
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Truncates a string to at most `max_chars` characters, appending `...` if shortened.
pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_inspector_prefers_word_boundaries_and_preserves_indent() {
        let measure = |s: &str| (s.chars().count() as i32) * 7;
        // 552px / 7px = 78 chars per line
        let line = "    \"content\": \"You are a helpful FreeModOS desktop assistant responding concisely to user prompts.\"";
        let wrapped = wrap_inspector_line(line, 552, measure);
        assert!(wrapped.len() == 2);
        assert!(wrapped[0].starts_with("    \"content\":"));
        assert!(!wrapped[0].ends_with(' '));
        assert!(measure(&wrapped[0]) <= 552);
        assert!(measure(&wrapped[1]) <= 552);
        // Word boundary preserved (no mid-word split)
        assert!(wrapped[1].starts_with("concisely") || wrapped[1].starts_with("to") || wrapped[1].starts_with("responding"));
    }

    #[test]
    fn wrap_inspector_falls_back_to_hard_split_on_long_token() {
        let measure = |s: &str| (s.chars().count() as i32) * 7;
        let url = "    https://api.example.com/v1/projects/freemodos/models/gemini-2.5-flash:generateContent?key=abcdefghijklmnopqrstuvwxyz";
        let wrapped = wrap_inspector_line(url, 280, measure);
        assert!(wrapped.len() >= 3);
        assert!(wrapped[0].starts_with("    https://"));
        for w in &wrapped {
            assert!(measure(w) <= 280);
        }
    }
}
