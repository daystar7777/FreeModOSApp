//! Cross-target OS-Native Semantic UI helper for all FreeModOS Track B apps.
//!
//! Compiles on BOTH host (`cargo test` with `std`) and bare-metal FreeModOS
//! (`x86_64-unknown-none` `no_std + alloc`), allowing every app to:
//! 1. Build a deterministic, bounded semantic tree from its pure layout/engine state.
//! 2. Unit-test semantic invariants on host (unique IDs, in-bounds rects, non-empty
//!    interactive labels, secret/password redaction, and direct `SemanticAction` routing).
//! 3. Atomically publish the tree via `uitk::semantic::SemanticBatch` (`SEM_SRC_UITK`,
//!    FNV-1a 0-IPC dedup) and handle direct zero-coordinate `UiEvent::SemanticAct`
//!    (`invoke`, `set_value`, `toggle`, `select`, `focus`) on FreeModOS.
#![cfg_attr(target_os = "none", no_std)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use gui_core::Rect;

pub const MAX_NODES: usize = 96;
pub const LABEL_MAX: usize = 64;
pub const VALUE_MAX: usize = 96;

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
}

pub const ST_VISIBLE: u16 = 1 << 0;
pub const ST_ENABLED: u16 = 1 << 1;
pub const ST_FOCUSED: u16 = 1 << 2;
pub const ST_SELECTED: u16 = 1 << 3;
pub const ST_CHECKED: u16 = 1 << 4;
pub const ST_SECRET: u16 = 1 << 5;
pub const ST_INTERACTIVE: u16 = 1 << 6;

/// Clean semantic action dispatched by `OP_SEMANTIC_ACT` (`fmos-bus ui-act` / `sandbox_gui_act`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticAction<'a> {
    Invoke,
    SetValue(&'a str),
    Toggle,
    Select,
    Focus,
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

    pub fn push(
        &mut self,
        id: u32,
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
            role,
            states,
            rect,
            label: clean_label,
            value: clean_value,
        });
    }

    pub fn button(&mut self, id: u32, rect: Rect, label: &str, enabled: bool, selected: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE;
        if enabled { st |= ST_ENABLED; }
        if selected { st |= ST_SELECTED; }
        self.push(id, Role::Button, st, rect, label, "");
    }

    pub fn tab(&mut self, id: u32, rect: Rect, label: &str, selected: bool, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if selected { st |= ST_SELECTED; }
        if focused { st |= ST_FOCUSED; }
        self.push(id, Role::Tab, st, rect, label, "");
    }

    pub fn textbox(&mut self, id: u32, rect: Rect, label: &str, value: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if focused { st |= ST_FOCUSED; }
        self.push(id, Role::Textbox, st, rect, label, value);
    }

    pub fn password(&mut self, id: u32, rect: Rect, label: &str, focused: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | ST_SECRET;
        if focused { st |= ST_FOCUSED; }
        self.push(id, Role::Password, st, rect, label, "");
    }

    pub fn checkbox(&mut self, id: u32, rect: Rect, label: &str, checked: bool, enabled: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE;
        if enabled { st |= ST_ENABLED; }
        if checked { st |= ST_CHECKED; }
        self.push(id, Role::Checkbox, st, rect, label, "");
    }

    pub fn list_item(&mut self, id: u32, rect: Rect, label: &str, value: &str, selected: bool) {
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if selected { st |= ST_SELECTED; }
        self.push(id, Role::ListItem, st, rect, label, value);
    }

    pub fn menu_item(&mut self, id: u32, rect: Rect, label: &str, enabled: bool, selected: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE;
        if enabled { st |= ST_ENABLED; }
        if selected { st |= ST_SELECTED; }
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
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if focused { st |= ST_FOCUSED; }
        self.push(id, Role::Document, st, rect, label, value);
    }

    pub fn link(&mut self, id: u32, rect: Rect, label: &str, enabled: bool) {
        let mut st = ST_VISIBLE | ST_INTERACTIVE;
        if enabled { st |= ST_ENABLED; }
        self.push(id, Role::Link, st, rect, label, "");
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
            batch.push(n.id, n.role as u8, n.states, n.rect, &n.label, &n.value);
        }
        batch.commit_if_changed(client, last_hash)
    }
}

/// Consistent Alt+F4 close detection helper across all FreeModOS `uitk` apps.
pub const VK_F4: u16 = 0x73;
pub const MOD_ALT_BIT: u32 = 1 << 2;

#[inline]
pub fn is_alt_f4(vk: u16, modifiers: u32) -> bool {
    vk == VK_F4 && (modifiers & MOD_ALT_BIT) != 0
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
    let parsed = match act.action {
        winproto::SEM_ACT_INVOKE => Some(SemanticAction::Invoke),
        winproto::SEM_ACT_SET_VALUE => Some(SemanticAction::SetValue(arg_str)),
        winproto::SEM_ACT_TOGGLE => Some(SemanticAction::Toggle),
        winproto::SEM_ACT_SELECT => Some(SemanticAction::Select),
        winproto::SEM_ACT_FOCUS => Some(SemanticAction::Focus),
        _ => None,
    };
    let outcome = match parsed {
        Some(a) => handler(act.node_id, a),
        None => SemanticOutcome::Unsupported,
    };
    let (status, flags, mutated) = match outcome {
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
    };
    let _ = client.reply_semantic_act(act.act_id, act.wid, status, flags);
    mutated
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
