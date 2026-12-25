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
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        CalcTab, HitTarget, SciCalcState, BIT_OPS, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{self, SemanticEffects};
    use crate::ui::{self, PointerUi};

    const APP_DIR_PARENT: &str = "/home/.appdata";
    const APP_DIR: &str = "/home/.appdata/scicalc";
    const STATE_FILE: &str = "/home/.appdata/scicalc/state.txt";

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

    fn save_state_to_disk(state: &mut SciCalcState) -> bool {
        let _ = syscall::mkdir(APP_DIR_PARENT.as_bytes());
        let _ = syscall::mkdir(APP_DIR.as_bytes());
        let payload = state.serialize_state();
        let Ok(fd) = syscall::open(
            STATE_FILE.as_bytes(),
            abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC,
        ) else {
            return false;
        };
        let ok = userlib::io::write_all(fd, payload.as_bytes()).is_ok();
        let _ = syscall::close(fd);
        if ok {
            state.dirty_persist = false;
        }
        ok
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
        match target {
            HitTarget::Tab(tab) => {
                state.switch_tab(tab);
            }
            HitTarget::DegCheckbox => {
                state.toggle_angle_mode();
            }
            HitTarget::CopyResult => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied {txt} to clipboard"), false);
            }
            HitTarget::ClearHistory => {
                state.clear_history();
            }
            HitTarget::ExprInput => {
                state.input_focused = true;
                state.place_cursor_from_x(x);
            }
            HitTarget::PreviewBadge => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied preview result: {txt}"), false);
            }
            HitTarget::EvalButton => {
                let _ = state.evaluate_current();
            }
            HitTarget::SciKey(idx) => {
                state.press_sci_key(idx);
            }
            HitTarget::HistoryRow(hi) => {
                let _ = state.recall_history(hi);
            }
            HitTarget::HistScrollUp => {
                let _ = state.scroll_history(-2);
            }
            HitTarget::HistScrollDown => {
                let _ = state.scroll_history(2);
            }
            HitTarget::ProgBaseRow(kind) => {
                let txt = state.copy_base(kind);
                copy_to_clipboard(client, &txt);
            }
            HitTarget::BitWidthBtn(w) => {
                state.set_bit_width(w);
            }
            HitTarget::SignedCheckbox => {
                state.toggle_prog_signed();
            }
            HitTarget::BitOpBtn(idx) => {
                if let Some(&(lbl, _, ins)) = BIT_OPS.get(idx) {
                    state.insert_str(ins);
                    state.input_focused = true;
                    state.set_status(format!("Inserted bitwise '{lbl}'"), false);
                }
            }
            HitTarget::BitQuick(qa) => {
                state.apply_bit_quick(qa);
            }
            HitTarget::BitCell(bit) => {
                let _ = state.toggle_bit(bit);
            }
            HitTarget::HexKey(idx) => {
                state.press_hex_key(idx);
            }
            HitTarget::UnitCategoryBtn(cat) => {
                state.set_unit_category(cat);
            }
            HitTarget::UnitSwap => {
                state.swap_units();
            }
            HitTarget::UnitCopy => {
                let txt = state.result_copy_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied conversion: {txt}"), false);
            }
            HitTarget::UnitFromRow(i) => {
                if i < state.unit_cat.units().len() {
                    state.unit_from = i;
                    state.set_status(format!("Converted: {}", state.unit_summary_text()), false);
                }
            }
            HitTarget::UnitToRow(i) => {
                if i < state.unit_cat.units().len() {
                    state.unit_to = i;
                    state.set_status(format!("Converted: {}", state.unit_summary_text()), false);
                }
            }
            HitTarget::VarResetBtn => {
                state.reset_user_vars();
            }
            HitTarget::VarRow(vi) => {
                let _ = state.insert_var_by_index(vi);
            }
            HitTarget::VarDelete(vi) => {
                let _ = state.delete_var_by_index(vi);
            }
            HitTarget::ConstRow(i) => {
                let _ = state.insert_const_by_index(i);
            }
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut SciCalcState,
        vk: u16,
        mods: u32,
    ) -> bool {
        // Alt+1..Alt+4 switch mode tabs
        if mods & MOD_ALT != 0 {
            if (0x31..=0x34).contains(&vk) {
                if let Some(tab) = CalcTab::from_index((vk - 0x31) as usize) {
                    state.switch_tab(tab);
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
                    return true;
                }
                0x56 => {
                    if let Some(clip) = paste_from_clipboard(client) {
                        state.input_focused = true;
                        state.insert_str(&clip);
                        state.set_status("Pasted expression from clipboard", false);
                    } else {
                        state.set_status("Clipboard is empty", true);
                    }
                    return true;
                }
                0x4C | 0x4B => {
                    state.clear_expr();
                    state.input_focused = true;
                    return true;
                }
                0x44 => {
                    state.toggle_angle_mode();
                    return true;
                }
                0x53 => {
                    if save_state_to_disk(state) {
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
                let _ = state.evaluate_current();
                return true;
            }
            VK_ESCAPE => {
                state.clear_expr();
                state.input_focused = true;
                return true;
            }
            VK_BACK => {
                state.input_focused = true;
                return state.backspace();
            }
            VK_DELETE => {
                state.input_focused = true;
                return state.delete();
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
                return state.navigate_history(-1);
            }
            VK_DOWN => {
                state.input_focused = true;
                return state.navigate_history(1);
            }
            VK_TAB => {
                let next_idx = (state.tab.index() + 1) % CalcTab::ALL.len();
                if let Some(tab) = CalcTab::from_index(next_idx) {
                    state.switch_tab(tab);
                    return true;
                }
                return false;
            }
            _ => {}
        }

        // Numpad keys
        if let Some(ch) = numpad_vk_to_char(vk) {
            state.input_focused = true;
            return state.insert_char(ch);
        }

        // Standard printable ASCII typing
        let Some(byte) = vk_to_ascii(vk, mods) else {
            return false;
        };
        if !(0x20..=0x7E).contains(&byte) {
            return false;
        }
        state.input_focused = true;
        state.insert_char(byte as char)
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
        if let Some(saved) = load_saved_state() {
            if state.deserialize_state(&saved) {
                state.set_status("Restored saved SciCalc workspace", false);
            }
        }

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
                            let _ = save_state_to_disk(&mut state);
                        }
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        if state.dirty_persist {
                            let _ = save_state_to_disk(&mut state);
                        }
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
                        if let Some(copy_txt) = effects.copy_text {
                            copy_to_clipboard(&mut client, &copy_txt);
                        }
                        if mutated {
                            if state.dirty_persist {
                                let _ = save_state_to_disk(&mut state);
                            }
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
                                let _ = save_state_to_disk(&mut state);
                            }
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut client, &mut state, k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                if state.dirty_persist {
                                    let _ = save_state_to_disk(&mut state);
                                }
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
                            if delta != 0 {
                                redraw |= state.scroll_at(p.x, p.y, delta);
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
                let _ = save_state_to_disk(&mut state);
            }
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                if state.dirty_persist {
                    let _ = save_state_to_disk(&mut state);
                }
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
