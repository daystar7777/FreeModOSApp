//! RetroMod — FreeModOS Native MIT Multi-System Retro Emulator, ROM Auditor,
//! Arcade Coin/Button Mapper, and Permanent Execution/Failure Logger.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(dead_code)]

extern crate alloc;

mod builtin_roms;
mod cores;
mod crc;
mod engine;
mod history;
mod input;
mod rmpack;
mod semantic;
#[cfg(target_os = "none")]
mod render;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_RETURN, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::crc::SystemKind;
    use crate::engine::{
        now_ms, RetroModEngine, ScreenMode, SidebarFilter, ViewMode, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::history::RunStatus;
    use crate::input::{ActionId, InputPreset};
    use crate::render;
    use crate::semantic::{
        self, build_semantic_tree, NODE_BTN_AUDIT, NODE_BTN_COIN, NODE_BTN_DIP, NODE_BTN_FAV,
        NODE_BTN_FILTER, NODE_BTN_KEYMAP, NODE_BTN_LOAD_SLOT, NODE_BTN_MODE, NODE_BTN_PLAY,
        NODE_BTN_RESET, NODE_BTN_RESUME, NODE_BTN_SAVE_SLOT, NODE_BTN_SHARE, NODE_BTN_STOP,
        NODE_BTN_UNDO, NODE_BTN_VIEW_TOGGLE, NODE_KEYMAP_ACT_BASE, NODE_KEYMAP_PRESET_BASE,
        NODE_LIST_SCROLL, NODE_SEARCH, NODE_SIDE_ALL,
    };
    use crate::storage::{self, AudioStreamer};

    const VK_F3: u16 = 0x72;
    const VK_F5: u16 = 0x74;
    const VK_F7: u16 = 0x76;
    const VK_F11: u16 = 0x7A;
    const VK_DELETE: u16 = 0x2E;
    const FRAME_NS: u64 = 16_666_666; // 60 Hz

    fn log_exit(eng: &mut RetroModEngine, client: &mut GuiClient, wid: u32, reason: &str) {
        eng.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "retromod",
            reason,
        );
        let _ = eng.sem_log.flush_to_os(client, wid);
    }

    fn handle_pointer_click(eng: &mut RetroModEngine, x: i32, y: i32, audio_ok: bool) -> bool {
        let ts = now_ms();
        // Toolbar buttons (y = 38..64)
        if (38..=64).contains(&y) {
            if (14..=264).contains(&x) {
                eng.search_focused = true;
                eng.sem_log.log_human(ts, NODE_SEARCH, "focus", "Search", "");
                return true;
            }
            eng.search_focused = false;
            if (274..=360).contains(&x) {
                storage::scan_user_roms(eng);
                eng.run_audit();
                eng.sem_log.log_human(ts, NODE_BTN_AUDIT, "click", "F5 Audit", &eng.last_audit_summary);
                return true;
            }
            if (368..=460).contains(&x) {
                eng.screen = if eng.screen == ScreenMode::KeymapModal {
                    ScreenMode::Library
                } else {
                    ScreenMode::KeymapModal
                };
                eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "click", "Keymap/Pad", "toggle");
                return true;
            }
            if (468..=540).contains(&x) {
                eng.screen = if eng.screen == ScreenMode::DipModal {
                    ScreenMode::Library
                } else {
                    ScreenMode::DipModal
                };
                eng.sem_log.log_human(ts, NODE_BTN_DIP, "click", "DIP Sw", "toggle");
                return true;
            }
            if (548..=644).contains(&x) {
                let _ = eng.build_legal_share_pack();
                storage::flush_pending_export(eng);
                eng.sem_log.log_human(ts, NODE_BTN_SHARE, "click", "Share .rmpack", &eng.last_export_summary);
                return true;
            }
            if (652..=736).contains(&x) {
                eng.view_mode = if eng.view_mode == ViewMode::List {
                    ViewMode::Grid
                } else {
                    ViewMode::List
                };
                eng.sem_log.log_human(
                    ts,
                    NODE_BTN_VIEW_TOGGLE,
                    "click",
                    "View Toggle",
                    if eng.view_mode == ViewMode::List { "list" } else { "grid" },
                );
                return true;
            }
            if (744..=848).contains(&x) {
                eng.insert_coin_action(0);
                eng.sem_log.log_human(
                    ts,
                    NODE_BTN_COIN,
                    "click",
                    "Coin +1",
                    &format!("credits={}", eng.input.credits),
                );
                return true;
            }
            if (856..=948).contains(&x) && eng.active.is_some() {
                eng.screen = if eng.screen == ScreenMode::Playing {
                    ScreenMode::Library
                } else {
                    ScreenMode::Playing
                };
                eng.sem_log.log_human(ts, NODE_BTN_MODE, "click", "Toggle Playing", "mode");
                return true;
            }
        }
        eng.search_focused = false;

        match eng.screen {
            ScreenMode::Library => {
                // Sidebar click (x = 10..188)
                if (10..=188).contains(&x) && y >= 82 {
                    let row = ((y - 82) / 28) as usize;
                    let filters = [
                        SidebarFilter::AllAvailable,
                        SidebarFilter::Favorites,
                        SidebarFilter::BuiltIn,
                        SidebarFilter::AuditIssues,
                        SidebarFilter::System(SystemKind::Chip8),
                        SidebarFilter::System(SystemKind::GameBoy),
                        SidebarFilter::System(SystemKind::Nes),
                        SidebarFilter::System(SystemKind::SmsGg),
                        SidebarFilter::System(SystemKind::Gba),
                        SidebarFilter::System(SystemKind::Snes),
                        SidebarFilter::HistoryAll,
                        SidebarFilter::HistoryFailures,
                        SidebarFilter::Stats,
                    ];
                    if let Some(&f) = filters.get(row) {
                        eng.filter = f;
                        eng.selected_visible = 0;
                        eng.list_scroll = 0;
                        eng.selected_history_row = 0;
                        eng.history_scroll = 0;
                        eng.sem_log.log_human(
                            ts,
                            NODE_SIDE_ALL + row as u32,
                            "select",
                            "Sidebar",
                            &format!("row={row}"),
                        );
                        return true;
                    }
                }
                // Center list click (x = 204..648)
                if (204..=648).contains(&x) && y >= 108 {
                    let row = ((y - 108) / 28) as usize;
                    if eng.is_history_view() {
                        let abs_row = eng.history_scroll + row;
                        let len = eng.visible_history_indices().len();
                        if abs_row < len {
                            eng.selected_history_row = abs_row;
                            eng.sem_log.log_human(
                                ts,
                                NODE_LIST_SCROLL,
                                "select",
                                "History List",
                                &format!("row={abs_row}"),
                            );
                            return true;
                        }
                    } else {
                        let vis = eng.visible_rom_indices();
                        let abs_row = eng.list_scroll + row;
                        if abs_row < vis.len() {
                            if eng.selected_visible == abs_row {
                                let _ = eng.launch_rom(vis[abs_row], ts, false, audio_ok);
                                eng.sem_log.log_human(
                                    ts,
                                    NODE_BTN_PLAY,
                                    "launch",
                                    "ROM Row",
                                    &format!("row={abs_row}"),
                                );
                            } else {
                                eng.selected_visible = abs_row;
                                eng.sem_log.log_human(
                                    ts,
                                    NODE_LIST_SCROLL,
                                    "select",
                                    "ROM List",
                                    &format!("row={abs_row}"),
                                );
                            }
                            return true;
                        }
                    }
                }
                // Right inspector buttons
                if !eng.is_history_view() {
                    if (668..=946).contains(&x) && (234..=266).contains(&y) {
                        if let Some(idx) = eng.selected_rom_index() {
                            let _ = eng.launch_rom(idx, ts, false, audio_ok);
                            eng.sem_log.log_human(ts, NODE_BTN_PLAY, "click", "Play Now", "ok");
                            return true;
                        }
                    }
                    if (668..=802).contains(&x) && (274..=302).contains(&y) {
                        if let Some(idx) = eng.selected_rom_index() {
                            let _ = eng.launch_rom(idx, ts, true, audio_ok);
                            eng.sem_log.log_human(ts, NODE_BTN_RESUME, "click", "Auto-Resume", "ok");
                            return true;
                        }
                    }
                    if (812..=946).contains(&x) && (274..=302).contains(&y) {
                        let ok = eng.toggle_favorite_selected();
                        if ok {
                            eng.sem_log.log_human(ts, NODE_BTN_FAV, "click", "Favorite", &eng.status_msg);
                        }
                        return ok;
                    }
                }
            }
            ScreenMode::Playing => {
                if let Some(ref mut sess) = eng.active {
                    if sess.quick_overlay {
                        if (280..=470).contains(&x) && (224..=254).contains(&y) {
                            sess.quick_overlay = false;
                            eng.sem_log.log_human(ts, NODE_BTN_MODE, "click", "Resume Overlay", "ok");
                            return true;
                        }
                        if (490..=680).contains(&x) && (224..=254).contains(&y) {
                            eng.insert_coin_action(0);
                            eng.sem_log.log_human(ts, NODE_BTN_COIN, "click", "Insert Coin", "ok");
                            return true;
                        }
                        if (280..=470).contains(&x) && (264..=294).contains(&y) {
                            let slot = eng.active_slot;
                            let ok = eng.save_state_slot(slot);
                            eng.sem_log.log_human(ts, NODE_BTN_SAVE_SLOT, "click", "Save State", &format!("slot={slot}"));
                            return ok;
                        }
                        if (490..=680).contains(&x) && (264..=294).contains(&y) {
                            let slot = eng.active_slot;
                            let ok = eng.load_state_slot(slot);
                            eng.sem_log.log_human(ts, NODE_BTN_LOAD_SLOT, "click", "Load State", &format!("slot={slot}"));
                            return ok;
                        }
                        if (280..=470).contains(&x) && (304..=334).contains(&y) {
                            let ok = eng.undo_last_state();
                            eng.sem_log.log_human(ts, NODE_BTN_UNDO, "click", "Undo State", "ok");
                            return ok;
                        }
                        if (490..=680).contains(&x) && (304..=334).contains(&y) {
                            eng.screen = ScreenMode::KeymapModal;
                            eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "click", "Keymap/Pad", "open");
                            return true;
                        }
                        if (280..=680).contains(&x) && (344..=374).contains(&y) {
                            eng.stop_active_session(ts, RunStatus::Ok);
                            eng.sem_log.log_human(ts, NODE_BTN_STOP, "click", "Stop Game", "ok");
                            return true;
                        }
                    }
                }
            }
            ScreenMode::KeymapModal => {
                // Preset buttons (y = 124..150)
                if (124..=150).contains(&y) && x >= 52 {
                    let idx = ((x - 52) / 168) as usize;
                    if let Some(&preset) = InputPreset::ALL.get(idx) {
                        eng.apply_preset(preset);
                        eng.sem_log.log_human(
                            ts,
                            NODE_KEYMAP_PRESET_BASE + idx as u32,
                            "click",
                            preset.name(),
                            "preset",
                        );
                        return true;
                    }
                }
                // Action rows
                if y >= 164 && y < 164 + 9 * 34 && x >= 52 {
                    let col = if x >= 484 { 1usize } else { 0usize };
                    let row = ((y - 164) / 34) as usize;
                    let idx = col * 9 + row;
                    if idx < ActionId::ALL.len() {
                        eng.selected_action_row = idx;
                        eng.input.capturing_action = Some(ActionId::ALL[idx]);
                        eng.sem_log.log_human(
                            ts,
                            NODE_KEYMAP_ACT_BASE + idx as u32,
                            "click",
                            ActionId::ALL[idx].label(),
                            "capture",
                        );
                        return true;
                    }
                }
            }
            ScreenMode::DipModal => {}
        }
        false
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) = GuiClient::connect(
            CLIENT_FLAG_NONE,
            (WIN_W * WIN_H * 4) as usize + 16384,
        ) else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "RetroMod — Multi-System Emulator",
        ) else {
            return 2;
        };

        storage::ensure_dirs();
        let mut eng = RetroModEngine::new();
        storage::load_history(&mut eng);
        storage::scan_user_roms(&mut eng);
        eng.run_audit();

        let mut audio = AudioStreamer::open();
        let font = Font8x16::embedded();
        let mut sem_hash = 0u64;
        let mut last_frame_ns = syscall::clock_ns();
        let mut drag: Option<(i32, i32)> = None;

        {
            let mut surf = client.surface_mut(&win);
            render::render_app(&mut surf, &font, &win, &eng);
        }
        let _ = client.commit_full(&mut win);
        build_semantic_tree(&eng).commit_if_changed(&mut client, &win, &mut sem_hash);
        let _ = eng.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        if eng.active.is_some() {
                            eng.stop_active_session(now_ms(), RunStatus::Interrupted);
                        }
                        if eng.history_needs_flush {
                            storage::save_history(&mut eng);
                        }
                        if let Some(a) = audio.take() {
                            a.close();
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if eng.active.is_some() {
                            eng.stop_active_session(now_ms(), RunStatus::Ok);
                        }
                        if eng.history_needs_flush {
                            storage::save_history(&mut eng);
                        }
                        log_exit(&mut eng, &mut client, win.wid, "close_request");
                        if let Some(a) = audio.take() {
                            a.close();
                        }
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::Focus { .. } | UiEvent::Activate { .. } => {
                        if !win.focused {
                            eng.input.release_all_keys();
                            drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if eng.active.is_some() {
                                    eng.stop_active_session(now_ms(), RunStatus::Ok);
                                }
                                if eng.history_needs_flush {
                                    storage::save_history(&mut eng);
                                }
                                log_exit(&mut eng, &mut client, win.wid, "close_button");
                                if let Some(a) = audio.take() {
                                    a.close();
                                }
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                            } else if handle_pointer_click(&mut eng, p.x, p.y, audio.is_some()) {
                                redraw = true;
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if eng.screen == ScreenMode::Library && (198..=654).contains(&p.x) {
                                let dir = if p.wheel > 0 { "up" } else { "down" };
                                if eng.scroll_active_list(dir) {
                                    eng.sem_log.log_human(
                                        now_ms(),
                                        NODE_LIST_SCROLL,
                                        "wheel.scroll",
                                        "Library List",
                                        dir,
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    UiEvent::Key(k) => {
                        let down = (k.flags & KEY_FLAG_DOWN) != 0;
                        let vk = k.vk;
                        let mods = k.modifiers;
                        let ts = now_ms();
                        if down && app_semantic::is_alt_f4(vk, mods) {
                            if eng.active.is_some() {
                                eng.stop_active_session(ts, RunStatus::Ok);
                            }
                            if eng.history_needs_flush {
                                storage::save_history(&mut eng);
                            }
                            log_exit(&mut eng, &mut client, win.wid, "alt_f4");
                            if let Some(a) = audio.take() {
                                a.close();
                            }
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }

                        if eng.screen == ScreenMode::Playing {
                            if down && vk == VK_ESCAPE {
                                if let Some(ref mut s) = eng.active {
                                    s.quick_overlay = !s.quick_overlay;
                                    eng.input.release_all_keys();
                                }
                                eng.sem_log.log_human(ts, NODE_BTN_MODE, "shortcut", "Esc", "overlay");
                                redraw = true;
                                continue;
                            }
                            if vk == VK_BACK {
                                if let Some(ref mut s) = eng.active {
                                    s.rewind_active = down;
                                }
                                continue;
                            }
                            if vk == VK_TAB {
                                if let Some(ref mut s) = eng.active {
                                    s.fast_forward = down;
                                }
                                continue;
                            }
                            if down && vk == VK_F3 {
                                if let Some(ref mut s) = eng.active {
                                    s.core.reset();
                                    eng.status_msg = alloc::string::String::from("Core reset (F3)");
                                }
                                eng.sem_log.log_human(ts, NODE_BTN_RESET, "shortcut", "F3", "reset");
                                redraw = true;
                                continue;
                            }
                            if down && vk == VK_F5 {
                                let slot = eng.active_slot;
                                let _ = eng.save_state_slot(slot);
                                eng.sem_log.log_human(ts, NODE_BTN_SAVE_SLOT, "shortcut", "F5", &format!("slot={slot}"));
                                redraw = true;
                                continue;
                            }
                            if down && vk == VK_F7 {
                                let slot = eng.active_slot;
                                let _ = eng.load_state_slot(slot);
                                eng.sem_log.log_human(ts, NODE_BTN_LOAD_SLOT, "shortcut", "F7", &format!("slot={slot}"));
                                redraw = true;
                                continue;
                            }
                            if down && vk == VK_F11 {
                                eng.video_filter = eng.video_filter.next();
                                eng.status_msg = alloc::format!("Filter: {}", eng.video_filter.label());
                                eng.sem_log.log_human(ts, NODE_BTN_FILTER, "shortcut", "F11", eng.video_filter.label());
                                redraw = true;
                                continue;
                            }
                            if down && (mods & MOD_CTRL) != 0 && vk == 0x5A {
                                let _ = eng.undo_last_state();
                                eng.sem_log.log_human(ts, NODE_BTN_UNDO, "shortcut", "Ctrl+Z", "undo");
                                redraw = true;
                                continue;
                            }
                            let crc = eng.selected_crc();
                            eng.input.on_key(vk, down, crc, eng.per_game_keymap);
                            continue;
                        }

                        if eng.screen == ScreenMode::KeymapModal {
                            let crc = eng.selected_crc();
                            if eng.input.capturing_action.is_some() && down {
                                if vk == VK_ESCAPE {
                                    eng.input.capturing_action = None;
                                } else {
                                    eng.input.on_key(vk, true, crc, eng.per_game_keymap);
                                    eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "key.bind", "Keymap", &format!("vk=0x{vk:02X}"));
                                }
                                redraw = true;
                                continue;
                            }
                            if down {
                                match vk {
                                    VK_ESCAPE => eng.screen = ScreenMode::Library,
                                    VK_UP => eng.selected_action_row = eng.selected_action_row.saturating_sub(1),
                                    VK_DOWN => eng.selected_action_row = (eng.selected_action_row + 1).min(ActionId::ALL.len() - 1),
                                    VK_RETURN => eng.input.capturing_action = Some(ActionId::ALL[eng.selected_action_row]),
                                    VK_DELETE => {
                                        let act = ActionId::ALL[eng.selected_action_row];
                                        eng.input.active_profile_mut(crc, eng.per_game_keymap).clear_action(act);
                                        eng.status_msg = alloc::format!("Cleared binding for {}", act.label());
                                        eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "key.clear", act.label(), "del");
                                    }
                                    0x54 => {
                                        let act = ActionId::ALL[eng.selected_action_row];
                                        eng.cycle_action_turbo(act);
                                        eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "key.turbo", act.label(), &eng.status_msg);
                                    }
                                    0x47 => {
                                        eng.per_game_keymap = !eng.per_game_keymap;
                                        eng.sem_log.log_human(ts, NODE_BTN_KEYMAP, "key.scope", "Keymap", if eng.per_game_keymap { "per_game" } else { "global" });
                                    }
                                    _ => { let _ = eng.input.on_key(vk, true, crc, eng.per_game_keymap); }
                                }
                                redraw = true;
                            } else {
                                let _ = eng.input.on_key(vk, false, crc, eng.per_game_keymap);
                                redraw = true;
                            }
                            continue;
                        }

                        if eng.screen == ScreenMode::DipModal && down {
                            let crc = eng.selected_crc();
                            let d = eng.input.dip_for_mut(crc);
                            match vk {
                                VK_ESCAPE => eng.screen = ScreenMode::Library,
                                0x31 => {
                                    d.difficulty = (d.difficulty + 1) % 4;
                                    let lbl = d.difficulty_label();
                                    eng.sem_log.log_human(ts, NODE_BTN_DIP, "dip.edit", "Difficulty", lbl);
                                }
                                0x32 => {
                                    d.lives = (d.lives % 5) + 1;
                                    let v = d.lives;
                                    eng.sem_log.log_human(ts, NODE_BTN_DIP, "dip.edit", "Lives", &format!("{v}"));
                                }
                                0x33 => {
                                    d.coins_per_credit = (d.coins_per_credit % 4) + 1;
                                    let v = d.coins_per_credit;
                                    eng.sem_log.log_human(ts, NODE_BTN_DIP, "dip.edit", "Coins/Credit", &format!("{v}"));
                                }
                                0x34 => {
                                    d.free_play = !d.free_play;
                                    let v = d.free_play;
                                    eng.sem_log.log_human(ts, NODE_BTN_DIP, "dip.edit", "Free Play", if v { "on" } else { "off" });
                                }
                                0x35 => {
                                    d.demo_sound = !d.demo_sound;
                                    let v = d.demo_sound;
                                    eng.sem_log.log_human(ts, NODE_BTN_DIP, "dip.edit", "Demo Sound", if v { "on" } else { "off" });
                                }
                                _ => {}
                            }
                            redraw = true;
                            continue;
                        }

                        if down {
                            if (mods & MOD_CTRL) != 0 && vk == 0x46 {
                                eng.search_focused = true;
                                eng.sem_log.log_human(ts, NODE_SEARCH, "shortcut", "Ctrl+F", "focus");
                                redraw = true;
                            } else if eng.search_focused {
                                if vk == VK_ESCAPE || vk == VK_RETURN {
                                    eng.search_focused = false;
                                } else if vk == VK_BACK {
                                    eng.search.pop();
                                } else if let Some(b) = vk_to_ascii(vk, mods) {
                                    if eng.search.len() < 32 && b >= 0x20 {
                                        eng.search.push(b as char);
                                    }
                                }
                                eng.selected_visible = 0;
                                eng.list_scroll = 0;
                                let q = eng.search.clone();
                                eng.sem_log.log_human(ts, NODE_SEARCH, "text.edit", "Search", &q);
                                redraw = true;
                            } else {
                                match vk {
                                    VK_F5 => {
                                        storage::scan_user_roms(&mut eng);
                                        eng.run_audit();
                                        eng.sem_log.log_human(ts, NODE_BTN_AUDIT, "shortcut", "F5", "audit");
                                        redraw = true;
                                    }
                                    VK_UP => {
                                        if eng.is_history_view() {
                                            eng.selected_history_row = eng.selected_history_row.saturating_sub(1);
                                        } else {
                                            eng.selected_visible = eng.selected_visible.saturating_sub(1);
                                        }
                                        eng.ensure_scroll_bounds();
                                        eng.sem_log.log_human(ts, NODE_LIST_SCROLL, "key.nav", "Library List", "up");
                                        redraw = true;
                                    }
                                    VK_DOWN => {
                                        if eng.is_history_view() {
                                            let max = eng.visible_history_indices().len().saturating_sub(1);
                                            eng.selected_history_row = (eng.selected_history_row + 1).min(max);
                                        } else {
                                            let max = eng.visible_rom_indices().len().saturating_sub(1);
                                            eng.selected_visible = (eng.selected_visible + 1).min(max);
                                        }
                                        eng.ensure_scroll_bounds();
                                        eng.sem_log.log_human(ts, NODE_LIST_SCROLL, "key.nav", "Library List", "down");
                                        redraw = true;
                                    }
                                    VK_RETURN => {
                                        if let Some(idx) = eng.selected_rom_index() {
                                            let _ = eng.launch_rom(idx, ts, false, audio.is_some());
                                            eng.sem_log.log_human(ts, NODE_BTN_PLAY, "shortcut", "Enter", "play");
                                            redraw = true;
                                        }
                                    }
                                    0x35 => {
                                        eng.insert_coin_action(0);
                                        eng.sem_log.log_human(ts, NODE_BTN_COIN, "shortcut", "5", "coin");
                                        redraw = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    UiEvent::SemanticAct(act) => {
                        let audio_ok = audio.is_some();
                        let t_ms = now_ms();
                        let pre_tree = build_semantic_tree(&eng);
                        let mut log_for_dispatch =
                            core::mem::replace(&mut eng.sem_log, SemanticLogger::new("retromod"));
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            t_ms,
                            Some(&pre_tree),
                            |nid, sa| semantic::handle_semantic_act(&mut eng, nid, sa, t_ms, audio_ok),
                        );
                        let inner_logs = core::mem::replace(&mut eng.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut eng.sem_log, &inner_logs);
                        let _ = eng.sem_log.flush_to_os(&mut client, win.wid);
                        if handled {
                            storage::flush_pending_export(&mut eng);
                            redraw = true;
                        }
                    }
                    _ => {}
                }
            }

            // 60Hz Emulation Tick & Audio Push
            let now_ns = syscall::clock_ns();
            if eng.screen == ScreenMode::Playing && now_ns.saturating_sub(last_frame_ns) >= FRAME_NS {
                last_frame_ns = now_ns;
                if eng.tick_emulation(now_ns / 1_000_000) {
                    if let (Some(ref mut ao), Some(ref sess)) = (&mut audio, &eng.active) {
                        if !ao.push_stereo_i16(&sess.audio_pcm) {
                            if let Some(old) = audio.take() {
                                old.close();
                            }
                        }
                    }
                    redraw = true;
                }
            }

            if eng.history_needs_flush {
                storage::save_history(&mut eng);
            }
            if eng.pending_export_bytes.is_some() {
                storage::flush_pending_export(&mut eng);
            }

            if redraw {
                {
                    let mut surf = client.surface_mut(&win);
                    render::render_app(&mut surf, &font, &win, &eng);
                }
                let _ = client.commit_full(&mut win);
                build_semantic_tree(&eng).commit_if_changed(&mut client, &win, &mut sem_hash);
            }
            let _ = eng.sem_log.flush_to_os(&mut client, win.wid);

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                return 0;
            }

            let wait_res = if eng.screen == ScreenMode::Playing {
                let elapsed = syscall::clock_ns().saturating_sub(last_frame_ns);
                let timeout = FRAME_NS.saturating_sub(elapsed).max(4_000_000);
                client.wait_next(&[], timeout).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    let eng = engine::RetroModEngine::new();
    if std::env::args().any(|a| a == "--print-schema") {
        println!("{}", semantic::schema_json(&eng));
    } else {
        println!(
            "RetroMod v0.3 host smoke: {} built-in MIT ROMs ready ({})",
            eng.roms.len(),
            eng.last_audit_summary
        );
    }
}
