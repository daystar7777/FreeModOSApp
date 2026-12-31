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

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        NID_APP_CTL,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_LEFT, VK_RIGHT, WS_VISIBLE,
    };

    use crate::catalog::{CatalogFilter, Flag};
    use crate::develop::{BasicSlider, Preset};
    use crate::engine::{
        format_basic_value, hit_test, layout, now_ms, AppState, Hit, InspectorTab, Layout,
        FILES_VISIBLE, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_BASIC_DEC_BASE,
        NID_BASIC_INC_BASE, NID_BASIC_SLIDER_BASE, NID_COLOR_LABEL, NID_COPY_SET,
        NID_CURVE_DEC_BASE, NID_CURVE_INC_BASE, NID_EXP_BMP, NID_EXP_PDF, NID_EXP_PNG,
        NID_EXP_PPM, NID_FILES_SCROLL, NID_FILE_ITEM_BASE, NID_FILMSTRIP_SCROLL, NID_FILM_NEXT,
        NID_FILM_PREV, NID_FILM_SLOT_BASE, NID_FILTER_ALL, NID_FILTER_PICKED, NID_FILTER_RATED3,
        NID_FLAG_PICK, NID_FLAG_REJECT, NID_FLAG_UNFLAG, NID_HSL_BAND_BASE, NID_HSL_HUE_DEC,
        NID_HSL_HUE_INC, NID_HSL_SAT_DEC, NID_HSL_SAT_INC, NID_LOAD_XMP, NID_OPEN_HOME,
        NID_PASTE_SET, NID_PRESET_BASE, NID_REDO, NID_RESET_CURVE_HSL, NID_RESET_DEV,
        NID_SAVE_ALL_XMP, NID_SAVE_XMP, NID_SCAN_HOME, NID_SPLIT_TOGGLE, NID_STAR_BASE,
        NID_TAB_BASIC, NID_TAB_CURVE_HSL, NID_TAB_FILES, NID_UNDO, NID_VIEWPORT,
    };
    use crate::ui::draw_app;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        SplitDivider,
        Slider(BasicSlider, i32, i32), // slider, bar_left, bar_w
    }

    fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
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
            "lightstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn basic_slider_index(s: BasicSlider) -> u32 {
        BasicSlider::ALL.iter().position(|&x| x == s).unwrap_or(0) as u32
    }

    fn scrub_slider(state: &mut AppState, slider: BasicSlider, bar_left: i32, bar_w: i32, px: i32) {
        let (lo, hi) = slider.range();
        let rel = (px - bar_left).clamp(0, bar_w.max(1));
        let val = lo as i32 + ((hi as i32 - lo as i32) * rel) / bar_w.max(1);
        state.set_basic_exact(slider, val as i16);
        let v = state.active().settings.get_basic(slider);
        state.sem_log.log_human(
            now_ms(),
            NID_BASIC_SLIDER_BASE + basic_slider_index(slider),
            "slider.scrub",
            slider.label(),
            &format_basic_value(slider, v),
        );
    }

    fn scrub_split(state: &mut AppState, l: &Layout, px: i32) {
        let img_rect = state.image_display_rect(l.viewport);
        if img_rect.width() > 0 {
            let pct = ((px - img_rect.left) * 100) / img_rect.width();
            state.set_split_pct(pct);
            state.sem_log.log_human(
                now_ms(),
                NID_SPLIT_TOGGLE,
                "split.scrub",
                "Before/After Split",
                &format!("{}%", state.split_pct),
            );
        }
    }

    fn handle_click(
        state: &mut AppState,
        hit: Hit,
        px: i32,
        l: &Layout,
        fs: &mut NativeFs,
    ) -> Option<DragMode> {
        let ts = now_ms();
        match hit {
            Hit::OpenHome => {
                let imported = state.scan_and_import_home(fs);
                state.inspector_tab = InspectorTab::FilesXmp;
                state.sem_log.log_human(
                    ts,
                    NID_OPEN_HOME,
                    "click",
                    "Open /home",
                    &format!("imported={}", imported),
                );
            }
            Hit::SaveXmp => {
                state.sem_log.log_human(ts, NID_SAVE_XMP, "click", "Save XMP", "");
                if let Err(e) = state.save_active_xmp(fs) {
                    state.status = format!("Save XMP failed: {}", e);
                }
            }
            Hit::LoadXmp => {
                state.sem_log.log_human(ts, NID_LOAD_XMP, "click", "Load XMP", "");
                if let Err(e) = state.load_active_xmp(fs) {
                    state.status = format!("Load XMP failed: {}", e);
                }
            }
            Hit::ExportPng => {
                state.sem_log.log_human(ts, NID_EXP_PNG, "click", "Export PNG", "");
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::ExportBmp => {
                state.sem_log.log_human(ts, NID_EXP_BMP, "click", "Export BMP", "");
                if let Err(e) = state.export_bmp(fs) {
                    state.status = format!("Export BMP failed: {}", e);
                }
            }
            Hit::ExportPpm => {
                state.sem_log.log_human(ts, NID_EXP_PPM, "click", "Export PPM", "");
                if let Err(e) = state.export_ppm(fs) {
                    state.status = format!("Export PPM failed: {}", e);
                }
            }
            Hit::ExportPdf => {
                state.sem_log.log_human(ts, NID_EXP_PDF, "click", "Export PDF Sheet", "");
                if let Err(e) = state.export_contact_sheet_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
            }
            Hit::Undo => {
                state.undo();
                state.sem_log.log_human(ts, NID_UNDO, "click", "Undo", "");
            }
            Hit::Redo => {
                state.redo();
                state.sem_log.log_human(ts, NID_REDO, "click", "Redo", "");
            }
            Hit::CopySettings => {
                state.copy_settings();
                state.sem_log.log_human(ts, NID_COPY_SET, "click", "Copy Settings", "");
            }
            Hit::PasteSettings => {
                state.paste_settings();
                state.sem_log.log_human(ts, NID_PASTE_SET, "click", "Paste Settings", "");
            }
            Hit::ToggleSplit => {
                state.toggle_split();
                state.sem_log.log_human(
                    ts,
                    NID_SPLIT_TOGGLE,
                    "toggle",
                    "Before/After Split",
                    if state.split_compare { "on" } else { "off" },
                );
            }
            Hit::Filter(f) => {
                state.set_filter(f);
                let nid = match f {
                    CatalogFilter::All => NID_FILTER_ALL,
                    CatalogFilter::Picked => NID_FILTER_PICKED,
                    CatalogFilter::Rated3Plus => NID_FILTER_RATED3,
                };
                state.sem_log.log_human(ts, nid, "filter", f.label(), "");
            }
            Hit::Rate(stars) => {
                state.set_rating(stars);
                state.sem_log.log_human(
                    ts,
                    NID_STAR_BASE + stars as u32,
                    "rate",
                    &state.active().title.clone(),
                    &format!("{} stars", stars),
                );
            }
            Hit::Flag(f) => {
                state.set_flag(f);
                let nid = match f {
                    Flag::Picked => NID_FLAG_PICK,
                    Flag::Rejected => NID_FLAG_REJECT,
                    Flag::Unflagged => NID_FLAG_UNFLAG,
                };
                state.sem_log.log_human(ts, nid, "flag", f.label(), "");
            }
            Hit::CycleColorLabel => {
                state.cycle_color_label();
                let lbl = state.active().color_label.label();
                state.sem_log.log_human(ts, NID_COLOR_LABEL, "label", "Color Label", lbl);
            }
            Hit::ResetDevelop => {
                state.apply_preset(Preset::Reset);
                state.sem_log.log_human(ts, NID_RESET_DEV, "reset", "Reset Develop", "");
            }
            Hit::Preset(p) => {
                state.apply_preset(p);
                let idx = Preset::CREATIVE.iter().position(|&x| x == p).unwrap_or(0) as u32;
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + idx, "preset", p.label(), "");
            }
            Hit::Viewport => {
                if state.split_compare {
                    scrub_split(state, l, px);
                    return Some(DragMode::SplitDivider);
                }
            }
            Hit::TabBasic => {
                state.inspector_tab = InspectorTab::Basic;
                state.sem_log.log_human(ts, NID_TAB_BASIC, "tab", "Basic Develop", "");
            }
            Hit::TabCurveHsl => {
                state.inspector_tab = InspectorTab::CurveHsl;
                state.sem_log.log_human(ts, NID_TAB_CURVE_HSL, "tab", "Curve & HSL", "");
            }
            Hit::TabFilesXmp => {
                state.inspector_tab = InspectorTab::FilesXmp;
                state.scan_home_files(fs);
                state.sem_log.log_human(ts, NID_TAB_FILES, "tab", "Files & XMP", "");
            }
            Hit::BasicDec(s) => {
                state.step_basic(s, -s.step());
                let v = state.active().settings.get_basic(s);
                state.sem_log.log_human(
                    ts,
                    NID_BASIC_DEC_BASE + basic_slider_index(s),
                    "slider.dec",
                    s.label(),
                    &format_basic_value(s, v),
                );
            }
            Hit::BasicInc(s) => {
                state.step_basic(s, s.step());
                let v = state.active().settings.get_basic(s);
                state.sem_log.log_human(
                    ts,
                    NID_BASIC_INC_BASE + basic_slider_index(s),
                    "slider.inc",
                    s.label(),
                    &format_basic_value(s, v),
                );
            }
            Hit::BasicBar(s) => {
                if let Some(&(_, _, bar, _, _)) = l.basic_rows.iter().find(|r| r.0 == s) {
                    scrub_slider(state, s, bar.left, bar.width(), px);
                    return Some(DragMode::Slider(s, bar.left, bar.width()));
                }
            }
            Hit::CurveDec(pt) => {
                state.step_curve(pt, -5);
                let idx = crate::develop::CurvePoint::ALL
                    .iter()
                    .position(|&x| x == pt)
                    .unwrap_or(0) as u32;
                let v = state.active().settings.get_curve(pt);
                state.sem_log.log_human(
                    ts,
                    NID_CURVE_DEC_BASE + idx,
                    "curve.dec",
                    pt.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::CurveInc(pt) => {
                state.step_curve(pt, 5);
                let idx = crate::develop::CurvePoint::ALL
                    .iter()
                    .position(|&x| x == pt)
                    .unwrap_or(0) as u32;
                let v = state.active().settings.get_curve(pt);
                state.sem_log.log_human(
                    ts,
                    NID_CURVE_INC_BASE + idx,
                    "curve.inc",
                    pt.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::HslBand(band) => {
                state.active_hsl_band = band;
                state.status = format!("HSL Channel: {}", band.label());
                state.sem_log.log_human(
                    ts,
                    NID_HSL_BAND_BASE + band.index() as u32,
                    "hsl.band",
                    band.label(),
                    "",
                );
            }
            Hit::HslHueDec => {
                state.step_hsl_hue(-6);
                let b = state.active_hsl_band;
                let v = state.active().settings.hsl_hue[b.index()];
                state.sem_log.log_human(
                    ts,
                    NID_HSL_HUE_DEC,
                    "hsl.hue",
                    b.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::HslHueInc => {
                state.step_hsl_hue(6);
                let b = state.active_hsl_band;
                let v = state.active().settings.hsl_hue[b.index()];
                state.sem_log.log_human(
                    ts,
                    NID_HSL_HUE_INC,
                    "hsl.hue",
                    b.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::HslSatDec => {
                state.step_hsl_sat(-10);
                let b = state.active_hsl_band;
                let v = state.active().settings.hsl_sat[b.index()];
                state.sem_log.log_human(
                    ts,
                    NID_HSL_SAT_DEC,
                    "hsl.sat",
                    b.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::HslSatInc => {
                state.step_hsl_sat(10);
                let b = state.active_hsl_band;
                let v = state.active().settings.hsl_sat[b.index()];
                state.sem_log.log_human(
                    ts,
                    NID_HSL_SAT_INC,
                    "hsl.sat",
                    b.label(),
                    &format!("{:+}", v),
                );
            }
            Hit::ResetCurveHsl => {
                state.reset_curve_and_hsl();
                state.sem_log.log_human(
                    ts,
                    NID_RESET_CURVE_HSL,
                    "reset",
                    "Reset Curve & HSL",
                    "",
                );
            }
            Hit::ScanHome => {
                let imported = state.scan_and_import_home(fs);
                state.sem_log.log_human(
                    ts,
                    NID_SCAN_HOME,
                    "scan",
                    "/home",
                    &format!("imported={}", imported),
                );
            }
            Hit::SaveAllXmp => {
                state.sem_log.log_human(ts, NID_SAVE_ALL_XMP, "click", "Save All XMP", "");
                if let Err(e) = state.save_all_xmp(fs) {
                    state.status = format!("Save all XMP failed: {}", e);
                }
            }
            Hit::FileRow(slot) => {
                state.open_home_entry(slot, fs);
                state.sem_log.log_human(
                    ts,
                    NID_FILE_ITEM_BASE + slot as u32,
                    "file.open",
                    "Files List",
                    &format!("slot={}", slot),
                );
            }
            Hit::FilmPrev => {
                state.step_filmstrip(-1);
                let title = state.active().title.clone();
                state.sem_log.log_human(ts, NID_FILM_PREV, "filmstrip.prev", &title, "");
            }
            Hit::FilmNext => {
                state.step_filmstrip(1);
                let title = state.active().title.clone();
                state.sem_log.log_human(ts, NID_FILM_NEXT, "filmstrip.next", &title, "");
            }
            Hit::FilmSlot(slot) => {
                if let Some(idx) = state.filmstrip_photo_index(slot) {
                    state.select_photo(idx);
                    let title = state.active().title.clone();
                    state.sem_log.log_human(
                        ts,
                        NID_FILM_SLOT_BASE + slot as u32,
                        "photo.select",
                        &title,
                        &format!("idx={}", idx),
                    );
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
        let ts = now_ms();
        if ctrl {
            let Some(ch) = vk_to_ascii(vk, mods & !MOD_CTRL) else {
                return false;
            };
            match ch.to_ascii_lowercase() {
                b'z' => {
                    state.undo();
                    state.sem_log.log_human(ts, NID_UNDO, "shortcut", "Ctrl+Z", "undo");
                    return true;
                }
                b'y' => {
                    state.redo();
                    state.sem_log.log_human(ts, NID_REDO, "shortcut", "Ctrl+Y", "redo");
                    return true;
                }
                b'c' => {
                    state.copy_settings();
                    state.sem_log.log_human(ts, NID_COPY_SET, "shortcut", "Ctrl+C", "copy");
                    return true;
                }
                b'v' => {
                    state.paste_settings();
                    state.sem_log.log_human(ts, NID_PASTE_SET, "shortcut", "Ctrl+V", "paste");
                    return true;
                }
                b's' => {
                    state.sem_log.log_human(ts, NID_SAVE_XMP, "shortcut", "Ctrl+S", "save_xmp");
                    if let Err(e) = state.save_active_xmp(fs) {
                        state.status = format!("Save XMP failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    state.sem_log.log_human(ts, NID_EXP_PNG, "shortcut", "Ctrl+E", "export_png");
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_LEFT => {
                state.step_filmstrip(-1);
                let title = state.active().title.clone();
                state.sem_log.log_human(ts, NID_FILM_PREV, "key.left", &title, "");
                return true;
            }
            VK_RIGHT => {
                state.step_filmstrip(1);
                let title = state.active().title.clone();
                state.sem_log.log_human(ts, NID_FILM_NEXT, "key.right", &title, "");
                return true;
            }
            _ => {}
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch {
            b'0'..=b'5' => {
                let r = ch - b'0';
                state.set_rating(r);
                state.sem_log.log_human(
                    ts,
                    NID_STAR_BASE + r as u32,
                    "shortcut",
                    "rate",
                    &format!("{} stars", r),
                );
            }
            b'p' | b'P' => {
                state.set_flag(Flag::Picked);
                state.sem_log.log_human(ts, NID_FLAG_PICK, "shortcut", "P", "pick");
            }
            b'x' | b'X' => {
                state.set_flag(Flag::Rejected);
                state.sem_log.log_human(ts, NID_FLAG_REJECT, "shortcut", "X", "reject");
            }
            b'u' | b'U' => {
                state.set_flag(Flag::Unflagged);
                state.sem_log.log_human(ts, NID_FLAG_UNFLAG, "shortcut", "U", "unflag");
            }
            b'\\' => {
                state.toggle_split();
                state.sem_log.log_human(ts, NID_SPLIT_TOGGLE, "shortcut", "\\", "toggle_split");
            }
            b'[' => {
                if state.split_compare {
                    state.set_split_pct(state.split_pct - 5);
                    state.sem_log.log_human(
                        ts,
                        NID_SPLIT_TOGGLE,
                        "shortcut",
                        "[",
                        &format!("split={}%", state.split_pct),
                    );
                } else {
                    state.step_filmstrip(-1);
                    state.sem_log.log_human(ts, NID_FILM_PREV, "shortcut", "[", "prev_photo");
                }
            }
            b']' => {
                if state.split_compare {
                    state.set_split_pct(state.split_pct + 5);
                    state.sem_log.log_human(
                        ts,
                        NID_SPLIT_TOGGLE,
                        "shortcut",
                        "]",
                        &format!("split={}%", state.split_pct),
                    );
                } else {
                    state.step_filmstrip(1);
                    state.sem_log.log_human(ts, NID_FILM_NEXT, "shortcut", "]", "next_photo");
                }
            }
            b'l' | b'L' => {
                state.cycle_color_label();
                let lbl = state.active().color_label.label();
                state.sem_log.log_human(ts, NID_COLOR_LABEL, "shortcut", "L", lbl);
            }
            b'r' | b'R' => {
                state.apply_preset(Preset::Reset);
                state.sem_log.log_human(ts, NID_RESET_DEV, "shortcut", "R", "reset");
            }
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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("lightstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &mut fs, nid, action),
                        );
                        let inner_log = core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        merge_semantic_log(&mut state.sem_log, &inner_log);
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut state, k.vk, k.modifiers, &mut fs);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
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
                            let ts = now_ms();
                            if l.filmstrip.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.step_filmstrip(-1);
                                } else if p.wheel < 0 {
                                    state.step_filmstrip(1);
                                }
                                state.sem_log.log_human(
                                    ts,
                                    NID_FILMSTRIP_SCROLL,
                                    "wheel.scroll",
                                    "Catalog Filmstrip",
                                    &format!("active={}", state.active_idx),
                                );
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
                                state.sem_log.log_human(
                                    ts,
                                    NID_FILES_SCROLL,
                                    "wheel.scroll",
                                    "Files List",
                                    &format!("offset={}", state.file_scroll),
                                );
                                redraw = true;
                            } else if l.viewport.contains_point(p.x, p.y) && state.split_compare {
                                let delta = if p.wheel > 0 { 5 } else { -5 };
                                state.set_split_pct(state.split_pct + delta);
                                state.sem_log.log_human(
                                    ts,
                                    NID_VIEWPORT,
                                    "wheel.split",
                                    "Develop Viewport",
                                    &format!("split={}%", state.split_pct),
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
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
