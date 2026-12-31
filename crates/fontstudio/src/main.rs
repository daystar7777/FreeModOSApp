//! FontStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust TrueType/OpenType
//! font browser, live specimen tester & Unicode glyph metrics inspector.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod export;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod sfnt;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{vk_to_ascii, GuiClient, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_ESCAPE, VK_RETURN,
        WS_VISIBLE,
    };

    use crate::engine::{
        hit_test, layout, now_ms, AppState, CategoryFilter, FocusArea, Hit, Layout, MainTab,
        PangramPreset, FONTS_VISIBLE, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, NID_APP_CTL, NID_FONT_LIST,
        NID_GLYPH_GRID,
    };
    use crate::sfnt::UnicodeBlock;
    use crate::ui::draw_app;

    fn log_exit(state: &mut AppState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "fontstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn handle_click(state: &mut AppState, hit: Hit, fs: &mut NativeFs) -> bool {
        if !matches!(hit, Hit::SearchBox | Hit::SampleBox | Hit::FilenameBox) {
            state.focus = FocusArea::Viewport;
        }
        match hit {
            Hit::ScanFonts => {
                state.scan_fonts(fs);
            }
            Hit::ExportPdf => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
            }
            Hit::ExportSvg => {
                if let Err(e) = state.export_svg(fs) {
                    state.status = format!("Export SVG failed: {}", e);
                }
            }
            Hit::ExportCss => {
                if let Err(e) = state.export_css(fs) {
                    state.status = format!("Export CSS failed: {}", e);
                }
            }
            Hit::ExportPng => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
            }
            Hit::FavToggle => state.toggle_favorite_selected(),
            Hit::ThemeToggle => state.toggle_preview_theme(),
            Hit::FilenameBox => state.focus = FocusArea::Filename,
            Hit::SearchBox => state.focus = FocusArea::Search,
            Hit::SearchClear => state.set_search(""),
            Hit::FavFilter => state.toggle_favorites_filter(),
            Hit::Category(i) => {
                if let Some(&cat) = CategoryFilter::ALL.get(i) {
                    state.set_category(cat);
                }
            }
            Hit::FontRow(slot) => {
                if let Some(idx) = state.font_index_for_slot(slot) {
                    state.select_font_index(idx);
                }
            }
            Hit::FontStar(slot) => {
                if let Some(idx) = state.font_index_for_slot(slot) {
                    state.toggle_favorite_index(idx);
                }
            }
            Hit::FontPrev => {
                state.font_scroll = state.font_scroll.saturating_sub(1);
            }
            Hit::FontNext => {
                let max_s = state.filtered_indices().len().saturating_sub(FONTS_VISIBLE);
                state.font_scroll = (state.font_scroll + 1).min(max_s);
            }
            Hit::TabWaterfall => {
                state.active_tab = MainTab::Waterfall;
                state.status = String::from("Waterfall specimen view");
            }
            Hit::TabCompare => {
                state.active_tab = MainTab::Compare;
                state.status = String::from("Side-by-side compare view");
            }
            Hit::TabGlyphs => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
                state.status = String::from("Unicode glyph inspector");
            }
            Hit::TabMetadata => {
                state.active_tab = MainTab::Metadata;
                state.status = String::from("SFNT metadata inspector");
            }
            Hit::SampleBox => state.focus = FocusArea::SampleText,
            Hit::Preset(i) => {
                if let Some(&p) = PangramPreset::ALL.get(i) {
                    state.apply_preset(p);
                }
            }
            Hit::ResetTypo => state.reset_typography(),
            Hit::SizeDec => state.step_size(-4),
            Hit::SizeInc => state.step_size(4),
            Hit::TrackDec => state.step_tracking(-1),
            Hit::TrackInc => state.step_tracking(1),
            Hit::LeadDec => state.step_leading(-10),
            Hit::LeadInc => state.step_leading(10),
            Hit::JumpCompare => state.active_tab = MainTab::Compare,
            Hit::JumpGlyphs => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
            }
            Hit::CmpPrev => state.cycle_compare_font(-1),
            Hit::CmpSwap => state.swap_compare_fonts(),
            Hit::CmpNext => state.cycle_compare_font(1),
            Hit::CmpReset => {
                state.compare_id = state
                    .fonts
                    .iter()
                    .find(|f| f.id != state.selected_id)
                    .map(|f| f.id)
                    .unwrap_or(state.selected_id);
                state.status = String::from("Reset compare pair");
            }
            Hit::CmpToGlyphs => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
            }
            Hit::GlyphBlock(i) => {
                if let Some(&b) = UnicodeBlock::ALL.get(i) {
                    state.set_glyph_block(b);
                }
            }
            Hit::GlyphPrevPage => state.glyph_page_step(-1),
            Hit::GlyphNextPage => state.glyph_page_step(1),
            Hit::GlyphCell(i) => state.select_glyph_cell(i),
            Hit::GlyphToWaterfall => state.active_tab = MainTab::Waterfall,
            Hit::GlyphToMetadata => state.active_tab = MainTab::Metadata,
            Hit::MetaCovJump(i) => {
                if let Some(&b) = UnicodeBlock::ALL.get(i) {
                    state.active_tab = MainTab::Glyphs;
                    state.set_glyph_block(b);
                }
            }
            Hit::Viewport => state.focus = FocusArea::Viewport,
        }
        state.sem_log.log_human(
            now_ms(),
            NID_APP_CTL,
            "click",
            &format!("{:?}", hit),
            "ok",
        );
        true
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
                b'p' => {
                    if let Err(e) = state.export_pdf(fs) {
                        state.status = format!("Export PDF failed: {}", e);
                    }
                    return true;
                }
                b's' => {
                    if let Err(e) = state.export_svg(fs) {
                        state.status = format!("Export SVG failed: {}", e);
                    }
                    return true;
                }
                b'e' => {
                    if let Err(e) = state.export_png(fs) {
                        state.status = format!("Export PNG failed: {}", e);
                    }
                    return true;
                }
                b'f' => {
                    state.focus = FocusArea::Search;
                    return true;
                }
                b'r' => {
                    state.scan_fonts(fs);
                    return true;
                }
                _ => return false,
            }
        }

        // Focused text inputs
        if state.focus != FocusArea::Viewport {
            match vk {
                VK_ESCAPE | VK_RETURN => {
                    state.focus = FocusArea::Viewport;
                    return true;
                }
                VK_BACK => {
                    match state.focus {
                        FocusArea::Search => {
                            state.search_query.pop();
                            state.font_scroll = 0;
                        }
                        FocusArea::SampleText => {
                            state.settings.sample_text.pop();
                        }
                        FocusArea::Filename => {
                            state.export_stem.pop();
                            if state.export_stem.is_empty() {
                                state.export_stem = String::from("specimen");
                            }
                        }
                        FocusArea::Viewport => {}
                    }
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        let ch = b as char;
                        match state.focus {
                            FocusArea::Search if state.search_query.len() < 32 => {
                                state.search_query.push(ch);
                                state.font_scroll = 0;
                            }
                            FocusArea::SampleText if state.settings.sample_text.len() < 96 => {
                                state.settings.sample_text.push(ch);
                            }
                            FocusArea::Filename
                                if state.export_stem.len() < 28
                                    && (ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')) =>
                            {
                                state.export_stem.push(ch);
                            }
                            _ => return false,
                        }
                        return true;
                    }
                    return false;
                }
            }
        }

        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        match ch.to_ascii_lowercase() {
            b'1' => state.active_tab = MainTab::Waterfall,
            b'2' => state.active_tab = MainTab::Compare,
            b'3' => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
            }
            b'4' => state.active_tab = MainTab::Metadata,
            b'/' => state.focus = FocusArea::Search,
            b'f' => state.toggle_favorite_selected(),
            b't' => state.toggle_preview_theme(),
            b'+' | b'=' => state.step_size(4),
            b'-' | b'_' => state.step_size(-4),
            b'[' => state.step_tracking(-1),
            b']' => state.step_tracking(1),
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
            "FontStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let l: Layout = layout();
        let mut fs = NativeFs::new();
        let mut state = AppState::new();
        state.scan_fonts(&fs);

        let mut hovered: Option<Hit> = None;
        let mut win_drag: Option<(i32, i32)> = None;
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
                            win_drag = None;
                            hovered = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts_ms = now_ms();
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("fontstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts_ms,
                            Some(&pre_tree),
                            |nid, action| handle_semantic_act(&mut state, &mut fs, nid, action),
                        );
                        let domain_log = core::mem::replace(&mut state.sem_log, log);
                        merge_semantic_log(&mut state.sem_log, &domain_log);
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
                        if handle_key(&mut state, k.vk, k.modifiers, &mut fs) {
                            state.sem_log.log_human(
                                now_ms(),
                                NID_APP_CTL,
                                "key",
                                "FontStudio",
                                &format!("vk=0x{:02x}", k.vk),
                            );
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if let Some(hit) = hit_test(&l, &state, p.x, p.y) {
                                win_drag = None;
                                redraw |= handle_click(&mut state, hit, &mut fs);
                            } else if win.is_in_titlebar(p.x, p.y) {
                                win_drag = Some((p.x, p.y));
                            }
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = win_drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let next_h = hit_test(&l, &state, p.x, p.y);
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            win_drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.font_list_rect.contains_point(p.x, p.y) {
                                let max_s = state.filtered_indices().len().saturating_sub(FONTS_VISIBLE);
                                if p.wheel > 0 {
                                    state.font_scroll = state.font_scroll.saturating_sub(1);
                                } else if p.wheel < 0 {
                                    state.font_scroll = (state.font_scroll + 1).min(max_s);
                                }
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_FONT_LIST,
                                    "wheel",
                                    "Font Catalog",
                                    &format!("offset={}", state.font_scroll),
                                );
                                redraw = true;
                            } else if state.active_tab == MainTab::Glyphs
                                && l.glyph_grid_rect.contains_point(p.x, p.y)
                            {
                                if p.wheel > 0 {
                                    state.glyph_page_step(-1);
                                } else if p.wheel < 0 {
                                    state.glyph_page_step(1);
                                }
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_GLYPH_GRID,
                                    "wheel",
                                    "Unicode Glyph Grid",
                                    &format!("page={}", state.glyph_page + 1),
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::AppState::new();
        let l = engine::layout();
        println!("{}", semantic::schema_json(&state, &l));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests;
