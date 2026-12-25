//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` router for HexView.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`),
//! exposing every toolbar control, sidebar tab, interactive bit checkbox, live data
//! inspector readout, structure field, bookmark, file browser item, search/goto input,
//! hex/ASCII buffer document, and status readout using the exact `Layout` rects painted
//! by `ui.rs`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::engine::{
    format_size, parent_home_dir, parse_hex_pattern, truncate_prefix_chars, EditPane,
    HexViewState, Layout, SearchMode, SidebarTab, StatusTone, BOOKMARK_VISIBLE_ROWS, COLS,
    FILE_VISIBLE_ROWS, SAMPLES_DIR, STRUCT_VISIBLE_ROWS,
};
use crate::formats::PresetKind;

// ---------------------------------------------------------------------------
// Stable, globally unique Semantic Node IDs
// ---------------------------------------------------------------------------

// Sidebar Tabs (10..12)
pub const NODE_TAB_INSPECT: u32 = 10;
pub const NODE_TAB_STRUCT: u32 = 11;
pub const NODE_TAB_FILES: u32 = 12;

// Built-in Sample Presets (14..17)
pub const NODE_PRESET_ELF64: u32 = 14;
pub const NODE_PRESET_PE64: u32 = 15;
pub const NODE_PRESET_PNG: u32 = 16;
pub const NODE_PRESET_DATA: u32 = 17;

// Toolbar Actions (30..38)
pub const NODE_SEARCH_MODE_BTN: u32 = 30;
pub const NODE_FIND_BTN: u32 = 31;
pub const NODE_NEXT_BTN: u32 = 32;
pub const NODE_ENDIAN_BTN: u32 = 33;
pub const NODE_UNDO_BTN: u32 = 34;
pub const NODE_REDO_BTN: u32 = 35;
pub const NODE_SAVE_BTN: u32 = 36;
pub const NODE_COPY_BTN: u32 = 37;
pub const NODE_BMK_BTN: u32 = 38;

// Inspect Tab Controls (40..52)
pub const NODE_INSP_ENDIAN_BTN: u32 = 40;
/// 8 interactive bit checkboxes: `41` = bit 7 (MSB) .. `48` = bit 0 (LSB).
pub const NODE_BIT_BASE: u32 = 41;
pub const NODE_QUICK_JUMP_0: u32 = 49;
pub const NODE_QUICK_JUMP_1: u32 = 50;
pub const NODE_APPEND_ROW_BTN: u32 = 51;
pub const NODE_ZERO_SEL_BTN: u32 = 52;

// Struct Tab Controls (53..54)
pub const NODE_BMK_ADD_BTN: u32 = 53;
pub const NODE_BMK_DEL_BTN: u32 = 54;

// Files Tab Controls (55..59, 65)
pub const NODE_FILES_UP_BTN: u32 = 55;
pub const NODE_FILES_HOME_BTN: u32 = 56;
pub const NODE_FILES_SAMPLES_BTN: u32 = 57;
pub const NODE_FILES_NEW_BTN: u32 = 58;
pub const NODE_FILES_SAVEAS_BTN: u32 = 59;
pub const NODE_FILES_REFRESH_BTN: u32 = 65;

// Primary Textbox & Editor Document (60..61)
pub const NODE_SEARCH_INPUT: u32 = 60;
pub const NODE_HEX_DOCUMENT: u32 = 61;

// Dynamic Interactive List Items (80..121)
/// 10 live data inspector rows (`80..=89`).
pub const NODE_INSP_ROW_BASE: u32 = 80;
/// Up to 11 visible parsed structure fields (`90..=100`).
pub const NODE_STRUCT_ROW_BASE: u32 = 90;
/// Up to 6 visible bookmarks (`101..=106`).
pub const NODE_BMK_ROW_BASE: u32 = 101;
/// Up to 15 visible files/directories (`107..=121`).
pub const NODE_FILE_ROW_BASE: u32 = 107;

// Output / Diagnostic / Status Readouts (122..129)
pub const NODE_FORMAT_REGION: u32 = 122;
pub const NODE_STATUS: u32 = 123;
pub const NODE_BUFFER_SUMMARY: u32 = 124;
pub const NODE_INSP_OFFSET: u32 = 125;
pub const NODE_INSP_STATS: u32 = 126;
pub const NODE_STRUCT_SUMMARY: u32 = 127;
pub const NODE_FILES_DIR: u32 = 128;
pub const NODE_HEX_ACTIVE_ROW: u32 = 129;

/// Optional OS-level side effect requested by a semantic action (clipboard/VFS/persistence).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    PersistState,
    SaveBuffer { force_appdata: bool },
    CopySelection,
    CopyInspectorRow(usize),
    RefreshFileList { notify: bool },
    NavigateSamplesDir,
    OpenFileEntry(usize),
}

fn active_row_preview(state: &HexViewState) -> String {
    if state.data.is_empty() {
        return String::from("(empty buffer)");
    }
    let row_start = (state.cursor / COLS) * COLS;
    let end = (row_start + COLS).min(state.data.len());
    let mut out = format!("0x{row_start:08X}:");
    for &b in &state.data[row_start..end] {
        out.push_str(&format!(" {b:02X}"));
    }
    out
}

fn hex_document_summary(state: &HexViewState) -> String {
    if state.data.is_empty() {
        return format!("{} (0 B, empty)", state.file_name);
    }
    let (s, e) = state.selection_range();
    let cur = state.cursor.min(state.data.len() - 1);
    let b = state.data[cur];
    let sel = if e > s {
        format!("sel 0x{s:X}..0x{e:X} ({}B)", e - s + 1)
    } else {
        format!("byte=0x{b:02X}")
    };
    let mut preview = String::new();
    for (i, &v) in state.data[cur..].iter().take(8).enumerate() {
        if i > 0 {
            preview.push(' ');
        }
        preview.push_str(&format!("{v:02X}"));
    }
    format!(
        "{} @0x{cur:04X} {sel} [{}] {preview}",
        state.edit_pane.short(),
        state.endian.short()
    )
}

/// Builds the complete, deterministic OS-native Semantic Tree from `HexViewState`.
pub fn build_semantic_tree(state: &HexViewState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // 1. Sample preset buttons
    for (kind, id, lbl) in [
        (PresetKind::Elf64, NODE_PRESET_ELF64, "Load ELF64 Sample"),
        (PresetKind::Pe64, NODE_PRESET_PE64, "Load PE32+ Sample"),
        (PresetKind::Png, NODE_PRESET_PNG, "Load PNG Sample"),
        (PresetKind::Vectors, NODE_PRESET_DATA, "Load DATA Sample"),
    ] {
        let selected = state.active_preset == Some(kind) && state.disk_path.is_none();
        t.button(id, Layout::preset_btn(kind), lbl, true, selected);
    }

    // 2. Search / Goto controls
    let mode_lbl = format!("Search Mode ({})", state.search_mode.label());
    t.button(NODE_SEARCH_MODE_BTN, Layout::SEARCH_MODE_BTN, &mode_lbl, true, true);
    t.textbox(
        NODE_SEARCH_INPUT,
        Layout::SEARCH_INPUT,
        "Search / Goto Input",
        &state.search_query,
        state.search_focused,
    );
    let find_lbl = if state.search_mode == SearchMode::Goto {
        "Go to Offset"
    } else {
        "Find Pattern"
    };
    t.button(NODE_FIND_BTN, Layout::FIND_BTN, find_lbl, true, false);
    let next_enabled = !state.search_matches.is_empty()
        || (!state.search_query.trim().is_empty() && state.search_mode != SearchMode::Goto)
        || state.search_mode == SearchMode::Goto;
    t.button(NODE_NEXT_BTN, Layout::NEXT_BTN, "Next Match", next_enabled, false);

    // 3. Endianness & edit action buttons
    let endian_lbl = format!("Endianness ({})", state.endian.short());
    t.button(NODE_ENDIAN_BTN, Layout::ENDIAN_BTN, &endian_lbl, true, true);
    t.button(
        NODE_UNDO_BTN,
        Layout::UNDO_BTN,
        "Undo",
        !state.undo_stack.is_empty(),
        false,
    );
    t.button(
        NODE_REDO_BTN,
        Layout::REDO_BTN,
        "Redo",
        !state.redo_stack.is_empty(),
        false,
    );
    t.button(NODE_SAVE_BTN, Layout::SAVE_BTN, "Save File", true, state.is_dirty());
    t.button(
        NODE_COPY_BTN,
        Layout::COPY_BTN,
        "Copy Selected Hex",
        !state.data.is_empty(),
        false,
    );
    let bmk_active = !state.data.is_empty() && state.bookmarks.iter().any(|b| b.offset == state.cursor);
    t.button(
        NODE_BMK_BTN,
        Layout::BMK_BTN,
        "Toggle Bookmark",
        !state.data.is_empty(),
        bmk_active,
    );

    // 4. Primary Hex / ASCII Editor Document + Active Row Readout + Format Footer
    t.label_val(
        NODE_HEX_ACTIVE_ROW,
        Layout::HEX_HEADER,
        "Active Hex Row",
        &active_row_preview(state),
    );
    t.document(
        NODE_HEX_DOCUMENT,
        Layout::HEX_GRID,
        "Hex/ASCII Buffer",
        &hex_document_summary(state),
        !state.search_focused,
    );
    let region_val = if let Some(reg) = state.region_at(state.cursor) {
        format!(
            "{} | {} [0x{:X}..+{}]: {}",
            state.analysis.badge, reg.name, reg.offset, reg.len, reg.value
        )
    } else {
        format!("{} | {}", state.analysis.badge, state.analysis.summary)
    };
    t.label_val(
        NODE_FORMAT_REGION,
        Layout::HEX_FOOTER,
        "Format & Region",
        &region_val,
    );

    // 5. Sidebar Tabs
    t.tab(
        NODE_TAB_INSPECT,
        Layout::sidebar_tab(SidebarTab::Inspect),
        "Inspect Tab",
        state.sidebar_tab == SidebarTab::Inspect,
        false,
    );
    t.tab(
        NODE_TAB_STRUCT,
        Layout::sidebar_tab(SidebarTab::Struct),
        "Struct Tab",
        state.sidebar_tab == SidebarTab::Struct,
        false,
    );
    t.tab(
        NODE_TAB_FILES,
        Layout::sidebar_tab(SidebarTab::Files),
        "Files Tab",
        state.sidebar_tab == SidebarTab::Files,
        false,
    );

    // 6. Active Sidebar Tab Nodes
    match state.sidebar_tab {
        SidebarTab::Inspect => {
            let insp = state.inspect_cursor();
            let hc = Layout::INSP_HEADER_CARD;
            let off_rect = Rect::new(hc.left, hc.top, Layout::INSP_ENDIAN_BADGE.left - 2, hc.bottom);
            let off_val = match insp.byte {
                Some(b) => format!("0x{:08X} (#{}) 0x{b:02X} oct {b:03o}", insp.offset, insp.offset),
                None => format!("0x{:08X} (empty)", insp.offset),
            };
            t.label_val(NODE_INSP_OFFSET, off_rect, "Cursor Offset", &off_val);

            let insp_end_lbl = format!("Inspector Byte Order ({})", state.endian.label());
            t.button(
                NODE_INSP_ENDIAN_BTN,
                Layout::INSP_ENDIAN_BADGE,
                &insp_end_lbl,
                true,
                true,
            );

            let byte_val = insp.byte.unwrap_or(0);
            let has_data = !state.data.is_empty();
            for i in 0..8usize {
                let bit = (7 - i) as u8;
                let mask = 1u8 << bit;
                let checked = (byte_val & mask) != 0;
                let lbl = format!("Bit {bit} (0x{mask:02X})");
                t.checkbox(NODE_BIT_BASE + (i as u32), Layout::bit_box(i), &lbl, checked, has_data);
            }

            let (sel_s, sel_e) = state.selection_range();
            let sel_len = if has_data { sel_e - sel_s + 1 } else { 0 };
            for r in 0..10usize {
                let (name, val, span) = insp.row_entry(r);
                let lbl = format!("Inspector {name}");
                let selected = has_data && sel_s == state.cursor && sel_len == span && span > 1;
                t.list_item(
                    NODE_INSP_ROW_BASE + (r as u32),
                    Layout::insp_row(r),
                    &lbl,
                    val,
                    selected,
                );
            }

            let stats_val = format!(
                "{} | CRC32 0x{:08X} | Sum8 {:02X} XOR8 {:02X} ASC {}% Null {}%",
                insp.scope_label, insp.crc32, insp.sum8, insp.xor8, insp.ascii_pct, insp.null_pct
            );
            t.label_val(NODE_INSP_STATS, Layout::INSP_STATS_CARD, "Checksum & Stats", &stats_val);

            for (slot, nid) in [(0usize, NODE_QUICK_JUMP_0), (1usize, NODE_QUICK_JUMP_1)] {
                let region = state.quick_jump_region(slot);
                let lbl = match region {
                    Some(r) => format!("Jump {}: {}", slot + 1, truncate_prefix_chars(&r.name, 24)),
                    None => format!("Jump {}: None", slot + 1),
                };
                t.button(nid, Layout::quick_jump_btn(slot), &lbl, region.is_some(), false);
            }
            t.button(NODE_APPEND_ROW_BTN, Layout::APPEND_ROW_BTN, "Append +16 Bytes", true, false);
            t.button(
                NODE_ZERO_SEL_BTN,
                Layout::ZERO_SEL_BTN,
                "Zero Selection",
                !state.data.is_empty(),
                false,
            );
        }
        SidebarTab::Struct => {
            let hdr_rect = Rect::from_xywh(594, 102, 228, 18);
            let sum_val = format!(
                "{} fields, {} bookmarks",
                state.analysis.regions.len(),
                state.bookmarks.len()
            );
            t.label_val(NODE_STRUCT_SUMMARY, hdr_rect, "Parsed Structure Summary", &sum_val);

            for vis in 0..STRUCT_VISIBLE_ROWS {
                let idx = state.struct_scroll + vis;
                let Some(reg) = state.analysis.regions.get(idx) else {
                    break;
                };
                let active = state.cursor >= reg.offset && state.cursor < reg.offset + reg.len;
                let lbl = format!("Field {}: {}", idx + 1, truncate_prefix_chars(&reg.name, 36));
                let val = format!("0x{:04X} (+{}B) {}", reg.offset, reg.len, reg.value);
                t.list_item(
                    NODE_STRUCT_ROW_BASE + (vis as u32),
                    Layout::struct_row(vis),
                    &lbl,
                    &val,
                    active,
                );
            }

            t.button(
                NODE_BMK_ADD_BTN,
                Layout::BMK_ADD_BTN,
                "Add Bookmark",
                !state.data.is_empty(),
                false,
            );
            t.button(
                NODE_BMK_DEL_BTN,
                Layout::BMK_DEL_BTN,
                "Delete Bookmark",
                state.selected_bookmark.is_some(),
                false,
            );

            for vis in 0..BOOKMARK_VISIBLE_ROWS {
                let Some(bm) = state.bookmarks.get(vis) else {
                    break;
                };
                let sel = state.selected_bookmark == Some(vis);
                let lbl = format!("Bookmark {}: {}", vis + 1, truncate_prefix_chars(&bm.label, 36));
                let val = format!("0x{:04X} ({} B)", bm.offset, bm.len);
                t.list_item(
                    NODE_BMK_ROW_BASE + (vis as u32),
                    Layout::bookmark_row(vis),
                    &lbl,
                    &val,
                    sel,
                );
            }
        }
        SidebarTab::Files => {
            t.label_val(
                NODE_FILES_DIR,
                Layout::FILES_PATH_BOX,
                "Current Directory",
                &state.browse_dir,
            );
            t.button(
                NODE_FILES_UP_BTN,
                Layout::FILES_UP_BTN,
                "Parent Directory (Up)",
                state.browse_dir != "/home",
                false,
            );
            t.button(NODE_FILES_HOME_BTN, Layout::FILES_HOME_BTN, "Open /home", true, false);
            t.button(
                NODE_FILES_SAMPLES_BTN,
                Layout::FILES_SAMPLES_BTN,
                "Open Samples",
                true,
                false,
            );
            t.button(NODE_FILES_NEW_BTN, Layout::FILES_NEW_BTN, "New Empty Buffer", true, false);

            for vis in 0..FILE_VISIBLE_ROWS {
                let idx = state.file_scroll + vis;
                let Some(ent) = state.file_entries.get(idx) else {
                    break;
                };
                let is_open = !ent.is_dir && state.file_name.eq_ignore_ascii_case(&ent.name);
                let prefix = if ent.is_dir { "Dir" } else { "File" };
                let lbl = format!("{prefix} {}: {}", idx + 1, truncate_prefix_chars(&ent.name, 40));
                let val = if ent.is_dir {
                    String::from("Directory")
                } else {
                    format_size(ent.size)
                };
                t.list_item(
                    NODE_FILE_ROW_BASE + (vis as u32),
                    Layout::file_row(vis),
                    &lbl,
                    &val,
                    is_open,
                );
            }

            t.button(
                NODE_FILES_SAVEAS_BTN,
                Layout::FILES_SAVEAS_BTN,
                "Save to /home",
                true,
                state.is_dirty(),
            );
            t.button(
                NODE_FILES_REFRESH_BTN,
                Layout::FILES_REFRESH_BTN,
                "Refresh Files",
                true,
                false,
            );
        }
    }

    // 7. Bottom Status Bar (split into Status message + Buffer Summary)
    let sb = Layout::STATUSBAR;
    let status_rect = Rect::new(sb.left, sb.top, sb.right - 262, sb.bottom);
    let summary_rect = Rect::new(sb.right - 260, sb.top, sb.right, sb.bottom);
    t.label_val(NODE_STATUS, status_rect, "Status", &state.status_msg);

    let (s, e) = state.selection_range();
    let sel_info = if !state.data.is_empty() && e > s {
        format!("Sel {}B @0x{s:X}", e - s + 1)
    } else {
        format!("0x{:04X}/{}", state.cursor, format_size(state.data.len() as u64))
    };
    let dirty_txt = if state.is_dirty() { "MOD" } else { "OK" };
    let match_info = if !state.search_matches.is_empty() {
        format!(
            " | Match {}/{}",
            state.active_match.map(|i| i + 1).unwrap_or(1),
            state.search_matches.len()
        )
    } else {
        String::new()
    };
    let summary_val = format!(
        "{} | {sel_info} | {} | {} | {dirty_txt}{match_info}",
        state.file_name,
        state.edit_pane.short(),
        state.endian.short(),
    );
    t.label_val(NODE_BUFFER_SUMMARY, summary_rect, "Buffer Summary", &summary_val);

    t
}

/// Pure host-testable entry point for direct `OP_SEMANTIC_ACT` dispatch.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut HexViewState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

/// Dispatches a semantic action against `HexViewState` and returns `(outcome, optional OS effect)`.
pub fn handle_semantic_act_with_effect(
    state: &mut HexViewState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<SemanticEffect>) {
    let ok = |eff: Option<SemanticEffect>| (SemanticOutcome::Ok, eff);
    let unsup = || (SemanticOutcome::Unsupported, None);
    let not_found = || (SemanticOutcome::NotFound, None);

    // Read-only labels/readouts exist (when visible) but do not accept mutations.
    match node_id {
        NODE_FORMAT_REGION | NODE_STATUS | NODE_BUFFER_SUMMARY | NODE_HEX_ACTIVE_ROW => {
            return unsup();
        }
        NODE_INSP_OFFSET | NODE_INSP_STATS => {
            return if state.sidebar_tab == SidebarTab::Inspect {
                unsup()
            } else {
                not_found()
            };
        }
        NODE_STRUCT_SUMMARY => {
            return if state.sidebar_tab == SidebarTab::Struct {
                unsup()
            } else {
                not_found()
            };
        }
        NODE_FILES_DIR => {
            return if state.sidebar_tab == SidebarTab::Files {
                unsup()
            } else {
                not_found()
            };
        }
        _ => {}
    }

    match node_id {
        // --- Sample Presets ---
        NODE_PRESET_ELF64 | NODE_PRESET_PE64 | NODE_PRESET_PNG | NODE_PRESET_DATA => {
            let kind = match node_id {
                NODE_PRESET_ELF64 => PresetKind::Elf64,
                NODE_PRESET_PE64 => PresetKind::Pe64,
                NODE_PRESET_PNG => PresetKind::Png,
                _ => PresetKind::Vectors,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.search_focused = false;
                    state.load_preset(kind, None);
                    state.dirty_state_persist = true;
                    ok(Some(SemanticEffect::PersistState))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        // --- Sidebar Tabs ---
        NODE_TAB_INSPECT | NODE_TAB_STRUCT | NODE_TAB_FILES => {
            let tab = match node_id {
                NODE_TAB_INSPECT => SidebarTab::Inspect,
                NODE_TAB_STRUCT => SidebarTab::Struct,
                _ => SidebarTab::Files,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.search_focused = false;
                    state.sidebar_tab = tab;
                    let name = match tab {
                        SidebarTab::Inspect => "Inspect",
                        SidebarTab::Struct => "Struct",
                        SidebarTab::Files => "Files",
                    };
                    state.set_status(StatusTone::Info, format!("Switched sidebar to {name} tab"));
                    let eff = if tab == SidebarTab::Files {
                        Some(SemanticEffect::RefreshFileList { notify: false })
                    } else {
                        None
                    };
                    ok(eff)
                }
                _ => unsup(),
            }
        }

        // --- Toolbar Search / Goto ---
        NODE_SEARCH_MODE_BTN => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.search_mode = state.search_mode.next();
                state.search_matches.clear();
                state.active_match = None;
                if !state.search_query.is_empty() && state.search_mode != SearchMode::Goto {
                    state.run_search(true);
                } else {
                    state.set_status(
                        StatusTone::Info,
                        format!("Search mode: {}", state.search_mode.label()),
                    );
                }
                ok(None)
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_SEARCH_INPUT => match action {
            SemanticAction::SetValue(text) => {
                let clean: String = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect();
                state.search_query = clean;
                state.search_focused = true;
                if state.search_query.trim().is_empty() {
                    state.search_matches.clear();
                    state.active_match = None;
                    state.set_status(StatusTone::Info, "Cleared search query");
                } else {
                    state.run_search(true);
                }
                ok(None)
            }
            SemanticAction::Focus => {
                state.search_focused = true;
                state.set_status(
                    StatusTone::Info,
                    format!(
                        "{} mode — type pattern and press Enter",
                        state.search_mode.label()
                    ),
                );
                ok(None)
            }
            SemanticAction::Invoke => {
                state.search_focused = true;
                state.run_search(true);
                ok(None)
            }
            _ => unsup(),
        },

        NODE_FIND_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                state.run_search(true);
                ok(None)
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_NEXT_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                state.next_match();
                ok(None)
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        // --- Endianness, Undo/Redo, Save, Copy, Bookmark ---
        NODE_ENDIAN_BTN => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.search_focused = false;
                state.endian = state.endian.toggle();
                state.dirty_state_persist = true;
                state.set_status(
                    StatusTone::Info,
                    format!("Byte order set to {}", state.endian.label()),
                );
                ok(Some(SemanticEffect::PersistState))
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_UNDO_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                if state.undo() {
                    ok(None)
                } else {
                    unsup()
                }
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_REDO_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                if state.redo() {
                    ok(None)
                } else {
                    unsup()
                }
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_SAVE_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                state.set_status(StatusTone::Info, format!("Saving {}...", state.file_name));
                ok(Some(SemanticEffect::SaveBuffer {
                    force_appdata: false,
                }))
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_COPY_BTN => match action {
            SemanticAction::Invoke => {
                state.search_focused = false;
                if state.data.is_empty() {
                    return unsup();
                }
                let (s, e) = state.selection_range();
                state.set_status(
                    StatusTone::Ok,
                    format!("Copied {} hex byte(s) to clipboard", e - s + 1),
                );
                ok(Some(SemanticEffect::CopySelection))
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        NODE_BMK_BTN => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.search_focused = false;
                if state.data.is_empty() {
                    return unsup();
                }
                state.toggle_bookmark_at_cursor();
                ok(Some(SemanticEffect::PersistState))
            }
            SemanticAction::Focus => {
                state.search_focused = false;
                ok(None)
            }
            _ => unsup(),
        },

        // --- Primary Hex / ASCII Buffer Document ---
        NODE_HEX_DOCUMENT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.search_focused = false;
                state.set_status(
                    StatusTone::Info,
                    format!(
                        "Focused {} editor @ 0x{:04X}",
                        state.edit_pane.short(),
                        state.cursor
                    ),
                );
                ok(None)
            }
            SemanticAction::Toggle => {
                state.search_focused = false;
                state.edit_pane = state.edit_pane.toggle();
                state.low_nibble = false;
                state.set_status(
                    StatusTone::Info,
                    format!("Active edit pane: {}", state.edit_pane.short()),
                );
                ok(None)
            }
            SemanticAction::SetValue(text) => {
                state.search_focused = false;
                if state.data.is_empty() {
                    return unsup();
                }
                match state.edit_pane {
                    EditPane::Hex => match parse_hex_pattern(text) {
                        Ok(pat) if !pat.is_empty() && pat.iter().all(|b| b.is_some()) => {
                            let bytes: Vec<u8> = pat.into_iter().flatten().collect();
                            if state.patch_bytes_at_cursor(&bytes) {
                                ok(None)
                            } else {
                                unsup()
                            }
                        }
                        _ => {
                            state.set_status(
                                StatusTone::Error,
                                "Invalid hex bytes for patch (expected e.g. '90 90')",
                            );
                            unsup()
                        }
                    },
                    EditPane::Ascii => {
                        let bytes = text.as_bytes();
                        if bytes.is_empty() {
                            return unsup();
                        }
                        if state.patch_bytes_at_cursor(bytes) {
                            ok(None)
                        } else {
                            unsup()
                        }
                    }
                }
            }
            _ => unsup(),
        },

        // --- Inspect Tab Interactive Controls ---
        NODE_INSP_ENDIAN_BTN => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.search_focused = false;
                    state.endian = state.endian.toggle();
                    state.dirty_state_persist = true;
                    state.set_status(
                        StatusTone::Info,
                        format!("Byte order set to {}", state.endian.label()),
                    );
                    ok(Some(SemanticEffect::PersistState))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        id if (NODE_BIT_BASE..NODE_BIT_BASE + 8).contains(&id) => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            let i = (id - NODE_BIT_BASE) as usize;
            let bit = (7 - i) as u8;
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.toggle_bit(bit) {
                        ok(None)
                    } else {
                        unsup()
                    }
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        id if (NODE_INSP_ROW_BASE..NODE_INSP_ROW_BASE + 10).contains(&id) => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            let row = (id - NODE_INSP_ROW_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.search_focused = false;
                    let insp = state.inspect_cursor();
                    let (label, val, span) = insp.row_entry(row);
                    if val == "--" {
                        return unsup();
                    }
                    let val_owned = String::from(val);
                    let off = state.cursor;
                    state.select_span(off, span);
                    state.set_status(
                        StatusTone::Ok,
                        format!("Selected {label} ({span} B) & copied: {val_owned}"),
                    );
                    ok(Some(SemanticEffect::CopyInspectorRow(row)))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_QUICK_JUMP_0 | NODE_QUICK_JUMP_1 => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            let slot = if node_id == NODE_QUICK_JUMP_0 { 0 } else { 1 };
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if let Some(r) = state.quick_jump_region(slot).cloned() {
                        state.select_span(r.offset, r.len);
                        state.set_status(
                            StatusTone::Ok,
                            format!("Jumped to {} @ 0x{:04X} ({} B)", r.name, r.offset, r.len),
                        );
                        ok(None)
                    } else {
                        unsup()
                    }
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_APPEND_ROW_BTN => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.append_row() {
                        ok(None)
                    } else {
                        unsup()
                    }
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_ZERO_SEL_BTN => {
            if state.sidebar_tab != SidebarTab::Inspect {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.data.is_empty() {
                        return unsup();
                    }
                    let _ = state.zero_selection();
                    ok(None)
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        // --- Struct Tab Interactive Controls ---
        NODE_BMK_ADD_BTN => {
            if state.sidebar_tab != SidebarTab::Struct {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.data.is_empty() {
                        return unsup();
                    }
                    state.toggle_bookmark_at_cursor();
                    ok(Some(SemanticEffect::PersistState))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_BMK_DEL_BTN => {
            if state.sidebar_tab != SidebarTab::Struct {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.selected_bookmark.is_none() {
                        return unsup();
                    }
                    state.delete_selected_bookmark();
                    ok(Some(SemanticEffect::PersistState))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        id if (NODE_STRUCT_ROW_BASE..NODE_STRUCT_ROW_BASE + STRUCT_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            if state.sidebar_tab != SidebarTab::Struct {
                return not_found();
            }
            let vis = (id - NODE_STRUCT_ROW_BASE) as usize;
            let idx = state.struct_scroll + vis;
            let Some(r) = state.analysis.regions.get(idx).cloned() else {
                return not_found();
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.search_focused = false;
                    state.select_span(r.offset, r.len);
                    state.set_status(
                        StatusTone::Ok,
                        format!("{} [0x{:04X}..+{}]: {}", r.name, r.offset, r.len, r.value),
                    );
                    ok(None)
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        id if (NODE_BMK_ROW_BASE..NODE_BMK_ROW_BASE + BOOKMARK_VISIBLE_ROWS as u32)
            .contains(&id) =>
        {
            if state.sidebar_tab != SidebarTab::Struct {
                return not_found();
            }
            let vis = (id - NODE_BMK_ROW_BASE) as usize;
            let Some(bm) = state.bookmarks.get(vis).cloned() else {
                return not_found();
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.search_focused = false;
                    state.selected_bookmark = Some(vis);
                    state.select_span(bm.offset, bm.len);
                    state.set_status(
                        StatusTone::Ok,
                        format!("Jumped to bookmark '{}' @ 0x{:04X}", bm.label, bm.offset),
                    );
                    ok(None)
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        // --- Files Tab Interactive Controls ---
        NODE_FILES_UP_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    if state.browse_dir == "/home" {
                        return unsup();
                    }
                    state.browse_dir = parent_home_dir(&state.browse_dir);
                    state.file_scroll = 0;
                    state.dirty_state_persist = true;
                    state.set_status(StatusTone::Info, format!("Directory: {}", state.browse_dir));
                    ok(Some(SemanticEffect::RefreshFileList { notify: true }))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_FILES_HOME_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    state.browse_dir = String::from("/home");
                    state.file_scroll = 0;
                    state.dirty_state_persist = true;
                    state.set_status(StatusTone::Info, "Directory: /home");
                    ok(Some(SemanticEffect::RefreshFileList { notify: true }))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_FILES_SAMPLES_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    state.browse_dir = String::from(SAMPLES_DIR);
                    state.file_scroll = 0;
                    state.dirty_state_persist = true;
                    state.set_status(StatusTone::Info, format!("Directory: {SAMPLES_DIR}"));
                    ok(Some(SemanticEffect::NavigateSamplesDir))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_FILES_NEW_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    state.new_empty_buffer(256);
                    ok(None)
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_FILES_SAVEAS_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    state.set_status(StatusTone::Info, format!("Saving {} to /home...", state.file_name));
                    ok(Some(SemanticEffect::SaveBuffer {
                        force_appdata: true,
                    }))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        NODE_FILES_REFRESH_BTN => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Invoke => {
                    state.search_focused = false;
                    state.set_status(StatusTone::Info, format!("Refreshing {}...", state.browse_dir));
                    ok(Some(SemanticEffect::RefreshFileList { notify: true }))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        id if (NODE_FILE_ROW_BASE..NODE_FILE_ROW_BASE + FILE_VISIBLE_ROWS as u32).contains(&id) => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            let vis = (id - NODE_FILE_ROW_BASE) as usize;
            let idx = state.file_scroll + vis;
            let Some(ent) = state.file_entries.get(idx).cloned() else {
                return not_found();
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.search_focused = false;
                    state.set_status(StatusTone::Info, format!("Opening {}...", ent.name));
                    ok(Some(SemanticEffect::OpenFileEntry(idx)))
                }
                SemanticAction::Focus => {
                    state.search_focused = false;
                    ok(None)
                }
                _ => unsup(),
            }
        }

        _ => not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};
    use crate::engine::{Endian, FileEntry, WIN_H, WIN_W};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive semantic label '{}' (node {})",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_tabs_presets_and_empty_state() {
        let mut st = HexViewState::new_default();

        // 1. Default ELF64 + Inspect tab
        let t_default = build_semantic_tree(&st);
        t_default.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
        assert!(t_default.find(NODE_STATUS).unwrap().value.contains("ELF64"));
        assert!(t_default.find(NODE_INSP_ROW_BASE).unwrap().value.contains("0x7F"));
        assert!(t_default.find(NODE_INSP_STATS).unwrap().value.contains("CRC32"));
        assert_ne!(t_default.find(NODE_BIT_BASE + 1).unwrap().states & ST_CHECKED, 0);
        assert_eq!(t_default.find(NODE_BIT_BASE).unwrap().states & ST_CHECKED, 0);

        // 2. Struct tab (ELF64 parsed fields + bookmarks)
        st.sidebar_tab = SidebarTab::Struct;
        let t_struct = build_semantic_tree(&st);
        t_struct.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_struct);
        assert!(t_struct.find(NODE_STRUCT_ROW_BASE).unwrap().label.contains("e_ident.magic"));
        assert!(t_struct.find(NODE_BMK_ROW_BASE).unwrap().label.contains("ELF64 Ident"));

        // 3. Files tab with realistic entries (including multibyte UTF-8 dir name)
        st.sidebar_tab = SidebarTab::Files;
        st.browse_dir = String::from("/home/.appdata/hexview/samples");
        st.file_entries = vec![
            FileEntry { name: String::from("문서_폴더"), is_dir: true, size: 0 },
            FileEntry { name: String::from("elf64_demo.elf"), is_dir: false, size: 384 },
            FileEntry { name: String::from("sample_icon.png"), is_dir: false, size: 196 },
        ];
        let t_files = build_semantic_tree(&st);
        t_files.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_files);
        assert!(t_files.find(NODE_FILES_DIR).unwrap().value.contains("samples"));
        assert!(t_files.find(NODE_FILE_ROW_BASE).unwrap().label.contains("문서_폴더"));

        // 4. All other presets (PE32+, PNG, DATA)
        st.sidebar_tab = SidebarTab::Inspect;
        for kind in [PresetKind::Pe64, PresetKind::Png, PresetKind::Vectors] {
            st.load_preset(kind, None);
            let t = build_semantic_tree(&st);
            t.assert_valid(WIN_W as i32, WIN_H as i32);
            assert_unique_interactive_labels(&t);
        }

        // 5. Empty buffer edge case
        st.load_buffer(String::from("empty.bin"), None, None, Vec::new());
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_empty);
    }

    #[test]
    fn semantic_act_supports_invoke_select_toggle_set_value_focus_and_not_found() {
        let mut st = HexViewState::new_default();

        // Unknown node ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab node ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BMK_ADD_BTN, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Invoke preset button -> loads PE32+
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PRESET_PE64, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_preset, Some(PresetKind::Pe64));
        assert!(st.analysis.badge.contains("PE32+"));

        // Invoke DATA preset & SetValue on Search Input in GOTO mode
        assert_eq!(
            handle_semantic_act(&mut st, NODE_PRESET_DATA, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        // Cycle Search Mode: HEX -> TXT -> GOTO
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEARCH_MODE_BTN, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search_mode, SearchMode::Text);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEARCH_MODE_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search_mode, SearchMode::Goto);

        // SetValue on Search/Goto textbox jumps cursor directly to 0x10 (f32 pi)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_SEARCH_INPUT, SemanticAction::SetValue("0x10")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0x10);
        let t_pi = build_semantic_tree(&st);
        assert_eq!(t_pi.find(NODE_INSP_ROW_BASE + 7).unwrap().value, "3.141593");
        assert_ne!(t_pi.find(NODE_SEARCH_INPUT).unwrap().states & ST_FOCUSED, 0);

        // Focus Hex Document clears search focus; Toggle switches to ASCII pane & back
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert!(!st.search_focused);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.edit_pane, EditPane::Ascii);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.edit_pane, EditPane::Hex);

        // Toggle Endianness
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ENDIAN_BTN, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.endian, Endian::Big);

        // Toggle MSB bit (bit 7 = NODE_BIT_BASE) & Undo via semantic Invoke
        let orig = st.data[0x10];
        assert_eq!(
            handle_semantic_act(&mut st, NODE_BIT_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0x10], orig ^ 0x80);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_UNDO_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0x10], orig);

        // Patch bytes directly via Hex Document SetValue and Undo
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::SetValue("90 90")),
            SemanticOutcome::Ok
        );
        assert_eq!(&st.data[0x10..0x12], &[0x90, 0x90]);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_UNDO_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0x10], orig);

        // Select Struct tab & Select a parsed structure field
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_STRUCT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_tab, SidebarTab::Struct);
        let t_st = build_semantic_tree(&st);
        assert_ne!(t_st.find(NODE_TAB_STRUCT).unwrap().states & ST_SELECTED, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STRUCT_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0);

        // Read-only Status node returns Unsupported (not NotFound)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
    }

    #[test]
    fn utf8_truncation_helpers_are_char_boundary_safe() {
        let s = "/home/사용자/매우긴한글디렉토리이름/samples";
        let pre = truncate_prefix_chars(s, 10);
        assert_eq!(pre.chars().count(), 10);
        let suf = crate::engine::truncate_suffix_chars(s, 12);
        assert_eq!(suf.chars().count(), 12);
        assert!(suf.ends_with("samples"));
    }

    #[test]
    fn semantic_act_covers_inspect_tools_bookmarks_and_files_tab() {
        let mut st = HexViewState::new_default();
        let fp_initial = build_semantic_tree(&st).fingerprint();

        // Inspector row Select selects span & emits CopyInspectorRow effect
        let (out, eff) =
            handle_semantic_act_with_effect(&mut st, NODE_INSP_ROW_BASE + 3, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::CopyInspectorRow(3)));
        assert_eq!(st.selection_range(), (0, 3));

        // Copy Selected Hex emits CopySelection
        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_COPY_BTN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::CopySelection));

        // Quick Jump 1 jumps to e_entry (0x18)
        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUICK_JUMP_0, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0x18);

        // Append +16 Bytes grows buffer from 384 -> 400 and changes tree fingerprint
        let prev_len = st.data.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_APPEND_ROW_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data.len(), prev_len + 16);
        assert_ne!(build_semantic_tree(&st).fingerprint(), fp_initial);

        // Zero Selection on non-zero byte zeroes it
        st.set_cursor(0, false);
        assert_eq!(st.data[0], 0x7F);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ZERO_SEL_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0], 0x00);

        // Struct tab: Add Bookmark at 0x40, jump to bookmark, delete bookmark
        assert_eq!(
            handle_semantic_act(&mut st, NODE_TAB_STRUCT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        st.set_cursor(0x40, false);
        let bmk_before = st.bookmarks.len();
        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_BMK_ADD_BTN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::PersistState));
        assert_eq!(st.bookmarks.len(), bmk_before + 1);

        assert_eq!(
            handle_semantic_act(&mut st, NODE_BMK_ROW_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_bookmark, Some(0));
        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_BMK_DEL_BTN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::PersistState));
        assert_eq!(st.bookmarks.len(), bmk_before);

        // Files tab: navigation, new empty buffer, Save to /home, open file entry
        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_TAB_FILES, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::RefreshFileList { notify: false }));
        st.file_entries = vec![FileEntry {
            name: String::from("demo.bin"),
            is_dir: false,
            size: 128,
        }];
        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_FILE_ROW_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::OpenFileEntry(0)));
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FILE_ROW_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FILES_NEW_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data.len(), 256);
        assert_eq!(st.file_name, "untitled.bin");
        let (out, eff) =
            handle_semantic_act_with_effect(&mut st, NODE_FILES_SAVEAS_BTN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::SaveBuffer { force_appdata: true }));

        let t_final = build_semantic_tree(&st);
        t_final.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_final);
    }
}
