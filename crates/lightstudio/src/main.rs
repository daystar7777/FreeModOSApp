//! LightStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust non-destructive
//! photo library & RAW/image developer with Adobe XMP sidecar & PDF 1.4 Contact Sheet support.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod catalog;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod develop;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg(target_os = "none")]
mod ui;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod xmp;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;

    use app_semantic::{dispatch_semantic_act, is_alt_f4};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_LEFT, VK_RIGHT, WS_VISIBLE,
    };

    use crate::catalog::Flag;
    use crate::develop::{BasicSlider, Preset};
    use crate::engine::{
        hit_test, layout, AppState, Hit, InspectorTab, Layout, FILES_VISIBLE, WIN_H, WIN_W, WIN_X,
        WIN_Y,
    };
    use crate::semantic::{build_semantic_tree, handle_semantic_act};
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        SplitDivider,
        Slider(BasicSlider, i32, i32), // slider, bar_left, bar_w
    }

    fn scrub_slider(state: &mut AppState, slider: BasicSlider, bar_left: i32, bar_w: i32, px: i32) {
        let (lo, hi) = slider.range();
        let rel = (px - bar_left).clamp(0, bar_w.max(1));
        let val = lo as i32 + ((hi as i32 - lo as i32) * rel) / bar_w.max(1);
        state.set_basic_exact(slider, val as i16);
    }

    fn scrub_split(state: &mut AppState, l: &Layout, px: i32) {
        let img_rect = state.image_display_rect(l.viewport);
        if img_rect.width() > 0 {
            let pct = ((px - img_rect.left) * 100) / img_rect.width();
            state.set_split_pct(pct);
        }
    }

    fn handle_click(
        state: &mut AppState,
        hit: Hit,
        px: i32,
        l: &Layout,
        fs: &mut NativeFs,
    ) -> Option<DragMode> {
        match hit {
            Hit::OpenHome => {
                state.scan_and_import_home(fs);
                state.inspector_tab = InspectorTab::FilesXmp;
            }
            Hit::SaveXmp => {
                if let Err(e) = state.save_active_xmp(fs) {
                    state.status = format!("Save XMP failed: {}", e);
                }
            }
            Hit::LoadXmp => {
                if let Err(e) = state.load_active_xmp(fs) {
                    state.status = format!("Load XMP failed: {}", e);
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::ExportBmp => {
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
            }
            Hit::ExportPpm => {
                if let Err(e) = state.export_ppm(fs) {
                    state.status = format!("Export PPM failed: {}", e);
                }
            }
            Hit::ExportPdf => {
                if let Err(e) = state.export_contact_sheet_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
            }
            Hit::Undo => { state.undo(); }
            Hit::Redo => { state.redo(); }
            Hit::CopySettings => state.copy_settings(),
            Hit::PasteSettings => { state.paste_settings(); }
            Hit::ToggleSplit => state.toggle_split(),
            Hit::Filter(f) => state.set_filter(f),
            Hit::Rate(stars) => state.set_rating(stars),
            Hit::Flag(f) => state.set_flag(f),
            Hit::CycleColorLabel => state.cycle_color_label(),
            Hit::ResetDevelop => state.apply_preset(Preset::Reset),
            Hit::Preset(p) => state.apply_preset(p),
            Hit::Viewport => {
                if state.split_compare {
                    scrub_split(state, l, px);
                    return Some(DragMode::SplitDivider);
                }
            }
            Hit::TabBasic => state.inspector_tab = InspectorTab::Basic,
            Hit::TabCurveHsl => state.inspector_tab = InspectorTab::CurveHsl,
            Hit::TabFilesXmp => {
                state.inspector_tab = InspectorTab::FilesXmp;
                state.scan_home_files(fs);
            }
            Hit::BasicDec(s) => state.step_basic(s, -s.step()),
            Hit::BasicInc(s) => state.step_basic(s, s.step()),
            Hit::BasicBar(s) => {
                if let Some(&(_, _, bar, _, _)) = l.basic_rows.iter().find(|r| r.0 == s) {
                    scrub_slider(state, s, bar.left, bar.width(), px);
                    return Some(DragMode::Slider(s, bar.left, bar.width()));
                }
            }
            Hit::CurveDec(pt) => state.step_curve(pt, -5),
            Hit::CurveInc(pt) => state.step_curve(pt, 5),
            Hit::HslBand(band) => {
                state.active_hsl_band = band;
                state.status = format!("HSL Channel: {}", band.label());
            }
            Hit::HslHueDec => state.step_hsl_hue(-6),
            Hit::HslHueInc => state.step_hsl_hue(6),
            Hit::HslSatDec => state.step_hsl_sat(-10),
            Hit::HslSatInc => state.step_hsl_sat(10),
            Hit::ResetCurveHsl => state.reset_curve_and_hsl(),
            Hit::ScanHome => { state.scan_and_import_home(fs); }
            Hit::SaveAllXmp => {
                if let Err(e) = state.save_all_xmp(fs) {
                    state.status = format!("Save all XMP failed: {}", e);
                }
            }
            Hit::FileRow(slot) => state.open_home_entry(slot, fs),
            Hit::FilmPrev => state.step_filmstrip(-1),
            Hit::FilmNext => state.step_filmstrip(1),
            Hit::FilmSlot(slot) => {
                if let Some(idx) = state.filmstrip_photo_index(slot) {
                    state.select_photo(idx);
                }
            }
        }
        None
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32, fs: &mut NativeFs) -> bool {
        let alt = (mods & MOD_ALT) != 0;
        let ctrl = (mods & MOD_CTRL) != 0;
        if alt {
            return false;
        }
        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => { state.undo(); return true; }
                b'y' => { state.redo(); return true; }
                b'c' => { state.copy_settings(); return true; }
                b'v' => { state.paste_settings(); return true; }
                b's' => {
                    if let Err(e) = state.save_active_xmp(fs) {
                        state.status = format!("Save XMP failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_LEFT => { state.step_filmstrip(-1); return true; }
            VK_RIGHT => { state.step_filmstrip(1); return true; }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch {
            b'0'..=b'5' => state.set_rating(ch - b'0'),
            b'p' | b'P' => state.set_flag(Flag::Picked),
            b'x' | b'X' => state.set_flag(Flag::Rejected),
            b'u' | b'U' => state.set_flag(Flag::Unflagged),
            b'\\' => state.toggle_split(),
            b'[' => {
                if state.split_compare {
                    state.set_split_pct(state.split_pct - 5);
                } else {
                    state.step_filmstrip(-1);
                }
            }
            b']' => {
                if state.split_compare {
                    state.set_split_pct(state.split_pct + 5);
                } else {
                    state.step_filmstrip(1);
                }
            }
            b'l' | b'L' => state.cycle_color_label(),
            b'r' | b'R' => state.apply_preset(Preset::Reset),
            _ => return false,
        }
        true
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
            WIN_W as u32,
            WIN_H as u32,
            WS_VISIBLE,
            0,
            "LightStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l = Box::new(layout());
        let mut fs = NativeFs::new();
        let mut state = Box::new(AppState::new());
        state.scan_home_files(&fs);

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_app(&mut client, &mut win, &font, &state, &l, hovered);
        build_semantic_tree(&state, &l).commit_if_changed(&mut client, &win, &mut semantic_hash);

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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mutated =
                            dispatch_semantic_act(act, &win, &mut client, |nid, action| {
                                handle_semantic_act(&mut state, &mut fs, nid, action)
                            });
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut state, k.vk, k.modifiers, &mut fs);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                drag = handle_click(&mut state, hit, p.x, &l, &mut fs);
                                redraw = true;
                            } else if win.is_in_titlebar(p.x, p.y) {
                                drag = Some(DragMode::Window(p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => match drag {
                            Some(DragMode::Window(dx, dy)) => {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            Some(DragMode::SplitDivider) => {
                                scrub_split(&mut state, &l, p.x);
                                redraw = true;
                            }
                            Some(DragMode::Slider(s, left, w)) => {
                                scrub_slider(&mut state, s, left, w, p.x);
                                redraw = true;
                            }
                            None => {
                                let next_h = hit_test(&l, &state, p.x, p.y);
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.filmstrip.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.step_filmstrip(-1);
                                } else if p.wheel < 0 {
                                    state.step_filmstrip(1);
                                }
                                redraw = true;
                            } else if state.inspector_tab == InspectorTab::FilesXmp
                                && l.file_list_rect.contains_point(p.x, p.y)
                            {
                                let max_s = state.home_files.len().saturating_sub(FILES_VISIBLE);
                                if p.wheel > 0 {
                                    state.file_scroll = state.file_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.file_scroll = (state.file_scroll + 1).min(max_s);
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
                draw_app(&mut client, &mut win, &font, &state, &l, hovered);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                build_semantic_tree(&state, &l).commit_if_changed(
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
mod tests;
