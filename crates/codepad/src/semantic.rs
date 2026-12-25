//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for CodePad Editor.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{sanitize_utf8, SemanticAction, SemanticOutcome, SemanticTree, VALUE_MAX};

use crate::engine::{
    CodePadState, FocusTarget, Layout, ToolbarId, MAX_DRAWER_ROWS, MAX_VISIBLE_TABS,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs
// ---------------------------------------------------------------------------

// Visible document tabs (10..=14) and per-tab close buttons (20..=24)
pub const ID_TAB_BASE: u32 = 10;
pub const ID_TAB_CLOSE_BASE: u32 = 20;
pub const ID_TAB_NEW: u32 = 29;

// Toolbar controls (30..=39)
pub const ID_BTN_NEW: u32 = 30;
pub const ID_BTN_OPEN: u32 = 31;
pub const ID_BTN_SAVE: u32 = 32;
pub const ID_BTN_UNDO: u32 = 33;
pub const ID_BTN_REDO: u32 = 34;
pub const ID_BTN_FIND: u32 = 35;
pub const ID_CHK_WRAP: u32 = 36;
pub const ID_BTN_LANG: u32 = 37;
pub const ID_BTN_COPY: u32 = 38;
pub const ID_BTN_PASTE: u32 = 39;

// Collapsible Find & Replace bar (40..=46)
pub const ID_INPUT_FIND: u32 = 40;
pub const ID_LBL_MATCHES: u32 = 41;
pub const ID_INPUT_REPLACE: u32 = 42;
pub const ID_BTN_FIND_NEXT: u32 = 43;
pub const ID_BTN_REPLACE: u32 = 44;
pub const ID_BTN_REPLACE_ALL: u32 = 45;
pub const ID_BTN_FIND_CLOSE: u32 = 46;

// Collapsible /home file browser drawer (50..=67)
pub const ID_DRAWER_HEADING: u32 = 50;
pub const ID_DRAWER_REFRESH: u32 = 51;
pub const ID_DRAWER_CLOSE: u32 = 52;
pub const ID_DRAWER_FILE_BASE: u32 = 54;

// Active code editor document & status bar (70, 80..=81)
pub const ID_EDITOR_DOC: u32 = 70;
pub const ID_STATUS_LEFT: u32 = 80;
pub const ID_STATUS_RIGHT: u32 = 81;

/// Host/OS environment inputs optionally supplied before handling a semantic action.
#[derive(Debug, Default, Clone, Copy)]
pub struct SemanticEnv<'a> {
    pub clipboard_text: Option<&'a str>,
}

/// Side effects requested by `handle_semantic_act` for the OS event loop to execute.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub save_active: bool,
    pub refresh_home: bool,
    pub open_path: Option<String>,
    pub copy_text: Option<String>,
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    for i in 0..=(hb.len() - nb.len()) {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return true;
        }
    }
    false
}

fn line_looks_sensitive(line: &str) -> bool {
    const MARKERS: [&str; 8] = [
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "token",
        "private_key",
        "authorization",
    ];
    for m in MARKERS {
        if contains_ascii_ci(line, m) {
            return true;
        }
    }
    // Redact JWT-like bearer payloads (`eyJ... . eyJ...`)
    if line.contains("eyJ") && line.bytes().filter(|&b| b == b'.').count() >= 2 {
        return true;
    }
    false
}

/// Produce a bounded, sanitized, secret-safe preview of the active document
/// suitable for `Role::Document` in the OS Semantic UI Tree.
pub fn safe_document_preview(text: &str) -> String {
    let mut out = String::new();
    for line in text.split('\n').take(6) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str(" | ");
        }
        if line_looks_sensitive(trimmed) {
            // Preserve key prefix if present, redact value completely
            if let Some(pos) = trimmed.find('=').or_else(|| trimmed.find(':')) {
                let key = trimmed[..pos].trim();
                if !key.is_empty() && key.len() <= 24 {
                    out.push_str(key);
                    out.push_str("=[REDACTED]");
                } else {
                    out.push_str("[REDACTED]");
                }
            } else {
                out.push_str("[REDACTED]");
            }
        } else {
            out.push_str(trimmed);
        }
        if out.len() >= VALUE_MAX + 16 {
            break;
        }
    }
    sanitize_utf8(&out, VALUE_MAX)
}

/// Build the full window-local OS-native semantic tree for the current CodePad state.
pub fn build_semantic_tree(state: &CodePadState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top tab bar: visible tabs, close buttons, and "+ New" button
    let (start, end) = state.visible_tab_range();
    for (slot, tab_idx) in (start..end).enumerate() {
        let tab = &state.tabs[tab_idx];
        let tab_label = if tab.dirty {
            format!("*{}", tab.title)
        } else {
            tab.title.clone()
        };
        tree.tab(
            ID_TAB_BASE + slot as u32,
            Layout::tab_select_rect(slot, state.tabs.len(), state.tab_scroll),
            &tab_label,
            tab_idx == state.active_tab,
            false,
        );
        let close_lbl = format!("Close {}", tab.title);
        tree.button(
            ID_TAB_CLOSE_BASE + slot as u32,
            Layout::tab_close_rect(slot, state.tabs.len(), state.tab_scroll),
            &close_lbl,
            true,
            false,
        );
    }
    tree.button(
        ID_TAB_NEW,
        Layout::tab_new_rect(state.tabs.len(), state.tab_scroll),
        "+ New Tab",
        state.tabs.len() < crate::engine::MAX_TABS,
        false,
    );

    // 2. Toolbar buttons & Word Wrap checkbox
    let doc = state.doc();
    tree.button(
        ID_BTN_NEW,
        Layout::toolbar_rect_for(ToolbarId::New),
        "New",
        true,
        false,
    );
    tree.button(
        ID_BTN_OPEN,
        Layout::toolbar_rect_for(ToolbarId::OpenHome),
        "Open /home",
        true,
        state.open_drawer_open,
    );
    tree.button(
        ID_BTN_SAVE,
        Layout::toolbar_rect_for(ToolbarId::Save),
        "Save",
        true,
        doc.dirty,
    );
    tree.button(
        ID_BTN_UNDO,
        Layout::toolbar_rect_for(ToolbarId::Undo),
        "Undo",
        doc.can_undo(),
        false,
    );
    tree.button(
        ID_BTN_REDO,
        Layout::toolbar_rect_for(ToolbarId::Redo),
        "Redo",
        doc.can_redo(),
        false,
    );
    tree.button(
        ID_BTN_FIND,
        Layout::toolbar_rect_for(ToolbarId::Find),
        "Find",
        true,
        state.find_bar_open,
    );
    tree.checkbox(
        ID_CHK_WRAP,
        Layout::toolbar_rect_for(ToolbarId::WordWrap),
        "Word Wrap",
        state.word_wrap,
        true,
    );
    let lang_lbl = format!("Language: {}", doc.language.label());
    tree.button(
        ID_BTN_LANG,
        Layout::toolbar_rect_for(ToolbarId::Language),
        &lang_lbl,
        true,
        false,
    );
    tree.button(
        ID_BTN_COPY,
        Layout::toolbar_rect_for(ToolbarId::Copy),
        "Copy",
        true,
        false,
    );
    tree.button(
        ID_BTN_PASTE,
        Layout::toolbar_rect_for(ToolbarId::Paste),
        "Paste",
        true,
        false,
    );

    // 3. Collapsible Find & Replace bar
    if state.find_bar_open {
        tree.textbox(
            ID_INPUT_FIND,
            Layout::find_input_rect(),
            "Find",
            &state.find_query,
            state.focus == FocusTarget::FindInput,
        );
        tree.label_val(
            ID_LBL_MATCHES,
            Layout::find_matches_rect(),
            "Matches",
            &state.match_counter_text(),
        );
        tree.textbox(
            ID_INPUT_REPLACE,
            Layout::replace_input_rect(),
            "Replace",
            &state.replace_query,
            state.focus == FocusTarget::ReplaceInput,
        );
        tree.button(
            ID_BTN_FIND_NEXT,
            Layout::find_next_rect(),
            "Find Next",
            !state.find_query.is_empty(),
            false,
        );
        tree.button(
            ID_BTN_REPLACE,
            Layout::replace_one_rect(),
            "Replace",
            !state.find_matches.is_empty(),
            false,
        );
        tree.button(
            ID_BTN_REPLACE_ALL,
            Layout::replace_all_rect(),
            "Replace All",
            !state.find_matches.is_empty(),
            false,
        );
        tree.button(
            ID_BTN_FIND_CLOSE,
            Layout::find_close_rect(),
            "Close Find Bar",
            true,
            false,
        );
    }

    // 4. Collapsible /home file browser drawer
    if state.open_drawer_open {
        tree.heading(
            ID_DRAWER_HEADING,
            Layout::drawer_heading_rect(state.find_bar_open),
            "/home Files",
        );
        tree.button(
            ID_DRAWER_REFRESH,
            Layout::drawer_refresh_rect(state.find_bar_open),
            "Refresh /home",
            true,
            false,
        );
        tree.button(
            ID_DRAWER_CLOSE,
            Layout::drawer_close_rect(state.find_bar_open),
            "Close /home Browser",
            true,
            false,
        );
        let vis = state
            .home_files
            .len()
            .saturating_sub(state.drawer_scroll)
            .min(MAX_DRAWER_ROWS);
        for row in 0..vis {
            let entry = &state.home_files[state.drawer_scroll + row];
            let val = format!("{} B", entry.size);
            let selected = doc.path.as_deref() == Some(entry.path.as_str());
            tree.list_item(
                ID_DRAWER_FILE_BASE + row as u32,
                Layout::drawer_row_rect(state.find_bar_open, row),
                &entry.name,
                &val,
                selected,
            );
        }
    }

    // 5. Active Editor Document (Role::Document with bounded safe preview)
    let doc_label = format!("Editor: {}", doc.title);
    let preview = safe_document_preview(&doc.text);
    tree.document(
        ID_EDITOR_DOC,
        Layout::editor_panel_rect(state.find_bar_open, state.open_drawer_open),
        &doc_label,
        &preview,
        state.focus == FocusTarget::Editor,
    );

    // 6. Status bar
    tree.label_val(
        ID_STATUS_LEFT,
        Layout::status_left_rect(),
        "Status",
        &state.status_msg,
    );
    tree.label_val(
        ID_STATUS_RIGHT,
        Layout::status_right_rect(),
        "Editor Info",
        &state.status_right_text(),
    );

    tree
}

/// Handle a direct `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`).
pub fn handle_semantic_act(
    state: &mut CodePadState,
    node_id: u32,
    action: SemanticAction<'_>,
    env: &SemanticEnv<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    // 1. Visible document tabs
    let (start, end) = state.visible_tab_range();
    let vis_tabs = end - start;
    if (ID_TAB_BASE..ID_TAB_BASE + MAX_VISIBLE_TABS as u32).contains(&node_id) {
        let slot = (node_id - ID_TAB_BASE) as usize;
        if slot >= vis_tabs {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                state.select_tab(start + slot);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 2. Per-tab close buttons
    if (ID_TAB_CLOSE_BASE..ID_TAB_CLOSE_BASE + MAX_VISIBLE_TABS as u32).contains(&node_id) {
        let slot = (node_id - ID_TAB_CLOSE_BASE) as usize;
        if slot >= vis_tabs {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Invoke => {
                state.close_tab(start + slot);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 3. New tab & Toolbar controls
    match node_id {
        ID_TAB_NEW | ID_BTN_NEW => {
            return match action {
                SemanticAction::Invoke => {
                    state.new_tab();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_OPEN => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_open_drawer();
                    if state.open_drawer_open {
                        effects.refresh_home = true;
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_SAVE => {
            return match action {
                SemanticAction::Invoke => {
                    effects.save_active = true;
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_UNDO => {
            return match action {
                SemanticAction::Invoke => {
                    state.undo();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_REDO => {
            return match action {
                SemanticAction::Invoke => {
                    state.redo();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_FIND => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_find_bar();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_CHK_WRAP => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.toggle_word_wrap();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_LANG => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.cycle_language();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_COPY => {
            return match action {
                SemanticAction::Invoke => {
                    let txt = state.copy_text();
                    state.set_status(format!("Copied {} byte(s)", txt.len()), false);
                    effects.copy_text = Some(txt);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        ID_BTN_PASTE => {
            return match action {
                SemanticAction::Invoke => {
                    if let Some(clip) = env.clipboard_text {
                        state.paste_text(clip);
                    } else {
                        state.set_status("Clipboard is empty", true);
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    // 4. Find & Replace bar (only active when find_bar_open)
    if state.find_bar_open {
        match node_id {
            ID_INPUT_FIND => {
                return match action {
                    SemanticAction::SetValue(val) => {
                        state.focus = FocusTarget::FindInput;
                        state.set_find_query(val);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        state.focus = FocusTarget::FindInput;
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_INPUT_REPLACE => {
                return match action {
                    SemanticAction::SetValue(val) => {
                        state.focus = FocusTarget::ReplaceInput;
                        state.set_replace_query(val);
                        state.set_status("Updated Replace text", false);
                        SemanticOutcome::Ok
                    }
                    SemanticAction::Focus | SemanticAction::Invoke => {
                        state.focus = FocusTarget::ReplaceInput;
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_FIND_NEXT => {
                return match action {
                    SemanticAction::Invoke => {
                        state.find_next();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_REPLACE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.replace_current();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_REPLACE_ALL => {
                return match action {
                    SemanticAction::Invoke => {
                        state.replace_all();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_BTN_FIND_CLOSE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.close_find_bar();
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ => {}
        }
    }

    // 5. /home file browser drawer (only active when open_drawer_open)
    if state.open_drawer_open {
        match node_id {
            ID_DRAWER_REFRESH => {
                return match action {
                    SemanticAction::Invoke => {
                        effects.refresh_home = true;
                        state.set_status("Refreshed /home listing", false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            ID_DRAWER_CLOSE => {
                return match action {
                    SemanticAction::Invoke => {
                        state.open_drawer_open = false;
                        state.ensure_cursor_visible();
                        state.set_status("Closed /home browser", false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ if (ID_DRAWER_FILE_BASE..ID_DRAWER_FILE_BASE + MAX_DRAWER_ROWS as u32)
                .contains(&node_id) =>
            {
                let row = (node_id - ID_DRAWER_FILE_BASE) as usize;
                let idx = state.drawer_scroll + row;
                let Some(entry) = state.home_files.get(idx) else {
                    return SemanticOutcome::NotFound;
                };
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        effects.open_path = Some(entry.path.clone());
                        state.set_status(format!("Opening {}", entry.path), false);
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                };
            }
            _ => {}
        }
    }

    // 6. Active Editor Document (Role::Document)
    if node_id == ID_EDITOR_DOC {
        return match action {
            SemanticAction::SetValue(val) => {
                state.focus = FocusTarget::Editor;
                state.replace_document_text(val);
                let title = state.doc().title.clone();
                let bytes = state.doc().text.len();
                state.set_status(format!("Updated {title} ({bytes} B)"), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusTarget::Editor;
                let title = state.doc().title.clone();
                state.set_status(format!("Focused editor ({title})"), false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 7. Read-only nodes present in the current tree return Unsupported
    if build_semantic_tree(state).find(node_id).is_some() {
        return SemanticOutcome::Unsupported;
    }

    SemanticOutcome::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{DiskFileEntry, WIN_H, WIN_W};
    use crate::highlight::Language;
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SELECTED};

    #[test]
    fn semantic_tree_valid_in_all_ui_configurations() {
        let mut st = CodePadState::new(None);
        // Default view
        let t0 = build_semantic_tree(&st);
        t0.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t0.len(), 20);
        assert_eq!(t0.find(ID_EDITOR_DOC).unwrap().role, Role::Document);
        assert_ne!(t0.find(ID_TAB_BASE).unwrap().states & ST_SELECTED, 0);
        assert!(t0.find(ID_STATUS_LEFT).is_some());
        assert!(t0.find(ID_STATUS_RIGHT).is_some());

        // With Find & Replace bar open + /home file drawer open + 7 tabs
        st.open_find_bar(false);
        st.set_find_query("let");
        st.home_files.push(DiskFileEntry {
            name: String::from("sample.txt"),
            path: String::from("/home/sample.txt"),
            size: 64,
        });
        st.home_files.push(DiskFileEntry {
            name: String::from("hello.rs"),
            path: String::from("/home/hello.rs"),
            size: 512,
        });
        st.toggle_open_drawer();
        for _ in 0..4 {
            st.new_tab();
        }
        let t1 = build_semantic_tree(&st);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t1.find(ID_INPUT_FIND).is_some());
        assert!(t1.find(ID_INPUT_REPLACE).is_some());
        assert!(t1.find(ID_DRAWER_FILE_BASE).is_some());
    }

    #[test]
    fn semantic_actions_drive_tabs_toolbar_wrap_lang_and_document() {
        let mut st = CodePadState::new(None);
        let env = SemanticEnv {
            clipboard_text: Some("CLIP_SNIPPET"),
        };
        let mut eff = SemanticEffects::default();

        // Select second tab (notes.md)
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_BASE + 1, SemanticAction::Select, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_tab, 1);
        assert_eq!(st.doc().title, "notes.md");

        // Toggle Word Wrap checkbox
        assert!(!st.word_wrap);
        assert_eq!(
            handle_semantic_act(&mut st, ID_CHK_WRAP, SemanticAction::Toggle, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.word_wrap);
        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree.find(ID_CHK_WRAP).unwrap().states & ST_CHECKED, 0);

        // Cycle language
        let prev_lang = st.doc().language;
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_LANG, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().language, prev_lang.next());

        // SetValue on Role::Document + Undo + Redo + Save + Copy + Paste
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EDITOR_DOC,
                SemanticAction::SetValue("fn alpha() {}\nfn alpha() {}"),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "fn alpha() {}\nfn alpha() {}");
        assert!(st.doc().dirty);

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_PASTE, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.ends_with("CLIP_SNIPPET"));

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_UNDO, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "fn alpha() {}\nfn alpha() {}");

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_REDO, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.doc().text.ends_with("CLIP_SNIPPET"));

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_SAVE, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_active);

        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_COPY, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.copy_text.is_some());
    }

    #[test]
    fn semantic_find_replace_and_home_drawer_actions_work_end_to_end() {
        let mut st = CodePadState::new(None);
        st.replace_document_text("foo 1 foo 2 foo 3");
        st.doc_mut().cursor = 0;
        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();

        // Hidden Find input returns NotFound before opening Find bar
        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_FIND, SemanticAction::Focus, &env, &mut eff),
            SemanticOutcome::NotFound
        );

        // Open Find bar via toolbar button
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_FIND, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.find_bar_open);

        // Set Find & Replace values and run Replace All
        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_FIND, SemanticAction::SetValue("foo"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.find_matches.len(), 3);
        let t_find = build_semantic_tree(&st);
        t_find.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_find.find(ID_INPUT_FIND).unwrap().states & ST_FOCUSED, 0);

        assert_eq!(
            handle_semantic_act(&mut st, ID_INPUT_REPLACE, SemanticAction::SetValue("bar"), &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_REPLACE_ALL, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc().text, "bar 1 bar 2 bar 3");

        // Open /home drawer and pick a file
        st.home_files.push(DiskFileEntry {
            name: String::from("demo.py"),
            path: String::from("/home/demo.py"),
            size: 42,
        });
        assert_eq!(
            handle_semantic_act(&mut st, ID_BTN_OPEN, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.refresh_home);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DRAWER_FILE_BASE, SemanticAction::Select, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(eff.open_path.as_deref(), Some("/home/demo.py"));

        // Read-only status bar returns Unsupported; bogus ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut st, ID_STATUS_LEFT, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, 9999, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn document_semantic_preview_redacts_secrets_and_stays_bounded() {
        let mut st = CodePadState::new(None);
        st.doc_mut().language = Language::Toml;
        let secret_doc = "\
# Service Config
API_KEY = \"sk_live_SUPERSECRET_99999\"
password = \"hunter2_do_not_leak\"
token: eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhZG1pbiJ9.sig123456
host = \"localhost\"
";
        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_EDITOR_DOC,
                SemanticAction::SetValue(secret_doc),
                &env,
                &mut eff,
            ),
            SemanticOutcome::Ok
        );

        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);
        let doc_node = tree.find(ID_EDITOR_DOC).unwrap();
        assert!(doc_node.value.len() <= VALUE_MAX);
        assert!(!doc_node.value.contains("SUPERSECRET"));
        assert!(!doc_node.value.contains("hunter2"));
        assert!(!doc_node.value.contains("eyJhbGci"));
        assert!(doc_node.value.contains("[REDACTED]"));
        // Status bar must also never leak document secrets
        let status_node = tree.find(ID_STATUS_LEFT).unwrap();
        assert!(!status_node.value.contains("SUPERSECRET"));
        assert!(!status_node.value.contains("hunter2"));
    }

    #[test]
    fn semantic_fingerprint_changes_on_state_updates_and_tab_close_works() {
        let mut st = CodePadState::new(None);
        let t0 = build_semantic_tree(&st);
        t0.assert_valid(WIN_W as i32, WIN_H as i32);
        let fp0 = t0.fingerprint();

        let env = SemanticEnv::default();
        let mut eff = SemanticEffects::default();
        // Close tab 1 via semantic action
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_CLOSE_BASE + 1, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 2);

        let t1 = build_semantic_tree(&st);
        t1.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(fp0, t1.fingerprint());

        // Create new tab via "+ New Tab" semantic node
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_NEW, SemanticAction::Invoke, &env, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tabs.len(), 3);
        let t2 = build_semantic_tree(&st);
        t2.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t1.fingerprint(), t2.fingerprint());
    }
}
