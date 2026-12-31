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
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
    use gui_core::Font8x16;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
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
    use crate::model::{
        RightTab, SourceMode, EXPORT_CSV_PATH, EXPORT_JSON_PATH, EXPORT_MD_PATH, RULES_SAVE_PATH,
    };
    use crate::semantic::{
        self, SemanticEffects, ID_BTN_ACT_MOVE, ID_BTN_APPLY, ID_BTN_CONF_SKIP, ID_BTN_DRY_RUN,
        ID_BTN_EXPORT_CSV, ID_BTN_EXPORT_JSON, ID_BTN_EXPORT_MD, ID_BTN_FILTER, ID_BTN_LOAD_RULES,
        ID_BTN_MATCH_EXT, ID_BTN_RESET_PRESETS, ID_BTN_RULE_ADD, ID_BTN_RULE_DEL, ID_BTN_RULE_DOWN,
        ID_BTN_RULE_DUP, ID_BTN_RULE_ENABLE_ALL, ID_BTN_RULE_SCROLL_DOWN, ID_BTN_RULE_SCROLL_UP,
        ID_BTN_RULE_UP, ID_BTN_SAVE_RULES, ID_BTN_SOURCE_MODE, ID_BTN_TABLE_DOWN, ID_BTN_TABLE_UP,
        ID_BTN_THEME, ID_BTN_UNDO_RUN, ID_BTN_WATCH_PRESET_BASE, ID_CHK_EDITOR_ENABLED,
        ID_INPUT_RULE_NAME, ID_RULES_SCROLL, ID_RULE_CHECK_BASE, ID_RULE_ROW_BASE, ID_TABLE_ROW_BASE,
        ID_TABLE_SCROLL, ID_TAB_DRY_RUN, ID_TAB_EXEC_LOG, ID_TAB_ROLLBACK,
    };
    use crate::ui::{self, PointerUi};

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn log_exit(state: &mut RuleBoxState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "rulebox",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn save_rules_logged(state: &mut RuleBoxState, fs: &mut NativeFs, actor: LogActor) -> bool {
        let ts = now_ms();
        let ok = state.save_rules(fs);
        if ok {
            state.sem_log.log_file(
                ts,
                actor,
                "rules.save",
                RULES_SAVE_PATH,
                &format!("{} rules", state.rules.len()),
            );
        } else {
            state.sem_log.log_error(
                ts,
                ID_BTN_SAVE_RULES,
                "rules.save",
                RULES_SAVE_PATH,
                &state.status_msg.clone(),
            );
        }
        ok
    }

    fn load_rules_logged(state: &mut RuleBoxState, fs: &NativeFs, actor: LogActor) -> bool {
        let ts = now_ms();
        let ok = state.load_rules(fs);
        if ok {
            state.sem_log.log_file(
                ts,
                actor,
                "rules.load",
                RULES_SAVE_PATH,
                &format!("{} rules", state.rules.len()),
            );
        } else {
            state.sem_log.log_error(
                ts,
                ID_BTN_LOAD_RULES,
                "rules.load",
                RULES_SAVE_PATH,
                &state.status_msg.clone(),
            );
        }
        ok
    }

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
        let ts = now_ms();
        match btn {
            ToolbarBtn::DryRun => {
                state.run_dry_run(fs);
                let msg = state.status_msg.clone();
                state.sem_log.log_human(ts, ID_BTN_DRY_RUN, "scan", "Dry-Run", &msg);
            }
            ToolbarBtn::Apply => {
                let sum = state.apply_rules(fs);
                state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "rules.apply",
                    if state.active_scan_is_sandbox { "sandbox" } else { "/home" },
                    &format!("applied={} skip={} blocked={} err={}", sum.applied, sum.skipped, sum.blocked, sum.failed),
                );
                if sum.failed > 0 || sum.blocked > 0 {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_error(ts, ID_BTN_APPLY, "rules.apply", "RuleBox", &msg);
                }
            }
            ToolbarBtn::UndoRun => {
                let (restored, failed) = state.undo_last_run(fs);
                state.sem_log.log_file(
                    ts,
                    LogActor::Human,
                    "rules.undo",
                    if state.active_scan_is_sandbox { "sandbox" } else { "/home" },
                    &format!("restored={} failed={}", restored, failed),
                );
                if failed > 0 {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_error(ts, ID_BTN_UNDO_RUN, "rules.undo", "RuleBox", &msg);
                }
            }
            ToolbarBtn::ToggleSource => {
                state.source_mode = match state.source_mode {
                    SourceMode::LiveHome => SourceMode::SandboxDemo,
                    SourceMode::SandboxDemo => SourceMode::LiveHome,
                };
                state.run_dry_run(fs);
                state.sem_log.log_human(
                    ts,
                    ID_BTN_SOURCE_MODE,
                    "source.toggle",
                    state.source_mode.label(),
                    &format!("plan={}", state.dry_run_plan.len()),
                );
            }
            ToolbarBtn::SaveRules => {
                save_rules_logged(state, fs, LogActor::Human);
            }
            ToolbarBtn::LoadRules => {
                if load_rules_logged(state, fs, LogActor::Human) {
                    state.run_dry_run(fs);
                }
            }
            ToolbarBtn::ExportJson => {
                if state.export_rules_json_file(fs) {
                    state.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.json",
                        EXPORT_JSON_PATH,
                        &format!("{} rules", state.rules.len()),
                    );
                } else {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_error(ts, ID_BTN_EXPORT_JSON, "export.json", EXPORT_JSON_PATH, &msg);
                }
            }
            ToolbarBtn::ExportMd => {
                if state.export_audit_md_file(fs) {
                    state.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.md",
                        EXPORT_MD_PATH,
                        &format!("{} rows", state.active_audit_entries().len()),
                    );
                } else {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_error(ts, ID_BTN_EXPORT_MD, "export.md", EXPORT_MD_PATH, &msg);
                }
            }
            ToolbarBtn::ExportCsv => {
                if state.export_audit_csv_file(fs) {
                    state.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "export.csv",
                        EXPORT_CSV_PATH,
                        &format!("{} rows", state.active_audit_entries().len()),
                    );
                } else {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_error(ts, ID_BTN_EXPORT_CSV, "export.csv", EXPORT_CSV_PATH, &msg);
                }
            }
            ToolbarBtn::CycleFilter => {
                state.filter_mode = state.filter_mode.next();
                state.table_scroll = 0;
                state.set_status(format!("Filter -> {}", state.filter_mode.label()), false);
                state.sem_log.log_human(ts, ID_BTN_FILTER, "filter", state.filter_mode.label(), "cycle");
            }
            ToolbarBtn::ResetPresets => {
                state.reset_curated_presets();
                state.sem_log.log_human(ts, ID_BTN_RESET_PRESETS, "presets.reset", "Rules", "5 presets");
                save_rules_logged(state, fs, LogActor::Human);
            }
            ToolbarBtn::ToggleTheme => {
                state.theme = state.theme.toggle();
                state.set_status(format!("Theme -> {}", state.theme.label()), false);
                state.sem_log.log_human(ts, ID_BTN_THEME, "theme", state.theme.label(), "toggle");
            }
        }
    }

    fn handle_click(state: &mut RuleBoxState, fs: &mut NativeFs, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::Toolbar(btn) => handle_toolbar(state, fs, btn),
            HitTarget::RuleCrud(btn) => {
                let (nid, verb) = match btn {
                    RuleCrudBtn::Add => {
                        state.add_new_rule();
                        (ID_BTN_RULE_ADD, "rule.add")
                    }
                    RuleCrudBtn::Duplicate => {
                        state.duplicate_selected_rule();
                        (ID_BTN_RULE_DUP, "rule.dup")
                    }
                    RuleCrudBtn::MoveUp => {
                        state.move_selected_rule_up();
                        (ID_BTN_RULE_UP, "rule.up")
                    }
                    RuleCrudBtn::MoveDown => {
                        state.move_selected_rule_down();
                        (ID_BTN_RULE_DOWN, "rule.down")
                    }
                    RuleCrudBtn::Delete => {
                        state.delete_selected_rule();
                        (ID_BTN_RULE_DEL, "rule.delete")
                    }
                    RuleCrudBtn::EnableAll => {
                        state.enable_all_rules();
                        (ID_BTN_RULE_ENABLE_ALL, "rule.enable_all")
                    }
                    RuleCrudBtn::ScrollUp => {
                        state.scroll_rules(-1);
                        (ID_BTN_RULE_SCROLL_UP, "rules.scroll_up")
                    }
                    RuleCrudBtn::ScrollDown => {
                        state.scroll_rules(1);
                        (ID_BTN_RULE_SCROLL_DOWN, "rules.scroll_down")
                    }
                };
                let msg = state.status_msg.clone();
                state.sem_log.log_human(ts, nid, verb, "Smart Rules", &msg);
                if state.dirty_rules {
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::RuleToggle(idx) => {
                if state.toggle_rule_enabled(idx) {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_RULE_CHECK_BASE + (idx.saturating_sub(state.rule_scroll) as u32).min(6),
                        "rule.toggle",
                        &format!("#{}", idx + 1),
                        &msg,
                    );
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::RuleSelect(idx) => {
                state.select_rule(idx);
                state.focus = FocusField::None;
                let nm = state
                    .selected_rule_ref()
                    .map(|r| r.name.clone())
                    .unwrap_or_default();
                state.sem_log.log_human(
                    ts,
                    ID_RULE_ROW_BASE + (idx.saturating_sub(state.rule_scroll) as u32).min(6),
                    "rule.select",
                    &nm,
                    &format!("#{}", idx + 1),
                );
            }
            HitTarget::EditorEnabledToggle => {
                if state.toggle_rule_enabled(state.selected_rule) {
                    let msg = state.status_msg.clone();
                    state.sem_log.log_human(ts, ID_CHK_EDITOR_ENABLED, "rule.toggle", "Rule Enabled", &msg);
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::EditorField(f) => {
                state.focus = f;
                state.sem_log.log_human(ts, ID_INPUT_RULE_NAME, "focus", "Rule Editor", "field");
            }
            HitTarget::WatchPreset(i) => {
                if let Some(&preset) = WATCH_PRESETS.get(i) {
                    state.set_field_value(FocusField::WatchFolder, preset);
                    state.set_status(format!("Watch folder -> {preset}"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_BTN_WATCH_PRESET_BASE + i as u32,
                        "watch.preset",
                        preset,
                        "selected",
                    );
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::MatchModeBtn(mode) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.match_mode = mode;
                    state.dirty_rules = true;
                    state.set_status(format!("Match mode -> {}", mode.label()), false);
                    state.sem_log.log_human(ts, ID_BTN_MATCH_EXT, "match.mode", mode.label(), "set");
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::ActionModeBtn(act) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.action = act;
                    state.dirty_rules = true;
                    state.set_status(format!("Rule action -> {}", act.label()), false);
                    state.sem_log.log_human(ts, ID_BTN_ACT_MOVE, "rule.action", act.label(), "set");
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::ConflictPolicyBtn(pol) => {
                if let Some(r) = state.selected_rule_mut() {
                    r.conflict_policy = pol;
                    state.dirty_rules = true;
                    state.set_status(format!("Conflict policy -> {}", pol.label()), false);
                    state.sem_log.log_human(ts, ID_BTN_CONF_SKIP, "rule.conflict", pol.label(), "set");
                    save_rules_logged(state, fs, LogActor::Human);
                }
            }
            HitTarget::TabBtn(tab) => {
                state.right_tab = tab;
                state.table_scroll = 0;
                state.selected_row = None;
                let (nid, lbl) = match tab {
                    RightTab::DryRunDiff => (ID_TAB_DRY_RUN, "Dry-Run Diff"),
                    RightTab::ExecutionLog => (ID_TAB_EXEC_LOG, "Execution Log"),
                    RightTab::RollbackJournal => (ID_TAB_ROLLBACK, "Rollback"),
                };
                state.sem_log.log_human(ts, nid, "tab", lbl, "select");
            }
            HitTarget::TableScrollUp => {
                state.scroll_table(-1);
                state.sem_log.log_human(
                    ts,
                    ID_BTN_TABLE_UP,
                    "table.scroll",
                    "Preview Table",
                    &format!("offset={}", state.table_scroll),
                );
            }
            HitTarget::TableScrollDown => {
                state.scroll_table(1);
                state.sem_log.log_human(
                    ts,
                    ID_BTN_TABLE_DOWN,
                    "table.scroll",
                    "Preview Table",
                    &format!("offset={}", state.table_scroll),
                );
            }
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
                let msg = state.status_msg.clone();
                state.sem_log.log_human(
                    ts,
                    ID_TABLE_ROW_BASE + (row_idx.saturating_sub(state.table_scroll) as u32).min(6),
                    "table.select",
                    "Row",
                    &msg,
                );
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
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        if alt {
            return false;
        }
        if ctrl {
            match vk {
                0x53 => {
                    // Ctrl+S: Save rules
                    save_rules_logged(state, fs, LogActor::Human);
                    return true;
                }
                0x4F => {
                    // Ctrl+O: Load rules
                    if load_rules_logged(state, fs, LogActor::Human) {
                        state.run_dry_run(fs);
                    }
                    return true;
                }
                0x52 => {
                    // Ctrl+R: Dry-Run Scan
                    state.run_dry_run(fs);
                    let msg = state.status_msg.clone();
                    state.sem_log.log_human(ts, ID_BTN_DRY_RUN, "key.scan", "Dry-Run", &msg);
                    return true;
                }
                0x5A => {
                    // Ctrl+Z: Undo Last Run
                    let (restored, failed) = state.undo_last_run(fs);
                    state.sem_log.log_file(
                        ts,
                        LogActor::Human,
                        "key.undo",
                        "Rollback",
                        &format!("restored={} failed={}", restored, failed),
                    );
                    return true;
                }
                0x4E => {
                    // Ctrl+N: Add new rule
                    state.add_new_rule();
                    let msg = state.status_msg.clone();
                    state.sem_log.log_human(ts, ID_BTN_RULE_ADD, "key.add_rule", "Smart Rules", &msg);
                    return true;
                }
                0x44 => {
                    // Ctrl+D: Toggle Theme
                    state.theme = state.theme.toggle();
                    state.sem_log.log_human(ts, ID_BTN_THEME, "key.theme", state.theme.label(), "toggle");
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
                    save_rules_logged(state, fs, LogActor::Human);
                    state.run_dry_run(fs);
                    let msg = state.status_msg.clone();
                    state.sem_log.log_human(ts, ID_INPUT_RULE_NAME, "key.commit", "Rule Editor", &msg);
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
        let ts_start = now_ms();
        if state.load_rules(&fs) {
            state.sem_log.log_file(
                ts_start,
                LogActor::App,
                "rules.load",
                RULES_SAVE_PATH,
                &format!("{} rules", state.rules.len()),
            );
            state.run_dry_run(&fs);
        } else {
            // Run live scan (auto-falls back to 10-file Sandbox if /home is empty).
            state.run_dry_run(&fs);
        }
        state.sem_log.record(
            ts_start,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "rulebox",
            &format!(
                "rules={} plan={} sandbox={}",
                state.rules.len(),
                state.dry_run_plan.len(),
                state.active_scan_is_sandbox
            ),
        );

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
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut effects = SemanticEffects::default();
                        let mut log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("rulebox"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        let domain_log = core::mem::replace(&mut state.sem_log, log);
                        semantic::merge_semantic_log(&mut state.sem_log, &domain_log);

                        if effects.save_rules {
                            save_rules_logged(&mut state, &mut fs, LogActor::Agent);
                        }
                        if effects.load_rules {
                            if load_rules_logged(&mut state, &fs, LogActor::Agent) {
                                state.run_dry_run(&fs);
                            }
                        }
                        if effects.dry_run {
                            state.run_dry_run(&fs);
                        }
                        if effects.apply_rules {
                            let sum = state.apply_rules(&mut fs);
                            state.sem_log.log_file(
                                now_ms(),
                                LogActor::Agent,
                                "rules.apply",
                                if state.active_scan_is_sandbox { "sandbox" } else { "/home" },
                                &format!("applied={} skip={} blocked={} err={}", sum.applied, sum.skipped, sum.blocked, sum.failed),
                            );
                        }
                        if effects.undo_run {
                            let (restored, failed) = state.undo_last_run(&mut fs);
                            state.sem_log.log_file(
                                now_ms(),
                                LogActor::Agent,
                                "rules.undo",
                                if state.active_scan_is_sandbox { "sandbox" } else { "/home" },
                                &format!("restored={} failed={}", restored, failed),
                            );
                        }
                        if effects.export_json {
                            if state.export_rules_json_file(&mut fs) {
                                state.sem_log.log_file(now_ms(), LogActor::Agent, "export.json", EXPORT_JSON_PATH, "ok");
                            } else {
                                let msg = state.status_msg.clone();
                                state.sem_log.log_error(now_ms(), ID_BTN_EXPORT_JSON, "export.json", EXPORT_JSON_PATH, &msg);
                            }
                        }
                        if effects.export_md {
                            if state.export_audit_md_file(&mut fs) {
                                state.sem_log.log_file(now_ms(), LogActor::Agent, "export.md", EXPORT_MD_PATH, "ok");
                            } else {
                                let msg = state.status_msg.clone();
                                state.sem_log.log_error(now_ms(), ID_BTN_EXPORT_MD, "export.md", EXPORT_MD_PATH, &msg);
                            }
                        }
                        if effects.export_csv {
                            if state.export_audit_csv_file(&mut fs) {
                                state.sem_log.log_file(now_ms(), LogActor::Agent, "export.csv", EXPORT_CSV_PATH, "ok");
                            } else {
                                let msg = state.status_msg.clone();
                                state.sem_log.log_error(now_ms(), ID_BTN_EXPORT_CSV, "export.csv", EXPORT_CSV_PATH, &msg);
                            }
                        }
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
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
                                log_exit(&mut state, &mut client, win.wid, "alt_f4");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            redraw |= handle_key(&mut state, &mut fs, k.vk, k.modifiers, k.input);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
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
                                let ts = now_ms();
                                if Layout::sidebar_panel().contains_point(p.x, p.y) {
                                    state.scroll_rules(step);
                                    state.sem_log.log_human(
                                        ts,
                                        ID_RULES_SCROLL,
                                        "wheel.scroll",
                                        "Smart Rules List",
                                        &format!("offset={}", state.rule_scroll),
                                    );
                                } else if Layout::table_panel().contains_point(p.x, p.y) {
                                    state.scroll_table(step);
                                    state.sem_log.log_human(
                                        ts,
                                        ID_TABLE_SCROLL,
                                        "wheel.scroll",
                                        "Preview Table",
                                        &format!("offset={}", state.table_scroll),
                                    );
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
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::RuleBoxState::new();
        println!("{}", semantic::schema_json(&state));
    }
}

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
        self, SemanticEffects, COMMANDS, ID_BTN_ACT_COPY, ID_BTN_APPLY, ID_BTN_CONF_OVERWRITE,
        ID_BTN_DRY_RUN, ID_BTN_EXPORT_CSV, ID_BTN_EXPORT_JSON, ID_BTN_EXPORT_MD, ID_BTN_LOAD_RULES,
        ID_BTN_MATCH_GLOB, ID_BTN_RULE_ADD, ID_BTN_RULE_DOWN, ID_BTN_RULE_DUP, ID_BTN_RULE_UP,
        ID_BTN_SAVE_RULES, ID_BTN_UNDO_RUN, ID_BTN_WATCH_PRESET_BASE, ID_CHK_EDITOR_ENABLED,
        ID_INPUT_DEST_DIR, ID_INPUT_MATCH_PATTERN, ID_INPUT_MAX_SIZE_KIB, ID_INPUT_MIN_SIZE_KIB,
        ID_INPUT_RENAME_PATTERN, ID_INPUT_RULE_NAME, ID_INPUT_WATCH_FOLDER, ID_RULES_SCROLL,
        ID_RULE_CHECK_BASE, ID_RULE_ROW_BASE, ID_TABLE_SCROLL, ID_TAB_EXEC_LOG, ID_TAB_ROLLBACK,
        NID_APP_CTL,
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
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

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
        tree2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut st = RuleBoxState::new();
        let mut fx = SemanticEffects::default();

        // NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("rule.select 3"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_rule, 2);
        assert_eq!(st.rules[2].name, "Archive Logs");

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("rule.test kernel.log size=4096"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Test MATCH"));
        assert!(st.status_msg.contains("log_kernel.log"));

        // Edit fields, priority, enable, add/dup/delete, watch preset, filter, tab, theme, source, scan/apply/undo/save/load/export
        for cmd in [
            "rule.enable off",
            "rule.enable on",
            "rule.enable all",
            "rule.enable all",
            "rule.add Quarantine",
            "rule.set watch=/home/Downloads match=glob pattern=*.tmp min=2 max=1024 action=copy dest=/home/Quarantine rename=q_{stem}.{ext} conflict=skip tag=quar",
            "rule.priority top",
            "rule.priority down",
            "rule.priority up",
            "rule.priority bottom",
            "rule.dup",
            "rule.delete",
            "rule.delete",
            "watch.preset 1",
            "source sandbox",
            "source live",
            "scan",
            "apply",
            "undo",
            "tab log",
            "tab rollback",
            "tab diff",
            "filter matched",
            "filter alerts",
            "filter all",
            "scroll table down",
            "scroll table top",
            "scroll rules top",
            "save",
            "load",
            "export json",
            "export md",
            "export csv",
            "theme light",
            "theme dark",
            "presets.reset",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    NID_APP_CTL,
                    SemanticAction::Command(cmd),
                    &mut fx
                ),
                SemanticOutcome::Ok,
                "command '{cmd}' should return Ok"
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

        // Scroll & Adjust on ScrollArea, numeric size inputs, and rule priority rows
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TABLE_SCROLL, SemanticAction::Scroll("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.table_scroll > 0);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TABLE_SCROLL, SemanticAction::Adjust("min"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.table_scroll, 0);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_MIN_SIZE_KIB, SemanticAction::Adjust("+8"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rules[st.selected_rule].min_size_kib, 8);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_MAX_SIZE_KIB, SemanticAction::Adjust("=512"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rules[st.selected_rule].max_size_kib, 512);

        // Adjust priority on rule row #1 -> moves down to index 1
        let first_name = st.rules[0].name.clone();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RULE_ROW_BASE, SemanticAction::Adjust("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.rules[1].name, first_name);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RULES_SCROLL, SemanticAction::Scroll("top"), &mut fx),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "source mars", "tab bogus", "export pdf", "scroll bogus up"] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    NID_APP_CTL,
                    SemanticAction::Command(bad),
                    &mut fx
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for '{bad}'"
            );
        }

        semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut st = RuleBoxState::new();
        let tree = semantic::build_semantic_tree(&st);
        let mut fx = SemanticEffects::default();
        let mut log = core::mem::replace(
            &mut st.sem_log,
            app_semantic::SemanticLogger::new("rulebox"),
        );
        let out = app_semantic::dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("theme light")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut fx),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let domain_log = core::mem::replace(&mut st.sem_log, log);
        semantic::merge_semantic_log(&mut st.sem_log, &domain_log);
        assert_eq!(st.theme, crate::model::ThemeMode::LightPaper);
        assert_eq!(st.sem_log.entries()[0].kind, app_semantic::LogKind::Cmd);
        app_semantic::assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        let st = RuleBoxState::new();
        let generated = semantic::schema_json(&st);
        assert!(
            generated.len() <= app_semantic::SCHEMA_JSON_MAX,
            "rulebox schema exceeded 8 KiB: {}B",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"rulebox\""));
        for c in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", c.verb);
            assert!(generated.contains(&needle), "missing verb {}", c.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= app_semantic::SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "checked-in rulebox/semantic.schema.json must match semantic::schema_json(&RuleBoxState::new())"
        );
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
