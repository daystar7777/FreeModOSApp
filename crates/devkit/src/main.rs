//! DevKit Toolbox — Offline all-in-one native FreeModOS `uitk` Rust developer utilities.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod crypto;
mod engine;
mod json;
mod regex_eng;
mod semantic;
mod time_jwt;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::{Font8x16, FONT_W};
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        civil_to_epoch_opt, startup_self_check, DevKitState, FocusField, HitTarget, Layout, Tool,
        ToolbarAction, GUTTER_TEXT_OFFSET, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        self, SemanticEffects, SemanticEnv, ID_HASH_ROW_BASE, ID_NAV_BASE, ID_OUTPUT_PRIMARY,
        ID_PRESET_BASE, ID_PRIMARY_INPUT, ID_REGEX_ROW_BASE, ID_SECONDARY_INPUT, ID_TIME_CARD_BASE,
        ID_UUID_ROW_BASE, NID_APP_CTL,
    };
    use crate::ui::{self, PointerUi};

    const APP_DIR_PARENT: &str = "/home/.appdata";
    const APP_DIR: &str = "/home/.appdata/devkit";
    const STATE_FILE: &str = "/home/.appdata/devkit/state.txt";

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn read_rtc_epoch() -> Option<i64> {
        let cal = syscall::utc_calendar().ok()?;
        civil_to_epoch_opt(cal.year, cal.month, cal.day, cal.hour, cal.minute, cal.second)
    }

    fn gather_entropy() -> ([u8; 32], &'static str) {
        if let Ok(buf) = syscall::getrandom32() {
            return (buf, "Kernel CSPRNG");
        }
        let mut seed = [0u8; 32];
        let t = syscall::clock_ns();
        let tk = syscall::ticks();
        let pid = syscall::getpid() as u64;
        let uid = syscall::getuid() as u64;
        seed[0..8].copy_from_slice(&t.to_le_bytes());
        seed[8..16].copy_from_slice(&tk.to_le_bytes());
        seed[16..24].copy_from_slice(&(pid ^ 0x9E37_79B9_7F4A_7C15).to_le_bytes());
        seed[24..32].copy_from_slice(&(uid ^ 0xBF58_476D_1CE4_E5B9).to_le_bytes());
        (seed, "Xoshiro256**")
    }

    fn load_saved_state() -> Option<String> {
        let fd = syscall::open(STATE_FILE.as_bytes(), abi::O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len() + n > 65_536 {
                        break;
                    }
                    out.extend_from_slice(&buf[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        String::from_utf8(out).ok()
    }

    fn save_state_to_disk(state: &mut DevKitState, actor: LogActor) -> bool {
        let ts = now_ms();
        state.set_clock_ms(ts);
        let _ = syscall::mkdir(APP_DIR_PARENT.as_bytes());
        let _ = syscall::mkdir(APP_DIR.as_bytes());
        let payload = state.serialize_state();
        let Ok(fd) = syscall::open(
            STATE_FILE.as_bytes(),
            abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
        ) else {
            state
                .sem_log
                .log_error(ts, 0, "state.save", STATE_FILE, "open failed");
            return false;
        };
        let ok = userlib::io::write_all(fd, payload.as_bytes()).is_ok();
        let _ = syscall::close(fd);
        if ok {
            state.dirty_persist = false;
            state.saved_once = true;
            state.sem_log.log_file(
                ts,
                actor,
                "state.save",
                STATE_FILE,
                &format!("{}B", payload.len()),
            );
        } else {
            state
                .sem_log
                .log_error(ts, 0, "state.save", STATE_FILE, "write failed");
        }
        ok
    }

    fn log_exit(state: &mut DevKitState, client: &mut GuiClient, wid: u32, reason: &str) {
        let ts = now_ms();
        state.set_clock_ms(ts);
        state.sem_log.record(
            ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "devkit",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn copy_to_clipboard(client: &mut GuiClient, text: &str) {
        if client.clipboard_set_text(text).is_err() {
            let _ = uitk::clipboard::fs_set_text(text);
        }
    }

    fn paste_from_clipboard(client: &mut GuiClient) -> Option<String> {
        client
            .clipboard_get_text()
            .or_else(uitk::clipboard::fs_get_text)
    }

    fn place_cursor_from_click(state: &mut DevKitState, x: i32, y: i32, target: HitTarget) {
        if state.tool == Tool::Jwt && target == HitTarget::PrimaryBox {
            let r = Layout::jwt_input_rect();
            let body_left = r.left + 12;
            let body_top = r.top + 26;
            let body_w = (r.width() - 8) - 16;
            let max_cols = (body_w / FONT_W).max(16) as usize;
            let row = ((y - body_top).max(0) / 16) as usize;
            let col = (((x - body_left).max(0) / FONT_W) as usize).min(max_cols);
            let target_vis = row.saturating_mul(max_cols).saturating_add(col);
            let mut seen = 0usize;
            let mut new_cur = state.jwt_input.text.len();
            for (bi, ch) in state.jwt_input.text.char_indices() {
                if ch == '\n' || ch == '\r' {
                    continue;
                }
                if seen == target_vis {
                    new_cur = bi;
                    break;
                }
                seen += 1;
            }
            state.jwt_input.cursor = new_cur;
            return;
        }
        let (body_x, body_y, is_single) = match (state.tool, target) {
            (Tool::Json, HitTarget::PrimaryBox) => (Layout::json_input_rect().left + GUTTER_TEXT_OFFSET, Layout::json_input_rect().top + 26, false),
            (Tool::Base64, HitTarget::PrimaryBox) => (Layout::b64_input_rect().left + GUTTER_TEXT_OFFSET, Layout::b64_input_rect().top + 26, false),
            (Tool::UrlHex, HitTarget::PrimaryBox) => (Layout::url_input_rect().left + GUTTER_TEXT_OFFSET, Layout::url_input_rect().top + 26, false),
            (Tool::Hash, HitTarget::PrimaryBox) => (Layout::hash_input_rect().left + 12, Layout::hash_input_rect().top + 26, false),
            (Tool::Hash, HitTarget::SecondaryBox) => (Layout::hash_verify_input_rect().left + 8, Layout::hash_verify_input_rect().top + 8, true),
            (Tool::Regex, HitTarget::PrimaryBox) => (Layout::regex_pattern_rect().left + 20, Layout::regex_pattern_rect().top + 9, true),
            (Tool::Regex, HitTarget::SecondaryBox) => (Layout::regex_text_rect().left + GUTTER_TEXT_OFFSET, Layout::regex_text_rect().top + 26, false),
            (Tool::Time, HitTarget::PrimaryBox) => (Layout::time_input_rect().left + 8, Layout::time_input_rect().top + 10, true),
            _ => return,
        };
        if let Some(tb) = state.active_textbox_mut() {
            let col = ((x - body_x).max(0) / FONT_W) as usize;
            if is_single {
                tb.set_cursor_line_col(0, col);
            } else {
                let row = ((y - body_y).max(0) / 17) as usize;
                let line = tb.scroll_y + row;
                tb.set_cursor_line_col(line, col);
            }
        }
    }

    fn handle_click(client: &mut GuiClient, state: &mut DevKitState, target: HitTarget, x: i32, y: i32) {
        let ts = now_ms();
        state.set_clock_ms(ts);
        match target {
            HitTarget::Nav(t) => {
                state.switch_tool(t);
                state.sem_log.log_human(
                    ts,
                    ID_NAV_BASE + t.index() as u32,
                    "tool.switch",
                    t.nav_title(),
                    "select",
                );
                if state.dirty_persist {
                    let _ = save_state_to_disk(state, LogActor::App);
                }
            }
            HitTarget::Preset(idx) => {
                if state.tool == Tool::Uuid {
                    let (extra, _) = gather_entropy();
                    state.rng.mix_entropy(extra);
                }
                state.apply_preset(idx);
                state.sem_log.log_human(
                    ts,
                    ID_PRESET_BASE + idx as u32,
                    "preset",
                    state.tool.nav_title(),
                    &format!("idx={idx}"),
                );
            }
            HitTarget::Toolbar(action) => {
                if matches!(action, ToolbarAction::UuidGen1 | ToolbarAction::UuidGen5) {
                    let (extra, _) = gather_entropy();
                    state.rng.mix_entropy(extra);
                }
                let paste = if action == ToolbarAction::Paste {
                    paste_from_clipboard(client)
                } else {
                    None
                };
                let rtc = if action == ToolbarAction::TimeNow {
                    read_rtc_epoch()
                } else {
                    None
                };
                if let Some(copy_text) = state.perform_action(action, paste.as_deref(), rtc) {
                    copy_to_clipboard(client, &copy_text);
                }
                let (nid, lbl, _, _) = semantic::toolbar_action_meta(action);
                if action == ToolbarAction::Paste && state.tool == Tool::Jwt {
                    state
                        .sem_log
                        .log_secret(ts, LogActor::Human, nid, "paste", "Encoded JWT Token");
                } else {
                    let detail = if semantic::looks_like_jwt_or_secret(&state.status_msg) {
                        "[REDACTED]"
                    } else {
                        state.status_msg.as_str()
                    };
                    state.sem_log.log_human(ts, nid, "toolbar", lbl, detail);
                }
            }
            HitTarget::PrimaryBox => {
                state.focus = FocusField::PrimaryInput;
                place_cursor_from_click(state, x, y, target);
                state.sem_log.log_human(
                    ts,
                    ID_PRIMARY_INPUT,
                    "focus",
                    state.tool.nav_title(),
                    "primary",
                );
            }
            HitTarget::SecondaryBox => {
                state.focus = FocusField::SecondaryInput;
                place_cursor_from_click(state, x, y, target);
                state.sem_log.log_human(
                    ts,
                    ID_SECONDARY_INPUT,
                    "focus",
                    state.tool.nav_title(),
                    "secondary",
                );
            }
            HitTarget::OutputPane => {}
            HitTarget::HashRow(idx) => {
                let rows = state.hashes.rows();
                if let Some(&(name, _, digest)) = rows.get(idx) {
                    let owned = String::from(digest);
                    copy_to_clipboard(client, &owned);
                    state.set_status(format!("Copied {name} digest to clipboard"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_HASH_ROW_BASE + idx as u32,
                        "hash.copy",
                        name,
                        "copied",
                    );
                }
            }
            HitTarget::UuidRow(idx) => {
                if idx < state.uuids.len() {
                    state.uuid_selected = idx;
                    if let Some(u) = state.formatted_uuid(idx) {
                        copy_to_clipboard(client, &u);
                        state.set_status(format!("Selected & copied UUID {u}"), false);
                        state.sem_log.log_human(
                            ts,
                            ID_UUID_ROW_BASE + idx as u32,
                            "uuid.select",
                            "UUID v4",
                            &format!("idx={idx}"),
                        );
                    }
                }
            }
            HitTarget::TimeCard(idx) => {
                if let Some((label, val)) = state.time_card_value(idx) {
                    copy_to_clipboard(client, &val);
                    state.set_status(format!("Copied {label}: {val}"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_TIME_CARD_BASE + idx as u32,
                        "time.copy",
                        label,
                        "copied",
                    );
                }
            }
            HitTarget::RegexMatchRow(row) => {
                let mi = state.regex_out_scroll + row;
                if let Some(m) = state.regex_matches.get(mi) {
                    let txt = m.text.clone();
                    copy_to_clipboard(client, &txt);
                    state.set_status(format!("Copied match #{}: {txt}", mi + 1), false);
                    state.sem_log.log_human(
                        ts,
                        ID_REGEX_ROW_BASE + row as u32,
                        "regex.copy",
                        "Regex Matches",
                        &format!("match={}", mi + 1),
                    );
                }
            }
        }
    }

    fn handle_key(client: &mut GuiClient, state: &mut DevKitState, vk: u16, mods: u32) -> bool {
        let ts = now_ms();
        state.set_clock_ms(ts);
        // Alt+1..Alt+8 switch tools directly
        if mods & MOD_ALT != 0 {
            if (0x31..=0x38).contains(&vk) {
                if let Some(t) = Tool::from_index((vk - 0x31) as usize) {
                    state.switch_tool(t);
                    state.sem_log.log_human(
                        ts,
                        ID_NAV_BASE + t.index() as u32,
                        "shortcut.tool",
                        t.nav_title(),
                        "alt_num",
                    );
                    return true;
                }
            }
            return false;
        }

        // Ctrl shortcuts
        if mods & MOD_CTRL != 0 {
            match vk {
                0x43 => {
                    // Ctrl+C: Copy primary output
                    if let Some(txt) = state.primary_copy_text() {
                        copy_to_clipboard(client, &txt);
                        state.set_status(format!("Copied {} byte(s) to clipboard", txt.len()), false);
                        state.sem_log.log_human(
                            ts,
                            ID_OUTPUT_PRIMARY,
                            "shortcut.copy",
                            state.tool.nav_title(),
                            &format!("{}B", txt.len()),
                        );
                        return true;
                    }
                    return false;
                }
                0x46 => {
                    // Ctrl+F: Focus search / regex pattern / checksum verify / primary input
                    let ok = state.focus_search_or_primary();
                    if ok {
                        state.sem_log.log_human(
                            ts,
                            ID_PRIMARY_INPUT,
                            "shortcut.focus",
                            state.tool.nav_title(),
                            "ctrl_f",
                        );
                    }
                    return ok;
                }
                0x56 => {
                    // Ctrl+V: Paste into active (or primary) input box
                    let paste = paste_from_clipboard(client);
                    if let Some(txt) = paste {
                        let is_jwt =
                            state.tool == Tool::Jwt || semantic::looks_like_jwt_or_secret(&txt);
                        if let Some(tb) = state.primary_or_active_textbox_mut() {
                            tb.insert_str(&txt);
                            tb.ensure_cursor_visible(6);
                            state.recompute_active();
                            state.dirty_persist = true;
                            state.set_status(format!("Pasted {} byte(s)", txt.len()), false);
                            if is_jwt {
                                state.sem_log.log_secret(
                                    ts,
                                    LogActor::Human,
                                    ID_PRIMARY_INPUT,
                                    "shortcut.paste",
                                    "Encoded JWT Token",
                                );
                            } else {
                                state.sem_log.log_human(
                                    ts,
                                    ID_PRIMARY_INPUT,
                                    "shortcut.paste",
                                    state.tool.nav_title(),
                                    &format!("{}B", txt.len()),
                                );
                            }
                            return true;
                        }
                    } else {
                        state.set_status("Clipboard is empty", true);
                        return true;
                    }
                    return false;
                }
                0x53 => {
                    // Ctrl+S: Persist workspace to /home/.appdata/devkit/state.txt
                    if save_state_to_disk(state, LogActor::Human) {
                        state.set_status(format!("Saved workspace to {STATE_FILE}"), false);
                    } else {
                        state.set_status("Could not save workspace file", true);
                    }
                    return true;
                }
                0x4C | 0x4B => {
                    // Ctrl+L / Ctrl+K: Clear active (or primary) input
                    if let Some(tb) = state.primary_or_active_textbox_mut() {
                        tb.clear();
                        state.recompute_active();
                        state.dirty_persist = true;
                        state.set_status("Cleared input", false);
                        state.sem_log.log_human(
                            ts,
                            ID_PRIMARY_INPUT,
                            "shortcut.clear",
                            state.tool.nav_title(),
                            "clear",
                        );
                        return true;
                    }
                    return false;
                }
                0x52 => {
                    // Ctrl+R: Tool refresh / generate
                    match state.tool {
                        Tool::Uuid => {
                            let (extra, _) = gather_entropy();
                            state.rng.mix_entropy(extra);
                            state.generate_uuids(5);
                            state.sem_log.log_human(
                                ts,
                                ID_PRIMARY_INPUT,
                                "shortcut.refresh",
                                "UUID v4",
                                "gen 5",
                            );
                            return true;
                        }
                        Tool::Time => {
                            let rtc = read_rtc_epoch();
                            let _ = state.perform_action(ToolbarAction::TimeNow, None, rtc);
                            state.sem_log.log_human(
                                ts,
                                ID_PRIMARY_INPUT,
                                "shortcut.refresh",
                                "Timestamp",
                                "rtc_now",
                            );
                            return true;
                        }
                        _ => {
                            state.recompute_active();
                            state.set_status("Refreshed output", false);
                            state.sem_log.log_human(
                                ts,
                                ID_PRIMARY_INPUT,
                                "shortcut.refresh",
                                state.tool.nav_title(),
                                "refresh",
                            );
                            return true;
                        }
                    }
                }
                _ => return false,
            }
        }

        // Navigation / special keys
        match vk {
            VK_TAB => {
                state.cycle_focus();
                return true;
            }
            VK_ESCAPE => {
                if state.tool == Tool::Hash
                    && state.focus == FocusField::SecondaryInput
                    && !state.hash_verify.text.is_empty()
                {
                    state.hash_verify.clear();
                    state.set_status("Cleared checksum verify input", false);
                    return true;
                }
                if state.focus != FocusField::None {
                    state.focus = FocusField::None;
                    state.set_status("Focus cleared (Tab to refocus)", false);
                    return true;
                }
                return false;
            }
            VK_PRIOR => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.scroll(-4, 6);
                    return true;
                }
                return false;
            }
            VK_NEXT => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.scroll(4, 6);
                    return true;
                }
                return false;
            }
            VK_BACK => {
                if let Some(tb) = state.active_textbox_mut() {
                    if tb.backspace() {
                        tb.ensure_cursor_visible(6);
                        state.recompute_active();
                        state.dirty_persist = true;
                        return true;
                    }
                }
                return false;
            }
            VK_DELETE => {
                if let Some(tb) = state.active_textbox_mut() {
                    if tb.delete() {
                        tb.ensure_cursor_visible(6);
                        state.recompute_active();
                        state.dirty_persist = true;
                        return true;
                    }
                }
                return false;
            }
            VK_LEFT => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_left();
                    tb.ensure_cursor_visible(6);
                    return true;
                }
                return false;
            }
            VK_RIGHT => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_right();
                    tb.ensure_cursor_visible(6);
                    return true;
                }
                return false;
            }
            VK_UP => {
                if state.tool == Tool::Uuid {
                    if state.uuid_selected > 0 {
                        state.uuid_selected -= 1;
                        state.set_status(format!("Selected UUID #{:02}", state.uuid_selected + 1), false);
                        return true;
                    }
                    return false;
                }
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_vertical(-1);
                    tb.ensure_cursor_visible(6);
                    return true;
                }
                return false;
            }
            VK_DOWN => {
                if state.tool == Tool::Uuid {
                    if state.uuid_selected + 1 < state.uuids.len().min(10) {
                        state.uuid_selected += 1;
                        state.set_status(format!("Selected UUID #{:02}", state.uuid_selected + 1), false);
                        return true;
                    }
                    return false;
                }
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_vertical(1);
                    tb.ensure_cursor_visible(6);
                    return true;
                }
                return false;
            }
            VK_HOME => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_home();
                    return true;
                }
                return false;
            }
            VK_END => {
                if let Some(tb) = state.active_textbox_mut() {
                    tb.move_end();
                    return true;
                }
                return false;
            }
            VK_RETURN => {
                if state.tool == Tool::Uuid {
                    let (extra, _) = gather_entropy();
                    state.rng.mix_entropy(extra);
                    state.add_one_uuid();
                    return true;
                }
                if let Some(tb) = state.active_textbox_mut() {
                    if tb.multiline {
                        if tb.insert_char('\n') {
                            tb.ensure_cursor_visible(6);
                            state.recompute_active();
                            state.dirty_persist = true;
                            return true;
                        }
                    } else {
                        state.recompute_active();
                        return true;
                    }
                }
                return false;
            }
            _ => {}
        }

        // Printable ASCII typing
        let Some(byte) = vk_to_ascii(vk, mods) else {
            return false;
        };
        if !(0x20..=0x7E).contains(&byte) {
            return false;
        }
        if state.tool == Tool::Uuid && byte == b' ' {
            let (extra, _) = gather_entropy();
            state.rng.mix_entropy(extra);
            state.add_one_uuid();
            return true;
        }
        if let Some(tb) = state.active_textbox_mut() {
            if tb.insert_char(byte as char) {
                tb.ensure_cursor_visible(6);
                state.recompute_active();
                state.dirty_persist = true;
                if state.tool == Tool::Jwt {
                    state.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        ID_PRIMARY_INPUT,
                        "edit.type",
                        "Encoded JWT Token",
                    );
                } else {
                    let nid = if state.focus == FocusField::SecondaryInput {
                        ID_SECONDARY_INPUT
                    } else {
                        ID_PRIMARY_INPUT
                    };
                    state.sem_log.log_human(
                        ts,
                        nid,
                        "edit.type",
                        state.tool.nav_title(),
                        "char",
                    );
                }
                return true;
            }
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &DevKitState,
        ptr: PointerUi,
    ) {
        let mut surf = client.surface_mut(win);
        ui::render(&mut surf, font, win.active, state, ptr);
        drop(surf);
        let _ = client.commit_full(win);
    }

    pub fn main(_args: &[u8]) -> i32 {
        let start_ns = syscall::clock_ns();
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };

        let self_ok = startup_self_check();
        let (seed, entropy_src) = gather_entropy();
        let rtc_now = read_rtc_epoch();
        let mut state = DevKitState::new(seed, entropy_src, rtc_now);
        let init_ts = now_ms();
        state.set_clock_ms(init_ts);

        if let Some(saved) = load_saved_state() {
            if state.deserialize_state(&saved) {
                state.set_status("Restored saved DevKit workspace", false);
                state.sem_log.log_file(
                    init_ts,
                    LogActor::App,
                    "state.load",
                    STATE_FILE,
                    &format!("{}B", saved.len()),
                );
            } else {
                state.sem_log.log_error(
                    init_ts,
                    0,
                    "state.load",
                    STATE_FILE,
                    "corrupt state file",
                );
            }
        } else if self_ok {
            state.set_status("Ready — DevKit Toolbox v0.2.1 (Self-check OK, Alt+1..8 tools)", false);
        }

        state.sem_log.record(
            init_ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "devkit",
            &format!("tool={} self_check={}", state.tool.nav_title(), self_ok),
        );

        // Allow desktop shell / terminal launch transition and initial theme events to settle
        // cleanly before presenting the window.
        let present_at = start_ns.saturating_add(1_800_000_000);
        for _ in 0..40 {
            for ev in client.drain_events() {
                if matches!(ev, UiEvent::Disconnected) {
                    return 0;
                }
            }
            client.maybe_send_idle_ack(false);
            if client.is_disconnected() {
                return 0;
            }
            let now = syscall::clock_ns();
            if now >= present_at {
                break;
            }
            let rem = (present_at - now).min(150_000_000);
            if client.wait_next(&[], rem).is_err() {
                return 0;
            }
        }

        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "DevKit Toolbox")
        else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut ptr = PointerUi::default();
        let mut drag: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &state, ptr);
        semantic::build_semantic_tree(&state).commit_if_changed(&mut client, &win, &mut semantic_hash);
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        if state.dirty_persist {
                            let _ = save_state_to_disk(&mut state, LogActor::App);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if state.dirty_persist {
                            let _ = save_state_to_disk(&mut state, LogActor::Human);
                        }
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        state.set_clock_ms(ts);
                        let arg_len = (act.arg_len as usize).min(act.arg.len());
                        let arg_str = core::str::from_utf8(&act.arg[..arg_len]).unwrap_or("");
                        let paste_clip = if semantic::needs_clipboard(act.node_id, arg_str) {
                            paste_from_clipboard(&mut client)
                        } else {
                            None
                        };
                        let rtc_epoch = if semantic::needs_rtc(act.node_id, arg_str) {
                            read_rtc_epoch()
                        } else {
                            None
                        };
                        let extra_entropy =
                            if semantic::needs_entropy(state.tool, act.node_id, arg_str) {
                                Some(gather_entropy().0)
                            } else {
                                None
                            };
                        let env = SemanticEnv {
                            clipboard_text: paste_clip.as_deref(),
                            rtc_epoch,
                            extra_entropy,
                        };
                        let pre_tree = semantic::build_semantic_tree_for_dispatch(
                            &state,
                            act.node_id,
                            arg_str,
                        );
                        let act_id = act.act_id;
                        let mut effects = SemanticEffects::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("devkit"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut state,
                                    nid,
                                    action,
                                    &env,
                                    &mut effects,
                                )
                            },
                        );
                        let inner = core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut state.sem_log, &inner, act_id);
                        if let Some(copy_txt) = effects.copy_text {
                            copy_to_clipboard(&mut client, &copy_txt);
                        }
                        if effects.save_state || (mutated && state.dirty_persist) {
                            let _ = save_state_to_disk(&mut state, LogActor::Agent);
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
                            drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        // Alt+F4: save state and close window cleanly
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if state.dirty_persist {
                                let _ = save_state_to_disk(&mut state, LogActor::Human);
                            }
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut client, &mut state, k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if state.dirty_persist {
                                    let _ = save_state_to_disk(&mut state, LogActor::Human);
                                }
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            ptr.hover = state.hit_test(p.x, p.y);
                            ptr.pressed = ptr.hover;
                            if ptr.pressed.is_none() && win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = state.hit_test(p.x, p.y);
                                redraw |= ptr.hover != hover;
                                ptr.hover = hover;
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ptr.pressed.take() {
                                ptr.hover = state.hit_test(p.x, p.y);
                                if ptr.hover == Some(target) {
                                    handle_click(&mut client, &mut state, target, p.x, p.y);
                                }
                                redraw = true;
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let delta = if p.wheel > 0 { -2 } else if p.wheel < 0 { 2 } else { 0 };
                            if delta != 0 && state.scroll_at(p.x, p.y, delta) {
                                let ts = now_ms();
                                state.set_clock_ms(ts);
                                state.sem_log.log_human(
                                    ts,
                                    ID_OUTPUT_PRIMARY,
                                    "wheel.scroll",
                                    state.tool.nav_title(),
                                    &format!("dy={delta}"),
                                );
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
                if state.dirty_persist {
                    let _ = save_state_to_disk(&mut state, LogActor::App);
                }
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::DevKitState::new([0x42; 32], "TestRNG", Some(engine::DEFAULT_REF_EPOCH));
        println!("{}", semantic::schema_json(&st));
    }
}
