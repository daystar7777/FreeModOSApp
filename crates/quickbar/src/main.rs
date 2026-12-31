//! QuickBar — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Raycast-style Instant Command Launcher, Fixed-Point Calculator, Unit & Color Converter,
//! and Custom Workflow Palette.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod calc;
mod engine;
mod fuzzy;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN,
        LAUNCH_CONNECTOR_FD, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
        POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::engine::{
        now_ms, ActionEffect, FocusField, HitTarget, Layout, QuickBarState, WIN_H, WIN_W, WIN_X,
        WIN_Y,
    };
    use crate::model::Scope;
    use crate::semantic;
    use crate::ui::{self, PointerUi};

    fn log_exit(state: &mut QuickBarState, client: &mut GuiClient, wid: u32, reason: &str) {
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
            "quickbar",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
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
            Some(
                HitTarget::QueryInput
                | HitTarget::SnipTitleInput
                | HitTarget::SnipAliasInput
                | HitTarget::SnipCatInput
                | HitTarget::SnipBodyInput,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn run_effect(
        effect: ActionEffect,
        state: &mut QuickBarState,
        fs: &mut NativeFs,
        client: &mut GuiClient,
    ) {
        let ts = now_ms();
        match effect {
            ActionEffect::None => {}
            ActionEffect::LaunchApp {
                path,
                args,
                cwd,
                label,
            } => {
                let effective_cwd = if cwd.is_empty() { "/home" } else { cwd.as_str() };
                match uitk::spawn_gui_app_in(&path, &args, LAUNCH_CONNECTOR_FD, effective_cwd) {
                    Ok(pid) => {
                        if pid > 0 && (pid as u64) <= u32::MAX as u64 {
                            let _ = client.allow_set_foreground(pid as u32);
                        }
                        state.set_status(format!("Launched {label} (pid {pid})"), false);
                        state.sem_log.log_state(
                            ts,
                            "app.launch",
                            &label,
                            &format!("pid={pid} path={path}"),
                        );
                    }
                    Err(e) => {
                        // Retry with `/home` cwd if app data directory does not exist yet
                        if effective_cwd != "/home" {
                            if let Ok(pid) =
                                uitk::spawn_gui_app_in(&path, &args, LAUNCH_CONNECTOR_FD, "/home")
                            {
                                if pid > 0 && (pid as u64) <= u32::MAX as u64 {
                                    let _ = client.allow_set_foreground(pid as u32);
                                }
                                state.set_status(format!("Launched {label} (pid {pid})"), false);
                                state.sem_log.log_state(
                                    ts,
                                    "app.launch",
                                    &label,
                                    &format!("pid={pid} path={path}"),
                                );
                                return;
                            }
                        }
                        state.set_status(format!("Could not launch {label} ({path}): {e:?}"), true);
                        state.sem_log.log_error(
                            ts,
                            semantic::ID_BTN_RUN_PRIMARY,
                            "app.launch",
                            &label,
                            &format!("{path}: {e:?}"),
                        );
                    }
                }
            }
            ActionEffect::CopyClipboard { text, label } => {
                let ok = client
                    .clipboard_set_text(&text)
                    .or_else(|_| uitk::clipboard::fs_set_text(&text))
                    .is_ok();
                if ok {
                    state.set_status(format!("Copied {label} to clipboard"), false);
                    state.sem_log.log_state(
                        ts,
                        "clipboard.copy",
                        &label,
                        &format!("{}B", text.len()),
                    );
                } else {
                    state.set_status(format!("Clipboard write unavailable for {label}"), true);
                    state.sem_log.log_error(
                        ts,
                        semantic::ID_BTN_COPY_PRIMARY,
                        "clipboard.copy",
                        &label,
                        "clipboard unavailable",
                    );
                }
            }
            ActionEffect::RescanOs => {
                state.rescan_os(fs);
            }
            ActionEffect::SaveConfig => {
                state.save_config(fs);
            }
            ActionEffect::LoadConfig => {
                state.load_config(fs);
            }
            ActionEffect::ExportJson => {
                state.export_config_json(fs);
            }
            ActionEffect::ExportMarkdown => {
                state.export_workflows_md(fs);
            }
        }
    }

    fn log_human_click(state: &mut QuickBarState, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::ScopeTab(i) => state.sem_log.log_human(
                ts,
                semantic::ID_SCOPE_BASE + i as u32,
                "scope",
                state.scope.label(),
                state.scope.slug(),
            ),
            HitTarget::Utility(u) => state.sem_log.log_human(
                ts,
                semantic::ID_UTIL_RESCAN,
                "utility",
                u.label(),
                "click",
            ),
            HitTarget::QueryInput => {
                state.sem_log.log_human(ts, semantic::ID_QUERY_INPUT, "focus", "Query", "click")
            }
            HitTarget::ClearQuery => state
                .sem_log
                .log_human(ts, semantic::ID_BTN_CLEAR_QUERY, "clear", "Query", "click"),
            HitTarget::RunPrimary => state
                .sem_log
                .log_human(ts, semantic::ID_BTN_RUN_PRIMARY, "run", "Primary", "click"),
            HitTarget::CopyPrimary => state
                .sem_log
                .log_human(ts, semantic::ID_BTN_COPY_PRIMARY, "copy", "Primary", "click"),
            HitTarget::QuickChip(i) => state.sem_log.log_human(
                ts,
                semantic::ID_QUICK_CHIP_BASE + i as u32,
                "chip",
                "QuickChip",
                &format!("idx={i}"),
            ),
            HitTarget::InstantCopyPrimary => state.sem_log.log_human(
                ts,
                semantic::ID_BTN_INSTANT_COPY,
                "copy",
                "Instant",
                "primary",
            ),
            HitTarget::InstantCopyAlt => state.sem_log.log_human(
                ts,
                semantic::ID_BTN_INSTANT_COPY_ALT,
                "copy",
                "Instant",
                "alt",
            ),
            HitTarget::ScrollUp => state
                .sem_log
                .log_human(ts, semantic::ID_BTN_SCROLL_UP, "scroll", "Results", "up"),
            HitTarget::ScrollDown => state
                .sem_log
                .log_human(ts, semantic::ID_BTN_SCROLL_DOWN, "scroll", "Results", "down"),
            HitTarget::ResultRow(vi) => state.sem_log.log_human(
                ts,
                semantic::ID_RESULT_ROW_BASE + vi as u32,
                "select",
                "Result",
                &format!("row={}", state.selected),
            ),
            HitTarget::Inspector(btn) => state.sem_log.log_human(
                ts,
                semantic::ID_INSP_EXEC,
                "inspector",
                "Action",
                &format!("{btn:?}"),
            ),
            HitTarget::SnipTitleInput => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_TITLE, "focus", "SnipTitle", "click"),
            HitTarget::SnipAliasInput => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_ALIAS, "focus", "SnipAlias", "click"),
            HitTarget::SnipCatInput => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_CAT, "focus", "SnipCat", "click"),
            HitTarget::SnipBodyInput => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_BODY, "focus", "SnipBody", "click"),
            HitTarget::SnipWorkflowChk => state.sem_log.log_human(
                ts,
                semantic::ID_SNIP_WORKFLOW_CHK,
                "toggle",
                "Workflow",
                if state.form_is_workflow { "on" } else { "off" },
            ),
            HitTarget::SnipPinnedChk => state.sem_log.log_human(
                ts,
                semantic::ID_SNIP_PINNED_CHK,
                "toggle",
                "Pinned",
                if state.form_pinned { "on" } else { "off" },
            ),
            HitTarget::SnipSaveBtn => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_SAVE_BTN, "snippet.save", "Composer", "click"),
            HitTarget::SnipResetBtn => state
                .sem_log
                .log_human(ts, semantic::ID_SNIP_RESET_BTN, "snippet.reset", "Composer", "click"),
            HitTarget::DockBtn(i) => state.sem_log.log_human(
                ts,
                semantic::ID_DOCK_BASE + i as u32,
                "dock",
                "PinnedDock",
                &format!("idx={i}"),
            ),
        }
    }

    fn handle_key(
        state: &mut QuickBarState,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> (bool, ActionEffect) {
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        if alt {
            return (false, ActionEffect::None);
        }

        if ctrl {
            match vk {
                0x4B => {
                    // Ctrl+K -> focus search bar
                    state.focus = FocusField::Query;
                    return (true, ActionEffect::None);
                }
                0x43 => {
                    // Ctrl+C -> copy primary answer or selected item
                    let fx = state.copy_primary();
                    return (true, fx);
                }
                0x53 => {
                    // Ctrl+S -> atomic save config
                    return (true, ActionEffect::SaveConfig);
                }
                0x45 => {
                    // Ctrl+E -> export Markdown workflows
                    return (true, ActionEffect::ExportMarkdown);
                }
                0x52 => {
                    // Ctrl+R -> rescan OS apps & /home files
                    return (true, ActionEffect::RescanOs);
                }
                0x4E => {
                    // Ctrl+N -> focus new snippet composer
                    state.reset_snippet_form();
                    state.focus = FocusField::SnippetTitle;
                    return (true, ActionEffect::None);
                }
                0x50 => {
                    // Ctrl+P -> toggle pin selected snippet
                    let ok = state.toggle_pin_selected_snippet();
                    return (
                        true,
                        if ok {
                            ActionEffect::SaveConfig
                        } else {
                            ActionEffect::None
                        },
                    );
                }
                0x44 => {
                    // Ctrl+D -> toggle theme
                    state.config.theme = state.config.theme.toggle();
                    return (true, ActionEffect::None);
                }
                0x31..=0x35 => {
                    let idx = (vk - 0x31) as usize;
                    if let Some(&sc) = Scope::ALL_SCOPES.get(idx) {
                        state.set_scope(sc);
                        return (true, ActionEffect::None);
                    }
                }
                _ => return (false, ActionEffect::None),
            }
        }

        match vk {
            VK_UP => {
                state.move_selection(-1);
                return (true, ActionEffect::None);
            }
            VK_DOWN => {
                state.move_selection(1);
                return (true, ActionEffect::None);
            }
            VK_TAB => {
                if state.focus == FocusField::Query {
                    state.set_scope(state.scope.next());
                } else {
                    state.focus = state.focus.next_form_field();
                }
                return (true, ActionEffect::None);
            }
            VK_ESCAPE => {
                if state.focus != FocusField::Query {
                    state.focus = FocusField::Query;
                    return (true, ActionEffect::None);
                }
                if !state.query.is_empty() {
                    state.set_query("");
                    state.set_status("Search cleared", false);
                    return (true, ActionEffect::None);
                }
                return (false, ActionEffect::None);
            }
            VK_BACK => {
                return (state.backspace(), ActionEffect::None);
            }
            VK_RETURN => {
                if state.focus == FocusField::Query {
                    let fx = state.execute_primary();
                    return (true, fx);
                }
                if state.save_snippet_from_form().is_some() {
                    return (true, ActionEffect::SaveConfig);
                }
                return (true, ActionEffect::None);
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            return (state.insert_char(ch), ActionEffect::None);
        }
        (false, ActionEffect::None)
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &QuickBarState,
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
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "QuickBar")
        else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-boxed state for 64 KiB bare-metal user stack safety
        let mut state = QuickBarState::new_boxed();
        let _ = state.load_config(&fs);
        state.rescan_os(&fs);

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
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("quickbar"),
                        );
                        let mut fx = ActionEffect::None;
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut fx)
                            },
                        );
                        let domain_log =
                            core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut state.sem_log, &domain_log, act_id);
                        run_effect(fx, &mut state, &mut fs, &mut client);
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
                            let (changed, fx) = handle_key(&mut state, k.vk, k.modifiers, k.input);
                            if changed {
                                state.sem_log.log_human(
                                    now_ms(),
                                    semantic::ID_QUERY_INPUT,
                                    "key",
                                    "Keyboard",
                                    &format!("vk=0x{:02X}", k.vk),
                                );
                            }
                            run_effect(fx, &mut state, &mut fs, &mut client);
                            redraw |= changed;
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
                                    let fx = state.handle_click(target);
                                    log_human_click(&mut state, target);
                                    run_effect(fx, &mut state, &mut fs, &mut client);
                                }
                                redraw = true;
                            }
                            drag_win = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if Layout::results_area_rect().contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.scroll_list(-1);
                                    state.sem_log.log_human(
                                        now_ms(),
                                        semantic::ID_RESULTS_SCROLL,
                                        "scroll",
                                        "Results",
                                        "wheel_up",
                                    );
                                    redraw = true;
                                } else if p.wheel < 0 {
                                    state.scroll_list(1);
                                    state.sem_log.log_human(
                                        now_ms(),
                                        semantic::ID_RESULTS_SCROLL,
                                        "scroll",
                                        "Results",
                                        "wheel_down",
                                    );
                                    redraw = true;
                                }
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
        let st = engine::QuickBarState::new_boxed();
        println!("{}", semantic::schema_json(&st));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::calc::{self, InstantResult};
    use crate::engine::{ActionEffect, QuickBarState, ResultRef, WIN_H, WIN_W};
    use crate::fuzzy;
    use crate::model::{
        self, Scope, ThemeMode, CONFIG_PATH, EXPORT_JSON_PATH, EXPORT_MD_PATH,
    };
    use crate::semantic::{
        self, COMMANDS, ID_BTN_COPY_PRIMARY, ID_BTN_INSTANT_COPY, ID_BTN_INSTANT_COPY_ALT,
        ID_BTN_RUN_PRIMARY, ID_DOCK_BASE, ID_INSP_DELETE, ID_INSP_PIN, ID_QUERY_INPUT,
        ID_QUICK_CHIP_BASE, ID_RESULTS_SCROLL, ID_RESULT_ROW_BASE, ID_SCOPE_BASE, ID_SNIP_ALIAS,
        ID_SNIP_BODY, ID_SNIP_CAT, ID_SNIP_PINNED_CHK, ID_SNIP_SAVE_BTN, ID_SNIP_TITLE,
        ID_UTIL_EXPORT_JSON, ID_UTIL_EXPORT_MD, ID_UTIL_RESCAN, ID_UTIL_SAVE, ID_UTIL_THEME,
        NID_APP_CTL,
    };

    #[test]
    fn fuzzy_scoring_ranks_prefix_and_word_boundaries_highest() {
        let exact = fuzzy::fuzzy_match("term", "Terminal").expect("match");
        let scattered = fuzzy::fuzzy_match("term", "The Remote Mirror").expect("match");
        assert!(exact.score > scattered.score);
        assert_eq!(exact.matched_chars, vec![0, 1, 2, 3]);

        // Acronym / word-boundary match
        let boundary = fuzzy::fuzzy_match("fmos", "Free Mod OS").expect("match");
        assert_eq!(boundary.matched_chars, vec![0, 5, 9, 10]);

        // Multi-field scoring prioritizes title & alias
        let s_alias = fuzzy::score_multi_field("pkgsync", "Sync Package Index", "pkgsync", "pkg sync", "sys")
            .expect("alias hit");
        let s_body = fuzzy::score_multi_field("pkgsync", "Other Tool", "other", "run pkgsync later", "sys")
            .expect("body hit");
        assert!(s_alias.score > s_body.score);

        // Non-match returns None
        assert!(fuzzy::fuzzy_match("zzzz", "FreeModOS Terminal").is_none());
    }

    #[test]
    fn fixed_point_recursive_descent_calculator_expressions() {
        // (128 + 256) * 4 = 1536 (0x600)
        match calc::evaluate_instant("(128 + 256) * 4") {
            Some(InstantResult::Calc {
                raw_dec,
                display_dec,
                hex_str,
                bin_str,
                is_exact_int,
                ..
            }) => {
                assert_eq!(raw_dec, "1536");
                assert_eq!(display_dec, "1,536");
                assert_eq!(hex_str, "0x600");
                assert_eq!(bin_str, "0b11000000000");
                assert!(is_exact_int);
            }
            other => panic!("Unexpected calc result: {other:?}"),
        }

        // 2^16 = 65536 (0x10000)
        match calc::evaluate_instant("2^16") {
            Some(InstantResult::Calc {
                raw_dec,
                hex_str,
                is_exact_int,
                ..
            }) => {
                assert_eq!(raw_dec, "65536");
                assert_eq!(hex_str, "0x10000");
                assert!(is_exact_int);
            }
            other => panic!("Unexpected 2^16 result: {other:?}"),
        }

        // Right-associative power: 2^3^2 = 512, negative exponent 2^-3 = 0.125
        assert_eq!(calc::format_fixed_raw(calc::eval_fixed_expr("2^3^2").unwrap()), "512");
        assert_eq!(calc::format_fixed_raw(calc::eval_fixed_expr("2^-3").unwrap()), "0.125");

        // 1024 / 8 = 128
        match calc::evaluate_instant("1024 / 8") {
            Some(InstantResult::Calc { raw_dec, hex_str, .. }) => {
                assert_eq!(raw_dec, "128");
                assert_eq!(hex_str, "0x80");
            }
            other => panic!("Unexpected 1024/8 result: {other:?}"),
        }

        // 19.99 * 12 = 239.88 (zero-float exact decimal!)
        match calc::evaluate_instant("19.99 * 12") {
            Some(InstantResult::Calc {
                raw_dec,
                is_exact_int,
                ..
            }) => {
                assert_eq!(raw_dec, "239.88");
                assert!(!is_exact_int);
            }
            other => panic!("Unexpected 19.99*12 result: {other:?}"),
        }

        // Functions & div-by-zero safety
        assert_eq!(calc::format_fixed_raw(calc::eval_fixed_expr("sqrt(144)").unwrap()), "12");
        assert_eq!(calc::format_fixed_raw(calc::eval_fixed_expr("-(3 + 4) * 2").unwrap()), "-14");
        assert!(calc::evaluate_instant("10 / 0").is_none());
        // Plain app name does NOT trigger calculator
        assert!(calc::evaluate_instant("store").is_none());
    }

    #[test]
    fn instant_unit_color_and_radix_conversions() {
        // 100 km to mi -> 62.137119 mi
        match calc::evaluate_instant("100 km to mi") {
            Some(InstantResult::Unit {
                category,
                raw_value,
                unit_label,
                ..
            }) => {
                assert_eq!(category, "Length");
                assert_eq!(unit_label, "mi");
                assert_eq!(raw_value, "62.137119");
            }
            other => panic!("Unexpected km->mi: {other:?}"),
        }

        // 72 f to c -> 22.222222 °C
        match calc::evaluate_instant("72 f to c") {
            Some(InstantResult::Unit {
                category,
                raw_value,
                unit_label,
                ..
            }) => {
                assert_eq!(category, "Temperature");
                assert_eq!(unit_label, "°C");
                assert_eq!(raw_value, "22.222222");
            }
            other => panic!("Unexpected f->c: {other:?}"),
        }

        // 256 mib to mb -> 268.435456 MB (exact!)
        match calc::evaluate_instant("256 mib to mb") {
            Some(InstantResult::Unit {
                category,
                raw_value,
                unit_label,
                ..
            }) => {
                assert_eq!(category, "Data");
                assert_eq!(unit_label, "MB");
                assert_eq!(raw_value, "268.435456");
            }
            other => panic!("Unexpected mib->mb: {other:?}"),
        }

        // 12 kg to lb -> 26.455471 lb
        match calc::evaluate_instant("12 kg to lb") {
            Some(InstantResult::Unit {
                category,
                raw_value,
                unit_label,
                ..
            }) => {
                assert_eq!(category, "Mass");
                assert_eq!(unit_label, "lb");
                assert_eq!(raw_value, "26.455471");
            }
            other => panic!("Unexpected kg->lb: {other:?}"),
        }

        // #38BDF8 -> RGB(56, 189, 248), HSL(198°, 93%, 60%)
        match calc::evaluate_instant("#38BDF8") {
            Some(InstantResult::Color {
                hex_upper,
                rgb_str,
                hsl_str,
                r,
                g,
                b,
                ..
            }) => {
                assert_eq!(hex_upper, "#38BDF8");
                assert_eq!((r, g, b), (56, 189, 248));
                assert_eq!(rgb_str, "rgb(56, 189, 248)");
                assert!(hsl_str.starts_with("hsl(198°, 93%, 60%)"));
            }
            other => panic!("Unexpected color: {other:?}"),
        }

        // 0xFF -> Dec 255, Bin 0b11111111, Oct 0o377
        match calc::evaluate_instant("0xFF") {
            Some(InstantResult::Base {
                dec_str,
                hex_str,
                bin_str,
                oct_str,
                ..
            }) => {
                assert_eq!(dec_str, "255");
                assert_eq!(hex_str, "0xFF");
                assert_eq!(bin_str, "0b11111111");
                assert_eq!(oct_str, "0o377");
            }
            other => panic!("Unexpected base: {other:?}"),
        }
    }

    #[test]
    fn live_os_app_and_home_file_discovery_on_memory_fs() {
        let mut fs = MemoryFs::new();
        fs.insert_file(
            "/home/apps/notestudio/manifest.txt",
            b"id notestudio\nversion 0.1.0\nname NoteStudio Pro\nsummary Freeform 2D notes\nkind app\nentry bin/notestudio.elf\n",
        );
        fs.insert_file("/bin/customtool.elf", b"\x7fELF");
        fs.insert_file("/bin/hbrowser.elf", b"\x7fELF");
        fs.insert_file("/home/notes.md", b"# Release Checklist\n");
        fs.insert_file("/home/Documents/architecture.txt", b"FreeModOS microkernel");

        let mut st = QuickBarState::new_boxed();
        st.rescan_os(&fs);

        assert!(st.apps.iter().any(|a| a.id == "notestudio" && a.exec_path == "/home/apps/notestudio/bin/notestudio.elf"));
        assert!(st.apps.iter().any(|a| a.id == "customtool" && a.exec_path == "/bin/customtool.elf"));
        assert!(st.apps.iter().any(|a| a.id == "store" && a.exec_path == "/bin/store.elf"));
        assert!(st.files.iter().any(|f| f.path == "/home/notes.md"));
        assert!(st.files.iter().any(|f| f.path == "/home/Documents/architecture.txt"));

        // Fuzzy searching "notest" finds NoteStudio Pro at top and produces LaunchApp effect
        st.set_scope(Scope::Apps);
        st.set_query("notest");
        assert!(!st.hits.is_empty());
        assert_eq!(st.hits[0].title, "NoteStudio Pro");
        match st.execute_primary() {
            ActionEffect::LaunchApp { path, .. } => {
                assert_eq!(path, "/home/apps/notestudio/bin/notestudio.elf");
            }
            other => panic!("Expected LaunchApp, got {other:?}"),
        }

        // Searching "arch" in Files finds /home/Documents/architecture.txt and launches notepad
        st.set_scope(Scope::Files);
        st.set_query("arch");
        assert_eq!(st.hits[0].title, "architecture.txt");
        match st.execute_selected() {
            ActionEffect::LaunchApp { path, args, .. } => {
                assert_eq!(path, "/bin/notepad.elf");
                assert_eq!(args, "/home/Documents/architecture.txt");
            }
            other => panic!("Expected notepad launch, got {other:?}"),
        }
    }

    #[test]
    fn snippet_crud_pin_delete_and_config_json_roundtrip_on_memory_fs() {
        let mut st = QuickBarState::new_boxed();
        assert_eq!(st.config.snippets.len(), 8);

        // Add custom Korean + quote-escaped workflow snippet
        st.form_title = String::from("한글 릴리스 점검 \"v0.6\"");
        st.form_alias = String::from("relchk");
        st.form_category = String::from("Release");
        st.form_body = String::from("pkg sync && echo \"OK\\nReady\"");
        st.form_is_workflow = true;
        st.form_pinned = true;
        let new_id = st.save_snippet_from_form().expect("save snippet");
        assert_eq!(st.config.snippets.len(), 9);

        // Toggle pin off then back on
        assert!(st.toggle_pin_selected_snippet());
        assert!(!st.snippet_by_id(new_id).unwrap().pinned);
        assert!(st.toggle_pin_selected_snippet());
        assert!(st.snippet_by_id(new_id).unwrap().pinned);

        // Persist atomically to `/home/.appdata/quickbar/config.json` via MemoryFs
        let mut fs = MemoryFs::new();
        st.config.theme = ThemeMode::LightFrost;
        assert!(st.save_config(&mut fs));
        let raw = fs.read_file(CONFIG_PATH, 128 * 1024).expect("config exists");
        let text = core::str::from_utf8(&raw).unwrap();
        let parsed = model::parse_config_json(text).expect("valid config json");
        assert_eq!(parsed, st.config);

        // Reload into a fresh state
        let mut st2 = QuickBarState::new_boxed();
        assert!(st2.load_config(&fs));
        assert_eq!(st2.config, st.config);

        // Delete the added snippet cleanly
        st2.set_scope(Scope::Snippets);
        st2.set_query("relchk");
        assert!(matches!(st2.selected_hit().unwrap().item, ResultRef::Snippet(id) if id == new_id));
        assert!(st2.delete_selected_snippet());
        assert_eq!(st2.config.snippets.len(), 8);
    }

    #[test]
    fn json_and_markdown_workflow_exports() {
        let mut fs = MemoryFs::new();
        let mut st = QuickBarState::new_boxed();
        assert!(st.export_config_json(&mut fs));
        assert!(st.export_workflows_md(&mut fs));

        let json_bytes = fs.read_file(EXPORT_JSON_PATH, 128 * 1024).unwrap();
        let json_str = core::str::from_utf8(&json_bytes).unwrap();
        assert!(json_str.contains("\"freemodos.quickbar.config.v1\""));
        assert!(json_str.contains("pkg sync && pkg list"));
        assert!(model::parse_config_json(json_str).is_ok());

        let md_bytes = fs.read_file(EXPORT_MD_PATH, 128 * 1024).unwrap();
        let md_str = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md_str.starts_with("# QuickBar Workflows & Snippets Library"));
        assert!(md_str.contains("## Quick Summary Table"));
        assert!(md_str.contains("fmos-bus ui-tree --active"));
        assert!(md_str.contains("100 km to mi"));
    }

    #[test]
    fn semantic_ui_40_plus_controls_and_action_dispatch() {
        let mut st = QuickBarState::new_boxed();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(ID_RESULTS_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(
            tree.find(ID_RESULT_ROW_BASE).unwrap().parent_id,
            ID_RESULTS_SCROLL
        );

        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 45,
            "Expected >= 45 labeled interactive controls, got {interactive_count}"
        );

        let mut fx = ActionEffect::None;

        // 1. SetValue on query textbox -> live unit conversion!
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_QUERY_INPUT,
                SemanticAction::SetValue("256 mib to mb"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(st.instant, Some(InstantResult::Unit { .. })));

        // Re-validate semantic tree while instant answer hero card is active
        let tree_inst = semantic::build_semantic_tree(&st);
        tree_inst.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let inst_interactive = tree_inst
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(inst_interactive >= 42);

        // Copy primary & secondary instant answer formats via SemanticAct
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_INSTANT_COPY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::CopyClipboard { ref text, .. } if text == "268.435456 MB"));

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_INSTANT_COPY_ALT, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::CopyClipboard { ref text, .. } if text == "268.435456"));

        // 2. Quick chip, scope tabs, dock, utilities
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_QUICK_CHIP_BASE + 4, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.query, "#38BDF8");

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SCOPE_BASE + 3, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scope, Scope::Snippets);

        // 3. Create, Pin, and Delete custom snippet entirely via SemanticAct!
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_TITLE, SemanticAction::SetValue("AI Flow"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_ALIAS, SemanticAction::SetValue("aiflow"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_CAT, SemanticAction::SetValue("AI"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_BODY, SemanticAction::SetValue("fmos-bus status"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_PINNED_CHK, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_SNIP_SAVE_BTN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::SaveConfig);
        assert_eq!(st.config.snippets.len(), 9);

        // Select row, toggle pin, delete
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_QUERY_INPUT, SemanticAction::SetValue("aiflow"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RESULT_ROW_BASE, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INSP_PIN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INSP_DELETE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.snippets.len(), 8);

        // Dock & utility buttons
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_DOCK_BASE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::LaunchApp { ref path, .. } if path == "/bin/term.elf"));

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_UTIL_RESCAN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::RescanOs);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_UTIL_SAVE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::SaveConfig);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_UTIL_EXPORT_JSON, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::ExportJson);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_UTIL_EXPORT_MD, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::ExportMarkdown);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_UTIL_THEME, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.theme, ThemeMode::LightFrost);

        // Run & copy primary buttons
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_RUN_PRIMARY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_COPY_PRIMARY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
    }

    #[test]
    fn layout_hit_testing_covers_all_controls_without_out_of_bounds() {
        let mut st = QuickBarState::new_boxed();
        st.set_query("(128 + 256) * 4");
        assert!(st.hit_test(100, 85).is_some()); // Query input
        assert!(st.hit_test(30, 48).is_some());  // Scope All tab
        assert!(st.hit_test(400, 204).is_some()); // Instant Copy btn
        assert!(st.hit_test(600, 346).is_some()); // Snippet title
        assert!(st.hit_test(60, 510).is_some());  // Dock btn 0
        // Alt+F4 close helper sanity
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
    }

    #[test]
    fn write_v06_interop_artifacts() {
        let st = QuickBarState::new_boxed();
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v06/quickbar");
        std::fs::create_dir_all(out_dir).expect("create interop dir");

        let json = model::serialize_config_json(&st.config);
        let md = model::export_workflows_markdown(&st.config, st.apps.len(), st.files.len());

        std::fs::write(out_dir.join("config.json"), json.as_bytes()).expect("write config.json");
        std::fs::write(out_dir.join("workflows.md"), md.as_bytes()).expect("write workflows.md");

        assert!(out_dir.join("config.json").metadata().unwrap().len() > 400);
        assert!(out_dir.join("workflows.md").metadata().unwrap().len() > 400);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_adjust_and_logger() {
        let mut st = QuickBarState::new_boxed();
        let mut fx = ActionEffect::None;

        // Verify v3 tree invariants and parent_id hierarchy
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(ID_RESULTS_SCROLL).unwrap().role, Role::ScrollArea);

        // 1. NID_APP_CTL Command + SetValue fallback
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("query (128 + 256) * 4"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(st.instant, Some(InstantResult::Calc { ref raw_dec, .. }) if raw_dec == "1536"));

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("copy primary"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::CopyClipboard { ref text, .. } if text == "1536"));

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("copy alt"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::CopyClipboard { ref text, .. } if text == "0x600"));

        // Clear, scope, chip, dock, history recall
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("clear"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.query.is_empty());

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scope snippets"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scope, Scope::Snippets);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("history list"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.status_text.contains("History"));

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("history 0"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(!st.query.is_empty());

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("chip 1"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.query, "100 km to mi");

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("dock 0"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(matches!(fx, ActionEffect::LaunchApp { ref path, .. } if path == "/bin/term.elf"));

        // Snippet create/pin/delete via NID_APP_CTL commands
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("scope all"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("clear"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("snippet.new title=\"Deploy Build\" alias=deploy cat=Ops body=\"pkg sync\" pin=on"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(fx, ActionEffect::SaveConfig);
        assert_eq!(st.config.snippets.len(), 9);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("snippet.pin"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("snippet.delete"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.snippets.len(), 8);

        // 2. Scroll & Adjust on ID_RESULTS_SCROLL
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("select top"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 0);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RESULTS_SCROLL, SemanticAction::Scroll("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.scroll >= 1);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RESULTS_SCROLL, SemanticAction::Scroll("top"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.scroll, 0);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_RESULTS_SCROLL, SemanticAction::Adjust("+2"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected, 2);

        // 3. theme, exports, help, schema, status & invalid commands
        for cmd in ["theme light", "theme dark", "export json", "export md", "rescan", "save", "load", "help", "schema", "status"] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd), &mut fx),
                SemanticOutcome::Ok,
                "expected Ok for command: {cmd}"
            );
        }
        for bad in ["", "bogus", "scope mars", "chip 99", "dock 99", "export xml", "theme neon", "history 99"] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad), &mut fx),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command: {bad}"
            );
        }

        // 4. Logged dispatch + bounded & redacted SemanticLogger contract
        let mut logger = SemanticLogger::new("quickbar");
        let tree_snap = semantic::build_semantic_tree(&st);
        let out = dispatch_action_logged(
            NID_APP_CTL,
            55,
            Some(SemanticAction::SetValue("status")),
            &mut logger,
            1000,
            Some(&tree_snap),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut fx),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        let st = QuickBarState::new_boxed();
        let json = semantic::schema_json(&st);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", json.len());
        assert!(json.contains("\"app_id\":\"quickbar\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing verb {}", cmd.verb);
        }
        let on_disk = include_str!("../semantic.schema.json").trim();
        assert!(on_disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(on_disk, json, "semantic.schema.json must match semantic::schema_json(&QuickBarState::new())");
    }
}
