//! RuleBox — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Hazel-style Automated Local Folder Rule Engine & Safe File Organizer.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
#[cfg(target_os = "none")]
mod fs_native;
mod io_formats;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_RETURN, VK_TAB, WS_VISIBLE,
    };

    use crate::engine::{
        FocusField, HitTarget, Layout, RuleBoxState, RuleCrudBtn, ToolbarBtn, WATCH_PRESETS,
        WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::fs_native::NativeFs;
    use crate::model::{RightTab, SourceMode};
    use crate::semantic::{self, SemanticEffects};
    use crate::ui::{self, PointerUi};

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn cursor_for_hit(hit: Option<HitTarget>) -> u32 {
        match hit {
            Some(HitTarget::EditorField(_)) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_toolbar(state: &mut RuleBoxState, fs: &mut NativeFs, btn: ToolbarBtn) {
        match btn {
            ToolbarBtn::DryRun => state.run_dry_run(fs),
            ToolbarBtn::Apply => {
                state.apply_rules(fs);
            }
            ToolbarBtn::UndoRun => {
                state.undo_last_run(fs);
            }
            ToolbarBtn::ToggleSource => {
                state.source_mode = match state.source_mode {
                    SourceMode::LiveHome => SourceMode::SandboxDemo,
                    SourceMode::SandboxDemo => SourceMode::LiveHome,
                };
                state.run_dry_run(fs);
            }
            ToolbarBtn::SaveRules => {
                state.save_rules(fs);
            }
            ToolbarBtn::LoadRules => {
                if state.load_rules(fs) {
                    state.run_dry_run(fs);
                }
            }
            ToolbarBtn::ExportJson => {
                state.export_rules_json_file(fs);
            }
            ToolbarBtn::ExportMd => {
                state.export_audit_md_file(fs);
            }
            ToolbarBtn::ExportCsv => {
                state.export_audit_csv_file(fs);
            }
            ToolbarBtn::CycleFilter => {
                state.filter_mode = state.filter_mode.next();
                state.table_scroll = 0;
                state.set_status(format!("Filter -> {}", state.filter_mode.label()), false);
            }
            ToolbarBtn::ResetPresets => {
                state.reset_curated_presets();
                state.save_rules(fs);
            }
            ToolbarBtn::ToggleTheme => {
                state.theme = state.theme.toggle();
                state.set_status(format!("Theme -> {}", state.theme.label()), false);
            }
        }
    }

    fn handle_click(state: &mut RuleBoxState, fs: &mut NativeFs, target: HitTarget) {
        match target {
            HitTarget::Toolbar(btn) => handle_toolbar(state, fs, btn),
            HitTarget::RuleCrud(btn) => {
                match btn {
                    RuleCrudBtn::Add => state.add_new_rule(),
                    RuleCrudBtn::Duplicate => state.duplicate_selected_rule(),
                    RuleCrudBtn::MoveUp => {
                        state.move_selected_rule_up();
                    }
                    RuleCrudBtn::MoveDown => {
                        state.move_selected_rule_down();
                    }
                    RuleCrudBtn::Delete => {
                        state.delete_selected_rule();
                    }
                    RuleCrudBtn::EnableAll => state.enable_all_rules(),
                    RuleCrudBtn::ScrollUp => state.scroll_rules(-1),
                    RuleCrudBtn::ScrollDown => state.scroll_rules(1),
                }
                if state.dirty_rules {
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::RuleToggle(idx) => {
                if state.toggle_rule_enabled(idx) {
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::RuleSelect(idx) => {
                state.select_rule(idx);
                state.focus = FocusField::None;
            }
            HitTarget::EditorEnabledToggle => {
                if state.toggle_rule_enabled(state.selected_rule) {
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::EditorField(f) => {
                state.focus = f;
            }
            HitTarget::WatchPreset(i) => {
                if let Some(&preset) = WATCH_PRESETS.get(i) {
                    state.set_field_value(FocusField::WatchFolder, preset);
                    state.set_status(format!("Watch folder -> {preset}"), false);
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::MatchModeBtn(mode) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.match_mode = mode;
                    state.dirty_rules = true;
                    state.set_status(format!("Match mode -> {}", mode.label()), false);
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::ActionModeBtn(act) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.action = act;
                    state.dirty_rules = true;
                    state.set_status(format!("Rule action -> {}", act.label()), false);
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::ConflictPolicyBtn(pol) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.conflict_policy = pol;
                    state.dirty_rules = true;
                    state.set_status(format!("Conflict policy -> {}", pol.label()), false);
                    let _ = state.save_rules(fs);
                }
            }
            HitTarget::TabBtn(tab) => {
                state.right_tab = tab;
                state.table_scroll = 0;
                state.selected_row = None;
            }
            HitTarget::TableScrollUp => state.scroll_table(-1),
            HitTarget::TableScrollDown => state.scroll_table(1),
            HitTarget::TableRow(row_idx) => {
                state.selected_row = Some(row_idx);
                match state.right_tab {
                    RightTab::RollbackJournal => {
                        if let Some(rb) = state.rollback_journal.get(row_idx) {
                            state.set_status(
                                format!("Rollback #{}: {} — {}", row_idx + 1, rb.rule_name, rb.summary),
                                false,
                            );
                        }
                    }
                    RightTab::DryRunDiff | RightTab::ExecutionLog => {
                        let indices = state.filtered_plan_indices();
                        if let Some(&real_i) = indices.get(row_idx) {
                            let src = if state.right_tab == RightTab::DryRunDiff {
                                &state.dry_run_plan
                            } else {
                                &state.exec_log
                            };
                            if let Some(e) = src.get(real_i) {
                                state.set_status(
                                    format!(
                                        "[{}] {} -> {} ({})",
                                        e.rule_name, e.source_path, e.target_path, e.note
                                    ),
                                    false,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn handle_key(
        state: &mut RuleBoxState,
        fs: &mut NativeFs,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        if alt {
            return false;
        }
        if ctrl {
            match vk {
                0x53 => {
                    // Ctrl+S: Save rules
                    state.save_rules(fs);
                    return true;
                }
                0x4F => {
                    // Ctrl+O: Load rules
                    if state.load_rules(fs) {
                        state.run_dry_run(fs);
                    }
                    return true;
                }
                0x52 => {
                    // Ctrl+R: Dry-Run Scan
                    state.run_dry_run(fs);
                    return true;
                }
                0x5A => {
                    // Ctrl+Z: Undo Last Run
                    state.undo_last_run(fs);
                    return true;
                }
                0x4E => {
                    // Ctrl+N: Add new rule
                    state.add_new_rule();
                    return true;
                }
                0x44 => {
                    // Ctrl+D: Toggle Theme
                    state.theme = state.theme.toggle();
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_ESCAPE => {
                state.focus = FocusField::None;
                return true;
            }
            VK_TAB => {
                state.cycle_focus();
                return true;
            }
            VK_BACK => {
                let changed = state.backspace();
                if changed {
                    let _ = state.save_rules(fs);
                }
                return changed;
            }
            VK_RETURN => {
                if state.focus != FocusField::None {
                    let _ = state.save_rules(fs);
                    state.run_dry_run(fs);
                    return true;
                }
                return false;
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            let changed = state.insert_char(ch);
            if changed {
                let _ = state.save_rules(fs);
            }
            return changed;
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &RuleBoxState,
        ptr: PointerUi,
    ) {
        let mut surf = client.surface_mut(win);
        ui::render(&mut surf, font, win.active, state, ptr);
        drop(surf);
        let _ = client.commit_full(win);
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "RuleBox",
        ) else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-box entire state to guarantee safety inside FreeModOS's 64 KiB bare-metal stack.
        let mut state = Box::new(RuleBoxState::new());
        // Restore persisted user rules from /home/.appdata/rulebox/rules.json if present.
        if state.load_rules(&fs) {
            state.run_dry_run(&fs);
        } else {
            // Run live scan (auto-falls back to 10-file Sandbox if /home is empty).
            state.run_dry_run(&fs);
        }

        let font = Font8x16::embedded();
        let mut ptr = PointerUi::default();
        let mut drag_win: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &state, ptr);
        semantic::build_semantic_tree(&state).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut effects = SemanticEffects::default();
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        if effects.save_rules {
                            state.save_rules(&mut fs);
                        }
                        if effects.load_rules {
                            if state.load_rules(&fs) {
                                state.run_dry_run(&fs);
                            }
                        }
                        if effects.dry_run {
                            state.run_dry_run(&fs);
                        }
                        if effects.apply_rules {
                            state.apply_rules(&mut fs);
                        }
                        if effects.undo_run {
                            state.undo_last_run(&mut fs);
                        }
                        if effects.export_json {
                            state.export_rules_json_file(&mut fs);
                        }
                        if effects.export_md {
                            state.export_audit_md_file(&mut fs);
                        }
                        if effects.export_csv {
                            state.export_audit_csv_file(&mut fs);
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerUi::default();
                            drag_win = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) => {
                        if k.flags & KEY_FLAG_DOWN != 0 {
                            if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            redraw |= handle_key(&mut state, &mut fs, k.vk, k.modifiers, k.input);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                drag_win = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag_win {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hit = state.hit_test(p.x, p.y);
                                if ptr.hover != hit {
                                    ptr.hover = hit;
                                    let _ = client.set_cursor(cursor_for_hit(hit));
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ptr.pressed.take() {
                                let hit = state.hit_test(p.x, p.y);
                                ptr.hover = hit;
                                if hit == Some(target) {
                                    handle_click(&mut state, &mut fs, target);
                                }
                                redraw = true;
                            }
                            drag_win = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 {
                                -1
                            } else if p.wheel < 0 {
                                1
                            } else {
                                0
                            };
                            if step != 0 {
                                if Layout::sidebar_panel().contains_point(p.x, p.y) {
                                    state.scroll_rules(step);
                                } else if Layout::table_panel().contains_point(p.x, p.y) {
                                    state.scroll_table(step);
                                }
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                draw_frame(&mut client, &mut win, &font, &state, ptr);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                semantic::build_semantic_tree(&state).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use alloc::string::String;
    use alloc::vec;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};

    use crate::engine::{
        build_dry_run_plan, execute_plan_with_rollback, expand_rename_pattern, glob_match,
        rollback_journal_ops, rule_matches_entry, FocusField, RuleBoxState, WIN_H, WIN_W,
    };
    use crate::io_formats::{
        export_audit_csv, export_audit_markdown, parse_rules_json, serialize_rules_json,
    };
    use crate::model::{
        default_curated_rules, validate_safe_home_path, ConflictKind, ConflictPolicy, DiskEntry,
        FolderRule, FsBackend, MatchMode, MemoryFs, PlanStatus, RightTab, RuleAction, SourceMode,
        RULES_SAVE_PATH,
    };
    use crate::semantic::{
        self, SemanticEffects, ID_BTN_ACT_COPY, ID_BTN_APPLY, ID_BTN_CONF_OVERWRITE,
        ID_BTN_DRY_RUN, ID_BTN_EXPORT_CSV, ID_BTN_EXPORT_JSON, ID_BTN_EXPORT_MD, ID_BTN_LOAD_RULES,
        ID_BTN_MATCH_GLOB, ID_BTN_RULE_ADD, ID_BTN_RULE_DOWN, ID_BTN_RULE_DUP, ID_BTN_RULE_UP,
        ID_BTN_SAVE_RULES, ID_BTN_UNDO_RUN, ID_BTN_WATCH_PRESET_BASE, ID_CHK_EDITOR_ENABLED,
        ID_INPUT_DEST_DIR, ID_INPUT_MATCH_PATTERN, ID_INPUT_MIN_SIZE_KIB, ID_INPUT_RENAME_PATTERN,
        ID_INPUT_RULE_NAME, ID_INPUT_WATCH_FOLDER, ID_RULE_CHECK_BASE, ID_RULE_ROW_BASE,
        ID_TAB_EXEC_LOG, ID_TAB_ROLLBACK,
    };

    #[test]
    fn curated_five_rules_and_crud_priority_ordering() {
        let mut st = RuleBoxState::new();
        assert_eq!(st.rules.len(), 5);
        assert_eq!(st.rules[0].name, "Sort Images");
        assert_eq!(st.rules[1].name, "Collect Documents");
        assert_eq!(st.rules[2].name, "Archive Logs");
        assert_eq!(st.rules[2].min_size_kib, 1);
        assert_eq!(st.rules[2].rename_pattern, "log_{stem}.{ext}");
        assert_eq!(st.rules[3].name, "Organize Media");
        assert_eq!(st.rules[4].name, "Group Code & Data");
        assert_eq!(st.rules[4].action, RuleAction::Copy);

        // Add, duplicate, reorder, toggle, delete
        st.add_new_rule();
        assert_eq!(st.rules.len(), 6);
        assert_eq!(st.selected_rule, 5);
        assert!(st.move_selected_rule_up());
        assert_eq!(st.selected_rule, 4);
        assert!(st.move_selected_rule_down());
        assert_eq!(st.selected_rule, 5);
        st.duplicate_selected_rule();
        assert_eq!(st.rules.len(), 7);
        assert!(st.toggle_rule_enabled(6));
        assert!(!st.rules[6].enabled);
        assert!(st.delete_selected_rule());
        assert_eq!(st.rules.len(), 6);
    }

    #[test]
    fn glob_extension_prefix_contains_and_size_matching() {
        // Glob wildcard tests
        assert!(glob_match("report_202?_*.pdf", "REPORT_2026_q4.PDF"));
        assert!(glob_match("*.tar.gz", "backup.tar.gz"));
        assert!(!glob_match("report_202?.pdf", "report_20260.pdf"));
        assert!(glob_match("a*b*c", "axxxbyyyc"));
        assert!(!glob_match("a*b*c", "axxxbyyy"));

        let rules = default_curated_rules();
        let archive_logs = &rules[2]; // .log,.tmp & size > 1 KiB (1024 bytes)

        let small_log = DiskEntry {
            name: String::from("tiny.log"),
            is_dir: false,
            size: 1024, // exactly 1 KiB -> NOT > 1 KiB
        };
        let big_log = DiskEntry {
            name: String::from("kernel.LOG"),
            is_dir: false,
            size: 1025, // > 1 KiB -> matches!
        };
        assert!(!rule_matches_entry(archive_logs, &small_log));
        assert!(rule_matches_entry(archive_logs, &big_log));

        // Prefix, Contains, and Max Size KiB
        let prefix_rule = FolderRule {
            id: 20,
            name: String::from("Invoices"),
            enabled: true,
            watch_folder: String::from("/home"),
            match_mode: MatchMode::Prefix,
            match_pattern: String::from("INV_"),
            min_size_kib: 0,
            max_size_kib: 10,
            action: RuleAction::Move,
            dest_dir: String::from("/home/Finance"),
            rename_pattern: String::new(),
            conflict_policy: ConflictPolicy::Skip,
            tag: String::new(),
        };
        assert!(rule_matches_entry(
            &prefix_rule,
            &DiskEntry {
                name: String::from("inv_2026.pdf"),
                is_dir: false,
                size: 10 * 1024,
            }
        ));
        assert!(!rule_matches_entry(
            &prefix_rule,
            &DiskEntry {
                name: String::from("inv_2026.pdf"),
                is_dir: false,
                size: 10 * 1024 + 1, // exceeds max_size_kib
            }
        ));

        let contains_rule = FolderRule {
            match_mode: MatchMode::Contains,
            match_pattern: String::from("draft"),
            max_size_kib: 0,
            ..prefix_rule.clone()
        };
        assert!(rule_matches_entry(
            &contains_rule,
            &DiskEntry {
                name: String::from("spec_DRAFT_v2.md"),
                is_dir: false,
                size: 200,
            }
        ));
    }

    #[test]
    fn rename_pattern_token_expansion_and_sanitization() {
        assert_eq!(
            expand_rename_pattern("log_{stem}.{ext}", "kernel_crash.log", 1).unwrap(),
            "log_kernel_crash.log"
        );
        assert_eq!(
            expand_rename_pattern("{idx}_{stem}.{ext}", "archive.tar.gz", 7).unwrap(),
            "7_archive.tar.gz"
        );
        assert_eq!(
            expand_rename_pattern("copy_{stem}_{idx}.{ext}", "README", 3).unwrap(),
            "copy_README_3"
        );
        assert_eq!(
            expand_rename_pattern("", "photo.png", 1).unwrap(),
            "photo.png"
        );
        // Reject path traversal inside rename patterns!
        assert!(expand_rename_pattern("../etc/{stem}", "passwd", 1).is_err());
        assert!(expand_rename_pattern("sub/{stem}.{ext}", "a.txt", 1).is_err());
    }

    #[test]
    fn conflict_policies_skip_number_suffix_and_overwrite() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/banner.png", b"new-banner");
        fs.insert_file("/home/Pictures/banner.png", b"existing-banner");
        fs.insert_file("/home/Pictures/banner_1.png", b"existing-banner-1");

        // 1. NumberSuffix -> picks banner_2.png
        let mut rules = vec![default_curated_rules()[0].clone()];
        rules[0].conflict_policy = ConflictPolicy::NumberSuffix;
        let plan_suffix = build_dry_run_plan(&rules, &fs);
        assert_eq!(plan_suffix.len(), 1);
        assert_eq!(plan_suffix[0].conflict, ConflictKind::Numbered);
        assert_eq!(plan_suffix[0].target_path, "/home/Pictures/banner_2.png");
        assert_eq!(plan_suffix[0].status, PlanStatus::Planned);

        // 2. Skip -> leaves existing untouched
        rules[0].conflict_policy = ConflictPolicy::Skip;
        let plan_skip = build_dry_run_plan(&rules, &fs);
        assert_eq!(plan_skip[0].conflict, ConflictKind::Skipped);
        assert_eq!(plan_skip[0].status, PlanStatus::SkippedConflict);

        // 3. Overwrite -> replaces target & backs up original for rollback!
        rules[0].conflict_policy = ConflictPolicy::Overwrite;
        let plan_ow = build_dry_run_plan(&rules, &fs);
        assert_eq!(plan_ow[0].conflict, ConflictKind::Overwritten);
        assert_eq!(plan_ow[0].status, PlanStatus::Planned);
        let (_, journal, summary) = execute_plan_with_rollback(&plan_ow, &mut fs);
        assert_eq!(summary.applied, 1);
        assert_eq!(fs.read_file("/home/Pictures/banner.png", 64).unwrap(), b"new-banner");
        assert!(!fs.exists("/home/banner.png"));

        // Rollback must restore BOTH /home/banner.png AND the overwritten /home/Pictures/banner.png!
        let (restored, failed, leftover) = rollback_journal_ops(&journal, &mut fs);
        assert_eq!((restored, failed, leftover.len()), (1, 0, 0));
        assert_eq!(fs.read_file("/home/banner.png", 64).unwrap(), b"new-banner");
        assert_eq!(
            fs.read_file("/home/Pictures/banner.png", 64).unwrap(),
            b"existing-banner"
        );
    }

    #[test]
    fn path_escape_security_blocks_system_and_traversal() {
        for bad in [
            "/sys",
            "/sys/kernel",
            "/bin/sh",
            "/etc/passwd",
            "/home/../etc/passwd",
            "/home/../../sys/boot",
            "/home/.appdata/rulebox",
            "/home/apps/rulebox",
            "relative/path",
            "/",
            "",
        ] {
            assert!(
                validate_safe_home_path(bad).is_err(),
                "Expected path to be blocked: {bad}"
            );
        }
        assert_eq!(validate_safe_home_path("/home").unwrap(), "/home");
        assert_eq!(
            validate_safe_home_path("/home/Pictures/").unwrap(),
            "/home/Pictures"
        );

        // Malicious rules attempting to target /sys or ../etc must be blocked in Dry-Run & Apply!
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/secret.png", b"img");
        let malicious = vec![
            FolderRule {
                id: 90,
                name: String::from("Escape Watch"),
                enabled: true,
                watch_folder: String::from("/etc"),
                match_mode: MatchMode::Glob,
                match_pattern: String::from("*"),
                min_size_kib: 0,
                max_size_kib: 0,
                action: RuleAction::Move,
                dest_dir: String::from("/home/Stolen"),
                rename_pattern: String::new(),
                conflict_policy: ConflictPolicy::Overwrite,
                tag: String::new(),
            },
            FolderRule {
                id: 91,
                name: String::from("Escape Dest"),
                enabled: true,
                watch_folder: String::from("/home"),
                match_mode: MatchMode::Extensions,
                match_pattern: String::from(".png"),
                min_size_kib: 0,
                max_size_kib: 0,
                action: RuleAction::Move,
                dest_dir: String::from("/home/../sys/evil"),
                rename_pattern: String::new(),
                conflict_policy: ConflictPolicy::Overwrite,
                tag: String::new(),
            },
        ];

        let plan = build_dry_run_plan(&malicious, &fs);
        assert!(plan.iter().all(|e| e.status == PlanStatus::BlockedSecurity));
        let (_, journal, summary) = execute_plan_with_rollback(&plan, &mut fs);
        assert_eq!(summary.applied, 0);
        assert_eq!(summary.blocked, plan.len());
        assert!(journal.is_empty());
        assert!(fs.exists("/home/secret.png"));
    }

    #[test]
    fn dry_run_vs_apply_and_full_rollback_on_memory_fs() {
        let mut fs = MemoryFs::new_sandbox_sample();
        let initial_files = fs.file_paths();
        assert_eq!(initial_files.len(), 10);

        let mut st = RuleBoxState::new();
        st.source_mode = SourceMode::LiveHome;

        // 1. Dry-Run must evaluate 9 matching files (tiny_trace.log <= 1 KiB excluded) and modify ZERO files!
        st.run_dry_run(&fs);
        assert!(!st.active_scan_is_sandbox);
        assert_eq!(st.dry_run_plan.len(), 9);
        assert_eq!(fs.file_paths(), initial_files);

        // 2. Apply Rules executes real moves, renames, and copies!
        let summary = st.apply_rules(&mut fs);
        assert_eq!(summary.applied, 9);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.blocked, 0);
        assert_eq!(st.rollback_journal.len(), 9);

        // Verify moved/renamed/copied destinations
        assert!(fs.exists("/home/Pictures/holiday_photo.png"));
        assert!(!fs.exists("/home/holiday_photo.png"));
        assert!(fs.exists("/home/Documents/q4_roadmap.pdf"));
        assert!(fs.exists("/home/Logs/log_kernel_crash.log"));
        assert!(fs.exists("/home/Logs/log_build_cache.tmp"));
        assert!(fs.exists("/home/tiny_trace.log")); // untouched (<= 1 KiB)!
        assert!(fs.exists("/home/Media/synth_pad.wav"));
        // Code & Data is Copy: BOTH source and /home/Projects copy exist!
        assert!(fs.exists("/home/main_engine.rs"));
        assert!(fs.exists("/home/Projects/main_engine.rs"));
        assert!(fs.exists("/home/Projects/metrics_export.csv"));

        // 3. Undo Last Run cleanly restores ALL moved/renamed files and deletes copies!
        let (restored, failed) = st.undo_last_run(&mut fs);
        assert_eq!((restored, failed), (9, 0));
        assert!(st.rollback_journal.is_empty());
        assert_eq!(fs.file_paths(), initial_files);
    }

    #[test]
    fn sandbox_fallback_activates_when_live_home_is_empty() {
        let empty_home = MemoryFs::new();
        let mut st = RuleBoxState::new();
        st.source_mode = SourceMode::LiveHome;

        st.run_dry_run(&empty_home);
        assert!(st.active_scan_is_sandbox);
        assert_eq!(st.dry_run_plan.len(), 9);
        assert!(empty_home.files.is_empty());
    }

    #[test]
    fn json_ruleset_roundtrip_and_appdata_persistence() {
        let mut st = RuleBoxState::new();
        st.add_new_rule();
        st.set_field_value(FocusField::RuleName, "한글 \"규칙\" \\Test");
        st.set_field_value(FocusField::MatchPattern, "report_*.md");
        st.set_field_value(FocusField::MinSizeKib, "4");
        st.set_field_value(FocusField::MaxSizeKib, "512");
        st.set_field_value(FocusField::RenamePattern, "{idx}_{stem}.{ext}");

        let mut fs = MemoryFs::new();
        assert!(st.save_rules(&mut fs));
        assert!(fs.exists(RULES_SAVE_PATH));

        let raw = fs.read_file(RULES_SAVE_PATH, 128 * 1024).unwrap();
        let txt = core::str::from_utf8(&raw).unwrap();
        let parsed = parse_rules_json(txt).expect("valid rules.json");
        assert_eq!(parsed, st.rules);

        let mut st2 = RuleBoxState::new();
        assert!(st2.load_rules(&fs));
        assert_eq!(st2.rules, st.rules);
    }

    #[test]
    fn markdown_and_csv_audit_exports_format_and_escaping() {
        let mut fs = MemoryFs::new_sandbox_sample();
        let mut st = RuleBoxState::new();
        st.source_mode = SourceMode::LiveHome;
        st.apply_rules(&mut fs);

        let md = export_audit_markdown(&st.rules, &st.exec_log, "Live /home", st.rollback_journal.len());
        assert!(md.starts_with("# RuleBox Audit Report"));
        assert!(md.contains("## Active Ruleset"));
        assert!(md.contains("## Before -> After Action Diff"));
        assert!(md.contains("/home/Logs/log_kernel_crash.log"));

        let csv = export_audit_csv(&st.exec_log);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "index,status,rule,action,conflict,source_path,target_path,size_bytes,tag,note"
        );
        assert_eq!(lines.len(), 10); // header + 9 applied rows
        assert!(csv.contains("/home/Pictures/holiday_photo.png"));
    }

    #[test]
    fn semantic_ui_invariants_45_plus_controls_and_dispatch() {
        let mut st = RuleBoxState::new();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive >= 45,
            "Expected >= 45 labeled interactive controls, got {interactive}"
        );
        assert!(tree.len() <= app_semantic::MAX_NODES);

        let mut fx = SemanticEffects::default();
        // Edit rule via SemanticAct
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RULE_ROW_BASE + 2, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_rule, 2);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_CHK_EDITOR_ENABLED, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(!st.rules[2].enabled);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RULE_CHECK_BASE + 2, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.rules[2].enabled);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_RULE_ADD, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_RULE_NAME,
                SemanticAction::SetValue("Archive Specs"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_WATCH_FOLDER,
                SemanticAction::SetValue("/home/Downloads"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_MATCH_GLOB, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_MATCH_PATTERN,
                SemanticAction::SetValue("spec_*.md"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_MIN_SIZE_KIB,
                SemanticAction::SetValue("2"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ACT_COPY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_DEST_DIR,
                SemanticAction::SetValue("/home/Specs"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_RENAME_PATTERN,
                SemanticAction::SetValue("spec_{stem}.{ext}"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CONF_OVERWRITE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_WATCH_PRESET_BASE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_RULE_UP, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_RULE_DOWN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_RULE_DUP, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_EXEC_LOG, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.right_tab, RightTab::ExecutionLog);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_ROLLBACK, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.right_tab, RightTab::RollbackJournal);

        // Verify FS effects flags
        for id in [
            ID_BTN_DRY_RUN,
            ID_BTN_APPLY,
            ID_BTN_UNDO_RUN,
            ID_BTN_SAVE_RULES,
            ID_BTN_LOAD_RULES,
            ID_BTN_EXPORT_JSON,
            ID_BTN_EXPORT_MD,
            ID_BTN_EXPORT_CSV,
        ] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, id, SemanticAction::Invoke, &mut fx),
                SemanticOutcome::Ok
            );
        }
        assert!(
            fx.dry_run
                && fx.apply_rules
                && fx.undo_run
                && fx.save_rules
                && fx.load_rules
                && fx.export_json
                && fx.export_md
                && fx.export_csv
        );

        let tree2 = semantic::build_semantic_tree(&st);
        tree2.assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn write_v06_interop_verified_artifacts() {
        let mut fs = MemoryFs::new_sandbox_sample();
        let mut st = RuleBoxState::new();
        st.source_mode = SourceMode::LiveHome;
        let summary = st.apply_rules(&mut fs);
        assert_eq!(summary.applied, 9);

        let out_dir = std::path::Path::new("/tmp/fmos_interop_v06/rulebox");
        std::fs::create_dir_all(out_dir).expect("create v06 interop dir");

        let rules_json = serialize_rules_json(&st.rules);
        let audit_md = export_audit_markdown(
            &st.rules,
            &st.exec_log,
            "Live /home",
            st.rollback_journal.len(),
        );
        let audit_csv = export_audit_csv(&st.exec_log);

        std::fs::write(out_dir.join("rules.json"), rules_json.as_bytes()).unwrap();
        std::fs::write(out_dir.join("audit.md"), audit_md.as_bytes()).unwrap();
        std::fs::write(out_dir.join("audit.csv"), audit_csv.as_bytes()).unwrap();

        assert!(out_dir.join("rules.json").metadata().unwrap().len() > 500);
        assert!(out_dir.join("audit.md").metadata().unwrap().len() > 500);
        assert!(out_dir.join("audit.csv").metadata().unwrap().len() > 400);
    }
}
