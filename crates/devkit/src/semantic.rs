//! OS-Native Semantic UI v3 tree builder, declarative command schema, secret/JWT redaction,
//! and `OP_SEMANTIC_ACT` dispatcher for DevKit Toolbox.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    contains_secret_pattern, format_schema_json, parse_adjust_delta, parse_command_line,
    parse_kv_arg, verb_eq, CommandSpec, LogActor, SemanticAction, SemanticLogger, SemanticOutcome,
    SemanticTree, ST_SECRET,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    DevKitState, FocusField, JsonMode, Layout, Tool, ToolbarAction, UrlHexMode,
    REGEX_VISIBLE_MATCH_ROWS, STATUSBAR_H, WIN_H, WIN_W,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (ID 1 is reserved for NID_APP_CTL)
// ---------------------------------------------------------------------------

// Sidebar tool tabs (10..=17)
pub const ID_NAV_BASE: u32 = 10;

// Header title, subtitle, presets (20..=24)
pub const ID_HEADER_TITLE: u32 = 20;
pub const ID_HEADER_SUB: u32 = 21;
pub const ID_PRESET_BASE: u32 = 22; // 22, 23, 24

// Toolbar actions & checkboxes (30..=66)
pub const ID_BTN_JSON_PRETTY2: u32 = 30;
pub const ID_BTN_JSON_PRETTY4: u32 = 31;
pub const ID_BTN_JSON_MINIFY: u32 = 32;
pub const ID_CHK_JSON_SORT: u32 = 33;
pub const ID_BTN_B64_ENCODE: u32 = 34;
pub const ID_BTN_B64_DECODE: u32 = 35;
pub const ID_CHK_B64_URL_SAFE: u32 = 36;
pub const ID_BTN_URL_ENC: u32 = 37;
pub const ID_BTN_URL_DEC: u32 = 38;
pub const ID_BTN_HEX_ENC: u32 = 39;
pub const ID_BTN_HEX_DEC: u32 = 40;
pub const ID_CHK_HASH_UPPER: u32 = 41;
pub const ID_BTN_HASH_COPY_SHA256: u32 = 42;
pub const ID_BTN_HASH_COPY_ALL: u32 = 43;
pub const ID_BTN_UUID_GEN1: u32 = 44;
pub const ID_BTN_UUID_GEN5: u32 = 45;
pub const ID_CHK_UUID_HYPHENS: u32 = 46;
pub const ID_CHK_UUID_UPPER: u32 = 47;
pub const ID_CHK_UUID_BRACES: u32 = 48;
pub const ID_BTN_UUID_COPY_SEL: u32 = 49;
pub const ID_BTN_UUID_COPY_ALL: u32 = 50;
pub const ID_CHK_REGEX_I: u32 = 51;
pub const ID_CHK_REGEX_M: u32 = 52;
pub const ID_CHK_REGEX_G: u32 = 53;
pub const ID_BTN_REGEX_COPY: u32 = 54;
pub const ID_BTN_JWT_COPY_PAY: u32 = 55;
pub const ID_BTN_JWT_COPY_HDR: u32 = 56;
pub const ID_BTN_TIME_NOW: u32 = 57;
pub const ID_BTN_TIME_PLUS_HOUR: u32 = 58;
pub const ID_BTN_TIME_PLUS_DAY: u32 = 59;
pub const ID_BTN_TIME_EPOCH0: u32 = 60;
pub const ID_BTN_TIME_COPY_ISO: u32 = 61;
pub const ID_BTN_TIME_COPY_UNIX: u32 = 62;
pub const ID_BTN_SWAP: u32 = 63;
pub const ID_BTN_PASTE: u32 = 64;
pub const ID_BTN_COPY_OUT: u32 = 65;
pub const ID_BTN_CLEAR: u32 = 66;

// Inputs (70..=71)
pub const ID_PRIMARY_INPUT: u32 = 70;
pub const ID_SECONDARY_INPUT: u32 = 71;

// List / card items (80..=116)
pub const ID_HASH_ROW_BASE: u32 = 80; // 80..=85 (6 hash digests)
pub const ID_UUID_ROW_BASE: u32 = 90; // 90..=99 (up to 10 UUIDs)
pub const ID_TIME_CARD_BASE: u32 = 100; // 100..=107 (8 timestamp formats)
pub const ID_REGEX_ROW_BASE: u32 = 110; // 110..=116 (up to 7 visible matches)

// Diagnostics / outputs / status bar (120..=131)
pub const ID_DIAGNOSTIC_SUMMARY: u32 = 120;
pub const ID_OUTPUT_PRIMARY: u32 = 121;
pub const ID_OUTPUT_SECONDARY: u32 = 122;
pub const ID_STATUS_BAR: u32 = 130;
pub const ID_CURSOR_INFO: u32 = 131;

// Semantic v3 list containers & sliders (140..=145)
pub const ID_LIST_HASHES: u32 = 140;
pub const ID_LIST_UUIDS: u32 = 141;
pub const ID_LIST_TIME_CARDS: u32 = 142;
pub const ID_SLIDER_UUID_COUNT: u32 = 143;
pub const ID_SLIDER_TIME_OFFSET: u32 = 144;
pub const ID_SLIDER_JSON_INDENT: u32 = 145;

/// Complete declarative Semantic Control v3 command surface covering all 8 DevKit tools.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<json|base64|url|hash|uuid|regex|jwt|time>",
        summary: "Switch active DevKit tool",
    },
    CommandSpec {
        verb: "preset",
        args: "<0|1|2>",
        summary: "Load tool preset sample",
    },
    CommandSpec {
        verb: "input",
        args: "<TEXT>",
        summary: "Set primary tool input (redacted on JWT)",
    },
    CommandSpec {
        verb: "input2",
        args: "<TEXT>",
        summary: "Set secondary input (hash verify / regex text)",
    },
    CommandSpec {
        verb: "json.mode",
        args: "<pretty2|pretty4|minify>",
        summary: "Set JSON format mode",
    },
    CommandSpec {
        verb: "json.sort",
        args: "<on|off|toggle>",
        summary: "Toggle JSON key sorting",
    },
    CommandSpec {
        verb: "b64.mode",
        args: "<encode|decode>",
        summary: "Set Base64 encode/decode mode",
    },
    CommandSpec {
        verb: "b64.urlsafe",
        args: "<on|off|toggle>",
        summary: "Toggle Base64 URL-safe alphabet",
    },
    CommandSpec {
        verb: "url.mode",
        args: "<url_enc|url_dec|hex_enc|hex_dec>",
        summary: "Set URL/Hex codec mode",
    },
    CommandSpec {
        verb: "hash.case",
        args: "<upper|lower|toggle>",
        summary: "Toggle uppercase hash hex",
    },
    CommandSpec {
        verb: "hash.verify",
        args: "<DIGEST>",
        summary: "Verify message against expected digest",
    },
    CommandSpec {
        verb: "hash.copy",
        args: "<sha256|sha1|crc32|fnv64|fnv32|adler32|all>",
        summary: "Copy hash digest to clipboard",
    },
    CommandSpec {
        verb: "uuid.gen",
        args: "[1..10|add]",
        summary: "Generate RFC 4122 UUID v4 batch",
    },
    CommandSpec {
        verb: "uuid.select",
        args: "<0..9>",
        summary: "Select UUID row index",
    },
    CommandSpec {
        verb: "uuid.format",
        args: "[hyphens=on|off] [upper=on|off] [braces=on|off]",
        summary: "Configure UUID display options",
    },
    CommandSpec {
        verb: "regex.pattern",
        args: "<PATTERN>",
        summary: "Set regular expression pattern",
    },
    CommandSpec {
        verb: "regex.text",
        args: "<TEXT>",
        summary: "Set regex test string",
    },
    CommandSpec {
        verb: "regex.flags",
        args: "[i=on|off] [m=on|off] [g=on|off]",
        summary: "Configure regex /i /m /g flags",
    },
    CommandSpec {
        verb: "jwt.decode",
        args: "<TOKEN>",
        summary: "Decode JWT (redacted from UI/logs)",
    },
    CommandSpec {
        verb: "jwt.copy",
        args: "<payload|header>",
        summary: "Copy decoded JWT payload or header",
    },
    CommandSpec {
        verb: "time.set",
        args: "<EPOCH|ISO8601|now|epoch0>",
        summary: "Set timestamp converter input",
    },
    CommandSpec {
        verb: "time.add",
        args: "<+N|-N|hour|day>",
        summary: "Offset timestamp by seconds or unit",
    },
    CommandSpec {
        verb: "time.copy",
        args: "<iso|unix|0..7>",
        summary: "Copy formatted timestamp card",
    },
    CommandSpec {
        verb: "swap",
        args: "",
        summary: "Swap input and output",
    },
    CommandSpec {
        verb: "paste",
        args: "",
        summary: "Paste clipboard into active input",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy primary tool output",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear active tool input",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll active output pane",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save workspace to appdata",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show available commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema stats",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh DevKit status summary",
    },
];

/// Host/OS environment inputs optionally supplied before executing a semantic action.
#[derive(Debug, Default, Clone, Copy)]
pub struct SemanticEnv<'a> {
    pub clipboard_text: Option<&'a str>,
    pub rtc_epoch: Option<i64>,
    pub extra_entropy: Option<[u8; 32]>,
}

/// Side effects requested by `handle_semantic_act` for the OS event loop to execute.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub copy_text: Option<String>,
    pub save_state: bool,
}

/// Detect JWT tokens (`header.payload.signature` or `eyJ...`) and secret/credential patterns.
pub fn looks_like_jwt_or_secret(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    if contains_secret_pattern(raw) {
        return true;
    }
    for tok in raw.split(|c: char| c.is_ascii_whitespace() || c == '"' || c == '\'') {
        if tok.starts_with("eyJ") && tok.len() >= 10 {
            return true;
        }
        let mut parts = tok.split('.');
        if let (Some(h), Some(p), Some(s), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        {
            let is_b64url = |seg: &str| {
                !seg.is_empty()
                    && seg
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
            };
            if tok.len() >= 16 && is_b64url(h) && is_b64url(p) && is_b64url(s) {
                return true;
            }
        }
    }
    false
}

/// Returns true if the semantic action carries a JWT token or secret payload that must be redacted.
pub fn is_sensitive_action(tool: Tool, node_id: u32, raw_arg: &str) -> bool {
    if node_id == ID_PRIMARY_INPUT && tool == Tool::Jwt {
        return true;
    }
    if looks_like_jwt_or_secret(raw_arg) {
        return true;
    }
    if node_id == NID_APP_CTL {
        let (verb, args) = parse_command_line(raw_arg);
        if !args.is_empty()
            && (verb_eq(verb, "jwt.decode")
                || verb_eq(verb, "jwt")
                || (verb_eq(verb, "input") && tool == Tool::Jwt))
        {
            return true;
        }
    }
    false
}

/// Build a semantic tree snapshot for `dispatch_action_logged` / `dispatch_semantic_act_logged`,
/// marking the target node `ST_SECRET` whenever the incoming payload carries a JWT or secret token
/// so zero plaintext tokens ever leak into semantic logs on wire or in memory.
pub fn build_semantic_tree_for_dispatch(
    state: &DevKitState,
    node_id: u32,
    raw_arg: &str,
) -> SemanticTree {
    let base = build_semantic_tree(state);
    if !is_sensitive_action(state.tool, node_id, raw_arg) {
        return base;
    }
    let mut masked = SemanticTree::new();
    for n in base.nodes() {
        let states = if n.id == node_id {
            n.states | ST_SECRET
        } else {
            n.states
        };
        masked.push_child(
            n.id,
            n.parent_id,
            n.role,
            states,
            n.rect,
            &n.label,
            &n.value,
        );
    }
    masked
}

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for DevKit Toolbox.
pub fn schema_json(state: &DevKitState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("devkit", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries recorded during `dispatch_semantic_act_logged` back into `DevKitState::sem_log`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { fallback_act_id },
            e.kind,
            e.level,
            e.actor,
            e.sensitive,
            e.no_coalesce,
            &e.verb,
            &e.target,
            &e.detail,
        );
    }
}

pub fn toolbar_action_meta(action: ToolbarAction) -> (u32, &'static str, bool, bool) {
    // Returns: (node_id, descriptive_label, is_checkbox, is_mode_selector)
    match action {
        ToolbarAction::JsonPretty2 => (ID_BTN_JSON_PRETTY2, "Pretty 2", false, true),
        ToolbarAction::JsonPretty4 => (ID_BTN_JSON_PRETTY4, "Pretty 4", false, true),
        ToolbarAction::JsonMinify => (ID_BTN_JSON_MINIFY, "Minify", false, true),
        ToolbarAction::JsonSortKeys => (ID_CHK_JSON_SORT, "Sort JSON Keys", true, false),
        ToolbarAction::B64Encode => (ID_BTN_B64_ENCODE, "Encode", false, true),
        ToolbarAction::B64Decode => (ID_BTN_B64_DECODE, "Decode", false, true),
        ToolbarAction::B64ToggleUrlSafe => (ID_CHK_B64_URL_SAFE, "Base64 URL-Safe", true, false),
        ToolbarAction::UrlEnc => (ID_BTN_URL_ENC, "URL Enc", false, true),
        ToolbarAction::UrlDec => (ID_BTN_URL_DEC, "URL Dec", false, true),
        ToolbarAction::HexEnc => (ID_BTN_HEX_ENC, "Hex Enc", false, true),
        ToolbarAction::HexDec => (ID_BTN_HEX_DEC, "Hex Dec", false, true),
        ToolbarAction::HashToggleCase => (ID_CHK_HASH_UPPER, "Uppercase Hex", true, false),
        ToolbarAction::HashCopySha256 => (ID_BTN_HASH_COPY_SHA256, "Copy SHA-256", false, false),
        ToolbarAction::HashCopyAll => (ID_BTN_HASH_COPY_ALL, "Copy All Hashes", false, false),
        ToolbarAction::UuidGen1 => (ID_BTN_UUID_GEN1, "Gen +1 UUID", false, false),
        ToolbarAction::UuidGen5 => (ID_BTN_UUID_GEN5, "Gen 5 UUIDs", false, false),
        ToolbarAction::UuidToggleHyphens => (ID_CHK_UUID_HYPHENS, "Include Hyphens", true, false),
        ToolbarAction::UuidToggleUpper => (ID_CHK_UUID_UPPER, "Uppercase UUID", true, false),
        ToolbarAction::UuidToggleBraces => (ID_CHK_UUID_BRACES, "Wrap Braces", true, false),
        ToolbarAction::UuidCopySelected => (ID_BTN_UUID_COPY_SEL, "Copy Selected UUID", false, false),
        ToolbarAction::UuidCopyAll => (ID_BTN_UUID_COPY_ALL, "Copy All UUIDs", false, false),
        ToolbarAction::RegexToggleI => (ID_CHK_REGEX_I, "Flag /i Ignore Case", true, false),
        ToolbarAction::RegexToggleM => (ID_CHK_REGEX_M, "Flag /m Multiline", true, false),
        ToolbarAction::RegexToggleG => (ID_CHK_REGEX_G, "Flag /g Global", true, false),
        ToolbarAction::RegexCopyMatches => (ID_BTN_REGEX_COPY, "Copy Regex Hits", false, false),
        ToolbarAction::JwtCopyPayload => (ID_BTN_JWT_COPY_PAY, "Copy JWT Payload", false, false),
        ToolbarAction::JwtCopyHeader => (ID_BTN_JWT_COPY_HDR, "Copy JWT Header", false, false),
        ToolbarAction::TimeNow => (ID_BTN_TIME_NOW, "Now (RTC)", false, false),
        ToolbarAction::TimePlusHour => (ID_BTN_TIME_PLUS_HOUR, "+1 Hour", false, false),
        ToolbarAction::TimePlusDay => (ID_BTN_TIME_PLUS_DAY, "+1 Day", false, false),
        ToolbarAction::TimeEpochZero => (ID_BTN_TIME_EPOCH0, "Epoch 0", false, false),
        ToolbarAction::TimeCopyIso => (ID_BTN_TIME_COPY_ISO, "Copy ISO-8601", false, false),
        ToolbarAction::TimeCopyUnix => (ID_BTN_TIME_COPY_UNIX, "Copy Unix Epoch", false, false),
        ToolbarAction::SwapIO => (ID_BTN_SWAP, "Swap Input/Output", false, false),
        ToolbarAction::Paste => (ID_BTN_PASTE, "Paste Clipboard", false, false),
        ToolbarAction::CopyOut => (ID_BTN_COPY_OUT, "Copy Output", false, false),
        ToolbarAction::Clear => (ID_BTN_CLEAR, "Clear Input", false, false),
    }
}

/// Returns true if handling `node_id` / `raw_arg` on `tool` benefits from fresh kernel entropy.
pub fn needs_entropy(tool: Tool, node_id: u32, raw_arg: &str) -> bool {
    if node_id == ID_BTN_UUID_GEN1
        || node_id == ID_BTN_UUID_GEN5
        || node_id == ID_SLIDER_UUID_COUNT
        || (tool == Tool::Uuid && (ID_PRESET_BASE..=ID_PRESET_BASE + 2).contains(&node_id))
    {
        return true;
    }
    if node_id == NID_APP_CTL {
        let (verb, _) = parse_command_line(raw_arg);
        return verb_eq(verb, "uuid.gen") || (tool == Tool::Uuid && verb_eq(verb, "preset"));
    }
    false
}

/// Returns true if handling `node_id` / `raw_arg` needs clipboard text.
pub fn needs_clipboard(node_id: u32, raw_arg: &str) -> bool {
    if node_id == ID_BTN_PASTE {
        return true;
    }
    if node_id == NID_APP_CTL {
        let (verb, _) = parse_command_line(raw_arg);
        return verb_eq(verb, "paste");
    }
    false
}

/// Returns true if handling `node_id` / `raw_arg` needs current RTC epoch.
pub fn needs_rtc(node_id: u32, raw_arg: &str) -> bool {
    if node_id == ID_BTN_TIME_NOW {
        return true;
    }
    if node_id == NID_APP_CTL {
        let (verb, args) = parse_command_line(raw_arg);
        return verb_eq(verb, "time.set") && verb_eq(args.trim(), "now");
    }
    false
}

fn compact_preview(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = true;
    for ch in s.chars() {
        let is_ws = ch == ' ' || ch == '\n' || ch == '\r' || ch == '\t';
        if is_ws {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else if (ch as u32) >= 0x20 && (ch as u32) != 0x7F {
            out.push(ch);
            prev_space = false;
        }
        if out.len() >= 104 {
            break;
        }
    }
    out
}

/// Build the full window-local OS-native Semantic UI v3 tree for the current DevKit state.
pub fn build_semantic_tree(state: &DevKitState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1, never echoes JWT/secret tokens)
    let safe_status = if looks_like_jwt_or_secret(&state.status_msg) {
        "[REDACTED]"
    } else {
        state.status_msg.as_str()
    };
    let ctl_summary = format!("{} | {}", state.tool.nav_title(), safe_status);
    tree.app_control(Layout::app_control_rect(), "DevKit Control", &ctl_summary);

    // 1. Sidebar navigation tabs (10..=17)
    for tool in Tool::ALL {
        let id = ID_NAV_BASE + tool.index() as u32;
        tree.tab(
            id,
            Layout::nav_rect(tool),
            tool.nav_title(),
            state.tool == tool,
            false,
        );
    }

    // 2. Header title, subtitle, and 3 preset buttons (20..=24)
    tree.heading(
        ID_HEADER_TITLE,
        Rect::new(184, 36, 560, 56),
        state.tool.header_title(),
    );
    tree.label(
        ID_HEADER_SUB,
        Rect::new(184, 57, 560, 74),
        state.tool.header_sub(),
    );
    for (idx, preset) in state.tool.presets().iter().enumerate() {
        let lbl = format!("Preset: {preset}");
        tree.button(
            ID_PRESET_BASE + idx as u32,
            Layout::preset_rect(idx),
            &lbl,
            true,
            false,
        );
    }

    // 3. Active tool's toolbar buttons & checkboxes (30..=66)
    for btn in state.toolbar_buttons() {
        let (id, label, is_checkbox, _is_mode) = toolbar_action_meta(btn.action);
        if is_checkbox {
            tree.checkbox(id, btn.rect, label, btn.active, true);
        } else {
            tree.button(id, btn.rect, label, true, btn.active);
        }
    }

    // 4. Active tool's inputs, interactive items, sliders, scrollareas, diagnostics & outputs
    let prim_focused = state.focus == FocusField::PrimaryInput;
    let sec_focused = state.focus == FocusField::SecondaryInput;

    match state.tool {
        Tool::Json => {
            tree.textbox(
                ID_PRIMARY_INPUT,
                Layout::json_input_rect(),
                "JSON Input",
                &state.json_input.text,
                prim_focused,
            );
            let diag = if let Some(ref err) = state.json_error {
                format!("INVALID: {err}")
            } else if let Some(ref st) = state.json_stats {
                format!(
                    "VALID: {} | {} keys | {} items | Depth {} | {}B -> {}B",
                    st.root_kind,
                    st.object_keys,
                    st.array_items,
                    st.max_depth,
                    state.json_input.text.len(),
                    state.json_output.len()
                )
            } else {
                String::from("Empty")
            };
            tree.label_val(
                ID_DIAGNOSTIC_SUMMARY,
                Layout::json_stats_left_rect(),
                "JSON Validation",
                &diag,
            );
            let indent_val = match state.json_mode {
                JsonMode::Minify => "0 (Minify)",
                JsonMode::Pretty2 => "2 spaces",
                JsonMode::Pretty4 => "4 spaces",
            };
            tree.slider(
                ID_SLIDER_JSON_INDENT,
                Layout::json_indent_slider_rect(),
                "JSON Indent",
                indent_val,
                true,
                false,
            );
            let out_val = if let Some(ref err) = state.json_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.json_output)
            };
            tree.scrollarea(
                ID_OUTPUT_PRIMARY,
                Layout::json_output_rect(),
                "Formatted JSON Output",
                &out_val,
            );
        }
        Tool::Base64 => {
            let in_lbl = if state.b64_encode_mode {
                "Plain Text Input"
            } else {
                "Base64 Input"
            };
            tree.textbox(
                ID_PRIMARY_INPUT,
                Layout::b64_input_rect(),
                in_lbl,
                &state.b64_input.text,
                prim_focused,
            );
            let diag = if let Some(ref err) = state.b64_error {
                format!("DECODE ERR: {err}")
            } else {
                let mode = if state.b64_encode_mode {
                    "ENCODED"
                } else {
                    "DECODED"
                };
                let alpha = if state.b64_url_safe {
                    "URL-Safe"
                } else {
                    "Standard"
                };
                format!(
                    "{mode} ({alpha}) | {}B -> {}B",
                    state.b64_input.text.len(),
                    state.b64_output.len()
                )
            };
            tree.label_val(
                ID_DIAGNOSTIC_SUMMARY,
                Layout::b64_stats_rect(),
                "Base64 Status",
                &diag,
            );
            let out_val = if let Some(ref err) = state.b64_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.b64_output)
            };
            tree.scrollarea(
                ID_OUTPUT_PRIMARY,
                Layout::b64_output_rect(),
                "Base64 Output",
                &out_val,
            );
        }
        Tool::UrlHex => {
            tree.textbox(
                ID_PRIMARY_INPUT,
                Layout::url_input_rect(),
                "URL / Hex Source Input",
                &state.url_input.text,
                prim_focused,
            );
            let mode_lbl = match state.url_mode {
                UrlHexMode::UrlEncode => "URL ENCODE",
                UrlHexMode::UrlDecode => "URL DECODE",
                UrlHexMode::HexEncode => "HEX ENCODE",
                UrlHexMode::HexDecode => "HEX DECODE",
            };
            let diag = if let Some(ref err) = state.url_error {
                format!("ERROR: {err}")
            } else {
                format!(
                    "{mode_lbl} | {}B -> {}B | {} query params",
                    state.url_input.text.len(),
                    state.url_output.len(),
                    state.url_query_params.len()
                )
            };
            tree.label_val(
                ID_DIAGNOSTIC_SUMMARY,
                Layout::url_stats_rect(),
                "Codec Status",
                &diag,
            );
            let out_val = if let Some(ref err) = state.url_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.url_output)
            };
            tree.scrollarea(
                ID_OUTPUT_PRIMARY,
                Layout::url_output_rect(),
                "Converted Result",
                &out_val,
            );

            let is_hex = matches!(state.url_mode, UrlHexMode::HexEncode | UrlHexMode::HexDecode);
            if is_hex || state.url_query_params.is_empty() {
                tree.panel(
                    ID_OUTPUT_SECONDARY,
                    Layout::url_inspector_rect(),
                    "Hex + ASCII Inspector",
                    &compact_preview(&state.hex_dump),
                );
            } else {
                let pairs: Vec<String> = state
                    .url_query_params
                    .iter()
                    .take(4)
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect();
                tree.panel(
                    ID_OUTPUT_SECONDARY,
                    Layout::url_inspector_rect(),
                    "Parsed Query Params",
                    &pairs.join("; "),
                );
            }
        }
        Tool::Hash => {
            tree.textbox(
                ID_PRIMARY_INPUT,
                Layout::hash_input_rect(),
                "Message to Hash",
                &state.hash_input.text,
                prim_focused,
            );
            tree.textbox(
                ID_SECONDARY_INPUT,
                Layout::hash_verify_input_rect(),
                "Verify Expected Digest",
                &state.hash_verify.text,
                sec_focused,
            );
            let verify_status = if state.hash_verify.text.trim().is_empty() {
                String::from("Live Ready")
            } else if let Some(algo) = state.hashes.match_expected(&state.hash_verify.text) {
                format!("MATCH {algo}")
            } else {
                String::from("NO MATCH")
            };
            tree.label_val(
                ID_DIAGNOSTIC_SUMMARY,
                Layout::hash_verify_badge_rect(),
                "Checksum Verify",
                &verify_status,
            );
            tree.list(
                ID_LIST_HASHES,
                Layout::hash_list_rect(),
                "Hash Digests",
                "6 algorithms",
            );
            let matched_algo = state.hashes.match_expected(&state.hash_verify.text);
            for (i, &(name, _bits, digest)) in state.hashes.rows().iter().enumerate() {
                tree.list_item_in(
                    ID_HASH_ROW_BASE + i as u32,
                    ID_LIST_HASHES,
                    Layout::hash_row_rect(i),
                    name,
                    digest,
                    matched_algo == Some(name),
                );
            }
        }
        Tool::Uuid => {
            let sel_str = state
                .formatted_uuid(state.uuid_selected)
                .unwrap_or_else(|| String::from("(none)"));
            let spot_val = format!("{sel_str} | {}", state.uuid_inspector_summary());
            tree.panel(
                ID_DIAGNOSTIC_SUMMARY,
                Layout::uuid_spotlight_rect(),
                "Selected UUID v4",
                &spot_val,
            );
            let list_val = format!("{} UUID(s)", state.uuids.len());
            tree.scrollarea(
                ID_LIST_UUIDS,
                Layout::uuid_list_rect(),
                "Generated UUIDs",
                &list_val,
            );
            let cnt_val = format!("{}", state.uuids.len());
            tree.slider(
                ID_SLIDER_UUID_COUNT,
                Layout::uuid_count_slider_rect(),
                "UUID Batch Count",
                &cnt_val,
                true,
                false,
            );
            for i in 0..state.uuids.len().min(10) {
                let lbl = format!("UUID #{:02}", i + 1);
                let val = state.formatted_uuid(i).unwrap_or_default();
                tree.list_item_in(
                    ID_UUID_ROW_BASE + i as u32,
                    ID_LIST_UUIDS,
                    Layout::uuid_row_rect(i),
                    &lbl,
                    &val,
                    i == state.uuid_selected,
                );
            }
        }
        Tool::Regex => {
            let pat_r = Layout::regex_pattern_rect();
            let badge_r = Rect::new(pat_r.right - 64, pat_r.top + 6, pat_r.right - 6, pat_r.bottom - 6);
            let pat_in_r = Rect::new(pat_r.left, pat_r.top, pat_r.right - 66, pat_r.bottom);
            tree.textbox(
                ID_PRIMARY_INPUT,
                pat_in_r,
                "Regex Pattern",
                &state.regex_pattern.text,
                prim_focused,
            );
            let badge_val = if let Some(ref err) = state.regex_error {
                format!("ERROR: {err}")
            } else {
                format!("{} hits", state.regex_matches.len())
            };
            tree.label_val(ID_DIAGNOSTIC_SUMMARY, badge_r, "Regex Match Count", &badge_val);
            tree.textbox(
                ID_SECONDARY_INPUT,
                Layout::regex_text_rect(),
                "Regex Test String",
                &state.regex_text.text,
                sec_focused,
            );
            let summary = if let Some(ref err) = state.regex_error {
                format!("Invalid Pattern: {err}")
            } else if state.regex_matches.is_empty() {
                String::from("No matches found")
            } else {
                let preview: Vec<&str> = state
                    .regex_matches
                    .iter()
                    .take(4)
                    .map(|m| m.text.as_str())
                    .collect();
                format!(
                    "{} match(es): {}",
                    state.regex_matches.len(),
                    preview.join(", ")
                )
            };
            tree.scrollarea(
                ID_OUTPUT_PRIMARY,
                Layout::regex_matches_rect(),
                "Regex Matches",
                &summary,
            );
            if state.regex_error.is_none() {
                let vis = state
                    .regex_matches
                    .len()
                    .saturating_sub(state.regex_out_scroll)
                    .min(REGEX_VISIBLE_MATCH_ROWS);
                for row in 0..vis {
                    let mi = state.regex_out_scroll + row;
                    if let Some(m) = state.regex_matches.get(mi) {
                        let lbl = format!("Match #{} ({}..{})", mi + 1, m.start, m.end);
                        let mut val = m.text.clone();
                        let mut grps = Vec::new();
                        for (gi, g) in m.groups.iter().enumerate() {
                            if let Some(gv) = g {
                                grps.push(format!("${}={gv}", gi + 1));
                            }
                        }
                        if !grps.is_empty() {
                            val.push_str(" [");
                            val.push_str(&grps.join(" "));
                            val.push(']');
                        }
                        tree.list_item_in(
                            ID_REGEX_ROW_BASE + row as u32,
                            ID_OUTPUT_PRIMARY,
                            Layout::regex_match_row_rect(row),
                            &lbl,
                            &val,
                            false,
                        );
                    }
                }
            }
        }
        Tool::Jwt => {
            // Raw signed JWT input is strictly ST_SECRET (`Role::Password`, empty value) so raw tokens never leak!
            tree.password(
                ID_PRIMARY_INPUT,
                Layout::jwt_input_rect(),
                "Encoded JWT Token",
                prim_focused,
            );
            match &state.jwt_decoded {
                Ok(jwt) => {
                    let claims = format!(
                        "ALG:{} TYP:{} SUB:{} ISS:{} EXP:{}",
                        jwt.alg,
                        jwt.typ,
                        jwt.sub.as_deref().unwrap_or("-"),
                        jwt.iss.as_deref().unwrap_or("-"),
                        jwt.exp_human.as_deref().unwrap_or("-")
                    );
                    tree.panel(
                        ID_DIAGNOSTIC_SUMMARY,
                        Layout::jwt_claims_rect(),
                        "JWT Claims Summary",
                        &claims,
                    );
                    tree.panel(
                        ID_OUTPUT_PRIMARY,
                        Layout::jwt_header_rect(),
                        "JWT Header JSON",
                        &compact_preview(&jwt.header_pretty),
                    );
                    tree.scrollarea(
                        ID_OUTPUT_SECONDARY,
                        Layout::jwt_payload_rect(),
                        "JWT Payload JSON",
                        &compact_preview(&jwt.payload_pretty),
                    );
                }
                Err(err) => {
                    tree.panel(
                        ID_DIAGNOSTIC_SUMMARY,
                        Layout::jwt_claims_rect(),
                        "JWT Validation",
                        &format!("INVALID JWT: {err}"),
                    );
                    tree.panel(
                        ID_OUTPUT_PRIMARY,
                        Layout::jwt_header_rect(),
                        "JWT Header JSON",
                        "Invalid token",
                    );
                    tree.scrollarea(
                        ID_OUTPUT_SECONDARY,
                        Layout::jwt_payload_rect(),
                        "JWT Payload JSON",
                        err,
                    );
                }
            }
        }
        Tool::Time => {
            tree.textbox(
                ID_PRIMARY_INPUT,
                Layout::time_input_rect(),
                "Timestamp Input",
                &state.time_input.text,
                prim_focused,
            );
            let cur_epoch_str = state
                .time_report
                .as_ref()
                .map(|r| format!("{}s", r.unix_secs))
                .unwrap_or_else(|_| String::from("invalid"));
            tree.slider(
                ID_SLIDER_TIME_OFFSET,
                Layout::time_offset_slider_rect(),
                "Timestamp Offset",
                &cur_epoch_str,
                true,
                false,
            );
            match &state.time_report {
                Ok(rep) => {
                    tree.label_val(
                        ID_DIAGNOSTIC_SUMMARY,
                        Layout::time_detected_rect(),
                        "Detected Format",
                        rep.detected_kind,
                    );
                    tree.list(
                        ID_LIST_TIME_CARDS,
                        Layout::time_list_rect(),
                        "Timestamp Formats",
                        "8 formats",
                    );
                    for i in 0..8 {
                        if let Some((label, val)) = state.time_card_value(i) {
                            tree.list_item_in(
                                ID_TIME_CARD_BASE + i as u32,
                                ID_LIST_TIME_CARDS,
                                Layout::time_card_rect(i),
                                label,
                                &val,
                                false,
                            );
                        }
                    }
                }
                Err(err) => {
                    tree.label_val(
                        ID_DIAGNOSTIC_SUMMARY,
                        Layout::time_detected_rect(),
                        "Detected Format",
                        "Invalid Input",
                    );
                    tree.panel(
                        ID_OUTPUT_PRIMARY,
                        Rect::new(184, 172, 807, 260),
                        "Timestamp Parse Error",
                        err,
                    );
                }
            }
        }
    }

    // 5. Status bar (130..=131) — always visible
    let sb_top = WIN_H as i32 - STATUSBAR_H;
    let sb_bot = WIN_H as i32 - 1;
    tree.label_val(
        ID_STATUS_BAR,
        Rect::new(1, sb_top, 520, sb_bot),
        "Status",
        safe_status,
    );
    tree.label_val(
        ID_CURSOR_INFO,
        Rect::new(520, sb_top, WIN_W as i32 - 1, sb_bot),
        "Cursor Info",
        &state.status_right_info(),
    );

    tree
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"')
            || (b[0] == b'\'' && b[b.len() - 1] == b'\'')
        {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_tool_name(raw: &str) -> Option<Tool> {
    let s = raw.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return Tool::from_index(idx);
    }
    if verb_eq(s, "json") {
        Some(Tool::Json)
    } else if verb_eq(s, "base64") || verb_eq(s, "b64") {
        Some(Tool::Base64)
    } else if verb_eq(s, "url") || verb_eq(s, "hex") || verb_eq(s, "urlhex") || verb_eq(s, "url_hex")
    {
        Some(Tool::UrlHex)
    } else if verb_eq(s, "hash") || verb_eq(s, "crc") || verb_eq(s, "sha256") {
        Some(Tool::Hash)
    } else if verb_eq(s, "uuid") || verb_eq(s, "uuid4") {
        Some(Tool::Uuid)
    } else if verb_eq(s, "regex") || verb_eq(s, "re") {
        Some(Tool::Regex)
    } else if verb_eq(s, "jwt") || verb_eq(s, "token") {
        Some(Tool::Jwt)
    } else if verb_eq(s, "time") || verb_eq(s, "timestamp") || verb_eq(s, "epoch") {
        Some(Tool::Time)
    } else {
        None
    }
}

fn parse_bool_opt(raw: &str) -> Option<bool> {
    let s = raw.trim();
    if verb_eq(s, "on") || s == "1" || verb_eq(s, "true") {
        Some(true)
    } else if verb_eq(s, "off") || s == "0" || verb_eq(s, "false") {
        Some(false)
    } else {
        None
    }
}

fn handle_json_indent_adjust(state: &mut DevKitState, raw: &str) -> SemanticOutcome {
    let cur = match state.json_mode {
        JsonMode::Minify => 0,
        JsonMode::Pretty2 => 2,
        JsonMode::Pretty4 => 4,
    };
    let s = raw.trim();
    if verb_eq(s, "minify") {
        state.perform_action(ToolbarAction::JsonMinify, None, None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "pretty2") {
        state.perform_action(ToolbarAction::JsonPretty2, None, None);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "pretty4") {
        state.perform_action(ToolbarAction::JsonPretty4, None, None);
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(s, cur, 2, 0, 4) else {
        return SemanticOutcome::Unsupported;
    };
    if next <= 0 {
        state.perform_action(ToolbarAction::JsonMinify, None, None);
    } else if next <= 2 {
        state.perform_action(ToolbarAction::JsonPretty2, None, None);
    } else {
        state.perform_action(ToolbarAction::JsonPretty4, None, None);
    }
    SemanticOutcome::Ok
}

fn handle_uuid_count_adjust(
    state: &mut DevKitState,
    raw: &str,
    env: &SemanticEnv<'_>,
) -> SemanticOutcome {
    let cur = state.uuids.len().clamp(1, 10) as i32;
    let Some(next) = parse_adjust_delta(raw, cur, 1, 1, 10) else {
        return SemanticOutcome::Unsupported;
    };
    if let Some(extra) = env.extra_entropy {
        state.rng.mix_entropy(extra);
    }
    state.generate_uuids(next as usize);
    SemanticOutcome::Ok
}

fn handle_time_offset_adjust(state: &mut DevKitState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = state
        .time_report
        .as_ref()
        .map(|r| r.unix_secs)
        .unwrap_or(state.time_ref_epoch);
    let next = if verb_eq(s, "inc") || verb_eq(s, "hour") || verb_eq(s, "+1h") {
        cur.saturating_add(3600)
    } else if verb_eq(s, "dec") || verb_eq(s, "-1h") {
        cur.saturating_sub(3600)
    } else if verb_eq(s, "day") || verb_eq(s, "+1d") {
        cur.saturating_add(86_400)
    } else if verb_eq(s, "-1d") {
        cur.saturating_sub(86_400)
    } else if verb_eq(s, "min") {
        0
    } else if verb_eq(s, "max") {
        2_147_483_647
    } else if let Some(rest) = s.strip_prefix('+') {
        let Ok(delta) = rest.parse::<i64>() else {
            return SemanticOutcome::Unsupported;
        };
        cur.saturating_add(delta)
    } else if let Some(rest) = s.strip_prefix('-') {
        let Ok(delta) = rest.parse::<i64>() else {
            return SemanticOutcome::Unsupported;
        };
        cur.saturating_sub(delta)
    } else if let Some(rest) = s.strip_prefix('=') {
        let Ok(val) = rest.trim().parse::<i64>() else {
            return SemanticOutcome::Unsupported;
        };
        val
    } else if let Ok(val) = s.parse::<i64>() {
        val
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.time_input.set_text(&format!("{next}"));
    state.recompute_time();
    state.dirty_persist = true;
    state.set_status(format!("Adjusted timestamp to {next}"), false);
    SemanticOutcome::Ok
}

fn handle_scroll_output_arg(state: &mut DevKitState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        state.scroll_output(-2);
    } else if verb_eq(s, "down") {
        state.scroll_output(2);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_output(-6);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_output(6);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.set_output_scroll(0);
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.set_output_scroll(usize::MAX / 2);
    } else if let Some(v) = parse_adjust_delta(s, 0, 2, -100, 100) {
        state.scroll_output(v);
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `DevKitState`, strictly redacting
/// any JWT/secret tokens from both `sem_log` and `status_msg`.
pub fn execute_command(
    state: &mut DevKitState,
    raw: &str,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let sensitive = is_sensitive_action(state.tool, NID_APP_CTL, raw);
    let outcome = execute_command_inner(state, verb, args, env, effects);
    if outcome == SemanticOutcome::Ok {
        if sensitive {
            state.sem_log.log_secret(
                state.clock_ms,
                LogActor::Agent,
                NID_APP_CTL,
                verb,
                "JWT/Secret",
            );
        } else {
            state.sem_log.log_cmd(
                state.clock_ms,
                LogActor::Agent,
                0,
                verb,
                state.tool.nav_title(),
                if args.is_empty() { "ok" } else { args },
            );
        }
    }
    outcome
}

fn execute_command_inner(
    state: &mut DevKitState,
    verb: &str,
    args: &str,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    if verb_eq(verb, "tool") {
        let Some(tool) = parse_tool_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.switch_tool(tool);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= 3 {
            return SemanticOutcome::Unsupported;
        }
        if state.tool == Tool::Uuid {
            if let Some(extra) = env.extra_entropy {
                state.rng.mix_entropy(extra);
            }
        }
        state.apply_preset(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "input") {
        if state.tool == Tool::Uuid {
            return SemanticOutcome::Unsupported;
        }
        let val = unquote(args);
        state.focus = FocusField::PrimaryInput;
        if let Some(tb) = state.active_textbox_mut() {
            tb.set_text(val);
            state.recompute_active();
            state.dirty_persist = true;
            if state.tool == Tool::Jwt || looks_like_jwt_or_secret(val) {
                state.set_status(format!("Updated sensitive input ({} B)", val.len()), false);
            } else {
                state.set_status(
                    format!("Updated {} input ({} B)", state.tool.nav_title(), val.len()),
                    false,
                );
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "input2") {
        if !matches!(state.tool, Tool::Hash | Tool::Regex) {
            return SemanticOutcome::Unsupported;
        }
        let val = unquote(args);
        state.focus = FocusField::SecondaryInput;
        if let Some(tb) = state.active_textbox_mut() {
            tb.set_text(val);
            state.recompute_active();
            state.dirty_persist = true;
            state.set_status(format!("Updated secondary input ({} B)", val.len()), false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "json.mode") {
        state.switch_tool(Tool::Json);
        return handle_json_indent_adjust(state, args);
    }

    if verb_eq(verb, "json.sort") {
        state.switch_tool(Tool::Json);
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.perform_action(ToolbarAction::JsonSortKeys, None, None);
            return SemanticOutcome::Ok;
        }
        let Some(v) = parse_bool_opt(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.json_sort_keys = v;
        state.recompute_json();
        state.dirty_persist = true;
        state.set_status(
            if v {
                "JSON key sorting enabled"
            } else {
                "JSON key sorting disabled"
            },
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "b64.mode") {
        state.switch_tool(Tool::Base64);
        let a = args.trim();
        if verb_eq(a, "encode") || verb_eq(a, "enc") {
            state.perform_action(ToolbarAction::B64Encode, None, None);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "decode") || verb_eq(a, "dec") {
            state.perform_action(ToolbarAction::B64Decode, None, None);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "b64.urlsafe") {
        state.switch_tool(Tool::Base64);
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.perform_action(ToolbarAction::B64ToggleUrlSafe, None, None);
            return SemanticOutcome::Ok;
        }
        let Some(v) = parse_bool_opt(a) else {
            return SemanticOutcome::Unsupported;
        };
        state.b64_url_safe = v;
        state.recompute_b64();
        state.dirty_persist = true;
        state.set_status(
            if v {
                "Base64 URL-safe alphabet (-_, no padding)"
            } else {
                "Base64 Standard alphabet (+/, padded)"
            },
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "url.mode") {
        state.switch_tool(Tool::UrlHex);
        let a = args.trim();
        let action = if verb_eq(a, "url_enc") || verb_eq(a, "urlencode") {
            ToolbarAction::UrlEnc
        } else if verb_eq(a, "url_dec") || verb_eq(a, "urldecode") {
            ToolbarAction::UrlDec
        } else if verb_eq(a, "hex_enc") || verb_eq(a, "hexencode") {
            ToolbarAction::HexEnc
        } else if verb_eq(a, "hex_dec") || verb_eq(a, "hexdecode") {
            ToolbarAction::HexDec
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.perform_action(action, None, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hash.case") {
        state.switch_tool(Tool::Hash);
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.perform_action(ToolbarAction::HashToggleCase, None, None);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "upper") || verb_eq(a, "uppercase") {
            state.hash_uppercase = true;
        } else if verb_eq(a, "lower") || verb_eq(a, "lowercase") {
            state.hash_uppercase = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.recompute_hash();
        state.dirty_persist = true;
        state.set_status(
            if state.hash_uppercase {
                "Hash output: UPPERCASE"
            } else {
                "Hash output: lowercase"
            },
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hash.verify") {
        state.switch_tool(Tool::Hash);
        let val = unquote(args);
        state.hash_verify.set_text(val);
        state.recompute_hash();
        let res = state
            .hashes
            .match_expected(val)
            .map(|a| format!("Checksum MATCH: {a}"))
            .unwrap_or_else(|| String::from("Checksum verify updated"));
        state.set_status(res, false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "hash.copy") {
        state.switch_tool(Tool::Hash);
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "sha256") || verb_eq(a, "sha-256") {
            effects.copy_text = state.perform_action(ToolbarAction::HashCopySha256, None, None);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "all") {
            effects.copy_text = state.perform_action(ToolbarAction::HashCopyAll, None, None);
            return SemanticOutcome::Ok;
        }
        let idx = if verb_eq(a, "sha1") || verb_eq(a, "sha-1") {
            1
        } else if verb_eq(a, "crc32") || verb_eq(a, "crc-32") {
            2
        } else if verb_eq(a, "fnv64") || verb_eq(a, "fnv1a64") {
            3
        } else if verb_eq(a, "fnv32") || verb_eq(a, "fnv1a32") {
            4
        } else if verb_eq(a, "adler32") || verb_eq(a, "adler-32") {
            5
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Some(&(name, _, digest)) = state.hashes.rows().get(idx) {
            effects.copy_text = Some(String::from(digest));
            state.set_status(format!("Copied {name} digest to clipboard"), false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "uuid.gen") {
        state.switch_tool(Tool::Uuid);
        if let Some(extra) = env.extra_entropy {
            state.rng.mix_entropy(extra);
        }
        let a = args.trim();
        if a.is_empty() {
            state.generate_uuids(5);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "add") || a == "+1" {
            state.add_one_uuid();
            return SemanticOutcome::Ok;
        }
        let Ok(n) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if n == 0 || n > 10 {
            return SemanticOutcome::Unsupported;
        }
        state.generate_uuids(n);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "uuid.select") {
        state.switch_tool(Tool::Uuid);
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= state.uuids.len().min(10) {
            return SemanticOutcome::Unsupported;
        }
        state.uuid_selected = idx;
        if let Some(u) = state.formatted_uuid(idx) {
            state.set_status(format!("Selected UUID #{:02}: {u}", idx + 1), false);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "uuid.format") {
        state.switch_tool(Tool::Uuid);
        let mut applied = false;
        if let Some(v) = parse_kv_arg(args, "hyphens").and_then(parse_bool_opt) {
            state.uuid_hyphens = v;
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "upper").and_then(parse_bool_opt) {
            state.uuid_uppercase = v;
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "braces").and_then(parse_bool_opt) {
            state.uuid_braces = v;
            applied = true;
        }
        if !applied {
            return SemanticOutcome::Unsupported;
        }
        state.dirty_persist = true;
        state.set_status("Updated UUID format options", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "regex.pattern") {
        state.switch_tool(Tool::Regex);
        let pat = unquote(args);
        state.regex_pattern.set_text(pat);
        state.recompute_regex();
        state.dirty_persist = true;
        state.set_status(
            format!("Regex pattern updated ({} hit(s))", state.regex_matches.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "regex.text") {
        state.switch_tool(Tool::Regex);
        let txt = unquote(args);
        state.regex_text.set_text(txt);
        state.recompute_regex();
        state.dirty_persist = true;
        state.set_status(
            format!("Regex text updated ({} hit(s))", state.regex_matches.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "regex.flags") {
        state.switch_tool(Tool::Regex);
        let mut applied = false;
        if let Some(v) = parse_kv_arg(args, "i").and_then(parse_bool_opt) {
            state.regex_flags.ignore_case = v;
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "m").and_then(parse_bool_opt) {
            state.regex_flags.multiline = v;
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "g").and_then(parse_bool_opt) {
            state.regex_flags.global = v;
            applied = true;
        }
        if !applied {
            return SemanticOutcome::Unsupported;
        }
        state.recompute_regex();
        state.dirty_persist = true;
        state.set_status(
            format!("Regex flags updated ({} hit(s))", state.regex_matches.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.decode") || verb_eq(verb, "jwt") {
        state.switch_tool(Tool::Jwt);
        let tok = unquote(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.jwt_input.set_text(tok);
        state.recompute_jwt();
        state.dirty_persist = true;
        // Never echo any raw JWT token characters into status_msg!
        let status = match &state.jwt_decoded {
            Ok(j) => format!("Decoded JWT ({} B, alg={})", tok.len(), j.alg),
            Err(_) => format!("Decoded JWT input ({} B, invalid format)", tok.len()),
        };
        state.set_status(status, state.jwt_decoded.is_err());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "jwt.copy") {
        state.switch_tool(Tool::Jwt);
        let a = args.trim();
        let action = if a.is_empty() || verb_eq(a, "payload") {
            ToolbarAction::JwtCopyPayload
        } else if verb_eq(a, "header") {
            ToolbarAction::JwtCopyHeader
        } else {
            return SemanticOutcome::Unsupported;
        };
        effects.copy_text = state.perform_action(action, None, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "time.set") {
        state.switch_tool(Tool::Time);
        let a = unquote(args);
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(a, "now") {
            state.perform_action(ToolbarAction::TimeNow, None, env.rtc_epoch);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "epoch0") || verb_eq(a, "epoch") {
            state.perform_action(ToolbarAction::TimeEpochZero, None, None);
            return SemanticOutcome::Ok;
        }
        state.time_input.set_text(a);
        state.recompute_time();
        state.dirty_persist = true;
        state.set_status(format!("Updated timestamp input ({} B)", a.len()), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "time.add") {
        state.switch_tool(Tool::Time);
        return handle_time_offset_adjust(state, args);
    }

    if verb_eq(verb, "time.copy") {
        state.switch_tool(Tool::Time);
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "iso") || verb_eq(a, "iso8601") {
            effects.copy_text = state.perform_action(ToolbarAction::TimeCopyIso, None, None);
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "unix") || verb_eq(a, "epoch") {
            effects.copy_text = state.perform_action(ToolbarAction::TimeCopyUnix, None, None);
            return SemanticOutcome::Ok;
        }
        if let Ok(idx) = a.parse::<usize>() {
            if let Some((label, val)) = state.time_card_value(idx) {
                effects.copy_text = Some(val.clone());
                state.set_status(format!("Copied {label}: {val}"), false);
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "swap") {
        state.perform_action(ToolbarAction::SwapIO, None, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "paste") {
        state.perform_action(ToolbarAction::Paste, env.clipboard_text, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy") {
        effects.copy_text = state.perform_action(ToolbarAction::CopyOut, None, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        state.perform_action(ToolbarAction::Clear, None, None);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        return handle_scroll_output_arg(state, args);
    }

    if verb_eq(verb, "save") {
        effects.save_state = true;
        state.set_status("Requested DevKit workspace save", false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            "Cmds: tool preset input json.* b64.* url.* hash.* uuid.* regex.* jwt.* time.* swap copy clear save",
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let summary = format!(
            "DevKit {} | {}",
            state.tool.nav_title(),
            state.status_right_info()
        );
        state.set_status(summary, false);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a direct `OP_SEMANTIC_ACT` covering all 8 `SemanticAction` variants
/// (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    state: &mut DevKitState,
    node_id: u32,
    action: SemanticAction<'_>,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1) with SetValue fallback!
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(state, raw, env, effects)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 1. Sidebar navigation tabs (10..=17)
    if (ID_NAV_BASE..ID_NAV_BASE + Tool::ALL.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_NAV_BASE) as usize;
        let Some(tool) = Tool::from_index(idx) else {
            return SemanticOutcome::NotFound;
        };
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                if state.tool == tool {
                    state.set_status(format!("Already on {}", tool.nav_title()), false);
                } else {
                    state.switch_tool(tool);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 2. Preset buttons (22..=24)
    if (ID_PRESET_BASE..=ID_PRESET_BASE + 2).contains(&node_id) {
        let idx = (node_id - ID_PRESET_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                if state.tool == Tool::Uuid {
                    if let Some(extra) = env.extra_entropy {
                        state.rng.mix_entropy(extra);
                    }
                }
                state.apply_preset(idx);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 3. Semantic v3 sliders (143..=145)
    if node_id == ID_SLIDER_JSON_INDENT {
        if state.tool != Tool::Json {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_json_indent_adjust(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }
    if node_id == ID_SLIDER_UUID_COUNT {
        if state.tool != Tool::Uuid {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_uuid_count_adjust(state, arg, env)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }
    if node_id == ID_SLIDER_TIME_OFFSET {
        if state.tool != Tool::Time {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_time_offset_adjust(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 4. Scrollable output / list containers
    if node_id == ID_LIST_UUIDS {
        if state.tool != Tool::Uuid {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                let max_i = state.uuids.len().min(10).saturating_sub(1);
                if verb_eq(s, "up") || verb_eq(s, "prev") {
                    state.uuid_selected = state.uuid_selected.saturating_sub(1);
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    state.uuid_selected = (state.uuid_selected + 1).min(max_i);
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    state.uuid_selected = 0;
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    state.uuid_selected = max_i;
                } else if let Some(v) =
                    parse_adjust_delta(s, state.uuid_selected as i32, 1, 0, max_i as i32)
                {
                    state.uuid_selected = v.max(0) as usize;
                } else {
                    return SemanticOutcome::Unsupported;
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    if node_id == ID_OUTPUT_PRIMARY
        && matches!(
            state.tool,
            Tool::Json | Tool::Base64 | Tool::UrlHex | Tool::Regex
        )
    {
        return match action {
            SemanticAction::Scroll(arg) => handle_scroll_output_arg(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    if node_id == ID_OUTPUT_SECONDARY && state.tool == Tool::Jwt {
        return match action {
            SemanticAction::Scroll(arg) => handle_scroll_output_arg(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 5. Toolbar buttons & checkboxes (must exist on the currently active tool!)
    for btn in state.toolbar_buttons() {
        let (id, _label, is_checkbox, is_mode) = toolbar_action_meta(btn.action);
        if id == node_id {
            if matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Ok;
            }
            let allowed = if is_checkbox {
                matches!(action, SemanticAction::Toggle | SemanticAction::Invoke)
            } else if is_mode {
                matches!(action, SemanticAction::Invoke | SemanticAction::Select)
            } else {
                matches!(action, SemanticAction::Invoke)
            };
            if !allowed {
                return SemanticOutcome::Unsupported;
            }
            if matches!(btn.action, ToolbarAction::UuidGen1 | ToolbarAction::UuidGen5) {
                if let Some(extra) = env.extra_entropy {
                    state.rng.mix_entropy(extra);
                }
            }
            let copy = state.perform_action(btn.action, env.clipboard_text, env.rtc_epoch);
            if copy.is_some() {
                effects.copy_text = copy;
            }
            return SemanticOutcome::Ok;
        }
    }

    // 6. Primary input field (70)
    if node_id == ID_PRIMARY_INPUT {
        if state.tool == Tool::Uuid {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::SetValue(val) => {
                state.focus = FocusField::PrimaryInput;
                if let Some(tb) = state.active_textbox_mut() {
                    tb.set_text(val);
                    state.recompute_active();
                    state.dirty_persist = true;
                    // Never echo raw JWT token bytes into status bar
                    if state.tool == Tool::Jwt || looks_like_jwt_or_secret(val) {
                        state.set_status(
                            format!("Updated JWT token input ({} B)", val.len()),
                            false,
                        );
                    } else {
                        state.set_status(
                            format!(
                                "Updated {} input ({} B)",
                                state.tool.nav_title(),
                                val.len()
                            ),
                            false,
                        );
                    }
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                let delta = if verb_eq(s, "up") {
                    -2
                } else if verb_eq(s, "down") {
                    2
                } else if verb_eq(s, "page_up") {
                    -6
                } else if verb_eq(s, "page_down") {
                    6
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    -1000
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    1000
                } else if let Some(d) = parse_adjust_delta(s, 0, 2, -100, 100) {
                    d
                } else {
                    return SemanticOutcome::Unsupported;
                };
                match state.tool {
                    Tool::Json => state.json_input.scroll(delta, 7),
                    Tool::Base64 => state.b64_input.scroll(delta, 8),
                    Tool::UrlHex => state.url_input.scroll(delta, 6),
                    Tool::Hash => state.hash_input.scroll(delta, 5),
                    Tool::Jwt => state.jwt_input.scroll(delta, 4),
                    _ => return SemanticOutcome::Unsupported,
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::PrimaryInput;
                state.set_status(format!("Focused {} input", state.tool.nav_title()), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 7. Secondary input field (71) — only on Hash (Verify) and Regex (Test String)
    if node_id == ID_SECONDARY_INPUT {
        if !matches!(state.tool, Tool::Hash | Tool::Regex) {
            return SemanticOutcome::NotFound;
        }
        let field_name = if state.tool == Tool::Hash {
            "Verify Expected Digest"
        } else {
            "Regex Test String"
        };
        return match action {
            SemanticAction::SetValue(val) => {
                state.focus = FocusField::SecondaryInput;
                if let Some(tb) = state.active_textbox_mut() {
                    tb.set_text(val);
                    state.recompute_active();
                    state.dirty_persist = true;
                    state.set_status(format!("Updated {field_name} ({} B)", val.len()), false);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Scroll(arg) if state.tool == Tool::Regex => {
                let s = arg.trim();
                let delta = if verb_eq(s, "up") {
                    -2
                } else if verb_eq(s, "down") {
                    2
                } else if verb_eq(s, "top") || verb_eq(s, "home") {
                    -1000
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
                    1000
                } else if let Some(d) = parse_adjust_delta(s, 0, 2, -100, 100) {
                    d
                } else {
                    return SemanticOutcome::Unsupported;
                };
                state.regex_text.scroll(delta, 7);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::SecondaryInput;
                state.set_status(format!("Focused {field_name}"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 8. Hash rows (80..=85)
    if state.tool == Tool::Hash && (ID_HASH_ROW_BASE..ID_HASH_ROW_BASE + 6).contains(&node_id) {
        let idx = (node_id - ID_HASH_ROW_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let rows = state.hashes.rows();
                if let Some(&(name, _, digest)) = rows.get(idx) {
                    effects.copy_text = Some(String::from(digest));
                    state.set_status(format!("Copied {name} digest to clipboard"), false);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 9. UUID rows (90..=99)
    if state.tool == Tool::Uuid && (ID_UUID_ROW_BASE..ID_UUID_ROW_BASE + 10).contains(&node_id) {
        let idx = (node_id - ID_UUID_ROW_BASE) as usize;
        if idx >= state.uuids.len().min(10) {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.uuid_selected = idx;
                if let Some(u) = state.formatted_uuid(idx) {
                    effects.copy_text = Some(u.clone());
                    state.set_status(format!("Selected & copied UUID {u}"), false);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 10. Time cards (100..=107)
    if state.tool == Tool::Time && (ID_TIME_CARD_BASE..ID_TIME_CARD_BASE + 8).contains(&node_id) {
        let idx = (node_id - ID_TIME_CARD_BASE) as usize;
        let Some((label, val)) = state.time_card_value(idx) else {
            return SemanticOutcome::NotFound;
        };
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                effects.copy_text = Some(val.clone());
                state.set_status(format!("Copied {label}: {val}"), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 11. Regex match rows (110..=116)
    if state.tool == Tool::Regex
        && state.regex_error.is_none()
        && (ID_REGEX_ROW_BASE..ID_REGEX_ROW_BASE + REGEX_VISIBLE_MATCH_ROWS as u32)
            .contains(&node_id)
    {
        let row = (node_id - ID_REGEX_ROW_BASE) as usize;
        let mi = state.regex_out_scroll + row;
        let Some(m) = state.regex_matches.get(mi) else {
            return SemanticOutcome::NotFound;
        };
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let txt = m.text.clone();
                effects.copy_text = Some(txt.clone());
                state.set_status(format!("Copied match #{}: {txt}", mi + 1), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 12. Read-only nodes present in the current tree return Unsupported (not NotFound)
    if build_semantic_tree(state).find(node_id).is_some() {
        return SemanticOutcome::Unsupported;
    }

    SemanticOutcome::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{JsonMode, DEFAULT_REF_EPOCH};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, Role, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED,
    };

    fn new_state() -> DevKitState {
        DevKitState::new([0x42; 32], "TestRNG", Some(DEFAULT_REF_EPOCH))
    }

    #[test]
    fn semantic_tree_valid_v3_across_all_8_tools_and_all_presets() {
        let mut st = new_state();
        for tool in Tool::ALL {
            st.switch_tool(tool);
            let t0 = build_semantic_tree(&st);
            t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            assert_eq!(t0.find(NID_APP_CTL).unwrap().label, "DevKit Control");
            let tab = t0.find(ID_NAV_BASE + tool.index() as u32).unwrap();
            assert_ne!(tab.states & ST_SELECTED, 0);
            assert!(t0.find(ID_STATUS_BAR).is_some());

            // Test every preset (including Bad JSON, Expired JWT, NIL UUID, Empty hash)
            for p in 0..3 {
                st.apply_preset(p);
                let tp = build_semantic_tree(&st);
                tp.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            }
        }
        // Also test Timestamp parse error state & Invalid JWT state
        st.switch_tool(Tool::Time);
        st.time_input.set_text("not-a-timestamp");
        st.recompute_time();
        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);

        st.switch_tool(Tool::Jwt);
        st.jwt_input.set_text("bad.token");
        st.recompute_jwt();
        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn jwt_input_redacts_secret_token_while_exposing_decoded_claims() {
        let mut st = new_state();
        st.switch_tool(Tool::Jwt);
        assert!(!st.jwt_input.text.is_empty());

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let jwt_node = tree.find(ID_PRIMARY_INPUT).unwrap();
        assert_eq!(jwt_node.role, Role::Password);
        assert_ne!(jwt_node.states & ST_SECRET, 0);
        assert!(
            jwt_node.value.is_empty(),
            "Raw JWT token must never leak in semantic value"
        );

        // Decoded header/payload/claims are readable without screenshots
        let claims = tree.find(ID_DIAGNOSTIC_SUMMARY).unwrap();
        assert!(claims.value.contains("ALG:HS256"));
        assert!(claims.value.contains("SUB:usr_dev_01"));
        let payload = tree.find(ID_OUTPUT_SECONDARY).unwrap();
        assert!(payload.value.contains("FreeModOS Dev"));
    }

    #[test]
    fn semantic_act_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = new_state();
        let env = SemanticEnv {
            clipboard_text: Some(r#"{"b":2,"a":1}"#),
            rtc_epoch: Some(DEFAULT_REF_EPOCH + 120),
            extra_entropy: Some([0x99; 32]),
        };
        let mut fx = SemanticEffects::default();

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::NotFound
        );
        // Toolbar button belonging to another tool -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_UUID_GEN5, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::NotFound
        );
        // Unsupported action on read-only status node -> Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, ID_STATUS_BAR, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Unsupported
        );

        // SetValue on JSON Input -> Ok + live re-evaluation
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_PRIMARY_INPUT,
                SemanticAction::SetValue(r#"{"z":9,"a":1}"#),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.json_input.text, r#"{"z":9,"a":1}"#);
        let fp1 = build_semantic_tree(&st).fingerprint();

        // Toggle Sort JSON Keys checkbox -> Ok + sorted output readable in semantic tree
        assert_eq!(
            handle_semantic_act(&mut st, ID_CHK_JSON_SORT, SemanticAction::Toggle, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.json_sort_keys);
        let tree_sorted = build_semantic_tree(&st);
        assert_ne!(tree_sorted.fingerprint(), fp1);
        assert_ne!(tree_sorted.find(ID_CHK_JSON_SORT).unwrap().states & ST_CHECKED, 0);

        // Invoke Minify -> Ok
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_JSON_MINIFY, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.json_mode, JsonMode::Minify);
        assert_eq!(st.json_output, r#"{"a":1,"z":9}"#);
        let out_node = build_semantic_tree(&st).find(ID_OUTPUT_PRIMARY).unwrap().clone();
        assert_eq!(out_node.value, r#"{"a":1,"z":9}"#);

        // Select Hash & CRC tab -> Ok
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_NAV_BASE + Tool::Hash.index() as u32,
                SemanticAction::Select,
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tool, Tool::Hash);

        // SetValue on Hash message -> live NIST SHA-256 visible in Hash Row 0
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_PRIMARY_INPUT,
                SemanticAction::SetValue("abc"),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        let hash_tree = build_semantic_tree(&st);
        let sha_node = hash_tree.find(ID_HASH_ROW_BASE).unwrap();
        assert_eq!(sha_node.parent_id, ID_LIST_HASHES);
        assert_eq!(
            sha_node.value,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // Focus + SetValue on Secondary Verify Digest -> MATCH SHA-256!
        assert_eq!(
            handle_semantic_act(&mut st, ID_SECONDARY_INPUT, SemanticAction::Focus, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_ne!(
            build_semantic_tree(&st).find(ID_SECONDARY_INPUT).unwrap().states & ST_FOCUSED,
            0
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_SECONDARY_INPUT,
                SemanticAction::SetValue(
                    "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
                ),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            build_semantic_tree(&st).find(ID_DIAGNOSTIC_SUMMARY).unwrap().value,
            "MATCH SHA-256"
        );

        // Invoke Hash Row 0 -> copies SHA-256
        fx.copy_text = None;
        assert_eq!(
            handle_semantic_act(&mut st, ID_HASH_ROW_BASE, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            fx.copy_text.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );

        // Switch to UUID tool, Select row #2, Toggle Uppercase
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_NAV_BASE + Tool::Uuid.index() as u32,
                SemanticAction::Invoke,
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_UUID_ROW_BASE + 2, SemanticAction::Select, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.uuid_selected, 2);
        assert_eq!(
            handle_semantic_act(&mut st, ID_CHK_UUID_UPPER, SemanticAction::Toggle, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.uuid_uppercase);

        // Switch to Timestamp tool, Invoke Epoch 0 & Time card copy
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_NAV_BASE + Tool::Time.index() as u32,
                SemanticAction::Invoke,
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_TIME_EPOCH0, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Ok
        );
        fx.copy_text = None;
        assert_eq!(
            handle_semantic_act(&mut st, ID_TIME_CARD_BASE, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx.copy_text.as_deref(), Some("1970-01-01T00:00:00Z"));

        // Switch to Regex Lab, Invoke match row 0 copy
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_NAV_BASE + Tool::Regex.index() as u32,
                SemanticAction::Invoke,
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        fx.copy_text = None;
        assert_eq!(
            handle_semantic_act(&mut st, ID_REGEX_ROW_BASE, SemanticAction::Invoke, &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx.copy_text.as_deref(), Some("v0.1.0-rc1"));
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_setvalue_fallback_and_jwt_log_redaction() {
        let mut st = new_state();
        let env = SemanticEnv {
            clipboard_text: Some("{\"k\":1}"),
            rtc_epoch: Some(1_798_161_900),
            extra_entropy: Some([0x77; 32]),
        };
        let mut fx = SemanticEffects::default();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("json.mode pretty4"),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.json_mode, JsonMode::Pretty4);

        // Adjust on JSON indent slider + Scroll on JSON output
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_SLIDER_JSON_INDENT,
                SemanticAction::Adjust("dec"),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.json_mode, JsonMode::Pretty2);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_OUTPUT_PRIMARY,
                SemanticAction::Scroll("down"),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );

        // Exercise all 8 tools via NID_APP_CTL commands
        for cmd in [
            "json.sort on",
            "tool base64",
            "b64.mode encode",
            "b64.urlsafe on",
            "input \"hello devkit\"",
            "swap",
            "tool url",
            "url.mode hex_enc",
            "input \"ABC\"",
            "tool hash",
            "input \"abc\"",
            "hash.case upper",
            "hash.verify BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
            "hash.copy sha256",
            "tool uuid",
            "uuid.gen 6",
            "uuid.select 3",
            "uuid.format hyphens=off upper=on braces=on",
            "tool regex",
            "regex.pattern \"([a-z]+)=([0-9]+)\"",
            "regex.text \"a=1 b=22 c=333\"",
            "regex.flags i=on m=on g=on",
            "tool time",
            "time.set epoch0",
            "time.add hour",
            "time.copy iso",
            "scroll top",
            "paste",
            "copy",
            "clear",
            "save",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd), &env, &mut fx),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        assert!(fx.save_state);

        // Adjust on UUID batch count slider & Scroll on UUID list
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tool uuid"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_SLIDER_UUID_COUNT, SemanticAction::Adjust("=8"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.uuids.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut st, ID_LIST_UUIDS, SemanticAction::Scroll("down"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.uuid_selected, 1);

        // Adjust on Timestamp offset slider
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("time.set 0"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_SLIDER_TIME_OFFSET, SemanticAction::Adjust("inc"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.time_report.as_ref().unwrap().unix_secs, 3600);

        // CRITICAL: JWT decode command via dispatch_action_logged MUST redact raw JWT in logs & tree!
        let secret_sig = "SECRET_JWT_SIG_DO_NOT_LEAK_999";
        let raw_jwt = format!("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJib2IifQ.{secret_sig}");
        let jwt_cmd = format!("jwt.decode {raw_jwt}");
        let dispatch_tree = build_semantic_tree_for_dispatch(&st, NID_APP_CTL, &jwt_cmd);
        let mut log_tmp = core::mem::replace(&mut st.sem_log, SemanticLogger::new("devkit"));
        let res = dispatch_action_logged(
            NID_APP_CTL,
            55,
            Some(SemanticAction::SetValue(&jwt_cmd)),
            &mut log_tmp,
            2000,
            Some(&dispatch_tree),
            |nid, act| handle_semantic_act(&mut st, nid, act, &env, &mut fx),
        );
        assert_eq!(res, SemanticOutcome::Ok);
        let inner = core::mem::replace(&mut st.sem_log, log_tmp);
        merge_semantic_log(&mut st.sem_log, &inner, 55);

        assert!(!st.status_msg.contains(secret_sig));
        assert!(!st.status_msg.contains("eyJhbGci"));
        for e in st.sem_log.entries() {
            assert!(
                !e.detail.contains(secret_sig) && !e.detail.contains("eyJhbGci"),
                "JWT leaked into sem_log entry: {:?}",
                e
            );
            assert!(
                !e.target.contains(secret_sig) && !e.target.contains("eyJhbGci"),
                "JWT leaked into sem_log target: {:?}",
                e
            );
        }
        let post_tree = build_semantic_tree(&st);
        post_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        for n in post_tree.nodes() {
            assert!(!n.value.contains(secret_sig) && !n.value.contains("eyJhbGci"));
        }

        // Verify bounded & redacted logger contract
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn interactive_labels_unique_and_jwt_set_value_never_leaks_secret() {
        let mut st = new_state();
        for tool in Tool::ALL {
            st.switch_tool(tool);
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            let mut seen_labels: Vec<String> = Vec::new();
            for n in tree.nodes() {
                assert!(n.label.len() <= app_semantic::LABEL_MAX);
                assert!(n.value.len() <= app_semantic::VALUE_MAX);
                if (n.states & app_semantic::ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen_labels.contains(&n.label),
                        "Duplicate interactive label '{}' in tool {:?}",
                        n.label,
                        tool
                    );
                    seen_labels.push(n.label.clone());
                }
            }
        }

        // Setting JWT via SemanticAction::SetValue must never leak token in tree or status bar
        st.switch_tool(Tool::Jwt);
        let secret_sig = "SUPER_SECRET_SIG_TOKEN_987654321";
        let fake_jwt = format!("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJib2IifQ.{secret_sig}");
        let env = SemanticEnv::default();
        let mut fx = SemanticEffects::default();
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_PRIMARY_INPUT,
                SemanticAction::SetValue(&fake_jwt),
                &env,
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        for n in tree.nodes() {
            assert!(
                !n.value.contains(secret_sig),
                "Secret JWT signature leaked in node {}",
                n.id
            );
            assert!(
                !n.label.contains(secret_sig),
                "Secret JWT signature leaked in label {}",
                n.id
            );
        }

        // Clear and Paste work even when focus was cleared via Esc
        st.switch_tool(Tool::Base64);
        st.focus = FocusField::None;
        let env_clip = SemanticEnv {
            clipboard_text: Some("hello"),
            rtc_epoch: None,
            extra_entropy: None,
        };
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_CLEAR, SemanticAction::Invoke, &env_clip, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.b64_input.text.is_empty());
        st.focus = FocusField::None;
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_PASTE, SemanticAction::Invoke, &env_clip, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.b64_input.text, "hello");
        assert_eq!(st.b64_output, "aGVsbG8=");

        // Ctrl+F helper targets secondary verify input on Hash and pattern on Regex
        st.switch_tool(Tool::Hash);
        assert!(st.focus_search_or_primary());
        assert_eq!(st.focus, FocusField::SecondaryInput);
        st.switch_tool(Tool::Regex);
        st.focus = FocusField::SecondaryInput;
        assert!(st.focus_search_or_primary());
        assert_eq!(st.focus, FocusField::PrimaryInput);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let st = new_state();
        let generated = schema_json(&st);
        assert!(
            generated.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeds 8 KiB: {} bytes",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"devkit\""));
        for spec in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", spec.verb);
            assert!(
                generated.contains(&needle),
                "schema_json missing verb {}",
                spec.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "devkit/semantic.schema.json must match semantic::schema_json(&default_state)"
        );
    }
}
