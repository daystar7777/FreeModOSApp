//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative schema generator, and direct `OP_SEMANTIC_ACT` router for ArcBox.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS bare-metal (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_SCROLL,
    CAP_SELECT, CAP_TOGGLE, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::{
    archive::{calc_ratio_saved_pct, entry_type_label, format_bytes, sha256_short, ArchiveFormat},
    engine::{ArcBoxEngine, FsBackend, PreviewTab, SourceKind, StatusKind},
    ui::{AppLayout, VISIBLE_DISK_ROWS, VISIBLE_TABLE_ROWS},
};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved)
// ============================================================================

// Left sidebar source tabs (10..13)
pub const NODE_TAB_DEMO_ZIP: u32 = 10;
pub const NODE_TAB_DEMO_TAR: u32 = 11;
pub const NODE_TAB_HOME_FILES: u32 = 12;
pub const NODE_TAB_REPO_FMP: u32 = 13;

// Top toolbar buttons (20..26)
pub const NODE_BTN_NEW_ZIP: u32 = 20;
pub const NODE_BTN_ADD_SAMPLE: u32 = 21;
pub const NODE_BTN_EXTRACT_SEL: u32 = 22;
pub const NODE_BTN_EXTRACT_ALL: u32 = 23;
pub const NODE_BTN_VERIFY: u32 = 24;
pub const NODE_BTN_CREATE_TAR: u32 = 25;
pub const NODE_BTN_REFRESH: u32 = 26;

// Filter/Search controls (30..31)
pub const NODE_SEARCH_BOX: u32 = 30;
pub const NODE_SEARCH_CLEAR: u32 = 31;

// ScrollArea list containers (38..39)
pub const NODE_DISK_LIST: u32 = 38;
pub const NODE_TABLE_LIST: u32 = 39;

// Discovered on-disk archive items (40..43, children of NODE_DISK_LIST)
pub const NODE_DISK_BASE: u32 = 40;
pub const NODE_DISK_END: u32 = 43;

// Visible table entry rows (50..59, children of NODE_TABLE_LIST)
pub const NODE_ROW_BASE: u32 = 50;
pub const NODE_ROW_END: u32 = 59;

// Archive stats & integrity readouts (70..72)
pub const NODE_ARCHIVE_TITLE: u32 = 70;
pub const NODE_STATS_SUMMARY: u32 = 71;
pub const NODE_INTEGRITY_STATUS: u32 = 72;

// Preview / Log tabs and scrollable preview panel (80..82)
pub const NODE_TAB_PREVIEW: u32 = 80;
pub const NODE_TAB_LOG: u32 = 81;
pub const NODE_PREVIEW_PANEL: u32 = 82;

// Bottom status bar (90)
pub const NODE_STATUS_BAR: u32 = 90;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "source",
        args: "<demo_zip|demo_tar|home|repo>",
        summary: "Switch archive source tab",
    },
    CommandSpec {
        verb: "open",
        args: "<idx|path>",
        summary: "Open discovered archive by index or file path",
    },
    CommandSpec {
        verb: "new_zip",
        args: "",
        summary: "Create a new Deflate ZIP archive in /home",
    },
    CommandSpec {
        verb: "add_sample",
        args: "",
        summary: "Add /home/sample.txt into active archive",
    },
    CommandSpec {
        verb: "create_tar",
        args: "",
        summary: "Pack active archive entries into USTAR TAR",
    },
    CommandSpec {
        verb: "extract.selected",
        args: "",
        summary: "Safely extract selected entry to /home/arcbox_out",
    },
    CommandSpec {
        verb: "extract.all",
        args: "",
        summary: "Safely extract all entries to /home/arcbox_out",
    },
    CommandSpec {
        verb: "verify",
        args: "",
        summary: "Verify CRC32 / USTAR / SHA-256 integrity",
    },
    CommandSpec {
        verb: "refresh",
        args: "",
        summary: "Rescan /home and /home/repo for archives",
    },
    CommandSpec {
        verb: "filter",
        args: "<QUERY>",
        summary: "Filter archive entries by substring",
    },
    CommandSpec {
        verb: "filter.clear",
        args: "",
        summary: "Clear active entry search filter",
    },
    CommandSpec {
        verb: "entry.select",
        args: "<idx|name>",
        summary: "Select entry by filtered index or name",
    },
    CommandSpec {
        verb: "entry.preview",
        args: "[idx|name]",
        summary: "Preview selected or named archive entry",
    },
    CommandSpec {
        verb: "entry.scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Navigate or scroll archive entry table",
    },
    CommandSpec {
        verb: "preview.tab",
        args: "<content|log|toggle>",
        summary: "Switch between Preview and Activity Log tabs",
    },
    CommandSpec {
        verb: "preview.scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll entry preview or activity log pane",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh archive stats and integrity summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ArcBox.
pub fn schema_json(engine: &ArcBoxEngine, layout: &AppLayout) -> String {
    let tree = build_semantic_tree(engine, layout);
    format_schema_json("arcbox", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build a deterministic, bounded OS-native Semantic Control v3 tree matching the painted layout.
pub fn build_semantic_tree(engine: &ArcBoxEngine, layout: &AppLayout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} [{}] | {} entries | {}",
        engine.archive.name,
        engine.archive.format.tag(),
        engine.archive.entries.len(),
        engine.integrity_summary
    );
    tree.app_control(layout.app_ctl_rect, "ArcBox Control", &ctl_summary);

    // 1. Source tabs
    let tab_ids = [
        (NODE_TAB_DEMO_ZIP, SourceKind::DemoZip),
        (NODE_TAB_DEMO_TAR, SourceKind::DemoTar),
        (NODE_TAB_HOME_FILES, SourceKind::HomeFiles),
        (NODE_TAB_REPO_FMP, SourceKind::RepoFmp),
    ];
    for (i, (nid, src)) in tab_ids.iter().enumerate() {
        tree.tab(
            *nid,
            layout.src_tabs[i].1,
            src.label(),
            engine.source == *src,
            false,
        );
    }

    // 2. Top toolbar action buttons
    let has_entries = !engine.archive.entries.is_empty();
    let has_sel = engine.selected_entry().is_some();
    tree.button(NODE_BTN_NEW_ZIP, layout.btn_new_zip, "New ZIP", true, false);
    tree.button(
        NODE_BTN_ADD_SAMPLE,
        layout.btn_add_sample,
        "Add /home/sample.txt",
        true,
        false,
    );
    tree.button(
        NODE_BTN_EXTRACT_SEL,
        layout.btn_extract_sel,
        "Extract Selected",
        has_sel,
        false,
    );
    tree.button(
        NODE_BTN_EXTRACT_ALL,
        layout.btn_extract_all,
        "Extract All",
        has_entries,
        false,
    );
    tree.button(
        NODE_BTN_VERIFY,
        layout.btn_verify,
        "Verify Integrity",
        has_entries,
        false,
    );
    tree.button(
        NODE_BTN_CREATE_TAR,
        layout.btn_create_tar,
        "Create TAR",
        true,
        false,
    );
    tree.button(
        NODE_BTN_REFRESH,
        layout.btn_refresh,
        "Refresh /home",
        true,
        false,
    );

    // 3. Filter/search textbox (+ clear button when non-empty)
    let has_filter = !engine.filter.is_empty();
    let search_rect = if has_filter {
        Rect::new(
            layout.search_box.left,
            layout.search_box.top,
            layout.search_clear.left - 1,
            layout.search_box.bottom,
        )
    } else {
        layout.search_box
    };
    tree.textbox(
        NODE_SEARCH_BOX,
        search_rect,
        "Filter Entries",
        &engine.filter,
        engine.filter_focused,
    );
    if has_filter {
        tree.button(NODE_SEARCH_CLEAR, layout.search_clear, "Clear Filter", true, false);
    }

    // 4. Discovered on-disk archives ScrollArea container + child ListItems
    let disk_list = engine.active_disk_list();
    let disk_val = format!("{} archives", disk_list.len());
    tree.scrollarea(
        NODE_DISK_LIST,
        layout.disk_card,
        "Discovered Archives",
        &disk_val,
    );
    for i in 0..VISIBLE_DISK_ROWS {
        let Some(item) = disk_list.get(i) else { break };
        let selected = engine.selected_disk_idx == Some(i)
            && engine.archive.source_path.as_deref() == Some(item.path.as_str());
        let val = format!("{} | {}", item.format_tag, format_bytes(item.size));
        tree.list_item_in(
            NODE_DISK_BASE + i as u32,
            NODE_DISK_LIST,
            layout.disk_rows[i],
            &item.name,
            &val,
            selected,
        );
    }

    // 5. Archive entry table ScrollArea container + visible child rows
    let total_filtered = engine.filtered_indices.len();
    let vis_rows = total_filtered
        .saturating_sub(engine.scroll_row)
        .min(VISIBLE_TABLE_ROWS);
    let table_val = if total_filtered == 0 {
        String::from("0 entries")
    } else {
        format!(
            "rows {}-{}/{}",
            engine.scroll_row + 1,
            engine.scroll_row + vis_rows,
            total_filtered
        )
    };
    tree.push(
        NODE_TABLE_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout.table_body,
        "Archive Entries",
        &table_val,
    );

    for row_i in 0..VISIBLE_TABLE_ROWS {
        let filtered_pos = engine.scroll_row + row_i;
        let Some(&entry_idx) = engine.filtered_indices.get(filtered_pos) else {
            break;
        };
        let Some(entry) = engine.archive.entries.get(entry_idx) else {
            break;
        };
        let selected = filtered_pos == engine.selected_row;
        let ratio = calc_ratio_saved_pct(entry.raw_size, entry.packed_size);
        let check = if engine.archive.format == ArchiveFormat::Fmp {
            format!("sha256:{}", sha256_short(&entry.sha256))
        } else {
            format!("{:08X} {}", entry.crc32, entry.method.short_label())
        };
        let val = format!(
            "{} | {} -> {} ({}%) | {}",
            entry_type_label(&entry.name, entry.is_dir),
            format_bytes(entry.raw_size),
            format_bytes(entry.packed_size),
            ratio,
            check
        );
        tree.list_item_in(
            NODE_ROW_BASE + row_i as u32,
            NODE_TABLE_LIST,
            layout.table_rows[row_i],
            &entry.name,
            &val,
            selected,
        );
    }

    // 6. Archive header, stats summary & integrity status label
    tree.label_val(
        NODE_ARCHIVE_TITLE,
        layout.archive_title_rect,
        "Active Archive",
        &format!("{} [{}]", engine.archive.name, engine.archive.format.tag()),
    );
    let stats_val = format!(
        "{} files, {} raw, {} packed ({}% saved)",
        engine.archive.file_count(),
        format_bytes(engine.archive.total_raw_bytes()),
        format_bytes(engine.archive.total_packed_bytes()),
        engine.archive.saved_ratio_pct()
    );
    tree.label_val(
        NODE_STATS_SUMMARY,
        layout.stats_summary_rect,
        "Archive Stats",
        &stats_val,
    );
    tree.label_val(
        NODE_INTEGRITY_STATUS,
        layout.stats_integrity_rect,
        "Integrity Status",
        &engine.integrity_summary,
    );

    // 7. Preview/Log tabs & scrollable preview content panel
    let mut prev_tab_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_TOGGLE;
    if engine.preview_tab == PreviewTab::Content {
        prev_tab_st |= ST_SELECTED;
    }
    tree.push(NODE_TAB_PREVIEW, Role::Tab, prev_tab_st, layout.tab_preview, "Preview", "");

    let mut log_tab_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_TOGGLE;
    if engine.preview_tab == PreviewTab::Log {
        log_tab_st |= ST_SELECTED;
    }
    tree.push(NODE_TAB_LOG, Role::Tab, log_tab_st, layout.tab_log, "Activity Log", "");

    let preview_lines = engine.preview_lines();
    let mut snippet = String::new();
    for line in preview_lines.iter().skip(engine.preview_scroll).take(3) {
        if !snippet.is_empty() {
            snippet.push_str(" | ");
        }
        snippet.push_str(line);
        if snippet.len() >= 96 {
            break;
        }
    }
    tree.push(
        NODE_PREVIEW_PANEL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout.preview_body,
        if engine.preview_tab == PreviewTab::Log {
            "Activity Log Panel"
        } else {
            "Entry Preview Panel"
        },
        &snippet,
    );

    // 8. Bottom status bar
    tree.label_val(NODE_STATUS_BAR, layout.status_bar, "Status", &engine.status);

    tree
}

// ============================================================================
// Scroll, Adjust, and Command Helpers
// ============================================================================

fn scroll_table_arg(engine: &mut ArcBoxEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if engine.filtered_indices.is_empty() {
        return SemanticOutcome::Ok;
    }
    let max_i = engine.filtered_indices.len().saturating_sub(1);
    if verb_eq(s, "up") || verb_eq(s, "dec") {
        engine.move_selection(-1, VISIBLE_TABLE_ROWS);
    } else if verb_eq(s, "down") || verb_eq(s, "inc") {
        engine.move_selection(1, VISIBLE_TABLE_ROWS);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        engine.move_selection(-(VISIBLE_TABLE_ROWS as isize), VISIBLE_TABLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        engine.move_selection(VISIBLE_TABLE_ROWS as isize, VISIBLE_TABLE_ROWS);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        engine.jump_selection(false, VISIBLE_TABLE_ROWS);
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        engine.jump_selection(true, VISIBLE_TABLE_ROWS);
    } else if let Some(next) = parse_adjust_delta(s, engine.selected_row as i32, 1, 0, max_i as i32) {
        engine.selected_row = next.max(0) as usize;
        engine.preview_scroll = 0;
        engine.ensure_row_visible(VISIBLE_TABLE_ROWS);
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn scroll_preview_arg(engine: &mut ArcBoxEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_lines = engine.preview_lines().len().saturating_sub(1);
    if verb_eq(s, "up") || verb_eq(s, "dec") {
        engine.scroll_preview(-1);
    } else if verb_eq(s, "down") || verb_eq(s, "inc") {
        engine.scroll_preview(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        engine.scroll_preview(-5);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        engine.scroll_preview(5);
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        engine.preview_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        engine.preview_scroll = max_lines;
    } else if let Some(next) = parse_adjust_delta(s, engine.preview_scroll as i32, 2, 0, max_lines as i32) {
        engine.preview_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    SemanticOutcome::Ok
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let a = bytes[0];
        let b = bytes[bytes.len() - 1];
        if (a == b'"' && b == b'"') || (a == b'\'' && b == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

/// Execute a Semantic Control v3 command string against ArcBox state.
pub fn execute_command<F: FsBackend>(
    engine: &mut ArcBoxEngine,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "source") || verb_eq(verb, "tab") {
        let s = parse_kv_arg(args, "source")
            .or_else(|| parse_kv_arg(args, "tab"))
            .unwrap_or(args)
            .trim();
        let src = if verb_eq(s, "demo_zip") || verb_eq(s, "zip") || s == "1" {
            SourceKind::DemoZip
        } else if verb_eq(s, "demo_tar") || verb_eq(s, "tar") || s == "2" {
            SourceKind::DemoTar
        } else if verb_eq(s, "home") || verb_eq(s, "home_files") || s == "3" {
            SourceKind::HomeFiles
        } else if verb_eq(s, "repo") || verb_eq(s, "repo_fmp") || verb_eq(s, "fmp") || s == "4" {
            SourceKind::RepoFmp
        } else {
            return SemanticOutcome::Unsupported;
        };
        engine.select_source(fs, src);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open") {
        let spec = parse_kv_arg(args, "path")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or_else(|| unquote_if_wrapped(args));
        if spec.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(idx) = spec.parse::<usize>() {
            return if engine.open_discovered_archive(fs, idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            };
        }
        return if engine.open_archive_by_path(fs, spec) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "new_zip") {
        engine.action_new_zip(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add_sample") {
        engine.action_add_sample_txt(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "create_tar") {
        engine.action_create_tar(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "extract.selected") {
        engine.action_extract_selected(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "extract.all") {
        engine.action_extract_all(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "verify") {
        engine.action_verify_integrity();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "refresh") {
        engine.action_refresh_home(fs);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let q = parse_kv_arg(args, "query").unwrap_or_else(|| unquote_if_wrapped(args));
        engine.filter_focused = !q.is_empty();
        engine.set_filter(String::from(q));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter.clear") {
        engine.clear_filter();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "entry.select") {
        let spec = parse_kv_arg(args, "name")
            .or_else(|| parse_kv_arg(args, "idx"))
            .unwrap_or_else(|| unquote_if_wrapped(args));
        return if engine.select_entry_by_spec(spec, VISIBLE_TABLE_ROWS) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        };
    }

    if verb_eq(verb, "entry.preview") {
        let spec = unquote_if_wrapped(args);
        if !spec.is_empty() && !engine.select_entry_by_spec(spec, VISIBLE_TABLE_ROWS) {
            return SemanticOutcome::NotFound;
        }
        engine.activate_selected();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "entry.scroll") {
        return scroll_table_arg(engine, args);
    }

    if verb_eq(verb, "preview.tab") {
        let t = parse_kv_arg(args, "tab").unwrap_or(args).trim();
        if verb_eq(t, "content") || verb_eq(t, "preview") {
            engine.preview_tab = PreviewTab::Content;
            engine.preview_scroll = 0;
            return SemanticOutcome::Ok;
        }
        if verb_eq(t, "log") || verb_eq(t, "activity") {
            engine.preview_tab = PreviewTab::Log;
            engine.preview_scroll = 0;
            return SemanticOutcome::Ok;
        }
        if t.is_empty() || verb_eq(t, "toggle") {
            engine.preview_tab = match engine.preview_tab {
                PreviewTab::Content => PreviewTab::Log,
                PreviewTab::Log => PreviewTab::Content,
            };
            engine.preview_scroll = 0;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "preview.scroll") {
        return scroll_preview_arg(engine, args);
    }

    if verb_eq(verb, "help") {
        engine.set_status(
            "Cmds: source open new_zip add_sample create_tar extract.* verify refresh filter entry.* preview.*",
            StatusKind::Info,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let layout = AppLayout::compute();
        let js = schema_json(engine, &layout);
        engine.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            StatusKind::Info,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        engine.set_status(
            format!(
                "{} [{}] | {} entries ({}% saved) | {}",
                engine.archive.name,
                engine.archive.format.tag(),
                engine.archive.entries.len(),
                engine.archive.saved_ratio_pct(),
                engine.integrity_summary
            ),
            StatusKind::Info,
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch a direct OS-native `OP_SEMANTIC_ACT` action against `ArcBoxEngine`.
pub fn handle_semantic_act<F: FsBackend>(
    engine: &mut ArcBoxEngine,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(engine, fs, cmd)
            }
            SemanticAction::Scroll(arg) => scroll_table_arg(engine, arg),
            SemanticAction::Adjust(arg) => scroll_table_arg(engine, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Invoke => execute_command(engine, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NODE_TAB_DEMO_ZIP => handle_source_tab(engine, fs, SourceKind::DemoZip, action),
        NODE_TAB_DEMO_TAR => handle_source_tab(engine, fs, SourceKind::DemoTar, action),
        NODE_TAB_HOME_FILES => handle_source_tab(engine, fs, SourceKind::HomeFiles, action),
        NODE_TAB_REPO_FMP => handle_source_tab(engine, fs, SourceKind::RepoFmp, action),

        NODE_BTN_NEW_ZIP => match action {
            SemanticAction::Invoke => {
                engine.action_new_zip(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_ADD_SAMPLE => match action {
            SemanticAction::Invoke => {
                engine.action_add_sample_txt(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_EXTRACT_SEL => match action {
            SemanticAction::Invoke => {
                engine.action_extract_selected(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_EXTRACT_ALL => match action {
            SemanticAction::Invoke => {
                engine.action_extract_all(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_VERIFY => match action {
            SemanticAction::Invoke => {
                engine.action_verify_integrity();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_CREATE_TAR => match action {
            SemanticAction::Invoke => {
                engine.action_create_tar(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NODE_BTN_REFRESH => match action {
            SemanticAction::Invoke => {
                engine.action_refresh_home(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NODE_SEARCH_BOX => match action {
            SemanticAction::SetValue(text) => {
                engine.filter_focused = true;
                engine.set_filter(String::from(text));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                engine.filter_focused = true;
                engine.set_status("Type to filter archive entries (Esc to clear)", StatusKind::Info);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SEARCH_CLEAR => {
            if engine.filter.is_empty() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    engine.clear_filter();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        NODE_DISK_LIST => match action {
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Scroll(_) | SemanticAction::Adjust(_) => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NODE_TABLE_LIST => match action {
            SemanticAction::Focus => {
                engine.filter_focused = false;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                scroll_table_arg(engine, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },

        NODE_TAB_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                engine.preview_tab = PreviewTab::Content;
                engine.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                engine.preview_tab = match engine.preview_tab {
                    PreviewTab::Content => PreviewTab::Log,
                    PreviewTab::Log => PreviewTab::Content,
                };
                engine.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TAB_LOG => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                engine.preview_tab = PreviewTab::Log;
                engine.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => {
                engine.preview_tab = match engine.preview_tab {
                    PreviewTab::Content => PreviewTab::Log,
                    PreviewTab::Log => PreviewTab::Content,
                };
                engine.preview_scroll = 0;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PREVIEW_PANEL => match action {
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                scroll_preview_arg(engine, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },

        NODE_DISK_BASE..=NODE_DISK_END => {
            let idx = (node_id - NODE_DISK_BASE) as usize;
            if idx >= engine.active_disk_list().len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    engine.open_discovered_archive(fs, idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        NODE_ROW_BASE..=NODE_ROW_END => {
            if let SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) = action {
                return scroll_table_arg(engine, arg);
            }
            let row_offset = (node_id - NODE_ROW_BASE) as usize;
            let target = engine.scroll_row.saturating_add(row_offset);
            if target >= engine.filtered_indices.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    engine.filter_focused = false;
                    engine.select_visible_row(row_offset, VISIBLE_TABLE_ROWS);
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    engine.filter_focused = false;
                    engine.select_visible_row(row_offset, VISIBLE_TABLE_ROWS);
                    engine.activate_selected();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        NODE_ARCHIVE_TITLE | NODE_STATS_SUMMARY | NODE_INTEGRITY_STATUS | NODE_STATUS_BAR => {
            SemanticOutcome::Unsupported
        }

        _ => SemanticOutcome::NotFound,
    }
}

fn handle_source_tab<F: FsBackend>(
    engine: &mut ArcBoxEngine,
    fs: &F,
    src: SourceKind,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Invoke | SemanticAction::Select => {
            engine.select_source(fs, src);
            SemanticOutcome::Ok
        }
        SemanticAction::Focus => SemanticOutcome::Ok,
        _ => SemanticOutcome::Unsupported,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        archive::{build_fmp, ArchiveFormat},
        engine::{IntegrityState, MemoryFs},
        ui::{HEIGHT, WIDTH},
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        SCHEMA_JSON_MAX, ST_FOCUSED, ST_SECRET, ST_SELECTED,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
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
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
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
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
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
            fn str(&mut self) -> Result<(), String> {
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
                                    self.i += 5;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("ctrl byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad num at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P { b: s.as_bytes(), i: 0 };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_v3_valid_across_all_sources_and_no_secrets_leaked() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/sample.txt", b"FreeModOS test file\n");
        let fmp = build_fmp(
            "id demo\nversion 0.1.0\nname Demo Pkg\nkind app\nabi 1\nentry bin/demo.elf\n",
            &[("bin/demo.elf", b"\x7fELFdemo")],
        );
        fs.insert_file("/home/repo/demo-0.1.0.fmp", &fmp);

        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        let initial_tree = build_semantic_tree(&engine, &layout);
        initial_tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_eq!(initial_tree.len(), 26);
        assert_eq!(initial_tree.find(NID_APP_CTL).unwrap().label, "ArcBox Control");
        assert_eq!(initial_tree.find(NODE_TABLE_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(initial_tree.find(NODE_ROW_BASE).unwrap().parent_id, NODE_TABLE_LIST);
        assert_eq!(initial_tree.find(NODE_PREVIEW_PANEL).unwrap().role, Role::ScrollArea);

        for src in SourceKind::ALL {
            engine.select_source(&fs, src);
            let tree = build_semantic_tree(&engine, &layout);
            tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
            assert!(tree.find(NODE_INTEGRITY_STATUS).is_some());
            assert!(tree.find(NODE_PREVIEW_PANEL).is_some());
            assert!(tree.find(NODE_STATUS_BAR).is_some());
            assert!(tree.find(NODE_SEARCH_BOX).is_some());
            for n in tree.nodes() {
                if (n.states & ST_SECRET) != 0 {
                    assert!(n.value.is_empty());
                }
            }
        }
    }

    #[test]
    fn semantic_act_switches_sources_and_selects_rows() {
        let mut fs = MemoryFs::new();
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        build_semantic_tree(&engine, &layout).assert_valid_v3(WIDTH as i32, HEIGHT as i32);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_TAB_DEMO_TAR, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.source, SourceKind::DemoTar);
        assert_eq!(engine.archive.format, ArchiveFormat::Tar);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_ROW_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.selected_entry().unwrap().name, "notes/changelog.txt");

        let tree = build_semantic_tree(&engine, &layout);
        tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        let row2 = tree.find(NODE_ROW_BASE + 2).unwrap();
        assert_ne!(row2.states & ST_SELECTED, 0);
        let preview = tree.find(NODE_PREVIEW_PANEL).unwrap();
        assert!(preview.value.contains("CRC32"));
    }

    #[test]
    fn semantic_act_filters_entries_and_clears_search() {
        let mut fs = MemoryFs::new();
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                NODE_SEARCH_BOX,
                SemanticAction::SetValue("toml")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.filtered_indices.len(), 1);
        assert_eq!(engine.selected_entry().unwrap().name, "config.toml");

        let tree = build_semantic_tree(&engine, &layout);
        tree.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        let sbox = tree.find(NODE_SEARCH_BOX).unwrap();
        assert_eq!(sbox.value, "toml");
        assert_ne!(sbox.states & ST_FOCUSED, 0);
        assert!(tree.find(NODE_SEARCH_CLEAR).is_some());

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_SEARCH_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.filtered_indices.len(), 4);
        assert!(build_semantic_tree(&engine, &layout)
            .find(NODE_SEARCH_CLEAR)
            .is_none());
    }

    #[test]
    fn semantic_actions_all_eight_variants_and_commands() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/sample.txt", b"Semantic v3 command test\nline 2\nline 3\nline 4\n");
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        // SetValue fallback + Command on NID_APP_CTL
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::SetValue("source demo_tar")), SemanticOutcome::Ok);
        assert_eq!(engine.archive.format, ArchiveFormat::Tar);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("source demo_zip")), SemanticOutcome::Ok);
        assert_eq!(engine.archive.format, ArchiveFormat::Zip);

        // Filter & clear via command
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("filter readme")), SemanticOutcome::Ok);
        assert_eq!(engine.filtered_indices.len(), 1);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("filter.clear")), SemanticOutcome::Ok);
        assert_eq!(engine.filtered_indices.len(), 4);

        // Entry select, preview, scroll, and Adjust on NODE_TABLE_LIST & NODE_PREVIEW_PANEL
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("entry.select config.toml")), SemanticOutcome::Ok);
        assert_eq!(engine.selected_entry().unwrap().name, "config.toml");
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("entry.preview 0")), SemanticOutcome::Ok);
        assert_eq!(engine.selected_row, 0);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NODE_TABLE_LIST, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert_eq!(engine.selected_row, 1);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NODE_TABLE_LIST, SemanticAction::Adjust("+2")), SemanticOutcome::Ok);
        assert_eq!(engine.selected_row, 3);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("entry.scroll top")), SemanticOutcome::Ok);
        assert_eq!(engine.selected_row, 0);

        // Preview tab toggle & preview scroll
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NODE_TAB_PREVIEW, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert_eq!(engine.preview_tab, PreviewTab::Log);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("preview.tab content")), SemanticOutcome::Ok);
        assert_eq!(engine.preview_tab, PreviewTab::Content);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NODE_PREVIEW_PANEL, SemanticAction::Scroll("down")), SemanticOutcome::Ok);
        assert_eq!(engine.preview_scroll, 1);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("preview.scroll top")), SemanticOutcome::Ok);
        assert_eq!(engine.preview_scroll, 0);

        // Archive operations: verify, extract.selected, extract.all, new_zip, add_sample, create_tar, refresh, open
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("verify")), SemanticOutcome::Ok);
        assert_eq!(engine.integrity, IntegrityState::Verified);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("extract.selected")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("extract.all")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("new_zip")), SemanticOutcome::Ok);
        assert!(fs.read_file("/home/arcbox-new-1.zip", 65536).is_ok());
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("add_sample")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("create_tar")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("refresh")), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("open /home/arcbox-new-1.zip")), SemanticOutcome::Ok);
        assert_eq!(engine.archive.name, "arcbox-new-1.zip");

        // help, schema, status
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("help")), SemanticOutcome::Ok);
        assert!(engine.status.contains("Cmds:"));
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")), SemanticOutcome::Ok);
        assert!(engine.status.contains("Schema v3:"));
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NID_APP_CTL, SemanticAction::Command("status")), SemanticOutcome::Ok);
        assert!(engine.status.contains("arcbox-new-1.zip"));

        build_semantic_tree(&engine, &layout).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut fs = MemoryFs::new();
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        assert_eq!(engine.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&engine, &layout);
        let mut logger = SemanticLogger::new("arcbox");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("verify")),
            &mut logger,
            300,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut engine, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ArcBox Control");

        assert_logger_bounded_and_redacted(&mut engine.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let fs = MemoryFs::new();
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        let json = schema_json(&engine, &layout);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeded 8 KiB: {}", json.len());
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"arcbox\""));
        for c in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", c.verb);
            assert!(json.contains(&needle), "schema missing verb {}", c.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_engine, &layout)"
        );
    }

    #[test]
    fn semantic_act_returns_not_found_and_unsupported_cleanly() {
        let mut fs = MemoryFs::new();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        assert_eq!(handle_semantic_act(&mut engine, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);
        assert_eq!(handle_semantic_act(&mut engine, &mut fs, NODE_ROW_BASE + 9, SemanticAction::Invoke), SemanticOutcome::NotFound);
        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_BTN_NEW_ZIP, SemanticAction::SetValue("invalid")),
            SemanticOutcome::Unsupported
        );
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
    }

    #[test]
    fn layout_hit_testing_matches_semantic_controls() {
        let layout = AppLayout::compute();
        assert_eq!(
            layout.hit_test(layout.btn_new_zip.left + 10, layout.btn_new_zip.top + 10, false),
            Some(crate::ui::HitTarget::Toolbar(crate::ui::ToolbarBtn::NewZip))
        );
        assert_eq!(
            layout.hit_test(layout.src_tabs[3].1.left + 10, layout.src_tabs[3].1.top + 10, false),
            Some(crate::ui::HitTarget::SourceTab(SourceKind::RepoFmp))
        );
        assert_eq!(
            layout.hit_test(layout.table_rows[1].left + 20, layout.table_rows[1].top + 10, false),
            Some(crate::ui::HitTarget::TableRow(1))
        );
    }
}
