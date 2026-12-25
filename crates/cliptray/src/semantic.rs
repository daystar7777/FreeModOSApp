#![cfg_attr(not(target_os = "none"), allow(dead_code))]
//! OS-native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` dispatcher for ClipTray.
//! Compiles on BOTH host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    apply_transform, format_bytes, looks_like_secret, plural_s, wrap_lines, ClipTrayEngine,
    FilterTab, StatusTone, TransformKind,
};
use crate::layout::{self, PREVIEW_MAX_COLS, PREVIEW_VISIBLE_LINES, VISIBLE_ROWS};

// 10..29: Filter tabs
pub const NODE_TAB_ALL: u32 = 10;
pub const NODE_TAB_PINNED: u32 = 11;
pub const NODE_TAB_CODE: u32 = 12;
pub const NODE_TAB_URLS: u32 = 13;
pub const NODE_TAB_CMDS: u32 = 14;
pub const NODE_TAB_TEXT: u32 = 15;

// 30..59: Toolbar, inspector, and composer action controls
pub const NODE_BTN_SEARCH_CLEAR: u32 = 30;
pub const NODE_CHK_LIVE_POLL: u32 = 31;
pub const NODE_BTN_CAPTURE: u32 = 32;
pub const NODE_BTN_NEW_CLIP: u32 = 33;
pub const NODE_BTN_CLEAR: u32 = 34;
pub const NODE_BTN_SORT: u32 = 35;

pub const NODE_BTN_XFORM_TRIM: u32 = 40;
pub const NODE_BTN_XFORM_UPPER: u32 = 41;
pub const NODE_BTN_XFORM_LOWER: u32 = 42;
pub const NODE_BTN_XFORM_1LINE: u32 = 43;
pub const NODE_BTN_EDIT: u32 = 44;
pub const NODE_BTN_COPY: u32 = 45;
pub const NODE_BTN_PIN: u32 = 46;
pub const NODE_BTN_DELETE: u32 = 47;
pub const NODE_BTN_PREVIEW_UP: u32 = 48;
pub const NODE_BTN_PREVIEW_DOWN: u32 = 49;

pub const NODE_CHK_COMPOSE_PIN: u32 = 50;
pub const NODE_BTN_COMPOSE_SAVE_COPY: u32 = 51;
pub const NODE_BTN_COMPOSE_SAVE: u32 = 52;
pub const NODE_BTN_COMPOSE_CANCEL: u32 = 53;

// 60..79: Text inputs
pub const NODE_INPUT_SEARCH: u32 = 60;
pub const NODE_INPUT_COMPOSE: u32 = 61;

// 80..119: Clipboard history list container, visible rows, and row pin checkboxes
pub const NODE_LIST_CLIPS: u32 = 80;
pub const NODE_ROW_BASE: u32 = 81; // 81..=87
pub const NODE_ROW_PIN_BASE: u32 = 91; // 91..=97

// 120..139: Readouts, inspector preview document, and status bar
pub const NODE_READOUT_COUNT: u32 = 120;
pub const NODE_READOUT_DETAIL_HEADER: u32 = 121;
pub const NODE_READOUT_DETAIL_META: u32 = 122;
pub const NODE_DOC_PREVIEW: u32 = 123;
pub const NODE_STATUS: u32 = 125;
pub const NODE_STORAGE_SUMMARY: u32 = 126;

/// Side effect returned by `handle_semantic_act` so bare-metal `main.rs` can execute
/// compositor clipboard IPC while keeping core dispatch 100% pure and host-testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    CaptureClipboard,
    RestoreClipboard {
        id: u64,
        payload: String,
    },
}

pub const fn tab_node_id(tab: FilterTab) -> u32 {
    match tab {
        FilterTab::All => NODE_TAB_ALL,
        FilterTab::Pinned => NODE_TAB_PINNED,
        FilterTab::Code => NODE_TAB_CODE,
        FilterTab::Urls => NODE_TAB_URLS,
        FilterTab::Commands => NODE_TAB_CMDS,
        FilterTab::Text => NODE_TAB_TEXT,
    }
}

const fn node_id_to_tab(node_id: u32) -> Option<FilterTab> {
    match node_id {
        NODE_TAB_ALL => Some(FilterTab::All),
        NODE_TAB_PINNED => Some(FilterTab::Pinned),
        NODE_TAB_CODE => Some(FilterTab::Code),
        NODE_TAB_URLS => Some(FilterTab::Urls),
        NODE_TAB_CMDS => Some(FilterTab::Commands),
        NODE_TAB_TEXT => Some(FilterTab::Text),
        _ => None,
    }
}

pub fn build_semantic_tree(eng: &ClipTrayEngine) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let filtered = eng.filtered_ids();
    let composing = eng.compose.is_some();

    // 1. Toolbar controls
    tree.textbox(
        NODE_INPUT_SEARCH,
        layout::SEARCH_BOX,
        "Search clipboard history",
        &eng.query,
        eng.search_focused && !composing,
    );
    if !eng.query.is_empty() {
        tree.button(
            NODE_BTN_SEARCH_CLEAR,
            layout::SEARCH_CLEAR_BTN,
            "Clear Search",
            true,
            false,
        );
    }
    tree.checkbox(
        NODE_CHK_LIVE_POLL,
        layout::BTN_POLL,
        if eng.poll_enabled {
            "Live Poll"
        } else {
            "Live Poll (Paused)"
        },
        eng.poll_enabled,
        true,
    );
    tree.button(
        NODE_BTN_CAPTURE,
        layout::BTN_CAPTURE,
        "Capture Clipboard",
        true,
        false,
    );
    tree.button(
        NODE_BTN_NEW_CLIP,
        layout::BTN_NEW,
        if composing {
            "Back to Inspector"
        } else {
            "New Clip"
        },
        true,
        composing,
    );
    tree.button(
        NODE_BTN_CLEAR,
        layout::BTN_CLEAR,
        if eng.confirm_clear {
            "Confirm Clear"
        } else {
            "Clear Unpinned"
        },
        true,
        eng.confirm_clear,
    );

    // 2. Filter tabs, match counter, and sort button
    for tab in FilterTab::ALL {
        let count = eng.count_for_tab(tab);
        let label = format!("{} ({count})", tab.label());
        tree.tab(
            tab_node_id(tab),
            layout::tab_rect(tab),
            &label,
            eng.filter == tab,
            false,
        );
    }

    let count_val = format!(
        "Showing {} of {} clip{} ({} pinned)",
        filtered.len(),
        eng.items.len(),
        plural_s(eng.items.len()),
        eng.pinned_count()
    );
    tree.label_val(
        NODE_READOUT_COUNT,
        layout::COUNT_LABEL_RECT,
        "Visible Clips",
        &count_val,
    );
    tree.button(
        NODE_BTN_SORT,
        layout::BTN_SORT,
        eng.sort.label(),
        true,
        false,
    );

    // 3. Clipboard history list and visible rows
    let list_val = if filtered.is_empty() {
        String::from("0 matching clips")
    } else {
        format!(
            "{} matching clip{}, scroll {}",
            filtered.len(),
            plural_s(filtered.len()),
            eng.list_scroll
        )
    };
    tree.list(
        NODE_LIST_CLIPS,
        layout::LIST_PANEL,
        "Clipboard History",
        &list_val,
    );

    if !filtered.is_empty() {
        let start = eng.list_scroll.min(filtered.len().saturating_sub(1));
        let end = (start + VISIBLE_ROWS).min(filtered.len());
        for (slot, &id) in filtered[start..end].iter().enumerate() {
            let Some(item) = eng.get(id) else { continue };
            let display_idx = start + slot + 1;
            let secret = looks_like_secret(&item.text);
            let preview = if secret {
                String::from("[secret redacted]")
            } else {
                item.one_line_preview(36)
            };
            let row_label = format!("#{display_idx} [{}] {preview}", item.kind.badge());
            let mut meta = format!(
                "id:{} {} {}L",
                item.id,
                format_bytes(item.byte_len()),
                item.line_count()
            );
            if item.use_count > 1 {
                meta.push_str(&format!(" {}x", item.use_count));
            }
            if item.pinned {
                meta.push_str(" pinned");
            }
            if eng.active_clip_hash == Some(item.hash) {
                meta.push_str(" active");
            }
            tree.list_item(
                NODE_ROW_BASE + slot as u32,
                layout::row_rect(slot),
                &row_label,
                &meta,
                eng.selected_id == Some(item.id),
            );
            tree.checkbox(
                NODE_ROW_PIN_BASE + slot as u32,
                layout::row_pin_rect(slot),
                &format!("Pin clip #{display_idx}"),
                item.pinned,
                true,
            );
        }
    }

    // 4. Right detail pane (Compose mode vs Inspector mode)
    if let Some(comp) = eng.compose.as_ref() {
        let title = match comp.editing_id {
            Some(id) => format!("Edit Clip #{id}"),
            None => String::from("New Clipboard Snippet"),
        };
        tree.heading(NODE_READOUT_DETAIL_HEADER, layout::INSPECTOR_BADGES, &title);
        let meta = format!(
            "{} char{} · Ctrl+S Save & Copy · Esc Cancel",
            comp.buffer.chars().count(),
            plural_s(comp.buffer.chars().count())
        );
        tree.label_val(
            NODE_READOUT_DETAIL_META,
            layout::INSPECTOR_META,
            "Composer",
            &meta,
        );
        if looks_like_secret(&comp.buffer) {
            tree.password(
                NODE_INPUT_COMPOSE,
                layout::COMPOSE_BOX,
                "Snippet Editor (Secret)",
                true,
            );
        } else {
            tree.textbox(
                NODE_INPUT_COMPOSE,
                layout::COMPOSE_BOX,
                "Snippet Editor",
                &comp.buffer,
                true,
            );
        }
        tree.checkbox(
            NODE_CHK_COMPOSE_PIN,
            layout::COMPOSE_PIN_CHECK,
            "Pin favorite snippet",
            comp.pin_on_save,
            true,
        );
        let can_save = !comp.buffer.trim().is_empty();
        tree.button(
            NODE_BTN_COMPOSE_SAVE_COPY,
            layout::BTN_COMPOSE_SAVE_COPY,
            "Save and Copy",
            can_save,
            false,
        );
        tree.button(
            NODE_BTN_COMPOSE_SAVE,
            layout::BTN_COMPOSE_SAVE,
            "Save Clip",
            can_save,
            false,
        );
        tree.button(
            NODE_BTN_COMPOSE_CANCEL,
            layout::BTN_COMPOSE_CANCEL,
            "Cancel Compose",
            true,
            false,
        );
    } else if let Some(item) = eng.selected_item() {
        let mut hdr = format!("#{} {}", item.id, item.kind.label());
        if item.pinned {
            hdr.push_str(" · PINNED");
        }
        if eng.active_clip_hash == Some(item.hash) {
            hdr.push_str(" · IN CLIPBOARD");
        }
        tree.label_val(
            NODE_READOUT_DETAIL_HEADER,
            layout::INSPECTOR_BADGES,
            "Selected Clip",
            &hdr,
        );

        let lines = item.line_count();
        let words = item.word_count();
        let chars = item.char_count();
        let stats = format!(
            "{lines} line{} · {words} word{} · {chars} char{} · {} · Used {}x",
            plural_s(lines),
            plural_s(words),
            plural_s(chars),
            format_bytes(item.byte_len()),
            item.use_count
        );
        tree.label_val(
            NODE_READOUT_DETAIL_META,
            layout::INSPECTOR_META,
            "Clip Stats",
            &stats,
        );

        if looks_like_secret(&item.text) {
            tree.password(
                NODE_DOC_PREVIEW,
                layout::PREVIEW_BOX,
                &format!("Selected Clip #{} Preview (Secret)", item.id),
                false,
            );
        } else {
            tree.document(
                NODE_DOC_PREVIEW,
                layout::PREVIEW_BOX,
                &format!("Selected Clip #{} Preview", item.id),
                &item.text,
                false,
            );
        }

        let wrapped = wrap_lines(&item.text, PREVIEW_MAX_COLS);
        if wrapped.len() > PREVIEW_VISIBLE_LINES {
            let max_scroll = wrapped.len().saturating_sub(PREVIEW_VISIBLE_LINES);
            tree.button(
                NODE_BTN_PREVIEW_UP,
                layout::PREVIEW_UP_BTN,
                "Scroll Preview Up",
                eng.preview_scroll > 0,
                false,
            );
            tree.button(
                NODE_BTN_PREVIEW_DOWN,
                layout::PREVIEW_DN_BTN,
                "Scroll Preview Down",
                eng.preview_scroll < max_scroll,
                false,
            );
        }

        tree.button(
            NODE_BTN_XFORM_TRIM,
            layout::BTN_XFORM_TRIM,
            "Copy Trim",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_UPPER,
            layout::BTN_XFORM_UPPER,
            "Copy UPPER",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_LOWER,
            layout::BTN_XFORM_LOWER,
            "Copy lower",
            true,
            false,
        );
        tree.button(
            NODE_BTN_XFORM_1LINE,
            layout::BTN_XFORM_1LINE,
            "Copy 1-Line",
            true,
            false,
        );
        tree.button(NODE_BTN_EDIT, layout::BTN_EDIT, "Edit Clip", true, false);
        tree.button(
            NODE_BTN_COPY,
            layout::BTN_COPY,
            "Copy to Clipboard",
            true,
            false,
        );
        tree.button(
            NODE_BTN_PIN,
            layout::BTN_PIN,
            if item.pinned {
                "Unpin Selected"
            } else {
                "Pin Selected"
            },
            true,
            item.pinned,
        );
        tree.button(
            NODE_BTN_DELETE,
            layout::BTN_DELETE,
            "Delete Selected",
            true,
            false,
        );
    } else {
        tree.panel(
            NODE_DOC_PREVIEW,
            layout::PREVIEW_BOX,
            "Selected Clip Preview",
            "No clip selected",
        );
    }

    // 5. Status bar readouts
    tree.label_val(
        NODE_STATUS,
        layout::STATUS_LEFT_RECT,
        "Status",
        &eng.status_msg,
    );
    let save_tag = if eng.saved_ok { "Saved" } else { "Memory" };
    let summary = format!(
        "{} clip{} ({} pinned) · Seq #{} · {save_tag}",
        eng.items.len(),
        plural_s(eng.items.len()),
        eng.pinned_count(),
        eng.clipboard_seq
    );
    tree.label_val(
        NODE_STORAGE_SUMMARY,
        layout::STATUS_RIGHT_RECT,
        "History Summary",
        &summary,
    );

    tree
}

fn clamp_utf8(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out
}

fn scroll_preview_by(eng: &mut ClipTrayEngine, delta: i32) -> SemanticOutcome {
    let Some(item) = eng.selected_item() else {
        return SemanticOutcome::NotFound;
    };
    let total = wrap_lines(&item.text, PREVIEW_MAX_COLS).len();
    if total <= PREVIEW_VISIBLE_LINES {
        return SemanticOutcome::NotFound;
    }
    let max_scroll = total.saturating_sub(PREVIEW_VISIBLE_LINES) as i32;
    let next = (eng.preview_scroll as i32 + delta).clamp(0, max_scroll) as usize;
    eng.preview_scroll = next;
    eng.set_status(
        format!("Preview line {} of {total}", next + 1),
        StatusTone::Neutral,
    );
    SemanticOutcome::Ok
}

pub fn handle_semantic_act(
    eng: &mut ClipTrayEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    if node_id != NODE_BTN_CLEAR {
        eng.confirm_clear = false;
    }

    // Filter tabs
    if let Some(tab) = node_id_to_tab(node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                eng.search_focused = false;
                eng.set_filter(tab, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible list rows
    if (NODE_ROW_BASE..NODE_ROW_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let slot = (node_id - NODE_ROW_BASE) as usize;
        let filtered = eng.filtered_ids();
        let start = if filtered.is_empty() {
            0
        } else {
            eng.list_scroll.min(filtered.len().saturating_sub(1))
        };
        let Some(&id) = filtered.get(start + slot) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                eng.search_focused = false;
                eng.compose = None;
                eng.select_by_id(id, VISIBLE_ROWS);
                eng.set_status(format!("Selected clip #{id}"), StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                eng.search_focused = false;
                eng.compose = None;
                eng.select_by_id(id, VISIBLE_ROWS);
                let Some(item) = eng.get(id).cloned() else {
                    return (SemanticOutcome::NotFound, SemanticEffect::None);
                };
                eng.mark_restored(item.id, &item.text, None);
                (
                    SemanticOutcome::Ok,
                    SemanticEffect::RestoreClipboard {
                        id: item.id,
                        payload: item.text,
                    },
                )
            }
            SemanticAction::Toggle => {
                eng.toggle_pin(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(_) => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Row pin checkboxes
    if (NODE_ROW_PIN_BASE..NODE_ROW_PIN_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let slot = (node_id - NODE_ROW_PIN_BASE) as usize;
        let filtered = eng.filtered_ids();
        let start = if filtered.is_empty() {
            0
        } else {
            eng.list_scroll.min(filtered.len().saturating_sub(1))
        };
        let Some(&id) = filtered.get(start + slot) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.toggle_pin(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => {
                eng.select_by_id(id, VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NODE_INPUT_SEARCH => match action {
            SemanticAction::SetValue(text) => {
                let q = clamp_utf8(text.trim_matches(['\r', '\n']), 96);
                eng.compose = None;
                eng.search_focused = true;
                eng.set_query(q.clone(), VISIBLE_ROWS);
                let count = eng.filtered_ids().len();
                if q.is_empty() {
                    eng.set_status("Search cleared", StatusTone::Neutral);
                } else {
                    eng.set_status(
                        format!("Search \"{q}\" — {count} clip{} matched", plural_s(count)),
                        StatusTone::Neutral,
                    );
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.compose = None;
                eng.search_focused = true;
                eng.set_status("Search focused — type to filter clips", StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SEARCH_CLEAR => {
            if eng.query.is_empty() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.set_query(String::new(), VISIBLE_ROWS);
                    eng.search_focused = true;
                    eng.set_status("Search cleared", StatusTone::Neutral);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_CHK_LIVE_POLL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                eng.poll_enabled = !eng.poll_enabled;
                eng.dirty = true;
                eng.set_status(
                    if eng.poll_enabled {
                        "Live clipboard polling resumed"
                    } else {
                        "Live clipboard polling paused"
                    },
                    StatusTone::Neutral,
                );
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CAPTURE => match action {
            SemanticAction::Invoke => {
                eng.set_status("Capturing system clipboard...", StatusTone::Neutral);
                (SemanticOutcome::Ok, SemanticEffect::CaptureClipboard)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_NEW_CLIP => match action {
            SemanticAction::Invoke => {
                if eng.compose.is_some() {
                    eng.compose = None;
                    eng.set_status("Returned to clip inspector", StatusTone::Neutral);
                } else {
                    eng.open_compose_new();
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_CLEAR => match action {
            SemanticAction::Invoke => {
                eng.press_clear_history(VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        NODE_BTN_SORT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.cycle_sort(VISIBLE_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        // Inspector-only controls
        NODE_BTN_XFORM_TRIM
        | NODE_BTN_XFORM_UPPER
        | NODE_BTN_XFORM_LOWER
        | NODE_BTN_XFORM_1LINE => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            if !matches!(action, SemanticAction::Invoke) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            let kind = match node_id {
                NODE_BTN_XFORM_TRIM => TransformKind::Trim,
                NODE_BTN_XFORM_UPPER => TransformKind::Upper,
                NODE_BTN_XFORM_LOWER => TransformKind::Lower,
                _ => TransformKind::SingleLine,
            };
            let transformed = apply_transform(&item.text, kind);
            if transformed.is_empty() {
                eng.set_status("Transform produced empty text", StatusTone::Warning);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            eng.mark_restored(item.id, &transformed, Some(kind.label()));
            (
                SemanticOutcome::Ok,
                SemanticEffect::RestoreClipboard {
                    id: item.id,
                    payload: transformed,
                },
            )
        }

        NODE_BTN_EDIT => {
            if eng.compose.is_some() || eng.selected_item().is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.open_compose_edit_selected();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_COPY => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    eng.mark_restored(item.id, &item.text, None);
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id: item.id,
                            payload: item.text,
                        },
                    )
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PIN => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(id) = eng.selected_id else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    eng.toggle_pin(id, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_DELETE => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(id) = eng.selected_id else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    eng.delete_item(id, VISIBLE_ROWS);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PREVIEW_UP => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (scroll_preview_by(eng, -3), SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_PREVIEW_DOWN => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => (scroll_preview_by(eng, 3), SemanticEffect::None),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_DOC_PREVIEW => {
            if eng.compose.is_some() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            let Some(item) = eng.selected_item().cloned() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            match action {
                SemanticAction::Focus => {
                    eng.search_focused = false;
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Invoke => {
                    eng.mark_restored(item.id, &item.text, None);
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id: item.id,
                            payload: item.text,
                        },
                    )
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        // Compose-only controls
        NODE_INPUT_COMPOSE => {
            let Some(comp) = eng.compose.as_mut() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::SetValue(text) => {
                    comp.buffer = clamp_utf8(text, 8192);
                    let chars = comp.buffer.chars().count();
                    eng.set_status(
                        format!("Draft updated ({chars} char{})", plural_s(chars)),
                        StatusTone::Neutral,
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_CHK_COMPOSE_PIN => {
            let Some(comp) = eng.compose.as_mut() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    comp.pin_on_save = !comp.pin_on_save;
                    let pinned = comp.pin_on_save;
                    eng.set_status(
                        if pinned {
                            "Will pin snippet on save"
                        } else {
                            "Snippet will be saved unpinned"
                        },
                        StatusTone::Neutral,
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_BTN_COMPOSE_SAVE_COPY | NODE_BTN_COMPOSE_SAVE => {
            let Some(comp) = eng.compose.clone() else {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            };
            if !matches!(action, SemanticAction::Invoke) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            let also_copy = node_id == NODE_BTN_COMPOSE_SAVE_COPY;
            if let Some(id) = eng.save_composed(&comp.buffer, comp.pin_on_save, comp.editing_id) {
                eng.ensure_valid_selection(VISIBLE_ROWS);
                if also_copy {
                    eng.mark_restored(id, &comp.buffer, None);
                    return (
                        SemanticOutcome::Ok,
                        SemanticEffect::RestoreClipboard {
                            id,
                            payload: comp.buffer,
                        },
                    );
                }
            }
            (SemanticOutcome::Ok, SemanticEffect::None)
        }

        NODE_BTN_COMPOSE_CANCEL => {
            if eng.compose.is_none() {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    eng.compose = None;
                    eng.set_status("Cancelled snippet composer", StatusTone::Neutral);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        }

        NODE_LIST_CLIPS => match action {
            SemanticAction::Focus => {
                eng.search_focused = false;
                eng.compose = None;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },

        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{Role, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED};
    use crate::layout::{WIN_H, WIN_W};

    #[test]
    fn semantic_tree_valid_across_default_search_empty_scroll_and_compose_states() {
        let mut eng = ClipTrayEngine::new_with_samples();

        // 1. Default inspector view
        let t_default = build_semantic_tree(&eng);
        t_default.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_default.find(NODE_INPUT_SEARCH).is_some());
        assert!(t_default.find(NODE_BTN_COPY).is_some());
        assert!(t_default.find(NODE_DOC_PREVIEW).is_some());
        assert!(t_default.find(NODE_STATUS).is_some());
        assert!(t_default
            .find(NODE_DOC_PREVIEW)
            .unwrap()
            .value
            .contains("clamp_i32"));

        // 2. Active search query with Clear Search button
        eng.set_query(String::from("cargo"), VISIBLE_ROWS);
        eng.search_focused = true;
        let t_search = build_semantic_tree(&eng);
        t_search.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_search.find(NODE_BTN_SEARCH_CLEAR).is_some());
        assert_ne!(t_search.find(NODE_INPUT_SEARCH).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t_search.find(NODE_INPUT_SEARCH).unwrap().value, "cargo");

        // 3. No matching results (empty state)
        eng.set_query(String::from("zzz_no_match_zzz"), VISIBLE_ROWS);
        let t_empty = build_semantic_tree(&eng);
        t_empty.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_empty.find(NODE_ROW_BASE).is_none());
        assert!(t_empty.find(NODE_BTN_COPY).is_none());
        assert_eq!(t_empty.find(NODE_DOC_PREVIEW).unwrap().value, "No clip selected");

        // 4. Long scrollable clip preview
        eng.set_query(String::new(), VISIBLE_ROWS);
        let long_text = (1..=20)
            .map(|i| format!("Line {i:02}: clipboard content entry"))
            .collect::<alloc::vec::Vec<_>>()
            .join("\n");
        let long_id = eng.save_composed(&long_text, false, None).unwrap();
        eng.select_by_id(long_id, VISIBLE_ROWS);
        let t_scroll = build_semantic_tree(&eng);
        t_scroll.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_scroll.find(NODE_BTN_PREVIEW_UP).is_some());
        assert!(t_scroll.find(NODE_BTN_PREVIEW_DOWN).is_some());

        // 5. Compose New & Edit states
        eng.open_compose_new();
        let t_compose = build_semantic_tree(&eng);
        t_compose.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_compose.find(NODE_INPUT_COMPOSE).is_some());
        assert!(t_compose.find(NODE_BTN_COMPOSE_SAVE_COPY).is_some());
        assert!(t_compose.find(NODE_BTN_COPY).is_none());

        eng.compose = None;
        eng.open_compose_edit_selected();
        let t_edit = build_semantic_tree(&eng);
        t_edit.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(t_edit
            .find(NODE_READOUT_DETAIL_HEADER)
            .unwrap()
            .label
            .starts_with("Edit Clip #"));
    }

    #[test]
    fn semantic_tree_never_leaks_secret_clips_or_compose_secrets() {
        let mut eng = ClipTrayEngine::new_empty();
        let secret_val = "sk-live-SuperSecretToken987654321";
        let id = eng.capture_clipboard(secret_val).unwrap();
        eng.select_by_id(id, VISIBLE_ROWS);

        let tree = build_semantic_tree(&eng);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);

        let preview = tree.find(NODE_DOC_PREVIEW).unwrap();
        assert_eq!(preview.role, Role::Password);
        assert_ne!(preview.states & ST_SECRET, 0);
        assert!(preview.value.is_empty());

        for node in tree.nodes() {
            assert!(
                !node.label.contains("SuperSecretToken") && !node.value.contains("SuperSecretToken"),
                "secret leaked in node {} ('{}' = '{}')",
                node.id,
                node.label,
                node.value
            );
        }

        // Also redact while editing a secret in Compose mode
        eng.open_compose_edit_selected();
        let t_comp = build_semantic_tree(&eng);
        t_comp.assert_valid(WIN_W as i32, WIN_H as i32);
        let editor = t_comp.find(NODE_INPUT_COMPOSE).unwrap();
        assert_eq!(editor.role, Role::Password);
        assert_ne!(editor.states & ST_SECRET, 0);
        assert!(editor.value.is_empty());
    }

    #[test]
    fn semantic_act_handles_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut eng = ClipTrayEngine::new_with_samples();

        // Unknown node ID returns NotFound
        let (out, eff) = handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
        assert_eq!(eff, SemanticEffect::None);

        // Select a filter tab
        let (out, _) = handle_semantic_act(&mut eng, NODE_TAB_URLS, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.filter, FilterTab::Urls);
        let t_urls = build_semantic_tree(&eng);
        assert_ne!(t_urls.find(NODE_TAB_URLS).unwrap().states & ST_SELECTED, 0);

        // Switch back to All
        let (out, _) = handle_semantic_act(&mut eng, NODE_TAB_ALL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.filter, FilterTab::All);

        // SetValue on search textbox filters live
        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_INPUT_SEARCH,
            SemanticAction::SetValue("cargo"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.query, "cargo");
        assert!(eng.search_focused);
        assert!(!eng.filtered_ids().is_empty());

        // Invoke Clear Search button
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.query.is_empty());
        // Calling Clear Search again when query is empty -> NotFound
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SEARCH_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);

        // Toggle Live Poll checkbox
        let poll_before = eng.poll_enabled;
        let (out, _) = handle_semantic_act(&mut eng, NODE_CHK_LIVE_POLL, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.poll_enabled, !poll_before);
        let t_poll = build_semantic_tree(&eng);
        let checked = (t_poll.find(NODE_CHK_LIVE_POLL).unwrap().states & ST_CHECKED) != 0;
        assert_eq!(checked, eng.poll_enabled);

        // Select row #2 and invoke Copy + UPPER transform
        let second_id = eng.filtered_ids()[1];
        let (out, _) = handle_semantic_act(&mut eng, NODE_ROW_BASE + 1, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.selected_id, Some(second_id));

        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::RestoreClipboard { id, .. } if id == second_id));

        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_XFORM_UPPER, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        match eff {
            SemanticEffect::RestoreClipboard { payload, .. } => {
                assert_eq!(payload, eng.get(second_id).unwrap().text.to_uppercase());
            }
            other => panic!("expected RestoreClipboard, got {other:?}"),
        }

        // Toggle pin via row pin checkbox
        let was_pinned = eng.get(second_id).unwrap().pinned;
        let (out, _) = handle_semantic_act(&mut eng, NODE_ROW_PIN_BASE + 1, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.get(second_id).unwrap().pinned, !was_pinned);

        // Compose workflow via semantic actions: New Clip -> SetValue -> Toggle Pin -> Save & Copy
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_NEW_CLIP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_some());

        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_INPUT_COMPOSE,
            SemanticAction::SetValue("semantic test snippet"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut eng, NODE_CHK_COMPOSE_PIN, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, eff) =
            handle_semantic_act(&mut eng, NODE_BTN_COMPOSE_SAVE_COPY, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_none());
        match eff {
            SemanticEffect::RestoreClipboard { id, payload } => {
                assert_eq!(payload, "semantic test snippet");
                assert!(eng.get(id).unwrap().pinned);
            }
            other => panic!("expected RestoreClipboard from compose save, got {other:?}"),
        }

        // Focus search box
        let (out, _) = handle_semantic_act(&mut eng, NODE_INPUT_SEARCH, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.search_focused);

        // Capture clipboard emits CaptureClipboard effect
        let (out, eff) = handle_semantic_act(&mut eng, NODE_BTN_CAPTURE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::CaptureClipboard);

        // Sort cycle, Edit -> Cancel, Pin toggle on inspector, Clear two-step, Delete, and Unsupported
        let sort_before = eng.sort;
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_SORT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_ne!(eng.sort, sort_before);

        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_EDIT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_some());
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_COMPOSE_CANCEL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.compose.is_none());

        let sel_id = eng.selected_id.unwrap();
        let pin_before = eng.get(sel_id).unwrap().pinned;
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_PIN, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.get(sel_id).unwrap().pinned, !pin_before);

        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.confirm_clear);
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_CLEAR, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.confirm_clear);
        assert!(eng.items.iter().all(|it| it.pinned));

        let (out, _) = handle_semantic_act(
            &mut eng,
            NODE_BTN_COPY,
            SemanticAction::SetValue("unsupported"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        let count_before = eng.items.len();
        let (out, _) = handle_semantic_act(&mut eng, NODE_BTN_DELETE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.items.len(), count_before - 1);
    }
}
