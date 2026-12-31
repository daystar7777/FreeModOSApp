//! Cross-target OS-Native Semantic UI v2 (Semantic Control v3 + Bounded Semantic Log v1)
//! helper for all FreeModOS Track B apps.
//!
//! Compiles on BOTH host (`cargo test` with `std`) and bare-metal FreeModOS
//! (`x86_64-unknown-none` `no_std + alloc`, `#![deny(clippy::float_arithmetic)]`),
//! allowing every app to:
//! 1. Build a deterministic, bounded hierarchical semantic tree with `CAP_*` capability
//!    bits and a reserved `NID_APP_CTL` (`id=1`) Command/Action Controller.
//! 2. Unit-test semantic v3 invariants on host (unique IDs, parent links, in-bounds rects,
//!    non-empty interactive labels + capability bits, secret/password redaction, command
//!    parsing, compact JSON command schema, and bounded/redacted semantic logging).
//! 3. Atomically publish the tree via `uitk::semantic::SemanticBatch::push_child`
//!    (`SEM_SRC_UITK`, FNV-1a 0-IPC dedup), handle direct zero-coordinate
//!    `UiEvent::SemanticAct` (`invoke`, `set_value`, `toggle`, `select`, `focus`,
//!    `scroll`, `adjust`, `command`), and flush bounded/redacted semantic logs to
//!    `compsrv` via `OP_SEMANTIC_LOG_EMIT`.
#![cfg_attr(target_os = "none", no_std)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;
use gui_core::Rect;

pub const MAX_NODES: usize = 120;
pub const LABEL_MAX: usize = 64;
pub const VALUE_MAX: usize = 96;

/// Well-known reserved node ID for every app's root Command/Action Controller (`Role::Command`).
/// Mirrors `winproto::SEM_NODE_APP_CONTROL`.
pub const NID_APP_CTL: u32 = 1;

/// Maximum byte size of `format_schema_json` output (8 KiB).
pub const SCHEMA_JSON_MAX: usize = 8192;

/// Mirror of `winproto::SEM_ROLE_*` (usable in host tests without `no_std` winproto deps).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Button = 2,
    Textbox = 3,
    Password = 4,
    Label = 5,
    ListItem = 6,
    MenuItem = 7,
    Tab = 8,
    Checkbox = 9,
    Dialog = 10,
    Link = 11,
    Heading = 12,
    Document = 13,
    Panel = 14,
    List = 15,
    Slider = 16,
    Canvas = 17,
    Command = 18,
    ScrollArea = 19,
}

impl Role {
    pub const fn as_str(self) -> &'static str {
        match self {
            Role::Button => "button",
            Role::Textbox => "textbox",
            Role::Password => "password",
            Role::Label => "label",
            Role::ListItem => "list_item",
            Role::MenuItem => "menu_item",
            Role::Tab => "tab",
            Role::Checkbox => "checkbox",
            Role::Dialog => "dialog",
            Role::Link => "link",
            Role::Heading => "heading",
            Role::Document => "document",
            Role::Panel => "panel",
            Role::List => "list",
            Role::Slider => "slider",
            Role::Canvas => "canvas",
            Role::Command => "command",
            Role::ScrollArea => "scrollarea",
        }
    }
}

pub const ST_VISIBLE: u16 = 1 << 0;
pub const ST_ENABLED: u16 = 1 << 1;
pub const ST_FOCUSED: u16 = 1 << 2;
pub const ST_SELECTED: u16 = 1 << 3;
pub const ST_CHECKED: u16 = 1 << 4;
pub const ST_SECRET: u16 = 1 << 5;
pub const ST_INTERACTIVE: u16 = 1 << 6;

/// Semantic v3 capability bits & busy state (mirroring `winproto::SEM_CAP_*` / `SEM_STATE_BUSY`).
pub const CAP_INVOKE: u16 = 1 << 8;
pub const CAP_SET_VALUE: u16 = 1 << 9;
pub const CAP_TOGGLE: u16 = 1 << 10;
pub const CAP_SELECT: u16 = 1 << 11;
pub const CAP_SCROLL: u16 = 1 << 12;
pub const CAP_ADJUST: u16 = 1 << 13;
pub const CAP_COMMAND: u16 = 1 << 14;
pub const ST_BUSY: u16 = 1 << 15;

/// Bitmask of all Semantic v3 action capability bits.
pub const CAP_MASK: u16 = CAP_INVOKE
    | CAP_SET_VALUE
    | CAP_TOGGLE
    | CAP_SELECT
    | CAP_SCROLL
    | CAP_ADJUST
    | CAP_COMMAND;

/// Clean semantic action dispatched by `OP_SEMANTIC_ACT` (`fmos-bus ui-act` / `sandbox_gui_act`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticAction<'a> {
    Invoke,
    SetValue(&'a str),
    Toggle,
    Select,
    Focus,
    Scroll(&'a str),
    Adjust(&'a str),
    Command(&'a str),
}

/// Outcome returned by an app's `handle_semantic_act` implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticOutcome {
    /// Action succeeded and mutated/focused app state.
    Ok,
    /// Node exists but does not support the requested action.
    Unsupported,
    /// Node ID is not currently present/active in the window.
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticNode {
    pub id: u32,
    pub parent_id: u32,
    pub role: Role,
    pub states: u16,
    pub rect: Rect,
    pub label: String,
    pub value: String,
}

/// Truncate UTF-8 cleanly to at most `max_bytes` bytes while stripping control characters.
pub fn sanitize_utf8(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => continue,
            c => c,
        };
        let len = mapped.len_utf8();
        if out.len() + len > max_bytes {
            break;
        }
        out.push(mapped);
    }
    out
}

/// Host + target semantic tree builder for a single FreeModOS `uitk` window.
#[derive(Debug, Clone, Default)]
pub struct SemanticTree {
    nodes: Vec<SemanticNode>,
}

impl SemanticTree {
    pub fn new() -> Self {
        Self { nodes: Vec::new() }
    }

    pub fn nodes(&self) -> &[SemanticNode] {
        &self.nodes
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_child(
        &mut self,
        id: u32,
        parent_id: u32,
        role: Role,
        mut states: u16,
        rect: Rect,
        label: &str,
        value: &str,
    ) {
        if id == 0 || self.nodes.len() >= MAX_NODES || rect.width() <= 0 || rect.height() <= 0 {
            return;
        }
        let is_secret = role == Role::Password || (states & ST_SECRET) != 0;
        if is_secret {
            states |= ST_SECRET;
        }
        let clean_label = sanitize_utf8(label, LABEL_MAX);
        let clean_value = if is_secret {
            String::new()
        } else {
            sanitize_utf8(value, VALUE_MAX)
        };
        self.nodes.push(SemanticNode {
            id,
            parent_id,
            role,
            states,
            rect,
            label: clean_label,
            value: clean_value,
        });
    }

    pub fn push(
        &mut self,
        id: u32,
        role: Role,
        states: u16,
        rect: Rect,
        label: &str,
        value: &str,
    ) {
        self.push_child(id, 0, role, states, rect, label, value);
    }

    /// Reserved root Command/Action Controller (`NID_APP_CTL = 1`, `Role::Command`).
    pub fn app_control(&mut self, rect: Rect, app_name: &str, summary: &str) {
        self.push(
            NID_APP_CTL,
            Role::Command,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SET_VALUE,
            rect,
            app_name,
            summary,
        );
    }

    pub fn button(&mut self, id: u32, rect: Rect, label: &str, enabled: bool, selected: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
        if enabled {
            st |= ST_ENABLED;
        }
        if selected {
            st |= ST_SELECTED;
        }
        self.push(id, Role::Button, st, rect, label, "");
    }

    pub fn tab(&mut self, id: u32, rect: Rect, label: &str, selected: bool, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT;
        if selected {
            st |= ST_SELECTED;
        }
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Tab, st, rect, label, "");
    }

    pub fn textbox(&mut self, id: u32, rect: Rect, label: &str, value: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE;
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Textbox, st, rect, label, value);
    }

    pub fn password(&mut self, id: u32, rect: Rect, label: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET | CAP_SET_VALUE;
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Password, st, rect, label, "");
    }

    pub fn checkbox(&mut self, id: u32, rect: Rect, label: &str, checked: bool, enabled: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_TOGGLE;
        if enabled {
            st |= ST_ENABLED;
        }
        if checked {
            st |= ST_CHECKED;
        }
        self.push(id, Role::Checkbox, st, rect, label, "");
    }

    pub fn list_item(&mut self, id: u32, rect: Rect, label: &str, value: &str, selected: bool) {
        self.list_item_in(id, 0, rect, label, value, selected);
    }

    pub fn list_item_in(
        &mut self,
        id: u32,
        parent_id: u32,
        rect: Rect,
        label: &str,
        value: &str,
        selected: bool,
    ) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
        if selected {
            st |= ST_SELECTED;
        }
        self.push_child(id, parent_id, Role::ListItem, st, rect, label, value);
    }

    pub fn menu_item(&mut self, id: u32, rect: Rect, label: &str, enabled: bool, selected: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
        if enabled {
            st |= ST_ENABLED;
        }
        if selected {
            st |= ST_SELECTED;
        }
        self.push(id, Role::MenuItem, st, rect, label, "");
    }

    pub fn heading(&mut self, id: u32, rect: Rect, text: &str) {
        self.push(id, Role::Heading, ST_VISIBLE, rect, text, "");
    }

    pub fn label(&mut self, id: u32, rect: Rect, text: &str) {
        self.push(id, Role::Label, ST_VISIBLE, rect, text, "");
    }

    pub fn label_val(&mut self, id: u32, rect: Rect, label: &str, value: &str) {
        self.push(id, Role::Label, ST_VISIBLE, rect, label, value);
    }

    pub fn panel(&mut self, id: u32, rect: Rect, label: &str, value: &str) {
        self.push(id, Role::Panel, ST_VISIBLE, rect, label, value);
    }

    pub fn list(&mut self, id: u32, rect: Rect, label: &str, value: &str) {
        self.push(id, Role::List, ST_VISIBLE | ST_ENABLED, rect, label, value);
    }

    pub fn document(&mut self, id: u32, rect: Rect, label: &str, value: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Document, st, rect, label, value);
    }

    pub fn link(&mut self, id: u32, rect: Rect, label: &str, enabled: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
        if enabled {
            st |= ST_ENABLED;
        }
        self.push(id, Role::Link, st, rect, label, "");
    }

    pub fn slider(
        &mut self,
        id: u32,
        rect: Rect,
        label: &str,
        value: &str,
        enabled: bool,
        focused: bool,
    ) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE;
        if enabled {
            st |= ST_ENABLED;
        }
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Slider, st, rect, label, value);
    }

    pub fn canvas(&mut self, id: u32, rect: Rect, label: &str, value: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL;
        if focused {
            st |= ST_FOCUSED;
        }
        self.push(id, Role::Canvas, st, rect, label, value);
    }

    pub fn command(&mut self, id: u32, rect: Rect, label: &str, value: &str) {
        self.push(
            id,
            Role::Command,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SET_VALUE,
            rect,
            label,
            value,
        );
    }

    pub fn scrollarea(&mut self, id: u32, rect: Rect, label: &str, value: &str) {
        self.push(
            id,
            Role::ScrollArea,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL,
            rect,
            label,
            value,
        );
    }

    pub fn find(&self, id: u32) -> Option<&SemanticNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Deterministic FNV-1a fingerprint (host & target) for change detection and tests.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        mix(&mut h, &(self.nodes.len() as u32).to_le_bytes());
        for n in &self.nodes {
            mix(&mut h, &n.id.to_le_bytes());
            mix(&mut h, &n.parent_id.to_le_bytes());
            mix(&mut h, &[n.role as u8]);
            mix(&mut h, &n.states.to_le_bytes());
            mix(&mut h, &n.rect.left.to_le_bytes());
            mix(&mut h, &n.rect.top.to_le_bytes());
            mix(&mut h, &n.rect.right.to_le_bytes());
            mix(&mut h, &n.rect.bottom.to_le_bytes());
            mix(&mut h, n.label.as_bytes());
            mix(&mut h, &[0xFF]);
            mix(&mut h, n.value.as_bytes());
        }
        if h == 0 { 1 } else { h }
    }

    /// Validate all structural, usability, and security invariants in host unit tests.
    pub fn assert_valid(&self, win_w: i32, win_h: i32) {
        assert!(!self.nodes.is_empty(), "semantic tree must not be empty");
        assert!(self.nodes.len() <= MAX_NODES, "semantic tree exceeds MAX_NODES");
        let mut seen_ids: Vec<u32> = Vec::with_capacity(self.nodes.len());
        let mut interactive_count = 0usize;
        for n in &self.nodes {
            assert!(n.id != 0, "semantic node id must be non-zero");
            assert!(!seen_ids.contains(&n.id), "duplicate semantic node id {}", n.id);
            seen_ids.push(n.id);
            assert!(
                n.rect.width() > 0 && n.rect.height() > 0,
                "node {} ('{}') has empty rect {:?}",
                n.id, n.label, n.rect
            );
            assert!(
                n.rect.left >= 0 && n.rect.top >= 0 && n.rect.right <= win_w && n.rect.bottom <= win_h,
                "node {} ('{}') rect {:?} outside window {}x{}",
                n.id, n.label, n.rect, win_w, win_h
            );
            if (n.states & ST_INTERACTIVE) != 0 {
                interactive_count += 1;
                assert!(
                    !n.label.trim().is_empty(),
                    "interactive node {} ({:?}) must have a descriptive non-empty label",
                    n.id, n.role
                );
            }
            if n.role == Role::Password || (n.states & ST_SECRET) != 0 {
                assert!(
                    n.value.is_empty(),
                    "secret/password node {} must never publish a value",
                    n.id
                );
            }
        }
        assert!(interactive_count >= 1, "semantic tree must expose at least 1 interactive control");
    }

    /// Semantic Control v3 strict validator:
    /// - Runs `assert_valid(win_w, win_h)`
    /// - Asserts `NID_APP_CTL` (`id=1`) exists with `Role::Command` and `CAP_COMMAND`
    /// - Asserts every `ST_INTERACTIVE` node advertises at least one `CAP_*` bit
    /// - Asserts every non-zero `parent_id` references an existing node without cycles
    pub fn assert_valid_v3(&self, win_w: i32, win_h: i32) {
        self.assert_valid(win_w, win_h);
        let ctl = self
            .find(NID_APP_CTL)
            .expect("semantic tree v3 must expose NID_APP_CTL (id=1) app_control node");
        assert_eq!(
            ctl.role,
            Role::Command,
            "NID_APP_CTL node must have Role::Command"
        );
        assert_ne!(
            ctl.states & CAP_COMMAND,
            0,
            "NID_APP_CTL node must advertise CAP_COMMAND"
        );
        for n in &self.nodes {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert_ne!(
                    n.states & CAP_MASK,
                    0,
                    "interactive node {} ('{}', {:?}) must advertise at least one CAP_* bit",
                    n.id, n.label, n.role
                );
            }
            if n.parent_id != 0 {
                assert_ne!(
                    n.parent_id, n.id,
                    "node {} ('{}') must not be its own parent",
                    n.id, n.label
                );
                assert!(
                    self.find(n.parent_id).is_some(),
                    "node {} ('{}') references missing parent_id {}",
                    n.id, n.label, n.parent_id
                );
                // Detect parent cycles.
                let mut cur = n.parent_id;
                for _ in 0..self.nodes.len() {
                    if cur == 0 {
                        break;
                    }
                    assert_ne!(
                        cur, n.id,
                        "node {} ('{}') participates in a parent_id cycle",
                        n.id, n.label
                    );
                    cur = match self.find(cur) {
                        Some(p) => p.parent_id,
                        None => break,
                    };
                }
            }
        }
    }

    /// Publish this semantic tree atomically to `compsrv` via `uitk::semantic::SemanticBatch`.
    #[cfg(target_os = "none")]
    pub fn commit_if_changed(
        &self,
        client: &mut uitk::GuiClient,
        win: &uitk::ShmWindow,
        last_hash: &mut u64,
    ) -> bool {
        let mut batch = uitk::semantic::SemanticBatch::for_window(win);
        for n in &self.nodes {
            batch.push_child(
                n.id,
                n.parent_id,
                n.role as u8,
                n.states,
                n.rect,
                &n.label,
                &n.value,
            );
        }
        batch.commit_if_changed(client, last_hash)
    }
}

// ---------------------------------------------------------------------------
// Command & Argument Parsing (no_std + alloc, zero float)
// ---------------------------------------------------------------------------

/// Split `"verb args..."` cleanly into `(verb, trimmed_args)`.
pub fn parse_command_line(raw: &str) -> (&str, &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ("", "");
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => (&trimmed[..idx], trimmed[idx..].trim_start()),
        None => (trimmed, ""),
    }
}

/// Case-insensitive ASCII verb comparison helper for `parse_command_line`.
#[inline]
pub fn verb_eq(verb: &str, expected: &str) -> bool {
    verb.eq_ignore_ascii_case(expected)
}

/// Parse a `key=value` or `key="value with spaces"` (or single-quoted) argument from `args`.
/// Key matching is exact token name (ASCII case-insensitive) and never matches suffixes of other keys.
pub fn parse_kv_arg<'a>(args: &'a str, key: &str) -> Option<&'a str> {
    if key.is_empty() {
        return None;
    }
    let bytes = args.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        // Skip quoted positional tokens so an embedded `key=val` inside quotes isn't misparsed.
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < len && bytes[i] != q {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            continue;
        }
        let k_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            let k = &args[k_start..i];
            i += 1; // skip '='
            let val = if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let v_start = i;
                while i < len && bytes[i] != q {
                    i += 1;
                }
                let v = &args[v_start..i];
                if i < len {
                    i += 1;
                }
                v
            } else {
                let v_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                &args[v_start..i]
            };
            if k.eq_ignore_ascii_case(key) {
                return Some(val);
            }
        }
    }
    None
}

/// Parse an adjustment argument (`"+N"`, `"-N"`, `"=N"`, `"N"`, `"inc"`, `"dec"`, `"min"`, `"max"`)
/// relative to `current` with step `step`, clamped to `[min, max]`.
pub fn parse_adjust_delta(arg: &str, current: i32, step: i32, min: i32, max: i32) -> Option<i32> {
    let s = arg.trim();
    if s.is_empty() {
        return None;
    }
    let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
    let clamp64 = |v: i64| -> i32 { v.clamp(lo as i64, hi as i64) as i32 };

    if s.eq_ignore_ascii_case("inc") {
        return Some(clamp64(current as i64 + step as i64));
    }
    if s.eq_ignore_ascii_case("dec") {
        return Some(clamp64(current as i64 - step as i64));
    }
    if s.eq_ignore_ascii_case("min") {
        return Some(lo);
    }
    if s.eq_ignore_ascii_case("max") {
        return Some(hi);
    }

    if let Some(rest) = s.strip_prefix('+') {
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let delta = rest.parse::<u32>().ok()? as i64;
        return Some(clamp64(current as i64 + delta));
    }
    if let Some(rest) = s.strip_prefix('-') {
        if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let delta = rest.parse::<u32>().ok()? as i64;
        return Some(clamp64(current as i64 - delta));
    }
    if let Some(rest) = s.strip_prefix('=') {
        let v = rest.trim().parse::<i32>().ok()?;
        return Some(v.clamp(lo, hi));
    }
    let v = s.parse::<i32>().ok()?;
    Some(v.clamp(lo, hi))
}

// ---------------------------------------------------------------------------
// Declarative Command Schema (`CommandSpec` + `format_schema_json`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub verb: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
}

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn format_control_json(n: &SemanticNode) -> String {
    let mut item = String::with_capacity(96);
    let _ = write!(item, "{{\"id\":{},\"role\":", n.id);
    push_json_str(&mut item, n.role.as_str());
    item.push_str(",\"label\":");
    push_json_str(&mut item, &n.label);
    item.push_str(",\"caps\":[");
    const CAP_NAMES: &[(u16, &str)] = &[
        (CAP_INVOKE, "invoke"),
        (CAP_SET_VALUE, "set_value"),
        (CAP_TOGGLE, "toggle"),
        (CAP_SELECT, "select"),
        (CAP_SCROLL, "scroll"),
        (CAP_ADJUST, "adjust"),
        (CAP_COMMAND, "command"),
    ];
    let mut first = true;
    for &(bit, name) in CAP_NAMES {
        if (n.states & bit) != 0 {
            if !first {
                item.push(',');
            }
            first = false;
            push_json_str(&mut item, name);
        }
    }
    item.push_str("]}");
    item
}

/// Output compact valid JSON (`<= 8 KiB`) listing `app_id`, `version`, `commands`,
/// and `controls` summary (`id`, `role`, `label`, `caps`).
pub fn format_schema_json(
    app_id: &str,
    version: &str,
    commands: &[CommandSpec],
    tree: &SemanticTree,
) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("{\"app_id\":");
    push_json_str(&mut out, &sanitize_utf8(app_id, LABEL_MAX));
    out.push_str(",\"version\":");
    push_json_str(&mut out, &sanitize_utf8(version, LABEL_MAX));
    out.push_str(",\"commands\":[");

    // Closing suffix after commands is `],"controls":[]}` = 16 bytes; reserve extra room for controls.
    let controls_reserve = if tree.is_empty() { 16 } else { 256 };
    let mut first_cmd = true;
    let mut cmd_buf = String::with_capacity(128);
    for c in commands {
        cmd_buf.clear();
        cmd_buf.push_str("{\"verb\":");
        push_json_str(&mut cmd_buf, c.verb);
        cmd_buf.push_str(",\"args\":");
        push_json_str(&mut cmd_buf, c.args);
        cmd_buf.push_str(",\"summary\":");
        push_json_str(&mut cmd_buf, c.summary);
        cmd_buf.push('}');

        let sep = if first_cmd { 0 } else { 1 };
        if out.len() + sep + cmd_buf.len() + controls_reserve > SCHEMA_JSON_MAX {
            break;
        }
        if !first_cmd {
            out.push(',');
        }
        first_cmd = false;
        out.push_str(&cmd_buf);
    }

    out.push_str("],\"controls\":[");

    // Pre-format all controls so we keep exact tree order when everything fits,
    // and prioritize interactive controls when truncating to <= 8 KiB.
    let formatted: Vec<(bool, String)> = tree
        .nodes()
        .iter()
        .map(|n| {
            let interactive = (n.states & (ST_INTERACTIVE | CAP_MASK)) != 0;
            (interactive, format_control_json(n))
        })
        .collect();

    let total_controls_bytes: usize = formatted
        .iter()
        .enumerate()
        .map(|(i, (_, s))| s.len() + usize::from(i > 0))
        .sum();

    let mut first_ctl = true;
    if out.len() + total_controls_bytes + 2 <= SCHEMA_JSON_MAX {
        for (_, s) in &formatted {
            if !first_ctl {
                out.push(',');
            }
            first_ctl = false;
            out.push_str(s);
        }
    } else {
        // Fit interactive controls first, then any remaining non-interactive nodes.
        for pass_interactive in [true, false] {
            for (interactive, s) in &formatted {
                if *interactive != pass_interactive {
                    continue;
                }
                let sep = if first_ctl { 0 } else { 1 };
                if out.len() + sep + s.len() + 2 > SCHEMA_JSON_MAX {
                    break;
                }
                if !first_ctl {
                    out.push(',');
                }
                first_ctl = false;
                out.push_str(s);
            }
        }
    }

    out.push_str("]}");
    out
}

// ---------------------------------------------------------------------------
// Bounded Semantic Log v1 (OS-Fused + Host-Testable + Zero Secret Leaks)
// ---------------------------------------------------------------------------

/// Mirror of `winproto::SEM_LOG_KIND_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LogKind {
    UiAct = 1,
    State = 2,
    FileIo = 3,
    NetSrv = 4,
    Cmd = 5,
    Error = 6,
    Lifecycle = 7,
}

/// Mirror of `winproto::SEM_LOG_LVL_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum LogLevel {
    Debug = 0,
    Info = 1,
    Action = 2,
    Warn = 3,
    Error = 4,
}

/// Mirror of `winproto::SEM_LOG_ACTOR_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LogActor {
    Unknown = 0,
    Human = 1,
    Agent = 2,
    App = 3,
    Os = 4,
    Cli = 5,
    Net = 6,
}

pub const LOG_LOCAL_CAP: usize = 64;
pub const LOG_COALESCE_WINDOW_MS: u64 = 500;
pub const LOG_APP_MAX: usize = 16;
pub const LOG_VERB_MAX: usize = 24;
pub const LOG_TARGET_MAX: usize = 32;
pub const LOG_DETAIL_MAX: usize = 104;

const REDACTED_MARKER: &str = "[REDACTED]";

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    if n.len() > h.len() {
        return false;
    }
    for i in 0..=(h.len() - n.len()) {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
    }
    false
}

/// Detect common secret/credential patterns (case-insensitive) in log strings.
pub fn contains_secret_pattern(s: &str) -> bool {
    const PATTERNS: &[&str] = &[
        "bearer ",
        "sk-",
        "ghp_",
        "github_pat_",
        "-----begin",
        "password=",
        "passwd=",
        "api_key=",
        "apikey=",
        "secret=",
        "token=",
        "authorization:",
    ];
    if s.is_empty() {
        return false;
    }
    let normalized = sanitize_utf8(s, s.len());
    PATTERNS.iter().any(|pat| contains_ascii_ci(&normalized, pat))
}

/// Strip control chars, check secret patterns (or `force_sensitive`), return `"[REDACTED]"` if
/// sensitive, otherwise truncate UTF-8 cleanly to `LOG_DETAIL_MAX`.
pub fn redact_detail(detail: &str, force_sensitive: bool) -> String {
    if force_sensitive || contains_secret_pattern(detail) {
        return String::from(REDACTED_MARKER);
    }
    sanitize_utf8(detail, LOG_DETAIL_MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticLogEntry {
    pub seq: u64,
    pub ts_ms: u64,
    pub node_id: u32,
    pub act_id: u32,
    pub kind: LogKind,
    pub level: LogLevel,
    pub actor: LogActor,
    pub sensitive: bool,
    pub no_coalesce: bool,
    pub repeat_count: u32,
    pub verb: String,
    pub target: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct SemanticLogger {
    app_id: String,
    entries: Vec<SemanticLogEntry>,
    pending_os_flush: Vec<SemanticLogEntry>,
    seq: u64,
    dropped: u32,
    last_tick_ms: u64,
}

impl SemanticLogger {
    pub fn new(app_id: &str) -> Self {
        Self {
            app_id: sanitize_utf8(app_id, LOG_APP_MAX),
            entries: Vec::new(),
            pending_os_flush: Vec::new(),
            seq: 0,
            dropped: 0,
            last_tick_ms: 0,
        }
    }

    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    pub fn entries(&self) -> &[SemanticLogEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    pub fn last(&self) -> Option<&SemanticLogEntry> {
        self.entries.last()
    }

    #[allow(clippy::too_many_arguments)]
    fn try_coalesce(
        buf: &mut [SemanticLogEntry],
        ts_ms: u64,
        node_id: u32,
        act_id: u32,
        kind: LogKind,
        level: LogLevel,
        actor: LogActor,
        is_sensitive: bool,
        clean_verb: &str,
        clean_target: &str,
        clean_detail: &str,
    ) -> bool {
        if let Some(last) = buf.last_mut() {
            if !last.no_coalesce
                && last.level < LogLevel::Error
                && last.node_id == node_id
                && last.kind == kind
                && last.actor == actor
                && last.verb == clean_verb
                && ts_ms.saturating_sub(last.ts_ms) <= LOG_COALESCE_WINDOW_MS
            {
                last.ts_ms = ts_ms;
                last.act_id = act_id;
                last.level = level;
                last.repeat_count = last.repeat_count.saturating_add(1);
                last.target.clear();
                last.target.push_str(clean_target);
                if last.sensitive || is_sensitive {
                    last.sensitive = true;
                    last.detail.clear();
                    last.detail.push_str(REDACTED_MARKER);
                } else {
                    last.detail.clear();
                    last.detail.push_str(clean_detail);
                }
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record(
        &mut self,
        ts_ms: u64,
        node_id: u32,
        act_id: u32,
        kind: LogKind,
        level: LogLevel,
        actor: LogActor,
        sensitive: bool,
        no_coalesce: bool,
        verb: &str,
        target: &str,
        detail: &str,
    ) {
        self.last_tick_ms = ts_ms;
        let clean_verb = sanitize_utf8(verb, LOG_VERB_MAX);
        let target_has_secret = contains_secret_pattern(target);
        let clean_target = if target_has_secret {
            String::from(REDACTED_MARKER)
        } else {
            sanitize_utf8(target, LOG_TARGET_MAX)
        };
        let is_sensitive = sensitive || target_has_secret || contains_secret_pattern(detail);
        let clean_detail = redact_detail(detail, is_sensitive);
        let can_coalesce = !no_coalesce && level < LogLevel::Error;

        let coalesced_local = can_coalesce
            && Self::try_coalesce(
                &mut self.entries,
                ts_ms,
                node_id,
                act_id,
                kind,
                level,
                actor,
                is_sensitive,
                &clean_verb,
                &clean_target,
                &clean_detail,
            );

        if !coalesced_local {
            self.seq = self.seq.wrapping_add(1);
            if self.entries.len() >= LOG_LOCAL_CAP {
                self.entries.remove(0);
                self.dropped = self.dropped.saturating_add(1);
            }
            self.entries.push(SemanticLogEntry {
                seq: self.seq,
                ts_ms,
                node_id,
                act_id,
                kind,
                level,
                actor,
                sensitive: is_sensitive,
                no_coalesce,
                repeat_count: 1,
                verb: clean_verb.clone(),
                target: clean_target.clone(),
                detail: clean_detail.clone(),
            });
        }

        let coalesced_pending = can_coalesce
            && Self::try_coalesce(
                &mut self.pending_os_flush,
                ts_ms,
                node_id,
                act_id,
                kind,
                level,
                actor,
                is_sensitive,
                &clean_verb,
                &clean_target,
                &clean_detail,
            );

        if !coalesced_pending {
            if self.pending_os_flush.len() >= LOG_LOCAL_CAP {
                self.pending_os_flush.remove(0);
            }
            self.pending_os_flush.push(SemanticLogEntry {
                seq: self.seq,
                ts_ms,
                node_id,
                act_id,
                kind,
                level,
                actor,
                sensitive: is_sensitive,
                no_coalesce,
                repeat_count: 1,
                verb: clean_verb,
                target: clean_target,
                detail: clean_detail,
            });
        }
    }

    pub fn log_human(
        &mut self,
        ts_ms: u64,
        node_id: u32,
        verb: &str,
        target: &str,
        detail: &str,
    ) {
        self.record(
            ts_ms,
            node_id,
            0,
            LogKind::UiAct,
            LogLevel::Action,
            LogActor::Human,
            false,
            false,
            verb,
            target,
            detail,
        );
    }

    pub fn log_agent(
        &mut self,
        ts_ms: u64,
        node_id: u32,
        act_id: u32,
        verb: &str,
        target: &str,
        detail: &str,
    ) {
        self.record(
            ts_ms,
            node_id,
            act_id,
            LogKind::UiAct,
            LogLevel::Action,
            LogActor::Agent,
            false,
            false,
            verb,
            target,
            detail,
        );
    }

    pub fn log_cmd(
        &mut self,
        ts_ms: u64,
        actor: LogActor,
        act_id: u32,
        verb: &str,
        target: &str,
        detail: &str,
    ) {
        self.record(
            ts_ms,
            NID_APP_CTL,
            act_id,
            LogKind::Cmd,
            LogLevel::Action,
            actor,
            false,
            false,
            verb,
            target,
            detail,
        );
    }

    pub fn log_file(
        &mut self,
        ts_ms: u64,
        actor: LogActor,
        verb: &str,
        path: &str,
        detail: &str,
    ) {
        self.record(
            ts_ms,
            0,
            0,
            LogKind::FileIo,
            LogLevel::Info,
            actor,
            false,
            false,
            verb,
            path,
            detail,
        );
    }

    pub fn log_net(&mut self, ts_ms: u64, verb: &str, target: &str, detail: &str) {
        self.record(
            ts_ms,
            0,
            0,
            LogKind::NetSrv,
            LogLevel::Info,
            LogActor::Net,
            false,
            false,
            verb,
            target,
            detail,
        );
    }

    pub fn log_state(&mut self, ts_ms: u64, verb: &str, target: &str, detail: &str) {
        self.record(
            ts_ms,
            0,
            0,
            LogKind::State,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            verb,
            target,
            detail,
        );
    }

    pub fn log_error(
        &mut self,
        ts_ms: u64,
        node_id: u32,
        verb: &str,
        target: &str,
        detail: &str,
    ) {
        self.record(
            ts_ms,
            node_id,
            0,
            LogKind::Error,
            LogLevel::Error,
            LogActor::App,
            false,
            true,
            verb,
            target,
            detail,
        );
    }

    pub fn log_secret(
        &mut self,
        ts_ms: u64,
        actor: LogActor,
        node_id: u32,
        verb: &str,
        target: &str,
    ) {
        self.record(
            ts_ms,
            node_id,
            0,
            LogKind::UiAct,
            LogLevel::Action,
            actor,
            true,
            false,
            verb,
            target,
            "",
        );
    }

    /// Compact summary of the last 1-2 log entries for status bar / `app_control` readouts.
    pub fn summary_text(&self) -> String {
        if self.entries.is_empty() {
            return String::new();
        }
        let start = self.entries.len().saturating_sub(2);
        let mut out = String::new();
        for (idx, e) in self.entries[start..].iter().enumerate() {
            if idx > 0 {
                out.push_str(" | ");
            }
            out.push_str(&e.verb);
            if !e.target.is_empty() {
                out.push(' ');
                out.push_str(&e.target);
            }
            if e.repeat_count > 1 {
                let _ = write!(out, " x{}", e.repeat_count);
            }
            if !e.detail.is_empty() {
                out.push(':');
                out.push_str(&e.detail);
            }
        }
        sanitize_utf8(&out, VALUE_MAX)
    }

    /// Drain pending entries and emit `winproto::SemanticLogEmitReq` to `compsrv`.
    /// Graceful no-op returning `0` when the compositor does not advertise `WELCOME_CAP_SEMANTIC_V3`.
    #[cfg(target_os = "none")]
    pub fn flush_to_os(&mut self, client: &mut uitk::GuiClient, wid: u32) -> usize {
        if !client.supports_semantic_v3() {
            self.pending_os_flush.clear();
            return 0;
        }
        let (app_buf, app_len) = copy_fixed_utf8::<{ winproto::SEM_LOG_APP_MAX }>(&self.app_id);
        let mut sent = 0usize;
        for e in self.pending_os_flush.drain(..) {
            let mut flags = 0u8;
            if e.sensitive {
                flags |= winproto::SEM_LOG_FLAG_SENSITIVE;
            }
            if e.no_coalesce {
                flags |= winproto::SEM_LOG_FLAG_NO_COALESCE;
            }
            let (verb_buf, verb_len) = copy_fixed_utf8::<{ winproto::SEM_LOG_VERB_MAX }>(&e.verb);
            let (target_buf, target_len) =
                copy_fixed_utf8::<{ winproto::SEM_LOG_TARGET_MAX }>(&e.target);
            let detail_owned = if e.repeat_count > 1 && !e.sensitive {
                let mut d = e.detail.clone();
                let suffix = format!(" (x{})", e.repeat_count);
                if d.len() + suffix.len() <= winproto::SEM_LOG_DETAIL_MAX {
                    d.push_str(&suffix);
                }
                d
            } else {
                e.detail
            };
            let (detail_buf, detail_len) =
                copy_fixed_utf8::<{ winproto::SEM_LOG_DETAIL_MAX }>(&detail_owned);
            let req = winproto::SemanticLogEmitReq {
                wid,
                node_id: e.node_id,
                act_id: e.act_id,
                kind: e.kind as u8,
                level: e.level as u8,
                actor: e.actor as u8,
                flags,
                app_len,
                verb_len,
                target_len,
                detail_len,
                app: app_buf,
                verb: verb_buf,
                target: target_buf,
                detail: detail_buf,
            };
            if client.emit_semantic_log(req).is_ok() {
                sent += 1;
            }
        }
        sent
    }
}

#[cfg(target_os = "none")]
fn copy_fixed_utf8<const N: usize>(s: &str) -> ([u8; N], u8) {
    let mut buf = [0u8; N];
    let bytes = s.as_bytes();
    let mut len = bytes.len().min(N);
    while len > 0 && !s.is_char_boundary(len) {
        len -= 1;
    }
    buf[..len].copy_from_slice(&bytes[..len]);
    (buf, len as u8)
}

/// Cross-target semantic action dispatch + automatic logging & secret redaction.
/// Maps `SetValue(arg)` targeting `NID_APP_CTL` into `Command(arg)` for backward
/// compatibility with older OS versions that only send `SEM_ACT_SET_VALUE`.
pub fn dispatch_action_logged<F>(
    node_id: u32,
    act_id: u32,
    action: Option<SemanticAction<'_>>,
    logger: &mut SemanticLogger,
    ts_ms: u64,
    tree: Option<&SemanticTree>,
    mut handler: F,
) -> SemanticOutcome
where
    F: FnMut(u32, SemanticAction<'_>) -> SemanticOutcome,
{
    let normalized = match action {
        Some(SemanticAction::SetValue(arg)) if node_id == NID_APP_CTL => {
            Some(SemanticAction::Command(arg))
        }
        other => other,
    };
    let outcome = match normalized {
        Some(a) => handler(node_id, a),
        None => SemanticOutcome::Unsupported,
    };

    let node = tree.and_then(|t| t.find(node_id));
    let is_secret = node.is_some_and(|n| n.role == Role::Password || (n.states & ST_SECRET) != 0);
    let fallback_target;
    let target: &str = match node {
        Some(n) if !n.label.is_empty() => &n.label,
        _ => {
            fallback_target = format!("#{}", node_id);
            &fallback_target
        }
    };

    let (kind, verb, raw_arg) = match normalized {
        Some(SemanticAction::Invoke) => (LogKind::UiAct, "invoke", ""),
        Some(SemanticAction::SetValue(arg)) => (LogKind::UiAct, "set_value", arg),
        Some(SemanticAction::Toggle) => (LogKind::UiAct, "toggle", ""),
        Some(SemanticAction::Select) => (LogKind::UiAct, "select", ""),
        Some(SemanticAction::Focus) => (LogKind::UiAct, "focus", ""),
        Some(SemanticAction::Scroll(arg)) => (LogKind::UiAct, "scroll", arg),
        Some(SemanticAction::Adjust(arg)) => (LogKind::UiAct, "adjust", arg),
        Some(SemanticAction::Command(arg)) => (LogKind::Cmd, "command", arg),
        None => (LogKind::UiAct, "unknown_act", ""),
    };

    let level = match outcome {
        SemanticOutcome::Ok => LogLevel::Action,
        SemanticOutcome::Unsupported | SemanticOutcome::NotFound => LogLevel::Warn,
    };

    let detail_owned;
    let detail: &str = if is_secret {
        ""
    } else {
        match outcome {
            SemanticOutcome::Ok => {
                if raw_arg.is_empty() {
                    "ok"
                } else {
                    raw_arg
                }
            }
            SemanticOutcome::Unsupported => {
                if raw_arg.is_empty() {
                    "unsupported"
                } else {
                    detail_owned = format!("unsupported: {}", raw_arg);
                    &detail_owned
                }
            }
            SemanticOutcome::NotFound => "not_found",
        }
    };

    logger.record(
        ts_ms,
        node_id,
        act_id,
        kind,
        level,
        LogActor::Agent,
        is_secret,
        false,
        verb,
        target,
        detail,
    );

    outcome
}

/// Host contract verifier: injects 100 rapid repeated events (verifying coalescing keeps
/// `len <= LOG_LOCAL_CAP`), injects 80 distinct events (verifying strict ring cap `<= LOG_LOCAL_CAP`),
/// and injects `"Bearer sk-secret-123"` plus a `sensitive = true` entry (verifying zero
/// plaintext secret ever appears in any entry or flush queue).
pub fn assert_logger_bounded_and_redacted(logger: &mut SemanticLogger) {
    let base_ts = logger
        .last_tick_ms
        .saturating_add(LOG_COALESCE_WINDOW_MS + 100);
    let before_burst = logger.len();

    // 1. Inject 100 rapid repeated events -> must coalesce into 1 entry.
    for i in 0..100u64 {
        logger.record(
            base_ts + i,
            999_001,
            0,
            LogKind::UiAct,
            LogLevel::Action,
            LogActor::Human,
            false,
            false,
            "burst_scroll",
            "viewport",
            "dy=12",
        );
        assert!(
            logger.len() <= LOG_LOCAL_CAP,
            "logger exceeded LOG_LOCAL_CAP during burst: {}",
            logger.len()
        );
        assert!(
            logger.pending_os_flush.len() <= LOG_LOCAL_CAP,
            "pending_os_flush exceeded LOG_LOCAL_CAP during burst: {}",
            logger.pending_os_flush.len()
        );
    }
    let expected_after_burst = (before_burst + 1).min(LOG_LOCAL_CAP);
    assert_eq!(
        logger.len(),
        expected_after_burst,
        "100 rapid repeated events should coalesce into 1 entry"
    );
    assert_eq!(
        logger.last().expect("burst entry missing").repeat_count,
        100,
        "coalesced repeat_count should be 100"
    );

    // 2. Inject 80 distinct events -> must stay strictly <= LOG_LOCAL_CAP.
    let distinct_ts = base_ts + 2000;
    for i in 0..80u32 {
        let verb = format!("step_{}", i);
        logger.record(
            distinct_ts + (i as u64) * 10,
            999_100 + i,
            i + 1,
            LogKind::State,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            &verb,
            "state",
            "ok",
        );
        assert!(
            logger.len() <= LOG_LOCAL_CAP,
            "logger exceeded LOG_LOCAL_CAP during distinct flood: {}",
            logger.len()
        );
        assert!(
            logger.pending_os_flush.len() <= LOG_LOCAL_CAP,
            "pending_os_flush exceeded LOG_LOCAL_CAP during distinct flood: {}",
            logger.pending_os_flush.len()
        );
    }
    assert_eq!(logger.len(), LOG_LOCAL_CAP);
    assert!(logger.dropped() >= (80 - LOG_LOCAL_CAP) as u32);

    // 3. Inject pattern secret ("Bearer sk-secret-123") and explicit sensitive=true secret.
    let sec_ts = distinct_ts + 5000;
    logger.record(
        sec_ts,
        999_200,
        0,
        LogKind::NetSrv,
        LogLevel::Info,
        LogActor::Net,
        false,
        true,
        "auth_hdr",
        "api",
        "Bearer sk-secret-123",
    );
    logger.record(
        sec_ts + 10,
        999_201,
        0,
        LogKind::UiAct,
        LogLevel::Action,
        LogActor::Human,
        true,
        true,
        "set_password",
        "Master Password",
        "my-plain-pass-9876",
    );
    assert!(logger.len() <= LOG_LOCAL_CAP);
    assert!(logger.pending_os_flush.len() <= LOG_LOCAL_CAP);

    for e in logger.entries() {
        assert!(
            !e.detail.contains("sk-secret-123")
                && !e.detail.contains("Bearer ")
                && !e.detail.contains("my-plain-pass-9876")
                && !e.target.contains("sk-secret-123")
                && !e.target.contains("my-plain-pass-9876"),
            "plaintext secret leaked in semantic log entry: {:?}",
            e
        );
    }
    for e in &logger.pending_os_flush {
        assert!(
            !e.detail.contains("sk-secret-123")
                && !e.detail.contains("Bearer ")
                && !e.detail.contains("my-plain-pass-9876"),
            "plaintext secret leaked in pending_os_flush entry: {:?}",
            e
        );
    }
    let last = logger.last().expect("sensitive entry must exist");
    assert_eq!(last.detail, REDACTED_MARKER);
    assert!(last.sensitive);
    let prev = &logger.entries()[logger.len() - 2];
    assert_eq!(prev.detail, REDACTED_MARKER);
    assert!(prev.sensitive);
}

/// Consistent Alt+F4 close detection helper across all FreeModOS `uitk` apps.
pub const VK_F4: u16 = 0x73;
pub const MOD_ALT_BIT: u32 = 1 << 2;

#[inline]
pub fn is_alt_f4(vk: u16, modifiers: u32) -> bool {
    vk == VK_F4 && (modifiers & MOD_ALT_BIT) != 0
}

#[cfg(target_os = "none")]
fn decode_wire_action(action: u8, arg_str: &str) -> Option<SemanticAction<'_>> {
    match action {
        winproto::SEM_ACT_INVOKE => Some(SemanticAction::Invoke),
        winproto::SEM_ACT_SET_VALUE => Some(SemanticAction::SetValue(arg_str)),
        winproto::SEM_ACT_TOGGLE => Some(SemanticAction::Toggle),
        winproto::SEM_ACT_SELECT => Some(SemanticAction::Select),
        winproto::SEM_ACT_FOCUS => Some(SemanticAction::Focus),
        winproto::SEM_ACT_SCROLL => Some(SemanticAction::Scroll(arg_str)),
        winproto::SEM_ACT_ADJUST => Some(SemanticAction::Adjust(arg_str)),
        winproto::SEM_ACT_COMMAND => Some(SemanticAction::Command(arg_str)),
        _ => None,
    }
}

#[cfg(target_os = "none")]
fn outcome_to_reply(outcome: SemanticOutcome) -> (u32, u32, bool) {
    match outcome {
        SemanticOutcome::Ok => (
            winproto::SEM_ACT_STATUS_OK,
            winproto::SEM_ACT_RES_WIN32_NATIVE,
            true,
        ),
        SemanticOutcome::Unsupported => (
            winproto::SEM_ACT_STATUS_UNSUPPORTED,
            winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
            false,
        ),
        SemanticOutcome::NotFound => (
            winproto::SEM_ACT_STATUS_NOT_FOUND,
            winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
            false,
        ),
    }
}

/// Decode and dispatch an incoming `UiEvent::SemanticAct` (`OP_SEMANTIC_ACT_EVENT`)
/// and immediately send `OP_SEMANTIC_ACT_RESULT` back to `compsrv`.
/// Returns `true` if the app handled the action and needs a redraw + semantic republish.
#[cfg(target_os = "none")]
pub fn dispatch_semantic_act<F>(
    act: winproto::SemanticActEvent,
    win: &uitk::ShmWindow,
    client: &mut uitk::GuiClient,
    mut handler: F,
) -> bool
where
    F: FnMut(u32, SemanticAction<'_>) -> SemanticOutcome,
{
    if act.wid != win.wid {
        let _ = client.reply_semantic_act(
            act.act_id,
            act.wid,
            winproto::SEM_ACT_STATUS_NOT_FOUND,
            winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
        );
        return false;
    }
    let arg_len = (act.arg_len as usize).min(act.arg.len());
    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
    let parsed = decode_wire_action(act.action, arg_str);
    let outcome = match parsed {
        Some(a) => handler(act.node_id, a),
        None => SemanticOutcome::Unsupported,
    };
    let (status, flags, mutated) = outcome_to_reply(outcome);
    let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
    mutated
}

/// Decode and dispatch an incoming `UiEvent::SemanticAct` (`OP_SEMANTIC_ACT_EVENT`),
/// automatically mapping `SetValue` on `NID_APP_CTL` into `Command(arg)` for backward
/// compatibility, replying via `OP_SEMANTIC_ACT_RESULT`, recording the action into
/// `logger` (with automatic `Role::Password` / `ST_SECRET` redaction via `tree`),
/// and flushing pending entries to `compsrv`.
#[cfg(target_os = "none")]
#[allow(clippy::too_many_arguments)]
pub fn dispatch_semantic_act_logged<F>(
    act: winproto::SemanticActEvent,
    win: &uitk::ShmWindow,
    client: &mut uitk::GuiClient,
    logger: &mut SemanticLogger,
    ts_ms: u64,
    tree: Option<&SemanticTree>,
    handler: F,
) -> bool
where
    F: FnMut(u32, SemanticAction<'_>) -> SemanticOutcome,
{
    if act.wid != win.wid {
        let _ = client.reply_semantic_act(
            act.act_id,
            act.wid,
            winproto::SEM_ACT_STATUS_NOT_FOUND,
            winproto::SEM_ACT_RES_FALLBACK_RECOMMENDED,
        );
        return false;
    }
    let arg_len = (act.arg_len as usize).min(act.arg.len());
    let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
    let parsed = decode_wire_action(act.action, arg_str);
    let outcome = dispatch_action_logged(
        act.node_id,
        act.act_id,
        parsed,
        logger,
        ts_ms,
        tree,
        handler,
    );
    let (status, flags, mutated) = outcome_to_reply(outcome);
    let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
    let _ = logger.flush_to_os(client, win.wid);
    mutated
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Strict zero-dependency JSON syntax validator for verifying `format_schema_json`.
    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("unescaped control byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser { b: s.as_bytes(), i: 0 };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn tree_validates_bounds_and_redacts_secrets() {
        let mut t = SemanticTree::new();
        t.tab(1, Rect::from_xywh(10, 40, 120, 32), "JSON Studio", true, false);
        t.textbox(2, Rect::from_xywh(10, 80, 300, 32), "Search", "hello\nworld", true);
        t.password(3, Rect::from_xywh(10, 120, 300, 32), "API Key", false);
        t.checkbox(4, Rect::from_xywh(10, 160, 120, 24), "Pretty", true, true);
        t.label_val(5, Rect::from_xywh(10, 200, 300, 24), "Status", "Ready");
        t.assert_valid(800, 600);
        assert_eq!(t.find(2).unwrap().value, "hello world");
        assert_eq!(t.find(3).unwrap().value, "");
        assert_ne!(t.find(4).unwrap().states & ST_CHECKED, 0);
        assert_ne!(t.fingerprint(), 0);
    }

    #[test]
    fn v3_builders_capabilities_parents_and_fingerprint() {
        let mut t = SemanticTree::new();
        t.app_control(Rect::from_xywh(0, 0, 800, 32), "DemoApp", "Idle");
        t.button(2, Rect::from_xywh(10, 40, 80, 28), "Run", true, false);
        t.tab(3, Rect::from_xywh(100, 40, 80, 28), "Main", true, false);
        t.textbox(4, Rect::from_xywh(10, 80, 200, 28), "Query", "abc", false);
        t.password(5, Rect::from_xywh(220, 80, 200, 28), "Secret", false);
        t.checkbox(6, Rect::from_xywh(10, 120, 120, 24), "Enabled", true, true);
        t.menu_item(7, Rect::from_xywh(140, 120, 100, 24), "Export", true, false);
        t.link(8, Rect::from_xywh(250, 120, 100, 24), "Docs", true);
        t.document(9, Rect::from_xywh(10, 160, 300, 120), "Editor", "content", false);
        t.slider(10, Rect::from_xywh(320, 160, 160, 24), "Zoom", "100%", true, false);
        t.canvas(11, Rect::from_xywh(320, 190, 200, 120), "Viewport", "1920x1080", true);
        t.command(12, Rect::from_xywh(540, 160, 140, 28), "Palette", "ready");
        t.scrollarea(13, Rect::from_xywh(10, 300, 300, 200), "Results", "0/50");
        t.list(14, Rect::from_xywh(320, 320, 200, 180), "Files", "2 items");
        t.list_item_in(15, 14, Rect::from_xywh(324, 324, 190, 24), "a.rs", "1 KB", true);
        t.list_item_in(16, 14, Rect::from_xywh(324, 352, 190, 24), "b.rs", "2 KB", false);

        t.assert_valid_v3(800, 600);

        assert_eq!(t.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_ne!(t.find(NID_APP_CTL).unwrap().states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        assert_eq!(t.find(2).unwrap().states & CAP_MASK, CAP_INVOKE);
        assert_eq!(t.find(3).unwrap().states & CAP_MASK, CAP_SELECT);
        assert_eq!(t.find(4).unwrap().states & CAP_MASK, CAP_SET_VALUE);
        assert_eq!(t.find(5).unwrap().states & CAP_MASK, CAP_SET_VALUE);
        assert_eq!(t.find(6).unwrap().states & CAP_MASK, CAP_TOGGLE);
        assert_eq!(t.find(7).unwrap().states & CAP_MASK, CAP_INVOKE);
        assert_eq!(t.find(8).unwrap().states & CAP_MASK, CAP_INVOKE);
        assert_eq!(t.find(9).unwrap().states & CAP_MASK, CAP_SET_VALUE | CAP_SCROLL);
        assert_eq!(t.find(10).unwrap().role, Role::Slider);
        assert_eq!(t.find(10).unwrap().states & CAP_MASK, CAP_ADJUST | CAP_SET_VALUE);
        assert_eq!(t.find(11).unwrap().role, Role::Canvas);
        assert_eq!(t.find(11).unwrap().states & CAP_MASK, CAP_COMMAND | CAP_SCROLL);
        assert_eq!(t.find(12).unwrap().role, Role::Command);
        assert_eq!(t.find(12).unwrap().states & CAP_MASK, CAP_COMMAND | CAP_SET_VALUE);
        assert_eq!(t.find(13).unwrap().role, Role::ScrollArea);
        assert_eq!(t.find(13).unwrap().states & CAP_MASK, CAP_SCROLL);
        assert_eq!(t.find(15).unwrap().parent_id, 14);
        assert_eq!(t.find(15).unwrap().states & CAP_MASK, CAP_SELECT | CAP_INVOKE);

        // Changing parent_id must change fingerprint.
        let fp1 = t.fingerprint();
        let mut t2 = SemanticTree::new();
        for n in t.nodes() {
            let pid = if n.id == 15 { 13 } else { n.parent_id };
            t2.push_child(n.id, pid, n.role, n.states, n.rect, &n.label, &n.value);
        }
        assert_ne!(fp1, t2.fingerprint());
    }

    #[test]
    #[should_panic(expected = "NID_APP_CTL")]
    fn assert_valid_v3_requires_app_ctl() {
        let mut t = SemanticTree::new();
        t.button(2, Rect::from_xywh(10, 10, 80, 24), "Click", true, false);
        t.assert_valid_v3(400, 300);
    }

    #[test]
    #[should_panic(expected = "CAP_*")]
    fn assert_valid_v3_requires_caps_on_interactive() {
        let mut t = SemanticTree::new();
        t.app_control(Rect::from_xywh(0, 0, 400, 24), "App", "Ok");
        t.push(2, Role::Button, ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE, Rect::from_xywh(10, 30, 80, 24), "Raw", "");
        t.assert_valid_v3(400, 300);
    }

    #[test]
    #[should_panic(expected = "missing parent_id")]
    fn assert_valid_v3_rejects_dangling_parent() {
        let mut t = SemanticTree::new();
        t.app_control(Rect::from_xywh(0, 0, 400, 24), "App", "Ok");
        t.list_item_in(2, 999, Rect::from_xywh(10, 30, 120, 24), "Orphan", "", false);
        t.assert_valid_v3(400, 300);
    }

    #[test]
    #[should_panic(expected = "parent_id cycle")]
    fn assert_valid_v3_rejects_parent_cycle() {
        let mut t = SemanticTree::new();
        t.app_control(Rect::from_xywh(0, 0, 400, 24), "App", "Ok");
        t.push_child(2, 3, Role::Panel, ST_VISIBLE, Rect::from_xywh(10, 30, 100, 40), "A", "");
        t.push_child(3, 2, Role::Panel, ST_VISIBLE, Rect::from_xywh(10, 80, 100, 40), "B", "");
        t.assert_valid_v3(400, 300);
    }

    #[test]
    fn command_line_kv_and_adjust_parsers() {
        assert_eq!(parse_command_line("  "), ("", ""));
        assert_eq!(parse_command_line("save"), ("save", ""));
        assert_eq!(parse_command_line("  OPEN   path=\"/home/my file.txt\" mode=ro  "), ("OPEN", "path=\"/home/my file.txt\" mode=ro"));
        assert!(verb_eq("OPEN", "open"));
        assert!(!verb_eq("OPEN", "close"));

        let args = "subpath=/wrong path=\"/home/my file.txt\" mode=fast flag='a=b c' empty= url=https://a.test/?x=1";
        assert_eq!(parse_kv_arg(args, "path"), Some("/home/my file.txt"));
        assert_eq!(parse_kv_arg(args, "PATH"), Some("/home/my file.txt"));
        assert_eq!(parse_kv_arg(args, "subpath"), Some("/wrong"));
        assert_eq!(parse_kv_arg(args, "mode"), Some("fast"));
        assert_eq!(parse_kv_arg(args, "flag"), Some("a=b c"));
        assert_eq!(parse_kv_arg(args, "empty"), Some(""));
        assert_eq!(parse_kv_arg(args, "url"), Some("https://a.test/?x=1"));
        assert_eq!(parse_kv_arg(args, "missing"), None);
        assert_eq!(parse_kv_arg("\"path=/quoted_pos\" real=1", "path"), None);
        assert_eq!(parse_kv_arg("\"path=/quoted_pos\" real=1", "real"), Some("1"));

        assert_eq!(parse_adjust_delta("+10", 50, 5, 0, 100), Some(60));
        assert_eq!(parse_adjust_delta("-15", 50, 5, 0, 100), Some(35));
        assert_eq!(parse_adjust_delta("+999", 50, 5, 0, 100), Some(100));
        assert_eq!(parse_adjust_delta("-999", 50, 5, 0, 100), Some(0));
        assert_eq!(parse_adjust_delta("=42", 50, 5, 0, 100), Some(42));
        assert_eq!(parse_adjust_delta("=-25", 10, 5, -50, 50), Some(-25));
        assert_eq!(parse_adjust_delta("75", 50, 5, 0, 100), Some(75));
        assert_eq!(parse_adjust_delta("inc", 50, 5, 0, 100), Some(55));
        assert_eq!(parse_adjust_delta("DEC", 50, 5, 0, 100), Some(45));
        assert_eq!(parse_adjust_delta("min", 50, 5, -20, 100), Some(-20));
        assert_eq!(parse_adjust_delta("MAX", 50, 5, -20, 100), Some(100));
        assert_eq!(parse_adjust_delta("", 50, 5, 0, 100), None);
        assert_eq!(parse_adjust_delta("+", 50, 5, 0, 100), None);
        assert_eq!(parse_adjust_delta("-", 50, 5, 0, 100), None);
        assert_eq!(parse_adjust_delta("+-5", 50, 5, 0, 100), None);
        assert_eq!(parse_adjust_delta("bogus", 50, 5, 0, 100), None);
    }

    #[test]
    fn schema_json_valid_and_bounded_under_8kib() {
        const CMDS: &[CommandSpec] = &[
            CommandSpec { verb: "open", args: "path=<file>", summary: "Open a \"file\" \\ path" },
            CommandSpec { verb: "zoom", args: "+N|-N|=N|min|max", summary: "Adjust canvas zoom" },
        ];
        let mut t = SemanticTree::new();
        t.app_control(Rect::from_xywh(0, 0, 800, 32), "Studio \"v2\"", "Ready");
        t.slider(2, Rect::from_xywh(10, 40, 200, 24), "Zoom", "100%", true, false);
        t.canvas(3, Rect::from_xywh(10, 70, 600, 400), "Stage", "600x400", true);

        let json = format_schema_json("studio", "2.0.0", CMDS, &t);
        assert!(json.len() <= SCHEMA_JSON_MAX);
        validate_json(&json).expect("schema json must be valid JSON");
        assert!(json.contains("\"app_id\":\"studio\""));
        assert!(json.contains("\"version\":\"2.0.0\""));
        assert!(json.contains("\"verb\":\"open\""));
        assert!(json.contains("\"role\":\"slider\""));
        assert!(json.contains("\"caps\":[\"set_value\",\"adjust\"]"));

        // Stress test with 120 nodes + 80 commands -> still strictly valid JSON <= 8 KiB.
        let mut big = SemanticTree::new();
        big.app_control(Rect::from_xywh(0, 0, 800, 24), "BigApp", "Busy");
        for i in 2..=(MAX_NODES as u32) {
            let lbl = format!("Long Interactive Control Label Number {:03} Extra Text", i);
            big.button(i, Rect::from_xywh(0, 24, 100, 24), &lbl, true, false);
        }
        let many_cmds: Vec<CommandSpec> = (0..80)
            .map(|_| CommandSpec {
                verb: "execute_long_command",
                args: "path=<string> mode=<fast|safe> limit=<int>",
                summary: "Run a long descriptive command action against the active document",
            })
            .collect();
        let big_json = format_schema_json("bigapp", "1.0.0", &many_cmds, &big);
        assert!(
            big_json.len() <= SCHEMA_JSON_MAX,
            "schema json exceeded 8 KiB: {}",
            big_json.len()
        );
        validate_json(&big_json).expect("truncated schema json must remain valid JSON");
    }

    #[test]
    fn secret_patterns_and_bounded_logger_contract() {
        for sample in [
            "Bearer abc123",
            "bearer\ttoken",
            "sk-proj-xyz",
            "ghp_123456",
            "github_pat_abc",
            "-----BEGIN PRIVATE KEY-----",
            "user=a password=secret",
            "passwd=123",
            "api_key=xyz",
            "APIKEY=xyz",
            "secret=top",
            "token=abc",
            "Authorization: Basic abc",
        ] {
            assert!(contains_secret_pattern(sample), "failed to detect secret: {}", sample);
            assert_eq!(redact_detail(sample, false), "[REDACTED]");
        }
        assert!(!contains_secret_pattern("Opened /home/notes.md cleanly"));
        assert_eq!(redact_detail("hello\nworld", false), "hello world");
        assert_eq!(redact_detail("plain", true), "[REDACTED]");

        let mut logger = SemanticLogger::new("testapp");
        assert_logger_bounded_and_redacted(&mut logger);
        assert!(!logger.summary_text().is_empty());
        assert!(logger.summary_text().contains("[REDACTED]"));
    }

    #[test]
    fn logger_shorthands_coalescing_window_and_errors_no_coalesce() {
        let mut l = SemanticLogger::new("demo");
        l.log_human(1000, 10, "scroll", "doc", "dy=1");
        l.log_human(1200, 10, "scroll", "doc", "dy=2");
        assert_eq!(l.len(), 1);
        assert_eq!(l.last().unwrap().repeat_count, 2);
        assert_eq!(l.last().unwrap().detail, "dy=2");

        // Outside 500ms window -> new entry.
        l.log_human(1701, 10, "scroll", "doc", "dy=3");
        assert_eq!(l.len(), 2);
        assert_eq!(l.last().unwrap().repeat_count, 1);

        // Errors never coalesce even at the exact same timestamp.
        l.log_error(2000, 10, "save", "/home/a", "disk full");
        l.log_error(2000, 10, "save", "/home/a", "disk full");
        assert_eq!(l.len(), 4);

        // Shorthands smoke check.
        l.log_agent(3000, 2, 77, "invoke", "Run", "ok");
        l.log_cmd(3100, LogActor::Agent, 78, "zoom", "canvas", "+10");
        l.log_file(3200, LogActor::Human, "write", "/home/out.txt", "42B");
        l.log_net(3300, "listen", ":8080", "ready");
        l.log_state(3400, "tab", "Settings", "active");
        l.log_secret(3500, LogActor::Human, 5, "set_value", "API Key");
        assert_eq!(l.last().unwrap().detail, "[REDACTED]");
        assert!(l.last().unwrap().sensitive);
    }

    #[test]
    fn dispatch_action_logged_maps_ctl_set_value_and_redacts_password() {
        let mut tree = SemanticTree::new();
        tree.app_control(Rect::from_xywh(0, 0, 800, 32), "App", "Ready");
        tree.password(5, Rect::from_xywh(10, 40, 200, 28), "Master Key", true);

        let mut logger = SemanticLogger::new("app");
        let mut seen_cmd = String::new();
        let out1 = dispatch_action_logged(
            NID_APP_CTL,
            11,
            Some(SemanticAction::SetValue("export fmt=json")),
            &mut logger,
            100,
            Some(&tree),
            |nid, act| {
                assert_eq!(nid, NID_APP_CTL);
                if let SemanticAction::Command(c) = act {
                    seen_cmd = String::from(c);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            },
        );
        assert_eq!(out1, SemanticOutcome::Ok);
        assert_eq!(seen_cmd, "export fmt=json");
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "App");

        // Secret password node SetValue MUST redact detail automatically.
        let out2 = dispatch_action_logged(
            5,
            12,
            Some(SemanticAction::SetValue("super-secret-pass")),
            &mut logger,
            200,
            Some(&tree),
            |nid, act| {
                assert_eq!(nid, 5);
                assert_eq!(act, SemanticAction::SetValue("super-secret-pass"));
                SemanticOutcome::Ok
            },
        );
        assert_eq!(out2, SemanticOutcome::Ok);
        let last = logger.last().unwrap();
        assert!(last.sensitive);
        assert_eq!(last.target, "Master Key");
        assert_eq!(last.detail, "[REDACTED]");
    }
}
