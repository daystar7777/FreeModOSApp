//! OS-Native Semantic Control v3 tree builder, declarative command schema, and direct
//! `OP_SEMANTIC_ACT` router for HexView.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`),
//! exposing `NID_APP_CTL` (`id=1`), every toolbar control, sidebar tab, interactive bit
//! checkbox, live data inspector table, structure scroll area, bookmark list, file browser
//! scroll area, search/goto input, hex/ASCII buffer document, hex scrollbar slider, and
//! status readouts using the exact `Layout` rects painted by `ui.rs`.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::engine::{
    format_size, parent_home_dir, parse_hex_pattern, parse_offset, sanitize_home_dir,
    truncate_prefix_chars, EditPane, Endian, HexViewState, Layout, SearchMode, SidebarTab,
    StatusTone, BOOKMARK_VISIBLE_ROWS, COLS, FILE_VISIBLE_ROWS, SAMPLES_DIR, STRUCT_VISIBLE_ROWS,
    VISIBLE_ROWS,
};
use crate::formats::PresetKind;

// ---------------------------------------------------------------------------
// Stable, globally unique Semantic Node IDs (`NID_APP_CTL = 1` reserved)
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

// Primary Textbox, Editor Document, Scrollbar Slider, & List/ScrollArea Containers (60..69)
pub const NODE_SEARCH_INPUT: u32 = 60;
pub const NODE_HEX_DOCUMENT: u32 = 61;
pub const NODE_HEX_SCROLLBAR: u32 = 62;
pub const NODE_INSP_LIST: u32 = 66;
pub const NODE_STRUCT_SCROLL: u32 = 67;
pub const NODE_BMK_LIST: u32 = 68;
pub const NODE_FILES_SCROLL: u32 = 69;

// Dynamic Interactive List Items (80..121)
/// 10 live data inspector rows (`80..=89`), parented to `NODE_INSP_LIST`.
pub const NODE_INSP_ROW_BASE: u32 = 80;
/// Up to 11 visible parsed structure fields (`90..=100`), parented to `NODE_STRUCT_SCROLL`.
pub const NODE_STRUCT_ROW_BASE: u32 = 90;
/// Up to 6 visible bookmarks (`101..=106`), parented to `NODE_BMK_LIST`.
pub const NODE_BMK_ROW_BASE: u32 = 101;
/// Up to 15 visible files/directories (`107..=121`), parented to `NODE_FILES_SCROLL`.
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

/// Complete declarative Semantic Control v3 command surface exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<elf64|pe64|png|data>",
        summary: "Load built-in binary sample preset",
    },
    CommandSpec {
        verb: "tab",
        args: "<inspect|struct|files>",
        summary: "Switch sidebar panel tab",
    },
    CommandSpec {
        verb: "goto",
        args: "<OFFSET>",
        summary: "Jump cursor to hex or decimal offset",
    },
    CommandSpec {
        verb: "select",
        args: "<OFFSET> <LEN> | all",
        summary: "Select byte span or entire buffer",
    },
    CommandSpec {
        verb: "search.mode",
        args: "<hex|text|goto|next>",
        summary: "Set or cycle search/goto mode",
    },
    CommandSpec {
        verb: "search",
        args: "<PATTERN>",
        summary: "Find hex pattern (?? wildcard) or text",
    },
    CommandSpec {
        verb: "search.next",
        args: "",
        summary: "Jump to next search match",
    },
    CommandSpec {
        verb: "pane",
        args: "<hex|ascii|toggle>",
        summary: "Switch active HEX or ASCII edit pane",
    },
    CommandSpec {
        verb: "patch",
        args: "<HEX_BYTES>",
        summary: "Patch hex bytes at cursor",
    },
    CommandSpec {
        verb: "write.ascii",
        args: "<TEXT>",
        summary: "Write ASCII bytes at cursor",
    },
    CommandSpec {
        verb: "bit.toggle",
        args: "<0..7>",
        summary: "Flip bit 0..7 of byte at cursor",
    },
    CommandSpec {
        verb: "endian",
        args: "<le|be|toggle>",
        summary: "Set or toggle Little/Big Endian",
    },
    CommandSpec {
        verb: "inspect",
        args: "[row]",
        summary: "Read data inspector or select row 0..9",
    },
    CommandSpec {
        verb: "append",
        args: "[rows]",
        summary: "Append 16-byte zero row(s) to buffer",
    },
    CommandSpec {
        verb: "zero",
        args: "",
        summary: "Zero-fill current selection",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last buffer edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone buffer edit",
    },
    CommandSpec {
        verb: "copy",
        args: "",
        summary: "Copy selected hex bytes to clipboard",
    },
    CommandSpec {
        verb: "template.select",
        args: "<idx>",
        summary: "Select parsed structure field by index",
    },
    CommandSpec {
        verb: "bookmark.toggle",
        args: "",
        summary: "Toggle bookmark at cursor/selection",
    },
    CommandSpec {
        verb: "bookmark.add",
        args: "[LABEL]",
        summary: "Add named bookmark at cursor/selection",
    },
    CommandSpec {
        verb: "bookmark.goto",
        args: "<idx>",
        summary: "Jump to bookmark by index",
    },
    CommandSpec {
        verb: "bookmark.delete",
        args: "[idx]",
        summary: "Delete selected or indexed bookmark",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll hex viewport rows",
    },
    CommandSpec {
        verb: "file.dir",
        args: "<home|samples|up|PATH>",
        summary: "Navigate Files browser directory",
    },
    CommandSpec {
        verb: "file.new",
        args: "[size]",
        summary: "Create new zeroed binary buffer",
    },
    CommandSpec {
        verb: "file.open",
        args: "<idx>",
        summary: "Open listed file or enter directory",
    },
    CommandSpec {
        verb: "file.save",
        args: "[appdata]",
        summary: "Save current buffer to disk",
    },
    CommandSpec {
        verb: "file.refresh",
        args: "",
        summary: "Refresh active directory listing",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show available HexView commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh offset, format, and buffer status",
    },
];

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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for HexView.
pub fn schema_json(state: &HexViewState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("hexview", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries recorded into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        let aid = if e.act_id != 0 { e.act_id } else { fallback_act_id };
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                aid,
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
}

fn push_toggle_button(
    t: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    t.push(id, Role::Button, st, rect, label, "");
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

/// Builds the complete, deterministic OS-native Semantic Control v3 tree from `HexViewState`.
pub fn build_semantic_tree(state: &HexViewState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    let ctl_summary = format!(
        "{} | @0x{:04X}/{}B | {} {} | {}",
        state.file_name,
        state.cursor,
        state.data.len(),
        state.edit_pane.short(),
        state.endian.short(),
        state.analysis.badge
    );
    t.app_control(Layout::APP_CTL_RECT, "HexView Control", &ctl_summary);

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
    push_toggle_button(&mut t, NODE_SEARCH_MODE_BTN, Layout::SEARCH_MODE_BTN, &mode_lbl, true, true);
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
    push_toggle_button(&mut t, NODE_ENDIAN_BTN, Layout::ENDIAN_BTN, &endian_lbl, true, true);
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
    let bmk_active =
        !state.data.is_empty() && state.bookmarks.iter().any(|b| b.offset == state.cursor);
    push_toggle_button(
        &mut t,
        NODE_BMK_BTN,
        Layout::BMK_BTN,
        "Toggle Bookmark",
        !state.data.is_empty(),
        bmk_active,
    );

    // 4. Primary Hex / ASCII Editor Document + Scrollbar Slider + Active Row + Format Footer
    t.label_val(
        NODE_HEX_ACTIVE_ROW,
        Layout::HEX_HEADER,
        "Active Hex Row",
        &active_row_preview(state),
    );
    let mut doc_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_TOGGLE
        | CAP_COMMAND;
    if !state.search_focused {
        doc_st |= ST_FOCUSED;
    }
    t.push(
        NODE_HEX_DOCUMENT,
        Role::Document,
        doc_st,
        Layout::HEX_GRID,
        "Hex/ASCII Buffer",
        &hex_document_summary(state),
    );

    let max_sr = state.max_scroll_row();
    let scroll_val = format!(
        "Row {}/{} (0x{:04X})",
        state.scroll_row,
        max_sr,
        state.scroll_row * COLS
    );
    t.slider(
        NODE_HEX_SCROLLBAR,
        Layout::HEX_SCROLLBAR,
        "Hex Scrollbar",
        &scroll_val,
        max_sr > 0,
        false,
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

    // 6. Active Sidebar Tab Nodes (with parent containers & ScrollAreas)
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
            push_toggle_button(
                &mut t,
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

            t.list(
                NODE_INSP_LIST,
                Layout::INSP_TABLE,
                "Data Inspector Table",
                state.endian.short(),
            );
            let (sel_s, sel_e) = state.selection_range();
            let sel_len = if has_data { sel_e - sel_s + 1 } else { 0 };
            for r in 0..10usize {
                let (name, val, span) = insp.row_entry(r);
                let lbl = format!("Inspector {name}");
                let selected = has_data && sel_s == state.cursor && sel_len == span && span > 1;
                t.list_item_in(
                    NODE_INSP_ROW_BASE + (r as u32),
                    NODE_INSP_LIST,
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

            let struct_val = format!(
                "scroll {}/{} ({} fields)",
                state.struct_scroll,
                state.analysis.regions.len().saturating_sub(STRUCT_VISIBLE_ROWS),
                state.analysis.regions.len()
            );
            t.scrollarea(
                NODE_STRUCT_SCROLL,
                Layout::STRUCT_LIST,
                "Parsed Structure List",
                &struct_val,
            );

            for vis in 0..STRUCT_VISIBLE_ROWS {
                let idx = state.struct_scroll + vis;
                let Some(reg) = state.analysis.regions.get(idx) else {
                    break;
                };
                let active = state.cursor >= reg.offset && state.cursor < reg.offset + reg.len;
                let lbl = format!("Field {}: {}", idx + 1, truncate_prefix_chars(&reg.name, 36));
                let val = format!("0x{:04X} (+{}B) {}", reg.offset, reg.len, reg.value);
                t.list_item_in(
                    NODE_STRUCT_ROW_BASE + (vis as u32),
                    NODE_STRUCT_SCROLL,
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

            t.list(
                NODE_BMK_LIST,
                Layout::BMK_LIST,
                "Bookmarks List",
                &format!("{} bookmark(s)", state.bookmarks.len()),
            );
            for vis in 0..BOOKMARK_VISIBLE_ROWS {
                let Some(bm) = state.bookmarks.get(vis) else {
                    break;
                };
                let sel = state.selected_bookmark == Some(vis);
                let lbl = format!("Bookmark {}: {}", vis + 1, truncate_prefix_chars(&bm.label, 36));
                let val = format!("0x{:04X} ({} B)", bm.offset, bm.len);
                t.list_item_in(
                    NODE_BMK_ROW_BASE + (vis as u32),
                    NODE_BMK_LIST,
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

            let files_val = format!(
                "scroll {}/{} ({} entries)",
                state.file_scroll,
                state.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS),
                state.file_entries.len()
            );
            t.scrollarea(
                NODE_FILES_SCROLL,
                Layout::FILES_LIST,
                "Files Directory List",
                &files_val,
            );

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
                t.list_item_in(
                    NODE_FILE_ROW_BASE + (vis as u32),
                    NODE_FILES_SCROLL,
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

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn scroll_hex_viewport(state: &mut HexViewState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_r = state.max_scroll_row();
    if verb_eq(s, "up") {
        state.scroll_by(-3);
    } else if verb_eq(s, "down") {
        state.scroll_by(3);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_by(-(VISIBLE_ROWS as isize));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_by(VISIBLE_ROWS as isize);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.scroll_row = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.scroll_row = max_r;
    } else if let Some(next) = parse_adjust_delta(s, state.scroll_row as i32, 3, 0, max_r as i32) {
        state.scroll_row = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(
        StatusTone::Info,
        format!(
            "Scrolled hex viewport to row {} (0x{:04X})",
            state.scroll_row,
            state.scroll_row * COLS
        ),
    );
    SemanticOutcome::Ok
}

fn scroll_list_index(cur: &mut usize, max_scroll: usize, page: usize, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    if verb_eq(s, "up") {
        *cur = cur.saturating_sub(1);
    } else if verb_eq(s, "down") {
        *cur = (*cur + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        *cur = cur.saturating_sub(page);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        *cur = (*cur + page).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        *cur = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        *cur = max_scroll;
    } else if let Some(next) = parse_adjust_delta(s, *cur as i32, 1, 0, max_scroll as i32) {
        *cur = next.max(0) as usize;
    } else {
        return false;
    }
    true
}

/// Execute a Semantic Control v3 command string against `HexViewState`.
pub fn execute_command(
    state: &mut HexViewState,
    raw: &str,
) -> (SemanticOutcome, Option<SemanticEffect>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }
    let ts = state.log_ts_ms;
    let ok = |eff: Option<SemanticEffect>| (SemanticOutcome::Ok, eff);
    let unsup = || (SemanticOutcome::Unsupported, None);

    if verb_eq(verb, "preset") {
        let arg = args.trim();
        let kind = if verb_eq(arg, "elf64") || verb_eq(arg, "elf") || arg == "0" {
            PresetKind::Elf64
        } else if verb_eq(arg, "pe64") || verb_eq(arg, "pe") || verb_eq(arg, "pe32+") || arg == "1"
        {
            PresetKind::Pe64
        } else if verb_eq(arg, "png") || arg == "2" {
            PresetKind::Png
        } else if verb_eq(arg, "data") || verb_eq(arg, "vectors") || arg == "3" {
            PresetKind::Vectors
        } else {
            return unsup();
        };
        state.search_focused = false;
        state.load_preset(kind, None);
        state.dirty_state_persist = true;
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", kind.filename(), "loaded");
        return ok(Some(SemanticEffect::PersistState));
    }

    if verb_eq(verb, "tab") {
        let arg = args.trim();
        let tab = if verb_eq(arg, "inspect") || verb_eq(arg, "inspector") || arg == "0" {
            SidebarTab::Inspect
        } else if verb_eq(arg, "struct") || verb_eq(arg, "templates") || verb_eq(arg, "template") || arg == "1"
        {
            SidebarTab::Struct
        } else if verb_eq(arg, "files") || verb_eq(arg, "file") || arg == "2" {
            SidebarTab::Files
        } else {
            return unsup();
        };
        state.search_focused = false;
        state.sidebar_tab = tab;
        let name = match tab {
            SidebarTab::Inspect => "Inspect",
            SidebarTab::Struct => "Struct",
            SidebarTab::Files => "Files",
        };
        state.set_status(StatusTone::Info, format!("Switched sidebar to {name} tab"));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", name, "ok");
        let eff = if tab == SidebarTab::Files {
            Some(SemanticEffect::RefreshFileList { notify: false })
        } else {
            None
        };
        return ok(eff);
    }

    if verb_eq(verb, "goto") || verb_eq(verb, "offset") {
        let tok = parse_kv_arg(args, "offset").unwrap_or_else(|| args.trim());
        let Ok(off) = parse_offset(tok) else {
            return unsup();
        };
        if state.data.is_empty() {
            return unsup();
        }
        let clamped = off.min(state.data.len() - 1);
        state.search_focused = false;
        state.set_cursor(clamped, false);
        state.set_status(
            StatusTone::Ok,
            format!("Jumped to offset 0x{clamped:08X} ({clamped})"),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "goto",
            &format!("0x{clamped:04X}"),
            "ok",
        );
        return ok(None);
    }

    if verb_eq(verb, "select") {
        let t = args.trim();
        if verb_eq(t, "all") {
            if !state.select_all() {
                return unsup();
            }
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "select",
                "all",
                &format!("{}B", state.data.len()),
            );
            return ok(None);
        }
        let (off_tok, len_tok) = if let (Some(o), Some(l)) =
            (parse_kv_arg(t, "offset"), parse_kv_arg(t, "len"))
        {
            (o, l)
        } else {
            parse_command_line(t)
        };
        let Ok(off) = parse_offset(off_tok) else {
            return unsup();
        };
        let len = if len_tok.is_empty() {
            1usize
        } else {
            match parse_offset(len_tok) {
                Ok(n) if n > 0 => n,
                _ => return unsup(),
            }
        };
        if state.data.is_empty() {
            return unsup();
        }
        state.search_focused = false;
        state.select_span(off, len);
        let (s, e) = state.selection_range();
        state.set_status(
            StatusTone::Ok,
            format!("Selected 0x{s:04X}..0x{e:04X} ({} B)", e - s + 1),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "select",
            &format!("0x{s:04X}"),
            &format!("{}B", e - s + 1),
        );
        return ok(None);
    }

    if verb_eq(verb, "search.mode") {
        let arg = args.trim();
        state.search_mode = if arg.is_empty() || verb_eq(arg, "next") || verb_eq(arg, "cycle") {
            state.search_mode.next()
        } else if verb_eq(arg, "hex") {
            SearchMode::Hex
        } else if verb_eq(arg, "text") || verb_eq(arg, "txt") || verb_eq(arg, "ascii") {
            SearchMode::Text
        } else if verb_eq(arg, "goto") || verb_eq(arg, "offset") {
            SearchMode::Goto
        } else {
            return unsup();
        };
        state.search_matches.clear();
        state.active_match = None;
        state.set_status(
            StatusTone::Info,
            format!("Search mode: {}", state.search_mode.label()),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "search.mode",
            state.search_mode.label(),
            "ok",
        );
        return ok(None);
    }

    if verb_eq(verb, "search") || verb_eq(verb, "find") {
        let mut pat = args.trim();
        if let Some(m) = parse_kv_arg(args, "mode") {
            if verb_eq(m, "hex") {
                state.search_mode = SearchMode::Hex;
            } else if verb_eq(m, "text") || verb_eq(m, "txt") {
                state.search_mode = SearchMode::Text;
            } else if verb_eq(m, "goto") {
                state.search_mode = SearchMode::Goto;
            } else {
                return unsup();
            }
            if let Some(q) = parse_kv_arg(args, "q").or_else(|| parse_kv_arg(args, "pattern")) {
                pat = q;
            }
        }
        let clean = unquote_if_wrapped(pat);
        if clean.is_empty() {
            return unsup();
        }
        state.search_query = clean.chars().filter(|c| !c.is_control()).take(48).collect();
        state.search_focused = false;
        state.run_search(true);
        let hits = state.search_matches.len();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "search",
            state.search_mode.label(),
            &format!("{clean} ({hits} hits)"),
        );
        return ok(None);
    }

    if verb_eq(verb, "search.next") || verb_eq(verb, "next") {
        state.search_focused = false;
        state.next_match();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "search.next",
            &format!("0x{:04X}", state.cursor),
            "ok",
        );
        return ok(None);
    }

    if verb_eq(verb, "pane") {
        let arg = args.trim();
        state.edit_pane = if arg.is_empty() || verb_eq(arg, "toggle") {
            state.edit_pane.toggle()
        } else if verb_eq(arg, "hex") {
            EditPane::Hex
        } else if verb_eq(arg, "ascii") || verb_eq(arg, "asc") {
            EditPane::Ascii
        } else {
            return unsup();
        };
        state.low_nibble = false;
        state.set_status(
            StatusTone::Info,
            format!("Active edit pane: {}", state.edit_pane.short()),
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "pane", state.edit_pane.short(), "ok");
        return ok(None);
    }

    if verb_eq(verb, "patch") || verb_eq(verb, "edit.hex") {
        if state.data.is_empty() {
            return unsup();
        }
        let hex_str = unquote_if_wrapped(parse_kv_arg(args, "bytes").unwrap_or(args));
        let Ok(pat) = parse_hex_pattern(hex_str) else {
            state
                .sem_log
                .log_error(ts, NID_APP_CTL, "patch", "hex", "invalid hex pattern");
            return unsup();
        };
        if pat.is_empty() || pat.iter().any(|b| b.is_none()) {
            return unsup();
        }
        let bytes: Vec<u8> = pat.into_iter().flatten().collect();
        let off = state.cursor;
        if !state.patch_bytes_at_cursor(&bytes) {
            return unsup();
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "patch",
            &format!("0x{off:04X}"),
            &format!("{}B", bytes.len()),
        );
        return ok(None);
    }

    if verb_eq(verb, "write.ascii") || verb_eq(verb, "edit.ascii") {
        if state.data.is_empty() {
            return unsup();
        }
        let text = unquote_if_wrapped(parse_kv_arg(args, "text").unwrap_or(args));
        if text.is_empty() {
            return unsup();
        }
        let off = state.cursor;
        if !state.patch_bytes_at_cursor(text.as_bytes()) {
            return unsup();
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "write.ascii",
            &format!("0x{off:04X}"),
            &format!("{}B", text.len()),
        );
        return ok(None);
    }

    if verb_eq(verb, "bit.toggle") || verb_eq(verb, "bit") {
        let Ok(bit) = args.trim().parse::<u8>() else {
            return unsup();
        };
        if !state.toggle_bit(bit) {
            return unsup();
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bit.toggle",
            &format!("0x{:04X}", state.cursor),
            &format!("b{bit}"),
        );
        return ok(None);
    }

    if verb_eq(verb, "endian") {
        let arg = args.trim();
        state.endian = if arg.is_empty() || verb_eq(arg, "toggle") {
            state.endian.toggle()
        } else if verb_eq(arg, "le") || verb_eq(arg, "little") {
            Endian::Little
        } else if verb_eq(arg, "be") || verb_eq(arg, "big") {
            Endian::Big
        } else {
            return unsup();
        };
        state.dirty_state_persist = true;
        state.set_status(
            StatusTone::Info,
            format!("Byte order set to {}", state.endian.label()),
        );
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "endian", state.endian.short(), "ok");
        return ok(Some(SemanticEffect::PersistState));
    }

    if verb_eq(verb, "inspect") {
        let arg = args.trim();
        let insp = state.inspect_cursor();
        if arg.is_empty() {
            state.set_status(
                StatusTone::Info,
                format!(
                    "@0x{:04X} [{}] u8={} u32={} f32={} CRC32=0x{:08X}",
                    insp.offset,
                    state.endian.short(),
                    insp.u8_i8,
                    insp.u32_str,
                    insp.f32_str,
                    insp.crc32
                ),
            );
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "inspect",
                &format!("0x{:04X}", insp.offset),
                &insp.u8_i8,
            );
            return ok(None);
        }
        let Ok(row) = arg.parse::<usize>() else {
            return unsup();
        };
        if row >= 10 {
            return unsup();
        }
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
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "inspect", label, &val_owned);
        return ok(Some(SemanticEffect::CopyInspectorRow(row)));
    }

    if verb_eq(verb, "append") {
        let count = if args.trim().is_empty() {
            1usize
        } else {
            match args.trim().parse::<usize>() {
                Ok(n) if (1..=64).contains(&n) => n,
                _ => return unsup(),
            }
        };
        for _ in 0..count {
            if !state.append_row() {
                return unsup();
            }
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "append",
            "buffer",
            &format!("+{}B", count * COLS),
        );
        return ok(None);
    }

    if verb_eq(verb, "zero") {
        if state.data.is_empty() {
            return unsup();
        }
        let _ = state.zero_selection();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "zero",
            &format!("0x{:04X}", state.cursor),
            "ok",
        );
        return ok(None);
    }

    if verb_eq(verb, "undo") {
        if !state.undo() {
            return unsup();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "buffer", "ok");
        return ok(None);
    }

    if verb_eq(verb, "redo") {
        if !state.redo() {
            return unsup();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "buffer", "ok");
        return ok(None);
    }

    if verb_eq(verb, "copy") {
        if state.data.is_empty() {
            return unsup();
        }
        let (s, e) = state.selection_range();
        state.set_status(
            StatusTone::Ok,
            format!("Copied {} hex byte(s) to clipboard", e - s + 1),
        );
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "copy", &format!("0x{s:04X}"), &format!("{}B", e - s + 1));
        return ok(Some(SemanticEffect::CopySelection));
    }

    if verb_eq(verb, "template.select") || verb_eq(verb, "struct.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return unsup();
        };
        let Some(r) = state.analysis.regions.get(idx).cloned() else {
            return unsup();
        };
        state.sidebar_tab = SidebarTab::Struct;
        state.select_span(r.offset, r.len);
        state.set_status(
            StatusTone::Ok,
            format!("{} [0x{:04X}..+{}]: {}", r.name, r.offset, r.len, r.value),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "template.select",
            &r.name,
            &format!("0x{:04X}", r.offset),
        );
        return ok(None);
    }

    if verb_eq(verb, "bookmark.toggle") {
        if state.data.is_empty() {
            return unsup();
        }
        state.toggle_bookmark_at_cursor();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bookmark.toggle",
            &format!("0x{:04X}", state.cursor),
            &format!("count={}", state.bookmarks.len()),
        );
        return ok(Some(SemanticEffect::PersistState));
    }

    if verb_eq(verb, "bookmark.add") {
        if state.data.is_empty() {
            return unsup();
        }
        let lbl = unquote_if_wrapped(args);
        state.add_bookmark_labeled(if lbl.is_empty() { None } else { Some(lbl) });
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bookmark.add",
            &format!("0x{:04X}", state.cursor),
            if lbl.is_empty() { "auto" } else { lbl },
        );
        return ok(Some(SemanticEffect::PersistState));
    }

    if verb_eq(verb, "bookmark.goto") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return unsup();
        };
        let Some(bm) = state.bookmarks.get(idx).cloned() else {
            return unsup();
        };
        state.selected_bookmark = Some(idx);
        state.select_span(bm.offset, bm.len);
        state.set_status(
            StatusTone::Ok,
            format!("Jumped to bookmark '{}' @ 0x{:04X}", bm.label, bm.offset),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bookmark.goto",
            &bm.label,
            &format!("0x{:04X}", bm.offset),
        );
        return ok(None);
    }

    if verb_eq(verb, "bookmark.delete") {
        let arg = args.trim();
        if !arg.is_empty() {
            let Ok(idx) = arg.parse::<usize>() else {
                return unsup();
            };
            if idx >= state.bookmarks.len() {
                return unsup();
            }
            state.selected_bookmark = Some(idx);
        }
        if state.selected_bookmark.is_none() {
            return unsup();
        }
        state.delete_selected_bookmark();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bookmark.delete",
            "bookmarks",
            &format!("left={}", state.bookmarks.len()),
        );
        return ok(Some(SemanticEffect::PersistState));
    }

    if verb_eq(verb, "scroll") {
        let out = scroll_hex_viewport(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "scroll",
                "hex",
                &format!("row={}", state.scroll_row),
            );
        }
        return (out, None);
    }

    if verb_eq(verb, "file.dir") {
        let arg = unquote_if_wrapped(args);
        if arg.is_empty() {
            return unsup();
        }
        state.sidebar_tab = SidebarTab::Files;
        state.file_scroll = 0;
        state.dirty_state_persist = true;
        if verb_eq(arg, "home") {
            state.browse_dir = String::from("/home");
            state.set_status(StatusTone::Info, "Directory: /home");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.dir", "/home", "ok");
            return ok(Some(SemanticEffect::RefreshFileList { notify: true }));
        }
        if verb_eq(arg, "samples") {
            state.browse_dir = String::from(SAMPLES_DIR);
            state.set_status(StatusTone::Info, format!("Directory: {SAMPLES_DIR}"));
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.dir", SAMPLES_DIR, "ok");
            return ok(Some(SemanticEffect::NavigateSamplesDir));
        }
        if verb_eq(arg, "up") {
            state.browse_dir = parent_home_dir(&state.browse_dir);
            let dir = state.browse_dir.clone();
            state.set_status(StatusTone::Info, format!("Directory: {dir}"));
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.dir", &dir, "up");
            return ok(Some(SemanticEffect::RefreshFileList { notify: true }));
        }
        state.browse_dir = sanitize_home_dir(arg);
        let dir = state.browse_dir.clone();
        state.set_status(StatusTone::Info, format!("Directory: {dir}"));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.dir", &dir, "ok");
        return ok(Some(SemanticEffect::RefreshFileList { notify: true }));
    }

    if verb_eq(verb, "file.new") {
        let len = if args.trim().is_empty() {
            256usize
        } else {
            match parse_offset(args.trim()) {
                Ok(n) if n > 0 => n,
                _ => return unsup(),
            }
        };
        state.new_empty_buffer(len);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "file.new",
            "untitled.bin",
            &format!("{}B", state.data.len()),
        );
        return ok(None);
    }

    if verb_eq(verb, "file.open") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return unsup();
        };
        let Some(ent) = state.file_entries.get(idx).cloned() else {
            return unsup();
        };
        state.sidebar_tab = SidebarTab::Files;
        state.set_status(StatusTone::Info, format!("Opening {}...", ent.name));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.open", &ent.name, "queued");
        return ok(Some(SemanticEffect::OpenFileEntry(idx)));
    }

    if verb_eq(verb, "file.save") || verb_eq(verb, "save") {
        let force_appdata = verb_eq(args.trim(), "appdata") || verb_eq(args.trim(), "saveas");
        let fname = state.file_name.clone();
        state.set_status(StatusTone::Info, format!("Saving {fname}..."));
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "file.save",
            &fname,
            if force_appdata { "appdata" } else { "default" },
        );
        return ok(Some(SemanticEffect::SaveBuffer { force_appdata }));
    }

    if verb_eq(verb, "file.refresh") {
        let dir = state.browse_dir.clone();
        state.set_status(StatusTone::Info, format!("Refreshing {dir}..."));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.refresh", &dir, "queued");
        return ok(Some(SemanticEffect::RefreshFileList { notify: true }));
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.set_status(
            StatusTone::Info,
            format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return ok(None);
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: {} cmds, {} bytes (hexview v{})",
                COMMANDS.len(),
                json.len(),
                env!("CARGO_PKG_VERSION")
            ),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "hexview",
            &format!("{}B {} cmds", json.len(), COMMANDS.len()),
        );
        return ok(None);
    }

    if verb_eq(verb, "status") {
        let msg = format!(
            "{} | {} B | @0x{:04X} | {} {} | {} | {} fields | {} bmks | log={}",
            state.file_name,
            state.data.len(),
            state.cursor,
            state.edit_pane.short(),
            state.endian.short(),
            state.analysis.badge,
            state.analysis.regions.len(),
            state.bookmarks.len(),
            state.sem_log.len()
        );
        state.set_status(StatusTone::Info, msg.clone());
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &state.file_name.clone(), &msg);
        return ok(None);
    }

    unsup()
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
        NODE_INSP_OFFSET | NODE_INSP_STATS | NODE_INSP_LIST => {
            return if state.sidebar_tab == SidebarTab::Inspect {
                unsup()
            } else {
                not_found()
            };
        }
        NODE_STRUCT_SUMMARY | NODE_BMK_LIST => {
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
        // --- Reserved Root Command/Action Controller (`NID_APP_CTL = 1`) ---
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(dir) => (scroll_hex_viewport(state, dir), None),
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                execute_command(state, "status")
            }
            _ => unsup(),
        },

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
                let clean: String = text.chars().filter(|c| !c.is_control()).take(48).collect();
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

        // --- Primary Hex / ASCII Buffer Document & Scrollbar Slider ---
        NODE_HEX_DOCUMENT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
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
            SemanticAction::Scroll(dir) => (scroll_hex_viewport(state, dir), None),
            SemanticAction::Adjust(delta) => {
                if state.data.is_empty() {
                    return unsup();
                }
                let max_off = (state.data.len() - 1) as i32;
                let Some(next) =
                    parse_adjust_delta(delta, state.cursor as i32, COLS as i32, 0, max_off)
                else {
                    return unsup();
                };
                state.search_focused = false;
                state.set_cursor(next.max(0) as usize, false);
                ok(None)
            }
            SemanticAction::Command(cmd) => execute_command(state, cmd),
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
        },

        NODE_HEX_SCROLLBAR => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let max_r = state.max_scroll_row() as i32;
                let Some(next) = parse_adjust_delta(arg, state.scroll_row as i32, 3, 0, max_r)
                else {
                    return unsup();
                };
                state.scroll_row = next.max(0) as usize;
                state.set_status(
                    StatusTone::Info,
                    format!(
                        "Scrolled hex viewport to row {} (0x{:04X})",
                        state.scroll_row,
                        state.scroll_row * COLS
                    ),
                );
                ok(None)
            }
            SemanticAction::Scroll(dir) => (scroll_hex_viewport(state, dir), None),
            SemanticAction::Focus => ok(None),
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

        // --- Struct Tab Interactive Controls & ScrollArea ---
        NODE_STRUCT_SCROLL => {
            if state.sidebar_tab != SidebarTab::Struct {
                return not_found();
            }
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    let max_s = state.analysis.regions.len().saturating_sub(STRUCT_VISIBLE_ROWS);
                    if scroll_list_index(&mut state.struct_scroll, max_s, STRUCT_VISIBLE_ROWS, arg) {
                        ok(None)
                    } else {
                        unsup()
                    }
                }
                SemanticAction::Focus => ok(None),
                _ => unsup(),
            }
        }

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

        // --- Files Tab Interactive Controls & ScrollArea ---
        NODE_FILES_SCROLL => {
            if state.sidebar_tab != SidebarTab::Files {
                return not_found();
            }
            match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    let max_s = state.file_entries.len().saturating_sub(FILE_VISIBLE_ROWS);
                    if scroll_list_index(&mut state.file_scroll, max_s, FILE_VISIBLE_ROWS, arg) {
                        ok(None)
                    } else {
                        unsup()
                    }
                }
                SemanticAction::Focus => ok(None),
                _ => unsup(),
            }
        }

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
                    state.set_status(
                        StatusTone::Info,
                        format!("Saving {} to /home...", state.file_name),
                    );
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
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    };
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
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_default);
        assert_eq!(t_default.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(t_default.find(NODE_HEX_SCROLLBAR).unwrap().role, Role::Slider);
        assert_eq!(t_default.find(NODE_INSP_ROW_BASE).unwrap().parent_id, NODE_INSP_LIST);
        assert!(t_default.find(NODE_STATUS).unwrap().value.contains("ELF64"));
        assert!(t_default.find(NODE_INSP_ROW_BASE).unwrap().value.contains("0x7F"));
        assert!(t_default.find(NODE_INSP_STATS).unwrap().value.contains("CRC32"));
        assert_ne!(t_default.find(NODE_BIT_BASE + 1).unwrap().states & ST_CHECKED, 0);
        assert_eq!(t_default.find(NODE_BIT_BASE).unwrap().states & ST_CHECKED, 0);

        // 2. Struct tab (ELF64 parsed fields + bookmarks)
        st.sidebar_tab = SidebarTab::Struct;
        let t_struct = build_semantic_tree(&st);
        t_struct.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_struct);
        assert_eq!(t_struct.find(NODE_STRUCT_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(t_struct.find(NODE_STRUCT_ROW_BASE).unwrap().parent_id, NODE_STRUCT_SCROLL);
        assert_eq!(t_struct.find(NODE_BMK_ROW_BASE).unwrap().parent_id, NODE_BMK_LIST);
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
        t_files.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_files);
        assert_eq!(t_files.find(NODE_FILES_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(t_files.find(NODE_FILE_ROW_BASE).unwrap().parent_id, NODE_FILES_SCROLL);
        assert!(t_files.find(NODE_FILES_DIR).unwrap().value.contains("samples"));
        assert!(t_files.find(NODE_FILE_ROW_BASE).unwrap().label.contains("문서_폴더"));

        // 4. All other presets (PE32+, PNG, DATA)
        st.sidebar_tab = SidebarTab::Inspect;
        for kind in [PresetKind::Pe64, PresetKind::Png, PresetKind::Vectors] {
            st.load_preset(kind, None);
            let t = build_semantic_tree(&st);
            t.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            assert_unique_interactive_labels(&t);
        }

        // 5. Empty buffer edge case
        st.load_buffer(String::from("empty.bin"), None, None, Vec::new());
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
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

        let (out, eff) =
            handle_semantic_act_with_effect(&mut st, NODE_INSP_ROW_BASE + 3, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::CopyInspectorRow(3)));
        assert_eq!(st.selection_range(), (0, 3));

        let (out, eff) = handle_semantic_act_with_effect(&mut st, NODE_COPY_BTN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::CopySelection));

        assert_eq!(
            handle_semantic_act(&mut st, NODE_QUICK_JUMP_0, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0x18);

        let prev_len = st.data.len();
        assert_eq!(
            handle_semantic_act(&mut st, NODE_APPEND_ROW_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data.len(), prev_len + 16);
        assert_ne!(build_semantic_tree(&st).fingerprint(), fp_initial);

        st.set_cursor(0, false);
        assert_eq!(st.data[0], 0x7F);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_ZERO_SEL_BTN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0], 0x00);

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
        t_final.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&t_final);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = HexViewState::new_default();

        // goto, select, search, search.next
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("goto 0xC0")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0xC0);

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("select 0x10 4")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selection_range(), (0x10, 0x13));

        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("search mode=text q=hexview")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor, 0x10A);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search.next")),
            SemanticOutcome::Ok
        );

        // patch, write.ascii, bit.toggle, endian, undo, redo, append, zero
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("goto 0xB0")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("patch DE AD BE EF")),
            SemanticOutcome::Ok
        );
        assert_eq!(&st.data[0xB0..0xB4], &[0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("bit.toggle 0")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data[0xB0], 0xDF);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("write.ascii HI")),
            SemanticOutcome::Ok
        );
        assert_eq!(&st.data[0xB0..0xB2], b"HI");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("endian be")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.endian, Endian::Big);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pane ascii")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.edit_pane, EditPane::Ascii);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("append 2")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.data.len(), 384 + 32);

        // Scroll & Adjust on HEX_DOCUMENT, HEX_SCROLLBAR, STRUCT_SCROLL, FILES_SCROLL
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(st.scroll_row > 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_SCROLLBAR, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scroll_row, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_HEX_DOCUMENT, SemanticAction::Adjust("+32")),
            SemanticOutcome::Ok
        );

        // Templates & Bookmarks via commands
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("template.select 1")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_tab, SidebarTab::Struct);
        assert_eq!(
            handle_semantic_act(&mut st, NODE_STRUCT_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("bookmark.add \"Test Mark\"")
            ),
            SemanticOutcome::Ok
        );
        assert!(st.bookmarks.iter().any(|b| b.label == "Test Mark"));
        let bidx = st.bookmarks.len() - 1;
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("bookmark.goto {bidx}"))
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(&format!("bookmark.delete {bidx}"))
            ),
            SemanticOutcome::Ok
        );

        // Files tab commands & scroll
        let (out, eff) =
            handle_semantic_act_with_effect(&mut st, NID_APP_CTL, SemanticAction::Command("file.dir home"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, Some(SemanticEffect::RefreshFileList { notify: true }));
        for i in 0..20 {
            st.file_entries.push(FileEntry {
                name: format!("file_{i:02}.bin"),
                is_dir: false,
                size: 64,
            });
        }
        assert_eq!(
            handle_semantic_act(&mut st, NODE_FILES_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.file_scroll, 1);

        // help, schema, status & malformed commands
        for verb in ["help", "schema", "status"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(verb)),
                SemanticOutcome::Ok
            );
        }
        for bad in ["", "unknown", "preset bogus", "goto zzz", "bit.toggle 9", "endian mid"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut st = HexViewState::new_default();
        assert!(
            st.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle log must be recorded on startup"
        );
        let tree = build_semantic_tree(&st);
        let mut dispatch_log =
            core::mem::replace(&mut st.sem_log, SemanticLogger::new("hexview"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            99,
            Some(SemanticAction::SetValue("goto 0x40")),
            &mut dispatch_log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        let inner = core::mem::replace(&mut st.sem_log, dispatch_log);
        merge_semantic_log(&mut st.sem_log, &inner, 99);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.cursor, 0x40);
        assert!(st.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));

        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let st = HexViewState::new_default();
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"hexview\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&HexViewState::new_default())"
        );
    }
}
