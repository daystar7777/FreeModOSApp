//! OS-Native Semantic UI tree builder and direct `OP_SEMANTIC_ACT` router for ArcBox.
//!
//! Compiles on BOTH host (`cargo test`) and FreeModOS bare-metal (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::{
    archive::{calc_ratio_saved_pct, entry_type_label, format_bytes, sha256_short, ArchiveFormat},
    engine::{ArcBoxEngine, FsBackend, PreviewTab, SourceKind, StatusKind},
    ui::{AppLayout, VISIBLE_DISK_ROWS, VISIBLE_TABLE_ROWS},
};

// ============================================================================
// Stable Semantic Node IDs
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

// Discovered on-disk archive items (40..43)
pub const NODE_DISK_BASE: u32 = 40;
pub const NODE_DISK_END: u32 = 43;

// Visible table entry rows (50..59)
pub const NODE_ROW_BASE: u32 = 50;
pub const NODE_ROW_END: u32 = 59;

// Archive stats & integrity readouts (70..72)
pub const NODE_ARCHIVE_TITLE: u32 = 70;
pub const NODE_STATS_SUMMARY: u32 = 71;
pub const NODE_INTEGRITY_STATUS: u32 = 72;

// Preview / Log tabs and preview content panel (80..82)
pub const NODE_TAB_PREVIEW: u32 = 80;
pub const NODE_TAB_LOG: u32 = 81;
pub const NODE_PREVIEW_PANEL: u32 = 82;

// Bottom status bar (90)
pub const NODE_STATUS_BAR: u32 = 90;

/// Build a deterministic, bounded OS-native semantic tree matching the painted layout.
pub fn build_semantic_tree(engine: &ArcBoxEngine, layout: &AppLayout) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // 4. Discovered on-disk archives list items
    let disk_list = engine.active_disk_list();
    for i in 0..VISIBLE_DISK_ROWS {
        let Some(item) = disk_list.get(i) else { break };
        let selected = engine.selected_disk_idx == Some(i)
            && engine.archive.source_path.as_deref() == Some(item.path.as_str());
        let val = format!("{} | {}", item.format_tag, format_bytes(item.size));
        tree.list_item(
            NODE_DISK_BASE + i as u32,
            layout.disk_rows[i],
            &item.name,
            &val,
            selected,
        );
    }

    // 5. Visible archive entry table rows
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
        tree.list_item(
            NODE_ROW_BASE + row_i as u32,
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

    // 7. Preview/Log tabs & preview content panel
    tree.tab(
        NODE_TAB_PREVIEW,
        layout.tab_preview,
        "Preview",
        engine.preview_tab == PreviewTab::Content,
        false,
    );
    tree.tab(
        NODE_TAB_LOG,
        layout.tab_log,
        "Activity Log",
        engine.preview_tab == PreviewTab::Log,
        false,
    );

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
    tree.panel(
        NODE_PREVIEW_PANEL,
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

/// Dispatch a direct OS-native `OP_SEMANTIC_ACT` action against `ArcBoxEngine`.
pub fn handle_semantic_act<F: FsBackend>(
    engine: &mut ArcBoxEngine,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
                SemanticAction::Invoke => {
                    engine.clear_filter();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        NODE_TAB_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                engine.preview_tab = PreviewTab::Content;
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
    use app_semantic::{ST_FOCUSED, ST_SECRET, ST_SELECTED};

    #[test]
    fn semantic_tree_is_valid_across_all_sources_and_no_secrets_leaked() {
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
        initial_tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(initial_tree.len(), 23);

        for src in SourceKind::ALL {
            engine.select_source(&fs, src);
            let tree = build_semantic_tree(&engine, &layout);
            tree.assert_valid(WIDTH as i32, HEIGHT as i32);
            assert!(tree.find(NODE_INTEGRITY_STATUS).is_some());
            assert!(tree.find(NODE_PREVIEW_PANEL).is_some());
            assert!(tree.find(NODE_STATUS_BAR).is_some());
            assert!(tree.find(NODE_SEARCH_BOX).is_some());
            // Verify zero secret-role leaks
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
        let initial_tree = build_semantic_tree(&engine, &layout);
        initial_tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(initial_tree.len(), 23);

        // Switch to Demo TAR via semantic Select
        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_TAB_DEMO_TAR, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.source, SourceKind::DemoTar);
        assert_eq!(engine.archive.format, ArchiveFormat::Tar);

        // Select row 2 (notes/changelog.txt) and invoke preview
        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_ROW_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.selected_entry().unwrap().name, "notes/changelog.txt");

        let tree = build_semantic_tree(&engine, &layout);
        tree.assert_valid(WIDTH as i32, HEIGHT as i32);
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
        let initial_tree = build_semantic_tree(&engine, &layout);
        initial_tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(initial_tree.len(), 23);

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
        tree.assert_valid(WIDTH as i32, HEIGHT as i32);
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
    fn semantic_act_invokes_toolbar_actions_and_log_tab() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/sample.txt", b"Semantic test sample content\n");
        let layout = AppLayout::compute();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);
        let initial_tree = build_semantic_tree(&engine, &layout);
        initial_tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(initial_tree.len(), 23);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_BTN_VERIFY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.integrity, IntegrityState::Verified);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_BTN_EXTRACT_SEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(fs.read_file("/home/arcbox_out/demo-workspace/sample.txt", 4096).is_ok());

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_BTN_CREATE_TAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.archive.format, ArchiveFormat::Tar);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_BTN_REFRESH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!engine.home_archives.is_empty());

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_TAB_LOG, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(engine.preview_tab, PreviewTab::Log);

        let tree = build_semantic_tree(&engine, &layout);
        tree.assert_valid(WIDTH as i32, HEIGHT as i32);
        assert_eq!(
            tree.find(NODE_PREVIEW_PANEL).unwrap().label,
            "Activity Log Panel"
        );
    }

    #[test]
    fn semantic_act_returns_not_found_and_unsupported_cleanly() {
        let mut fs = MemoryFs::new();
        let mut engine = ArcBoxEngine::new();
        engine.init(&fs);

        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut engine, &mut fs, NODE_ROW_BASE + 9, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(
                &mut engine,
                &mut fs,
                NODE_BTN_NEW_ZIP,
                SemanticAction::SetValue("invalid")
            ),
            SemanticOutcome::Unsupported
        );
        assert!(app_semantic::is_alt_f4(
            app_semantic::VK_F4,
            app_semantic::MOD_ALT_BIT
        ));
    }

    #[test]
    fn layout_hit_testing_matches_semantic_controls() {
        let layout = AppLayout::compute();
        assert_eq!(
            layout.hit_test(
                layout.btn_new_zip.left + 10,
                layout.btn_new_zip.top + 10,
                false
            ),
            Some(crate::ui::HitTarget::Toolbar(crate::ui::ToolbarBtn::NewZip))
        );
        assert_eq!(
            layout.hit_test(
                layout.src_tabs[3].1.left + 10,
                layout.src_tabs[3].1.top + 10,
                false
            ),
            Some(crate::ui::HitTarget::SourceTab(SourceKind::RepoFmp))
        );
        assert_eq!(
            layout.hit_test(
                layout.table_rows[1].left + 20,
                layout.table_rows[1].top + 10,
                false
            ),
            Some(crate::ui::HitTarget::TableRow(1))
        );
    }
}
