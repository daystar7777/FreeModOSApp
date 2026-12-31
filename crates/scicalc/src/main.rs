//! SciCalc Scientific Calculator — 100% original MIT-licensed native FreeModOS `uitk` Rust app.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod expr;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String, vec::Vec};
    use app_semantic::{LogActor, LogKind, LogLevel};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        CalcTab, HitTarget, SciCalcState, BIT_OPS, HEX_KEYS, SCI_KEYS, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        self, SemanticEffects, ID_BITACT_BASE, ID_BITOP_BASE, ID_BIT_SUMMARY, ID_BTN_CLEAR_HISTORY,
        ID_BTN_COPY_RESULT, ID_BTN_EVAL, ID_CHK_DEG, ID_CHK_SIGNED, ID_CONST_ROW_BASE,
        ID_EXPR_INPUT, ID_HEX_KEY_BASE, ID_HIST_LIST, ID_HIST_ROW_BASE, ID_HIST_SCROLL_DOWN,
        ID_HIST_SCROLL_UP, ID_LIVE_RESULT, ID_PROG_BASE_ROW, ID_SCI_KEY_BASE, ID_TAB_BASE,
        ID_UNIT_CAT_BASE, ID_UNIT_COPY, ID_UNIT_FROM_BASE, ID_UNIT_SWAP, ID_UNIT_TO_BASE,
        ID_VAR_LIST, ID_VAR_RESET, ID_VAR_ROW_BASE, ID_WIDTH_BASE, NID_APP_CTL,
    };
    use crate::ui::{self, PointerUi};

    const APP_DIR_PARENT: &str = "/home/.appdata";
    const APP_DIR: &str = "/home/.appdata/scicalc";
    const STATE_FILE: &str = "/home/.appdata/scicalc/state.txt";

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn load_saved_state() -> Option<String> {
        let fd = syscall::open(STATE_FILE.as_bytes(), abi::O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 2048];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len() + n > 32_768 {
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

    fn save_state_to_disk(state: &mut SciCalcState, actor: LogActor) -> bool {
        let ts = now_ms();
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
            state.sem_log.log_file(
                ts,
                actor,
                "state.save",
                STATE_FILE,
                &format!("{}B {} hist", payload.len(), state.history.len()),
            );
        } else {
            state
                .sem_log
                .log_error(ts, 0, "state.save", STATE_FILE, "write failed");
        }
        ok
    }

    fn log_exit(client: &mut GuiClient, wid: u32, state: &mut SciCalcState, reason: &str) {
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
            "scicalc",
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

    fn numpad_vk_to_char(vk: u16) -> Option<char> {
        match vk {
            0x60..=0x69 => Some((b'0' + (vk - 0x60) as u8) as char),
            0x6A => Some('*'),
            0x6B => Some('+'),
            0x6D => Some('-'),
            0x6E => Some('.'),
            0x6F => Some('/'),
            _ => None,
        }
    }

    fn handle_click(
        client: &mut GuiClient,
        state: &mut SciCalcState,
        target: HitTarget,
        x: i32,
    ) {
        let ts = now_ms();
        match target {
            HitTarget::Tab(tab) => {
                state.switch_tab(tab);
                state.sem_log.log_human(
                    ts,
                    ID_TAB_BASE + tab.index() as u32,
                    "tab",
                    tab.label(),
                    "select",
                );
            }
            HitTarget::DegCheckbox => {
                state.toggle_angle_mode();
                state.sem_log.log_human(
                    ts,
                    ID_CHK_DEG,
                    "angle",
                    "DEG Mode",
                    state.angle_mode.label(),
                );
            }
            HitTarget::CopyResult => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied {txt} to clipboard"), false);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_COPY_RESULT, "copy", "Result", &txt);
            }
            HitTarget::ClearHistory => {
                state.clear_history();
                state.sem_log.log_human(
                    ts,
                    ID_BTN_CLEAR_HISTORY,
                    "history.clear",
                    "History Tape",
                    "cleared",
                );
            }
            HitTarget::ExprInput => {
                state.input_focused = true;
                state.place_cursor_from_x(x);
                state.sem_log.log_human(
                    ts,
                    ID_EXPR_INPUT,
                    "focus",
                    "Expression Input",
                    &format!("cursor={}", state.cursor),
                );
            }
            HitTarget::PreviewBadge => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied preview result: {txt}"), false);
                state
                    .sem_log
                    .log_human(ts, ID_LIVE_RESULT, "copy", "Live Result", &txt);
            }
            HitTarget::EvalButton => {
                if state.evaluate_current() {
                    let detail = state.status.clone();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_EVAL, "eval", "Evaluate", &detail);
                } else {
                    let err = state.status.clone();
                    state
                        .sem_log
                        .log_error(ts, ID_BTN_EVAL, "eval.error", "Expression", &err);
                }
            }
            HitTarget::SciKey(idx) => {
                state.press_sci_key(idx);
                if let Some(key) = SCI_KEYS.get(idx) {
                    let detail = state.status.clone();
                    if state.status_is_err {
                        state.sem_log.log_error(
                            ts,
                            ID_SCI_KEY_BASE + idx as u32,
                            "keypad.error",
                            key.sem_label,
                            &detail,
                        );
                    } else {
                        state.sem_log.log_human(
                            ts,
                            ID_SCI_KEY_BASE + idx as u32,
                            "keypad",
                            key.sem_label,
                            &detail,
                        );
                    }
                }
            }
            HitTarget::HistoryRow(hi) => {
                if state.recall_history(hi) {
                    let detail = state.expr.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_HIST_ROW_BASE + (hi.saturating_sub(state.hist_scroll)) as u32,
                        "history.recall",
                        "History Tape",
                        &detail,
                    );
                }
            }
            HitTarget::HistScrollUp => {
                let _ = state.scroll_history(-2);
                state.sem_log.log_human(
                    ts,
                    ID_HIST_SCROLL_UP,
                    "scroll",
                    "History Tape",
                    &format!("up offset={}", state.hist_scroll),
                );
            }
            HitTarget::HistScrollDown => {
                let _ = state.scroll_history(2);
                state.sem_log.log_human(
                    ts,
                    ID_HIST_SCROLL_DOWN,
                    "scroll",
                    "History Tape",
                    &format!("down offset={}", state.hist_scroll),
                );
            }
            HitTarget::ProgBaseRow(kind) => {
                let txt = state.copy_base(kind);
                copy_to_clipboard(client, &txt);
                state.sem_log.log_human(
                    ts,
                    ID_PROG_BASE_ROW + kind as u32,
                    "copy.base",
                    kind.label(),
                    &txt,
                );
            }
            HitTarget::BitWidthBtn(w) => {
                state.set_bit_width(w);
                state.sem_log.log_human(
                    ts,
                    ID_WIDTH_BASE,
                    "prog.width",
                    "Bit Width",
                    w.label(),
                );
            }
            HitTarget::SignedCheckbox => {
                state.toggle_prog_signed();
                state.sem_log.log_human(
                    ts,
                    ID_CHK_SIGNED,
                    "prog.signed",
                    "Signed Display",
                    if state.prog_signed { "signed" } else { "unsigned" },
                );
            }
            HitTarget::BitOpBtn(idx) => {
                if let Some(&(lbl, sem_lbl, ins)) = BIT_OPS.get(idx) {
                    state.insert_str(ins);
                    state.input_focused = true;
                    state.set_status(format!("Inserted bitwise '{lbl}'"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_BITOP_BASE + idx as u32,
                        "prog.bitop",
                        sem_lbl,
                        lbl,
                    );
                }
            }
            HitTarget::BitQuick(qa) => {
                state.apply_bit_quick(qa);
                let detail = state.expr.clone();
                state.sem_log.log_human(
                    ts,
                    ID_BITACT_BASE + qa as u32,
                    "prog.op",
                    qa.sem_label(),
                    &detail,
                );
            }
            HitTarget::BitCell(bit) => {
                if state.toggle_bit(bit) {
                    let detail = format!("bit={} -> {}", bit, state.expr);
                    state
                        .sem_log
                        .log_human(ts, ID_BIT_SUMMARY, "prog.bit", "Bit Inspector", &detail);
                }
            }
            HitTarget::HexKey(idx) => {
                state.press_hex_key(idx);
                if let Some(&(lbl, _)) = HEX_KEYS.get(idx) {
                    state.sem_log.log_human(
                        ts,
                        ID_HEX_KEY_BASE + idx as u32,
                        "hexkey",
                        lbl,
                        &state.expr.clone(),
                    );
                }
            }
            HitTarget::UnitCategoryBtn(cat) => {
                state.set_unit_category(cat);
                state.sem_log.log_human(
                    ts,
                    ID_UNIT_CAT_BASE + cat.index() as u32,
                    "unit.cat",
                    cat.label(),
                    "select",
                );
            }
            HitTarget::UnitSwap => {
                state.swap_units();
                let summary = state.unit_summary_text();
                state
                    .sem_log
                    .log_human(ts, ID_UNIT_SWAP, "unit.swap", "Swap Units", &summary);
            }
            HitTarget::UnitCopy => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied conversion: {txt}"), false);
                state
                    .sem_log
                    .log_human(ts, ID_UNIT_COPY, "unit.copy", "Copy Conversion", &txt);
            }
            HitTarget::UnitFromRow(i) => {
                if i < state.unit_cat.units().len() {
                    state.unit_from = i;
                    let summary = state.unit_summary_text();
                    state.set_status(format!("Converted: {summary}"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_UNIT_FROM_BASE + i as u32,
                        "unit.from",
                        state.unit_cat.units()[i].symbol,
                        &summary,
                    );
                }
            }
            HitTarget::UnitToRow(i) => {
                if i < state.unit_cat.units().len() {
                    state.unit_to = i;
                    let summary = state.unit_summary_text();
                    state.set_status(format!("Converted: {summary}"), false);
                    state.sem_log.log_human(
                        ts,
                        ID_UNIT_TO_BASE + i as u32,
                        "unit.to",
                        state.unit_cat.units()[i].symbol,
                        &summary,
                    );
                }
            }
            HitTarget::VarResetBtn => {
                state.reset_user_vars();
                state.sem_log.log_human(
                    ts,
                    ID_VAR_RESET,
                    "var.reset",
                    "Reset Variables",
                    "cleared",
                );
            }
            HitTarget::VarRow(vi) => {
                if state.insert_var_by_index(vi) {
                    let detail = state.status.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_VAR_ROW_BASE + (vi.saturating_sub(state.var_scroll)) as u32,
                        "var.insert",
                        "Variables List",
                        &detail,
                    );
                }
            }
            HitTarget::VarDelete(vi) => {
                if state.delete_var_by_index(vi) {
                    let detail = state.status.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_VAR_LIST,
                        "var.delete",
                        "Variables List",
                        &detail,
                    );
                }
            }
            HitTarget::ConstRow(i) => {
                if state.insert_const_by_index(i) {
                    let detail = state.status.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_CONST_ROW_BASE + i as u32,
                        "const.insert",
                        "Constants",
                        &detail,
                    );
                }
            }
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut SciCalcState,
        vk: u16,
        mods: u32,
    ) -> bool {
        let ts = now_ms();
        // Alt+1..Alt+4 switch mode tabs
        if mods & MOD_ALT != 0 {
            if (0x31..=0x34).contains(&vk) {
                if let Some(tab) = CalcTab::from_index((vk - 0x31) as usize) {
                    state.switch_tab(tab);
                    state.sem_log.log_human(
                        ts,
                        ID_TAB_BASE + tab.index() as u32,
                        "key.tab",
                        tab.label(),
                        "alt+num",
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
                    let txt = state.result_copy_text();
                    copy_to_clipboard(client, &txt);
                    state.set_status(format!("Copied {txt} to clipboard"), false);
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_COPY_RESULT, "key.copy", "Result", &txt);
                    return true;
                }
                0x56 => {
                    if let Some(clip) = paste_from_clipboard(client) {
                        state.input_focused = true;
                        state.insert_str(&clip);
                        state.set_status("Pasted expression from clipboard", false);
                        state.sem_log.log_human(
                            ts,
                            ID_EXPR_INPUT,
                            "key.paste",
                            "Expression Input",
                            &format!("{} chars", clip.len()),
                        );
                    } else {
                        state.set_status("Clipboard is empty", true);
                    }
                    return true;
                }
                0x4C | 0x4B => {
                    state.clear_expr();
                    state.input_focused = true;
                    state.sem_log.log_human(
                        ts,
                        ID_EXPR_INPUT,
                        "key.clear",
                        "Expression Input",
                        "ctrl+l",
                    );
                    return true;
                }
                0x44 => {
                    state.toggle_angle_mode();
                    state.sem_log.log_human(
                        ts,
                        ID_CHK_DEG,
                        "key.angle",
                        "DEG Mode",
                        state.angle_mode.label(),
                    );
                    return true;
                }
                0x53 => {
                    if save_state_to_disk(state, LogActor::Human) {
                        state.set_status(format!("Saved state to {STATE_FILE}"), false);
                    } else {
                        state.set_status("Could not save state file", true);
                    }
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_RETURN => {
                state.input_focused = true;
                if state.evaluate_current() {
                    let detail = state.status.clone();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_EVAL, "key.eval", "Expression", &detail);
                } else {
                    let err = state.status.clone();
                    state
                        .sem_log
                        .log_error(ts, ID_BTN_EVAL, "eval.error", "Expression", &err);
                }
                return true;
            }
            VK_ESCAPE => {
                state.clear_expr();
                state.input_focused = true;
                state.sem_log.log_human(
                    ts,
                    ID_EXPR_INPUT,
                    "key.clear",
                    "Expression Input",
                    "escape",
                );
                return true;
            }
            VK_BACK => {
                state.input_focused = true;
                let ok = state.backspace();
                if ok {
                    state.sem_log.log_human(
                        ts,
                        ID_EXPR_INPUT,
                        "key.edit",
                        "Expression Input",
                        "backspace",
                    );
                }
                return ok;
            }
            VK_DELETE => {
                state.input_focused = true;
                let ok = state.delete();
                if ok {
                    state.sem_log.log_human(
                        ts,
                        ID_EXPR_INPUT,
                        "key.edit",
                        "Expression Input",
                        "delete",
                    );
                }
                return ok;
            }
            VK_LEFT => {
                state.input_focused = true;
                state.move_left();
                return true;
            }
            VK_RIGHT => {
                state.input_focused = true;
                state.move_right();
                return true;
            }
            VK_HOME => {
                state.input_focused = true;
                state.move_home();
                return true;
            }
            VK_END => {
                state.input_focused = true;
                state.move_end();
                return true;
            }
            VK_UP => {
                state.input_focused = true;
                let ok = state.navigate_history(-1);
                if ok {
                    let detail = state.expr.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_HIST_LIST,
                        "key.history",
                        "History Tape",
                        &detail,
                    );
                }
                return ok;
            }
            VK_DOWN => {
                state.input_focused = true;
                let ok = state.navigate_history(1);
                if ok {
                    let detail = state.expr.clone();
                    state.sem_log.log_human(
                        ts,
                        ID_HIST_LIST,
                        "key.history",
                        "History Tape",
                        &detail,
                    );
                }
                return ok;
            }
            VK_TAB => {
                let next_idx = (state.tab.index() + 1) % CalcTab::ALL.len();
                if let Some(tab) = CalcTab::from_index(next_idx) {
                    state.switch_tab(tab);
                    state.sem_log.log_human(
                        ts,
                        ID_TAB_BASE + tab.index() as u32,
                        "key.tab",
                        tab.label(),
                        "tab",
                    );
                    return true;
                }
                return false;
            }
            _ => {}
        }

        // Numpad keys
        if let Some(ch) = numpad_vk_to_char(vk) {
            state.input_focused = true;
            let ok = state.insert_char(ch);
            if ok {
                state.sem_log.log_human(
                    ts,
                    ID_EXPR_INPUT,
                    "key.edit",
                    "Expression Input",
                    &state.expr.clone(),
                );
            }
            return ok;
        }

        // Standard printable ASCII typing
        let Some(byte) = vk_to_ascii(vk, mods) else {
            return false;
        };
        if !(0x20..=0x7E).contains(&byte) {
            return false;
        }
        state.input_focused = true;
        let ok = state.insert_char(byte as char);
        if ok {
            state.sem_log.log_human(
                ts,
                ID_EXPR_INPUT,
                "key.edit",
                "Expression Input",
                &state.expr.clone(),
            );
        }
        ok
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &SciCalcState,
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

        let mut state = SciCalcState::new();
        let start_ts = now_ms();
        if let Some(saved) = load_saved_state() {
            if state.deserialize_state(&saved) {
                state.set_status("Restored saved SciCalc workspace", false);
                state.sem_log.log_file(
                    start_ts,
                    LogActor::App,
                    "state.load",
                    STATE_FILE,
                    &format!("{} hist {} vars", state.history.len(), state.env.vars.len()),
                );
            } else {
                state.sem_log.log_error(
                    start_ts,
                    0,
                    "state.load",
                    STATE_FILE,
                    "corrupt state file",
                );
            }
        }
        state.sem_log.record(
            start_ts,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "scicalc",
            &format!(
                "tab={} angle={} hist={}",
                state.tab.label(),
                state.angle_mode.label(),
                state.history.len()
            ),
        );

        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "SciCalc Scientific Calculator",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut ptr = PointerUi::default();
        let mut drag: Option<(i32, i32)> = None;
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
                    UiEvent::Disconnected => {
                        if state.dirty_persist {
                            let _ = save_state_to_disk(&mut state, LogActor::App);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if state.dirty_persist {
                            let _ = save_state_to_disk(&mut state, LogActor::App);
                        }
                        log_exit(&mut client, win.wid, &mut state, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut effects = SemanticEffects::default();
                        let mut logger = core::mem::replace(
                            &mut state.sem_log,
                            app_semantic::SemanticLogger::new("scicalc"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        state.sem_log = logger;
                        if let Some(copy_txt) = effects.copy_text {
                            copy_to_clipboard(&mut client, &copy_txt);
                        }
                        if effects.save_state {
                            let _ = save_state_to_disk(&mut state, LogActor::Agent);
                        } else if mutated && state.dirty_persist {
                            let _ = save_state_to_disk(&mut state, LogActor::App);
                        }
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
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            if state.dirty_persist {
                                let _ = save_state_to_disk(&mut state, LogActor::App);
                            }
                            log_exit(&mut client, win.wid, &mut state, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut client, &mut state, k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if state.dirty_persist {
                                    let _ = save_state_to_disk(&mut state, LogActor::App);
                                }
                                log_exit(&mut client, win.wid, &mut state, "close_button");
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
                                    handle_click(&mut client, &mut state, target, p.x);
                                }
                                redraw = true;
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let delta = if p.wheel > 0 { -2 } else if p.wheel < 0 { 2 } else { 0 };
                            if delta != 0 && state.scroll_at(p.x, p.y, delta) {
                                let (nid, label, off) = if state.tab == CalcTab::Variables {
                                    (ID_VAR_LIST, "Variables List", state.var_scroll)
                                } else {
                                    (ID_HIST_LIST, "History Tape", state.hist_scroll)
                                };
                                state.sem_log.log_human(
                                    now_ms(),
                                    nid,
                                    "wheel.scroll",
                                    label,
                                    &format!("offset={off}"),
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
            if state.dirty_persist {
                let _ = save_state_to_disk(&mut state, LogActor::App);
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
        let state = engine::SciCalcState::new();
        println!("{}", semantic::schema_json(&state));
    }
}
