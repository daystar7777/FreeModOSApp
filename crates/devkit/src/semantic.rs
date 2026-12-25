//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for DevKit Toolbox.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::engine::{
    DevKitState, FocusField, Layout, Tool, ToolbarAction, UrlHexMode, REGEX_VISIBLE_MATCH_ROWS,
    STATUSBAR_H, WIN_H, WIN_W,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs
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

/// Returns true if handling `node_id` on `tool` benefits from fresh kernel entropy.
pub fn needs_entropy(tool: Tool, node_id: u32) -> bool {
    node_id == ID_BTN_UUID_GEN1
        || node_id == ID_BTN_UUID_GEN5
        || (tool == Tool::Uuid && (ID_PRESET_BASE..=ID_PRESET_BASE + 2).contains(&node_id))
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

/// Build the full window-local OS-native semantic tree for the current DevKit state.
pub fn build_semantic_tree(state: &DevKitState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Sidebar navigation tabs (10..=17)
    for tool in Tool::ALL {
        let id = ID_NAV_BASE + tool.index() as u32;
        tree.tab(id, Layout::nav_rect(tool), tool.nav_title(), state.tool == tool, false);
    }

    // 2. Header title, subtitle, and 3 preset buttons (20..=24)
    tree.heading(ID_HEADER_TITLE, Rect::new(184, 36, 560, 56), state.tool.header_title());
    tree.label(ID_HEADER_SUB, Rect::new(184, 57, 560, 74), state.tool.header_sub());
    for (idx, preset) in state.tool.presets().iter().enumerate() {
        let lbl = format!("Preset: {preset}");
        tree.button(ID_PRESET_BASE + idx as u32, Layout::preset_rect(idx), &lbl, true, false);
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

    // 4. Active tool's inputs, interactive items, diagnostics, and readable outputs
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
            tree.label_val(ID_DIAGNOSTIC_SUMMARY, Layout::json_stats_rect(), "JSON Validation", &diag);
            let out_val = if let Some(ref err) = state.json_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.json_output)
            };
            tree.panel(ID_OUTPUT_PRIMARY, Layout::json_output_rect(), "Formatted JSON Output", &out_val);
        }
        Tool::Base64 => {
            let in_lbl = if state.b64_encode_mode { "Plain Text Input" } else { "Base64 Input" };
            tree.textbox(ID_PRIMARY_INPUT, Layout::b64_input_rect(), in_lbl, &state.b64_input.text, prim_focused);
            let diag = if let Some(ref err) = state.b64_error {
                format!("DECODE ERR: {err}")
            } else {
                let mode = if state.b64_encode_mode { "ENCODED" } else { "DECODED" };
                let alpha = if state.b64_url_safe { "URL-Safe" } else { "Standard" };
                format!("{mode} ({alpha}) | {}B -> {}B", state.b64_input.text.len(), state.b64_output.len())
            };
            tree.label_val(ID_DIAGNOSTIC_SUMMARY, Layout::b64_stats_rect(), "Base64 Status", &diag);
            let out_val = if let Some(ref err) = state.b64_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.b64_output)
            };
            tree.panel(ID_OUTPUT_PRIMARY, Layout::b64_output_rect(), "Base64 Output", &out_val);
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
            tree.label_val(ID_DIAGNOSTIC_SUMMARY, Layout::url_stats_rect(), "Codec Status", &diag);
            let out_val = if let Some(ref err) = state.url_error {
                format!("Error: {err}")
            } else {
                compact_preview(&state.url_output)
            };
            tree.panel(ID_OUTPUT_PRIMARY, Layout::url_output_rect(), "Converted Result", &out_val);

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
            let matched_algo = state.hashes.match_expected(&state.hash_verify.text);
            for (i, &(name, _bits, digest)) in state.hashes.rows().iter().enumerate() {
                tree.list_item(
                    ID_HASH_ROW_BASE + i as u32,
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
            tree.panel(ID_DIAGNOSTIC_SUMMARY, Layout::uuid_spotlight_rect(), "Selected UUID v4", &spot_val);
            for i in 0..state.uuids.len().min(10) {
                let lbl = format!("UUID #{:02}", i + 1);
                let val = state.formatted_uuid(i).unwrap_or_default();
                tree.list_item(
                    ID_UUID_ROW_BASE + i as u32,
                    Layout::uuid_row_rect(i),
                    &lbl,
                    &val,
                    i == state.uuid_selected,
                );
            }
        }
        Tool::Regex => {
            let pat_r = Layout::regex_pattern_rect();
            // Keep badge rect strictly inside pattern bar without exceeding window bounds
            let badge_r = Rect::new(pat_r.right - 64, pat_r.top + 6, pat_r.right - 6, pat_r.bottom - 6);
            let pat_in_r = Rect::new(pat_r.left, pat_r.top, pat_r.right - 66, pat_r.bottom);
            tree.textbox(ID_PRIMARY_INPUT, pat_in_r, "Regex Pattern", &state.regex_pattern.text, prim_focused);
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
                format!("{} match(es): {}", state.regex_matches.len(), preview.join(", "))
            };
            tree.panel(ID_OUTPUT_PRIMARY, Layout::regex_matches_rect(), "Regex Matches", &summary);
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
                        tree.list_item(
                            ID_REGEX_ROW_BASE + row as u32,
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
            // Treat raw signed JWT input as sensitive/secret (ST_SECRET, empty value) so raw bearer tokens never leak!
            tree.password(ID_PRIMARY_INPUT, Layout::jwt_input_rect(), "Encoded JWT Token", prim_focused);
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
                    tree.panel(ID_DIAGNOSTIC_SUMMARY, Layout::jwt_claims_rect(), "JWT Claims Summary", &claims);
                    tree.panel(
                        ID_OUTPUT_PRIMARY,
                        Layout::jwt_header_rect(),
                        "JWT Header JSON",
                        &compact_preview(&jwt.header_pretty),
                    );
                    tree.panel(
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
                    tree.panel(ID_OUTPUT_PRIMARY, Layout::jwt_header_rect(), "JWT Header JSON", "Invalid token");
                    tree.panel(ID_OUTPUT_SECONDARY, Layout::jwt_payload_rect(), "JWT Payload JSON", err);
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
            match &state.time_report {
                Ok(rep) => {
                    tree.label_val(
                        ID_DIAGNOSTIC_SUMMARY,
                        Layout::time_detected_rect(),
                        "Detected Format",
                        rep.detected_kind,
                    );
                    for i in 0..8 {
                        if let Some((label, val)) = state.time_card_value(i) {
                            tree.list_item(
                                ID_TIME_CARD_BASE + i as u32,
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
    tree.label_val(ID_STATUS_BAR, Rect::new(1, sb_top, 520, sb_bot), "Status", &state.status_msg);
    tree.label_val(
        ID_CURSOR_INFO,
        Rect::new(520, sb_top, WIN_W as i32 - 1, sb_bot),
        "Cursor Info",
        &state.status_right_info(),
    );

    tree
}

/// Dispatch a direct `OP_SEMANTIC_ACT` (`invoke`, `set_value`, `toggle`, `select`, `focus`).
pub fn handle_semantic_act(
    state: &mut DevKitState,
    node_id: u32,
    action: SemanticAction<'_>,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 3. Toolbar buttons & checkboxes (must exist on the currently active tool!)
    for btn in state.toolbar_buttons() {
        let (id, _label, is_checkbox, is_mode) = toolbar_action_meta(btn.action);
        if id == node_id {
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

    // 4. Primary input field (70)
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
                    if state.tool == Tool::Jwt {
                        state.set_status(format!("Updated JWT token input ({} B)", val.len()), false);
                    } else {
                        state.set_status(
                            format!("Updated {} input ({} B)", state.tool.nav_title(), val.len()),
                            false,
                        );
                    }
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::PrimaryInput;
                state.set_status(format!("Focused {} input", state.tool.nav_title()), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 5. Secondary input field (71) — only on Hash (Verify) and Regex (Test String)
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
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::SecondaryInput;
                state.set_status(format!("Focused {field_name}"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 6. Hash rows (80..=85)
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 7. UUID rows (90..=99)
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 8. Time cards (100..=107)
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 9. Regex match rows (110..=116)
    if state.tool == Tool::Regex
        && state.regex_error.is_none()
        && (ID_REGEX_ROW_BASE..ID_REGEX_ROW_BASE + REGEX_VISIBLE_MATCH_ROWS as u32).contains(&node_id)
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 10. Read-only nodes present in the current tree return Unsupported (not NotFound)
    if build_semantic_tree(state).find(node_id).is_some() {
        return SemanticOutcome::Unsupported;
    }

    SemanticOutcome::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{JsonMode, DEFAULT_REF_EPOCH};
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED};

    fn new_state() -> DevKitState {
        DevKitState::new([0x42; 32], "TestRNG", Some(DEFAULT_REF_EPOCH))
    }

    #[test]
    fn semantic_tree_valid_across_all_8_tools_and_all_presets() {
        let mut st = new_state();
        for tool in Tool::ALL {
            st.switch_tool(tool);
            let t0 = build_semantic_tree(&st);
            t0.assert_valid(WIN_W as i32, WIN_H as i32);
            // Active tab must be marked ST_SELECTED
            let tab = t0.find(ID_NAV_BASE + tool.index() as u32).unwrap();
            assert_ne!(tab.states & ST_SELECTED, 0);
            // Status bar always exposed
            assert!(t0.find(ID_STATUS_BAR).is_some());

            // Test every preset (including Bad JSON, Expired JWT, NIL UUID, Empty hash)
            for p in 0..3 {
                st.apply_preset(p);
                let tp = build_semantic_tree(&st);
                tp.assert_valid(WIN_W as i32, WIN_H as i32);
            }
        }
        // Also test Timestamp parse error state & Invalid JWT state
        st.switch_tool(Tool::Time);
        st.time_input.set_text("not-a-timestamp");
        st.recompute_time();
        build_semantic_tree(&st).assert_valid(WIN_W as i32, WIN_H as i32);

        st.switch_tool(Tool::Jwt);
        st.jwt_input.set_text("bad.token");
        st.recompute_jwt();
        build_semantic_tree(&st).assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn jwt_input_redacts_secret_token_while_exposing_decoded_claims() {
        let mut st = new_state();
        st.switch_tool(Tool::Jwt);
        assert!(!st.jwt_input.text.is_empty());

        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        let jwt_node = tree.find(ID_PRIMARY_INPUT).unwrap();
        assert_eq!(jwt_node.role, Role::Password);
        assert_ne!(jwt_node.states & ST_SECRET, 0);
        assert!(jwt_node.value.is_empty(), "Raw JWT token must never leak in semantic value");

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
            handle_semantic_act(&mut st, ID_PRIMARY_INPUT, SemanticAction::SetValue("abc"), &env, &mut fx),
            SemanticOutcome::Ok
        );
        let hash_tree = build_semantic_tree(&st);
        let sha_node = hash_tree.find(ID_HASH_ROW_BASE).unwrap();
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
                SemanticAction::SetValue("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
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
    fn interactive_labels_unique_and_jwt_set_value_never_leaks_secret() {
        let mut st = new_state();
        for tool in Tool::ALL {
            st.switch_tool(tool);
            let tree = build_semantic_tree(&st);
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
            handle_semantic_act(&mut st, ID_PRIMARY_INPUT, SemanticAction::SetValue(&fake_jwt), &env, &mut fx),
            SemanticOutcome::Ok
        );
        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        for n in tree.nodes() {
            assert!(!n.value.contains(secret_sig), "Secret JWT signature leaked in node {}", n.id);
            assert!(!n.label.contains(secret_sig), "Secret JWT signature leaked in label {}", n.id);
        }

        // Clear and Paste work even when focus was cleared via Esc
        st.switch_tool(Tool::Base64);
        st.focus = FocusField::None;
        let env_clip = SemanticEnv { clipboard_text: Some("hello"), rtc_epoch: None, extra_entropy: None };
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
}
