//! ImgBatch — Native FreeModOS `uitk` batch image resizer, filter pipeline, and BMP/PPM/PNG converter.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod codecs;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod engine;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod samples;
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
mod semantic;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use app_semantic::{
        dispatch_semantic_act_logged, is_alt_f4, LogActor, LogKind, LogLevel, SemanticLogger,
        SemanticOutcome, NID_APP_CTL,
    };
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        fonts, fonts::Weight, theme, vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
    };
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::codecs::{decode_image, Image, ImageFormat};
    use crate::engine::{
        format_bytes, hit_test, layout, now_ms, savings_pct, slider_value_from_x, AppState,
        FilterKind, FocusArea, Hit, Layout, Preset, ToneSlider, ViewMode, QUEUE_VISIBLE_ROWS,
        SCALES, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act_with_effect, merge_semantic_log, SemanticEffect,
        NID_ADD_SAMPLE, NID_EXPORT_BATCH, NID_FILTER_BASE, NID_FILTER_CLEAR, NID_FLIP_H,
        NID_FORMAT_BASE, NID_OXI_OPT, NID_PRESET_BASE, NID_PREVIEW_SUMMARY, NID_QUEUE_CHECK_BASE,
        NID_QUEUE_FILTER, NID_QUEUE_ITEM_BASE, NID_QUEUE_SCROLL, NID_REMOVE_ITEM, NID_RESET,
        NID_ROTATE, NID_SAMPLER, NID_SCALE_BASE, NID_SCAN_HOME, NID_SCROLL_DOWN, NID_SCROLL_UP,
        NID_SPLIT_POS, NID_TOGGLE_ALL, NID_TONE_BASE, NID_VIEW_TAB_BASE,
    };

    const APP_DATA_ROOT: &str = "/home/.appdata";
    const APP_DATA_DIR: &str = "/home/.appdata/imgbatch";
    const EXPORT_DIR: &str = "/home/.appdata/imgbatch/out";
    const CONFIG_PATH: &str = "/home/.appdata/imgbatch/config.txt";
    const MAX_READ_FILE_BYTES: usize = 4 * 1024 * 1024;

    // ========================================================================
    // Safe FreeModOS File I/O Helpers (never panic!)
    // ========================================================================

    fn ensure_app_dirs() {
        let _ = syscall::mkdir(APP_DATA_ROOT.as_bytes());
        let _ = syscall::mkdir(APP_DATA_DIR.as_bytes());
        let _ = syscall::mkdir(EXPORT_DIR.as_bytes());
    }

    fn read_file_capped(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut st = abi::FileStat::EMPTY;
        if syscall::fstat(fd, &mut st).is_ok() {
            if st.is_dir != 0 || st.size as usize > max_bytes {
                let _ = syscall::close(fd);
                return None;
            }
        }
        let mut out = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match syscall::read(fd, &mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    out.extend_from_slice(&chunk[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(out)
    }

    fn write_file_bytes(path: &str, data: &[u8]) -> Result<(), ()> {
        let flags = abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC;
        let fd = syscall::open(path.as_bytes(), flags).map_err(|_| ())?;
        let res = io::write_all(fd, data).map_err(|_| ());
        let _ = syscall::close(fd);
        res
    }

    fn load_saved_config(state: &mut AppState) {
        let ts = now_ms();
        if let Some(bytes) = read_file_capped(CONFIG_PATH, 16 * 1024) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                state.apply_serialized_config(text);
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "config.load",
                    CONFIG_PATH,
                    &format!("{}B", bytes.len()),
                );
            } else {
                state
                    .sem_log
                    .log_error(ts, 0, "config.load", CONFIG_PATH, "invalid utf8");
            }
        }
    }

    fn save_config(state: &mut AppState, actor: LogActor) {
        ensure_app_dirs();
        let ts = now_ms();
        let text = state.serialize_config();
        match write_file_bytes(CONFIG_PATH, text.as_bytes()) {
            Ok(()) => state.sem_log.log_file(
                ts,
                actor,
                "config.save",
                CONFIG_PATH,
                &format!("{}B", text.len()),
            ),
            Err(()) => {
                state
                    .sem_log
                    .log_error(ts, 0, "config.save", CONFIG_PATH, "write failed")
            }
        }
    }

    fn scan_home_images(state: &mut AppState, actor: LogActor) {
        const DIRS: [&str; 4] = [
            "/home",
            "/home/Pictures",
            "/home/Downloads",
            "/home/.appdata/imgbatch/out",
        ];
        let ts = now_ms();
        let mut added = 0usize;
        let mut scanned_dirs = 0usize;
        for dir in DIRS {
            let Ok(fd) = syscall::open(dir.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY) else {
                continue;
            };
            scanned_dirs += 1;
            let mut ent = abi::DirEntryEx::EMPTY;
            let mut entries_seen = 0usize;
            while entries_seen < 64 {
                match syscall::readdir_ex(fd, &mut ent) {
                    Ok(true) => {
                        entries_seen += 1;
                        if ent.is_dir != 0 {
                            continue;
                        }
                        let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                            continue;
                        };
                        if ImageFormat::from_name(name).is_none() {
                            continue;
                        }
                        let full = format!("{}/{}", dir, name);
                        let Some(raw) = read_file_capped(&full, MAX_READ_FILE_BYTES) else {
                            continue;
                        };
                        let raw_len = raw.len();
                        let Some((img, fmt)) = decode_image(&raw) else {
                            continue;
                        };
                        if state.add_loaded_file(String::from(name), full, fmt, raw_len, img) {
                            added += 1;
                            if added >= 16 {
                                break;
                            }
                        }
                    }
                    _ => break,
                }
            }
            let _ = syscall::close(fd);
            if added >= 16 {
                break;
            }
        }

        if added > 0 {
            let last = state.queue.len().saturating_sub(1);
            state.select_index(last);
            state.status = format!(
                "Loaded {} image(s) from /home ({} total in queue)",
                added,
                state.queue.len()
            );
        } else {
            state.status = format!(
                "Scanned {} /home folder(s) - no new BMP/PPM/PNG files found (export first!)",
                scanned_dirs
            );
        }
        state.sem_log.log_file(
            ts,
            actor,
            "scan.home",
            "/home",
            &format!("dirs={} added={}", scanned_dirs, added),
        );
    }

    fn export_batch(state: &mut AppState, actor: LogActor) {
        ensure_app_dirs();
        let ts = now_ms();
        let (ok, fail, total_bytes) = state.run_batch_export(|filename, bytes| {
            let full = format!("{}/{}", EXPORT_DIR, filename);
            write_file_bytes(&full, bytes)?;
            Ok(full)
        });
        if fail > 0 {
            state.sem_log.log_error(
                ts,
                NID_EXPORT_BATCH,
                "batch.export",
                EXPORT_DIR,
                &format!("ok={} fail={} {}B", ok, fail, total_bytes),
            );
        } else {
            state.sem_log.log_file(
                ts,
                actor,
                "batch.export",
                EXPORT_DIR,
                &format!(
                    "{} {} files ({}B)",
                    ok,
                    state.config.format.label(),
                    total_bytes
                ),
            );
        }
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
            "imgbatch",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    // ========================================================================
    // Crisp Color Palette & Drawing Helpers (zero float!)
    // ========================================================================

    struct UiPalette {
        panel: Color,
        raised: Color,
        inset: Color,
        line: Color,
        text: Color,
        muted: Color,
        accent: Color,
        violet: Color,
        violet_bg: Color,
        selection: Color,
        on_selection: Color,
        emerald: Color,
        amber: Color,
    }

    fn ui_palette() -> UiPalette {
        UiPalette {
            panel: theme::WIN_SURFACE,
            raised: theme::BTN_BG,
            inset: theme::INPUT_BG,
            line: theme::BTN_BORDER,
            text: theme::TEXT_PRIMARY,
            muted: theme::TEXT_MUTED,
            accent: theme::ACCENT,
            violet: Color::rgb(192, 132, 252),
            violet_bg: Color::rgb(96, 32, 152),
            selection: theme::SELECTION_BG,
            on_selection: theme::TEXT_PRIMARY,
            emerald: theme::SUCCESS,
            amber: theme::AMBER,
        }
    }

    fn draw_pill(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        primary: bool,
        enabled: bool,
        pal: &UiPalette,
    ) {
        let (bg, border, fg) = if !enabled {
            (pal.inset, Color::rgb(42, 54, 72), Color::rgb(96, 112, 134))
        } else if primary {
            (
                if hovered { Color::rgb(126, 34, 206) } else { pal.violet_bg },
                pal.violet,
                Color::rgb(248, 245, 255),
            )
        } else if active {
            (pal.selection, pal.accent, pal.on_selection)
        } else if hovered {
            (Color::rgb(46, 63, 88), pal.accent, pal.text)
        } else {
            (pal.raised, pal.line, pal.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, label, fg, rect);
    }

    fn draw_filter_chip(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        pal: &UiPalette,
    ) {
        let (bg, border, fg) = if active {
            (pal.violet_bg, pal.violet, Color::rgb(245, 236, 255))
        } else if hovered {
            (Color::rgb(44, 60, 84), pal.accent, pal.text)
        } else {
            (pal.inset, pal.line, pal.muted)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        // Status indicator dot on the left of each filter chip
        let dot_color = if active { pal.emerald } else { Color::rgb(68, 84, 108) };
        surf.fill_circle(rect.left + 10, (rect.top + rect.bottom) / 2, 3, dot_color, rect);
        let ty = rect.top + (rect.height() - FONT_H) / 2;
        fonts::draw_text(
            surf,
            font,
            if active { Weight::Bold } else { Weight::Regular },
            12,
            rect.left + 18,
            ty,
            label,
            fg,
            rect,
        );
    }

    /// Blits an `Image` stretched/fitted into `dst` clipped to `clip`.
    fn blit_image_fit(surf: &mut SurfaceMut<'_>, img: &Image, dst: Rect, clip: Rect) {
        let area = dst.intersect(clip).intersect(surf.bounds());
        if area.is_empty() || dst.width() <= 0 || dst.height() <= 0 || img.width == 0 || img.height == 0 {
            return;
        }
        let dw = dst.width() as usize;
        let dh = dst.height() as usize;
        let sw = img.width as usize;
        let sh = img.height as usize;

        for y in area.top..area.bottom {
            let sy = (((y - dst.top) as usize) * sh / dh).min(sh - 1);
            let srow = sy * sw;
            for x in area.left..area.right {
                let sx = (((x - dst.left) as usize) * sw / dw).min(sw - 1);
                let px = img.pixels[srow + sx];
                let (r, g, b) = Image::unpack(px);
                surf.put_rgb(x, y, Color::rgb(r, g, b));
            }
        }
    }

    fn fit_rect_centered(box_r: Rect, img_w: u32, img_h: u32, pad: i32) -> Rect {
        let avail_w = (box_r.width() - pad * 2).max(1) as u64;
        let avail_h = (box_r.height() - pad * 2).max(1) as u64;
        let iw = img_w.max(1) as u64;
        let ih = img_h.max(1) as u64;
        let (fw, fh) = if iw * avail_h >= ih * avail_w {
            (avail_w, ((ih * avail_w) / iw).max(1))
        } else {
            (((iw * avail_h) / ih).max(1), avail_h)
        };
        let x = box_r.left + (box_r.width() - fw as i32) / 2;
        let y = box_r.top + (box_r.height() - fh as i32) / 2;
        Rect::from_xywh(x, y, fw as i32, fh as i32)
    }

    fn draw_checkerboard(surf: &mut SurfaceMut<'_>, rect: Rect) {
        let c0 = Color::rgb(16, 22, 34);
        let c1 = Color::rgb(23, 31, 46);
        let cell = 12;
        let mut y = rect.top;
        let mut row = 0;
        while y < rect.bottom {
            let mut x = rect.left;
            let mut col = 0;
            while x < rect.right {
                let r = Rect::new(x, y, (x + cell).min(rect.right), (y + cell).min(rect.bottom));
                surf.fill_rect(r, if (row + col) & 1 == 0 { c0 } else { c1 });
                x += cell;
                col += 1;
            }
            y += cell;
            row += 1;
        }
    }

    fn draw_tag(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, x: i32, y: i32, text: &str, accent: Color) {
        let tw = fonts::text_width(Weight::Bold, 12, text);
        let r = Rect::from_xywh(x, y, tw + 12, 18);
        surf.fill_rounded_rect_alpha(r, 4, Color::rgb(10, 15, 25), 215);
        surf.draw_rounded_outline(r, 4, accent);
        fonts::draw_text(surf, font, Weight::Bold, 12, x + 6, y + 1, text, accent, r);
    }

    fn draw_preview_canvas(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        state: &AppState,
        l: &Layout,
        pal: &UiPalette,
    ) {
        let vp = l.viewport;
        draw_checkerboard(surf, vp);

        let Some(item) = state.selected_item() else {
            let msg = "Queue empty - click + Sample or Scan /home";
            let tw = fonts::text_width(Weight::Regular, 14, msg);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                14,
                vp.left + (vp.width() - tw) / 2,
                vp.top + vp.height() / 2 - 8,
                msg,
                pal.muted,
                vp,
            );
            surf.draw_rounded_outline(vp, 6, pal.line);
            return;
        };

        let before = &item.image;
        let after = state
            .preview
            .as_ref()
            .map(|p| &p.processed)
            .unwrap_or(before);

        match state.view_mode {
            ViewMode::Split => {
                let target = fit_rect_centered(vp, after.width, after.height, 10);
                let grip = l.split_grip_rect(state.split_permille);
                let split_x = (grip.left + grip.right) / 2;
                let left_clip = Rect::new(vp.left, vp.top, split_x, vp.bottom);
                let right_clip = Rect::new(split_x, vp.top, vp.right, vp.bottom);
                blit_image_fit(surf, before, target, left_clip);
                blit_image_fit(surf, after, target, right_clip);
                surf.draw_rect_outline(target, pal.line, 1);

                // Crisp interactive vertical split bar + handle pill
                surf.fill_rect(Rect::new(split_x - 1, vp.top + 1, split_x + 1, vp.bottom - 1), pal.accent);
                surf.fill_rounded_rect(grip, 6, Color::rgb(15, 24, 40));
                surf.draw_rounded_outline(grip, 6, pal.accent);
                fonts::draw_text(surf, font, Weight::Bold, 12, grip.left + 4, grip.top + 4, "<>", pal.accent, grip);

                draw_tag(surf, font, vp.left + 8, vp.top + 8, "BEFORE", pal.text);
                let after_lbl = format!("AFTER {}%", state.config.scale_pct);
                let aw = fonts::text_width(Weight::Bold, 12, &after_lbl) + 12;
                draw_tag(surf, font, vp.right - aw - 8, vp.top + 8, &after_lbl, pal.violet);
            }
            ViewMode::SideBySide => {
                let mid = (vp.left + vp.right) / 2;
                let left_box = Rect::new(vp.left + 4, vp.top + 26, mid - 3, vp.bottom - 6);
                let right_box = Rect::new(mid + 3, vp.top + 26, vp.right - 4, vp.bottom - 6);
                let lt = fit_rect_centered(left_box, before.width, before.height, 4);
                let rt = fit_rect_centered(right_box, after.width, after.height, 4);
                blit_image_fit(surf, before, lt, left_box);
                blit_image_fit(surf, after, rt, right_box);
                surf.draw_rect_outline(lt, pal.line, 1);
                surf.draw_rect_outline(rt, pal.violet, 1);
                surf.fill_rect(Rect::new(mid, vp.top + 6, mid + 1, vp.bottom - 6), pal.line);
                draw_tag(
                    surf,
                    font,
                    vp.left + 8,
                    vp.top + 6,
                    &format!("ORIG {}x{}", before.width, before.height),
                    pal.text,
                );
                draw_tag(
                    surf,
                    font,
                    mid + 8,
                    vp.top + 6,
                    &format!("OUT {}x{}", after.width, after.height),
                    pal.violet,
                );
            }
            ViewMode::After => {
                let target = fit_rect_centered(vp, after.width, after.height, 10);
                blit_image_fit(surf, after, target, vp);
                surf.draw_rect_outline(target, pal.violet, 1);
                draw_tag(
                    surf,
                    font,
                    vp.left + 8,
                    vp.top + 8,
                    &format!("PROCESSED {}x{}", after.width, after.height),
                    pal.violet,
                );
            }
            ViewMode::Before => {
                let target = fit_rect_centered(vp, before.width, before.height, 10);
                blit_image_fit(surf, before, target, vp);
                surf.draw_rect_outline(target, pal.accent, 1);
                draw_tag(
                    surf,
                    font,
                    vp.left + 8,
                    vp.top + 8,
                    &format!("ORIGINAL {}x{}", before.width, before.height),
                    pal.accent,
                );
            }
        }
        let border_col = if state.focus == FocusArea::Preview {
            pal.accent
        } else {
            pal.line
        };
        surf.draw_rounded_outline(vp, 6, border_col);
    }

    fn draw_histogram(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        state: &AppState,
        l: &Layout,
        pal: &UiPalette,
    ) {
        surf.fill_rounded_rect(l.histogram_box, 6, pal.inset);
        surf.draw_rounded_outline(l.histogram_box, 6, pal.line);

        let mean = state.preview.as_ref().map(|p| p.histogram.mean_luma).unwrap_or(0);
        let ops = state.config.active_filter_count();
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            l.histogram_box.left + 8,
            l.histogram_box.top + 4,
            "OUTPUT RGB HISTOGRAM",
            pal.muted,
            l.histogram_box,
        );
        let right_meta = format!("LUMA {}  |  {} OPS", mean, ops);
        let rw = fonts::text_width(Weight::Regular, 12, &right_meta);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            l.histogram_box.right - rw - 8,
            l.histogram_box.top + 4,
            &right_meta,
            pal.accent,
            l.histogram_box,
        );

        let bars = l.histogram_bars;
        // Subtle horizontal guide lines
        for frac in [1, 2, 3] {
            let gy = bars.top + (bars.height() * frac) / 4;
            surf.fill_rect(Rect::new(bars.left, gy, bars.right, gy + 1), Color::rgb(26, 36, 52));
        }

        let Some(prev) = &state.preview else {
            return;
        };
        let hist = &prev.histogram;
        let peak = hist.peak.max(1) as u64;
        let max_h = (bars.height() - 2).max(1) as u64;
        let x_start = bars.left + 2;

        for i in 0..64 {
            let bx = x_start + (i as i32) * 5;
            let hr = ((hist.r[i] as u64 * max_h) / peak) as i32;
            let hg = ((hist.g[i] as u64 * max_h) / peak) as i32;
            let hb = ((hist.b[i] as u64 * max_h) / peak) as i32;
            let hl = ((hist.luma[i] as u64 * max_h) / peak) as i32;

            if hr > 0 {
                surf.fill_rect_alpha(
                    Rect::new(bx, bars.bottom - hr, bx + 4, bars.bottom),
                    Color::rgb(248, 86, 108),
                    135,
                );
            }
            if hg > 0 {
                surf.fill_rect_alpha(
                    Rect::new(bx, bars.bottom - hg, bx + 4, bars.bottom),
                    Color::rgb(52, 211, 153),
                    135,
                );
            }
            if hb > 0 {
                surf.fill_rect_alpha(
                    Rect::new(bx, bars.bottom - hb, bx + 4, bars.bottom),
                    Color::rgb(56, 189, 248),
                    135,
                );
            }
            if hl > 0 {
                surf.fill_rect(
                    Rect::new(bx, bars.bottom - hl, bx + 4, (bars.bottom - hl + 2).min(bars.bottom)),
                    Color::rgb(236, 244, 255),
                );
            }
        }
    }

    fn draw_slider(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        slider: ToneSlider,
        value: i32,
        rects: crate::engine::SliderRects,
        focused: bool,
        hovered: Option<Hit>,
        pal: &UiPalette,
    ) {
        let (lo, hi, _) = slider.range();
        let lbl_y = rects.track.top - 16;
        let clip_row = Rect::new(588, lbl_y, 806, rects.track.bottom + 2);
        if focused {
            let focus_box = Rect::new(586, lbl_y - 1, 808, rects.track.bottom + 1);
            surf.draw_rounded_outline(focus_box, 4, pal.accent);
        }
        fonts::draw_text(
            surf,
            font,
            if focused { Weight::Bold } else { Weight::Regular },
            12,
            590,
            lbl_y,
            slider.label(),
            if focused { pal.accent } else { pal.text },
            clip_row,
        );
        let val_str = if value > 0 {
            format!("+{}", value)
        } else {
            format!("{}", value)
        };
        let vw = fonts::text_width(Weight::Bold, 12, &val_str);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            804 - vw,
            lbl_y,
            &val_str,
            if value != 0 { pal.accent } else { pal.muted },
            clip_row,
        );

        draw_pill(
            surf,
            font,
            rects.minus,
            "-",
            false,
            hovered == Some(Hit::SliderMinus(slider)),
            false,
            value > lo,
            pal,
        );
        draw_pill(
            surf,
            font,
            rects.plus,
            "+",
            false,
            hovered == Some(Hit::SliderPlus(slider)),
            false,
            value < hi,
            pal,
        );

        // Slider groove
        let cy = (rects.track.top + rects.track.bottom) / 2;
        let groove = Rect::new(rects.track.left + 4, cy - 3, rects.track.right - 4, cy + 3);
        surf.fill_rounded_rect(groove, 3, pal.inset);
        surf.draw_rounded_outline(groove, 3, if focused { pal.accent } else { pal.line });

        let gw = groove.width().max(1);
        let zero_x = groove.left + ((0 - lo) * gw) / (hi - lo);
        let val_x = groove.left + ((value - lo) * gw) / (hi - lo);

        // Active fill between 0 and current value
        let fill_l = zero_x.min(val_x);
        let fill_r = zero_x.max(val_x);
        if fill_r > fill_l {
            surf.fill_rect(Rect::new(fill_l, cy - 2, fill_r, cy + 2), pal.violet);
        }
        // Center zero tick
        surf.fill_rect(Rect::new(zero_x, groove.top - 2, zero_x + 1, groove.bottom + 2), pal.muted);
        // Thumb knob
        let knob_color = if focused || hovered == Some(Hit::SliderTrack(slider)) {
            Color::rgb(255, 255, 255)
        } else {
            pal.accent
        };
        surf.fill_circle(val_x, cy, 6, knob_color, rects.track);
        surf.fill_circle(val_x, cy, 3, pal.inset, rects.track);
    }

    fn draw_app(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &AppState,
        hovered: Option<Hit>,
    ) {
        let l = layout();
        let pal = ui_palette();
        let filtered = state.filtered_indices();
        let has_filter = !state.filter_text.is_empty();
        let mut surf = client.surface_mut(win);

        widgets::draw_window_frame(
            &mut surf,
            font,
            "ImgBatch - Batch Image Processor & Converter",
            win.active,
            true,
        );

        // --------------------------------------------------------------------
        // Top Toolbar
        // --------------------------------------------------------------------
        surf.fill_rounded_rect(l.toolbar, 7, pal.panel);
        surf.draw_rounded_outline(l.toolbar, 7, pal.line);

        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            12,
            16,
            46,
            "Preset:",
            pal.muted,
            l.toolbar,
        );
        for (i, &preset) in Preset::ALL.iter().enumerate() {
            draw_pill(
                &mut surf,
                font,
                l.preset_btns[i],
                preset.label(),
                state.config.preset == Some(preset),
                hovered == Some(Hit::Preset(preset)),
                false,
                true,
                &pal,
            );
        }
        draw_pill(
            &mut surf,
            font,
            l.reset_btn,
            "Reset",
            false,
            hovered == Some(Hit::Reset),
            false,
            true,
            &pal,
        );

        draw_pill(
            &mut surf,
            font,
            l.scan_btn,
            "Scan /home",
            false,
            hovered == Some(Hit::ScanHome),
            false,
            true,
            &pal,
        );
        draw_pill(
            &mut surf,
            font,
            l.toggle_all_btn,
            "Toggle All",
            false,
            hovered == Some(Hit::ToggleAll),
            false,
            !filtered.is_empty(),
            &pal,
        );
        draw_pill(
            &mut surf,
            font,
            l.export_btn,
            "Export Batch",
            false,
            hovered == Some(Hit::ExportBatch),
            true,
            state.enabled_count() > 0,
            &pal,
        );

        // --------------------------------------------------------------------
        // Left Panel: Batch Queue + Filter Input
        // --------------------------------------------------------------------
        surf.fill_rounded_rect(l.queue_panel, 7, pal.panel);
        surf.draw_rounded_outline(
            l.queue_panel,
            7,
            if state.focus == FocusArea::QueueList { pal.accent } else { pal.line },
        );

        let q_title = format!("QUEUE ({}/{})", state.enabled_count(), state.queue.len());
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            12,
            16,
            83,
            &q_title,
            pal.accent,
            l.queue_header,
        );
        if filtered.len() > QUEUE_VISIBLE_ROWS {
            let page = format!(
                "{}-{}",
                state.scroll + 1,
                (state.scroll + QUEUE_VISIBLE_ROWS).min(filtered.len())
            );
            let pw = fonts::text_width(Weight::Regular, 12, &page);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                12,
                (l.queue_scroll_up.left - pw - 4).max(122),
                83,
                &page,
                pal.muted,
                l.queue_panel,
            );
            draw_pill(
                &mut surf,
                font,
                l.queue_scroll_up,
                "^",
                false,
                hovered == Some(Hit::QueueScrollUp),
                false,
                state.scroll > 0,
                &pal,
            );
            draw_pill(
                &mut surf,
                font,
                l.queue_scroll_down,
                "v",
                false,
                hovered == Some(Hit::QueueScrollDown),
                false,
                state.scroll + QUEUE_VISIBLE_ROWS < filtered.len(),
                &pal,
            );
        }

        // Queue Filter textbox
        let filter_focused = state.focus == FocusArea::QueueFilter;
        let filter_border = if filter_focused {
            pal.accent
        } else if hovered == Some(Hit::FilterBox) {
            Color::rgb(96, 132, 180)
        } else {
            pal.line
        };
        surf.fill_rounded_rect(l.filter_box, 5, pal.inset);
        surf.draw_rounded_outline(l.filter_box, 5, filter_border);
        if filter_focused {
            let inner = Rect::new(
                l.filter_box.left + 1,
                l.filter_box.top + 1,
                l.filter_box.right - 1,
                l.filter_box.bottom - 1,
            );
            surf.draw_rounded_outline(inner, 4, pal.accent);
        }
        let filter_text_right = if has_filter {
            l.filter_clear_btn.left - 4
        } else {
            l.filter_box.right - 6
        };
        let filter_clip = Rect::new(
            l.filter_box.left + 6,
            l.filter_box.top + 2,
            filter_text_right,
            l.filter_box.bottom - 2,
        );
        let filter_ty = l.filter_box.top + (l.filter_box.height() - FONT_H) / 2;
        if state.filter_text.is_empty() {
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                12,
                l.filter_box.left + 8,
                filter_ty,
                "Filter queue (Ctrl+F)...",
                pal.muted,
                filter_clip,
            );
            if filter_focused {
                surf.fill_rect(
                    Rect::new(
                        l.filter_box.left + 7,
                        l.filter_box.top + 5,
                        l.filter_box.left + 9,
                        l.filter_box.bottom - 5,
                    ),
                    pal.accent,
                );
            }
        } else {
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                12,
                l.filter_box.left + 8,
                filter_ty,
                &state.filter_text,
                pal.text,
                filter_clip,
            );
            if filter_focused {
                let tw = fonts::text_width(Weight::Regular, 12, &state.filter_text);
                let cx = (l.filter_box.left + 8 + tw + 1).min(filter_text_right - 2);
                surf.fill_rect(
                    Rect::new(cx, l.filter_box.top + 5, cx + 2, l.filter_box.bottom - 5),
                    pal.accent,
                );
            }
            draw_pill(
                &mut surf,
                font,
                l.filter_clear_btn,
                "x",
                false,
                hovered == Some(Hit::FilterClear),
                false,
                true,
                &pal,
            );
        }

        if filtered.is_empty() {
            let empty_area = Rect::new(14, 140, 208, 416);
            let msg1 = if state.queue.is_empty() {
                "Queue is empty"
            } else {
                "No matching images"
            };
            let msg2 = if state.queue.is_empty() {
                "Click + Sample or Scan"
            } else {
                "Press Esc to clear filter"
            };
            let w1 = fonts::text_width(Weight::Bold, 12, msg1);
            let w2 = fonts::text_width(Weight::Regular, 12, msg2);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                empty_area.left + (empty_area.width() - w1) / 2,
                224,
                msg1,
                pal.muted,
                empty_area,
            );
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Regular,
                12,
                empty_area.left + (empty_area.width() - w2) / 2,
                244,
                msg2,
                pal.muted,
                empty_area,
            );
        } else {
            for row_i in 0..QUEUE_VISIBLE_ROWS {
                let Some(&idx) = filtered.get(state.scroll + row_i) else {
                    break;
                };
                let item = &state.queue[idx];
                let r = l.queue_rows[row_i];
                let chk = l.queue_checks[row_i];
                let is_sel = idx == state.selected;
                let is_hov =
                    hovered == Some(Hit::QueueRow(idx)) || hovered == Some(Hit::QueueCheck(idx));

                let row_bg = if is_sel {
                    Color::rgb(38, 56, 84)
                } else if is_hov {
                    Color::rgb(30, 42, 62)
                } else {
                    pal.inset
                };
                let row_border = if is_sel { pal.accent } else { pal.line };
                surf.fill_rounded_rect(r, 5, row_bg);
                surf.draw_rounded_outline(r, 5, row_border);
                if is_sel && state.focus == FocusArea::QueueList {
                    surf.fill_rect(
                        Rect::new(r.left + 1, r.top + 5, r.left + 4, r.bottom - 5),
                        pal.accent,
                    );
                }

                // Checkbox
                let box_r = Rect::from_xywh(chk.left + 2, chk.top + 2, 16, 16);
                surf.fill_rounded_rect(
                    box_r,
                    3,
                    if item.enabled { pal.violet_bg } else { pal.panel },
                );
                surf.draw_rounded_outline(
                    box_r,
                    3,
                    if item.enabled { pal.violet } else { pal.line },
                );
                if item.enabled {
                    // Crisp checkmark glyph
                    surf.fill_rect(Rect::from_xywh(box_r.left + 4, box_r.top + 8, 3, 2), pal.emerald);
                    surf.fill_rect(Rect::from_xywh(box_r.left + 6, box_r.top + 10, 2, 2), pal.emerald);
                    surf.fill_rect(Rect::from_xywh(box_r.left + 8, box_r.top + 7, 2, 3), pal.emerald);
                    surf.fill_rect(Rect::from_xywh(box_r.left + 10, box_r.top + 5, 2, 3), pal.emerald);
                }

                // Live 28x28 color thumbnail
                let thumb_box = Rect::from_xywh(42, r.top + 8, 28, 28);
                surf.fill_rect(thumb_box, Color::rgb(12, 16, 24));
                let fit_t = fit_rect_centered(thumb_box, item.thumb.width, item.thumb.height, 1);
                blit_image_fit(&mut surf, &item.thumb, fit_t, thumb_box);
                surf.draw_rect_outline(thumb_box, pal.line, 1);

                // Filename + dimensions / export status
                let text_clip = Rect::new(75, r.top + 2, r.right - 5, r.bottom - 2);
                fonts::draw_text(
                    &mut surf,
                    font,
                    if is_sel { Weight::Bold } else { Weight::Regular },
                    12,
                    76,
                    r.top + 5,
                    &item.name,
                    if item.enabled { pal.text } else { pal.muted },
                    text_clip,
                );
                let (ow, oh) = state.config.output_dims(item.image.width, item.image.height);
                let (sub, sub_col) = if let Some(exp_b) = item.last_export_bytes {
                    (
                        format!("OK {} {}", state.config.format.label(), format_bytes(exp_b)),
                        pal.emerald,
                    )
                } else {
                    (
                        format!("{}x{} -> {}x{}", item.image.width, item.image.height, ow, oh),
                        pal.muted,
                    )
                };
                fonts::draw_text(
                    &mut surf,
                    font,
                    Weight::Regular,
                    12,
                    76,
                    r.top + 22,
                    &sub,
                    sub_col,
                    text_clip,
                );
            }
        }

        // Queue Summary card
        surf.fill_rounded_rect(l.queue_summary, 5, pal.inset);
        surf.draw_rounded_outline(l.queue_summary, 5, pal.line);
        let raw_tot = state.total_source_bytes();
        let est_tot = state.estimated_batch_bytes();
        let pct = savings_pct(raw_tot, est_tot);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            12,
            l.queue_summary.left + 8,
            l.queue_summary.top + 6,
            &format!("Raw In:  {}", format_bytes(raw_tot)),
            pal.muted,
            l.queue_summary,
        );
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            12,
            l.queue_summary.left + 8,
            l.queue_summary.top + 23,
            &format!("Est Out: {}", format_bytes(est_tot)),
            pal.text,
            l.queue_summary,
        );
        let delta_str = if pct <= 0 {
            format!("Batch Delta: {}%", pct)
        } else {
            format!("Batch Delta: +{}%", pct)
        };
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Bold,
            12,
            l.queue_summary.left + 8,
            l.queue_summary.top + 40,
            &delta_str,
            if pct <= 0 { pal.emerald } else { pal.amber },
            l.queue_summary,
        );

        draw_pill(
            &mut surf,
            font,
            l.add_sample_btn,
            "+ Sample",
            false,
            hovered == Some(Hit::AddSample),
            false,
            true,
            &pal,
        );
        draw_pill(
            &mut surf,
            font,
            l.remove_btn,
            "Remove",
            false,
            hovered == Some(Hit::RemoveItem),
            false,
            !filtered.is_empty(),
            &pal,
        );

        // --------------------------------------------------------------------
        // Center Panel: Preview + Metrics + Histogram
        // --------------------------------------------------------------------
        surf.fill_rounded_rect(l.center_panel, 7, pal.panel);
        surf.draw_rounded_outline(
            l.center_panel,
            7,
            if state.focus == FocusArea::Preview { pal.accent } else { pal.line },
        );

        for (i, &mode) in ViewMode::ALL.iter().enumerate() {
            draw_pill(
                &mut surf,
                font,
                l.view_tabs[i],
                mode.label(),
                state.view_mode == mode,
                hovered == Some(Hit::ViewTab(mode)),
                false,
                true,
                &pal,
            );
        }

        if let Some(prev) = &state.preview {
            let badge = format!(
                "{}x{} {}",
                prev.processed.width,
                prev.processed.height,
                state.config.format.label()
            );
            let bw = fonts::text_width(Weight::Bold, 12, &badge);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                l.center_panel.right - bw - 10,
                88,
                &badge,
                pal.violet,
                l.center_panel,
            );
        }

        draw_preview_canvas(&mut surf, font, state, &l, &pal);

        // Metrics comparison bar
        surf.fill_rounded_rect(l.metrics_bar, 6, pal.inset);
        surf.draw_rounded_outline(l.metrics_bar, 6, pal.line);
        if let (Some(item), Some(prev)) = (state.selected_item(), &state.preview) {
            let c1 = l.metrics_c1;
            let c2 = l.metrics_c2;
            let c3 = l.metrics_c3;
            surf.fill_rect(Rect::new(c1.right, l.metrics_bar.top + 6, c1.right + 1, l.metrics_bar.bottom - 6), pal.line);
            surf.fill_rect(Rect::new(c2.right, l.metrics_bar.top + 6, c2.right + 1, l.metrics_bar.bottom - 6), pal.line);

            fonts::draw_text(&mut surf, font, Weight::Regular, 12, c1.left, l.metrics_bar.top + 2, "DIMENSIONS", pal.muted, c1);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                c1.left,
                l.metrics_bar.top + 18,
                &format!("{}x{} -> {}x{}", item.image.width, item.image.height, prev.processed.width, prev.processed.height),
                pal.text,
                c1,
            );

            fonts::draw_text(&mut surf, font, Weight::Regular, 12, c2.left + 4, l.metrics_bar.top + 2, "ENCODED SIZE", pal.muted, c2);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                c2.left + 4,
                l.metrics_bar.top + 18,
                &format!("{} {}", state.config.format.label(), format_bytes(prev.encoded_bytes)),
                pal.accent,
                c2,
            );

            let delta = savings_pct(item.source_bytes, prev.encoded_bytes);
            let dtext = if delta <= 0 {
                format!("{}%{}", delta, if prev.png_grayscale_opt { " G8" } else { "" })
            } else {
                format!("+{}%", delta)
            };
            fonts::draw_text(&mut surf, font, Weight::Regular, 12, c3.left + 4, l.metrics_bar.top + 2, "VS RAW RGB", pal.muted, c3);
            fonts::draw_text(
                &mut surf,
                font,
                Weight::Bold,
                12,
                c3.left + 4,
                l.metrics_bar.top + 18,
                &dtext,
                if delta <= 0 { pal.emerald } else { pal.amber },
                c3,
            );
        }

        draw_histogram(&mut surf, font, state, &l, &pal);

        // --------------------------------------------------------------------
        // Right Panel: Pipeline Inspector
        // --------------------------------------------------------------------
        surf.fill_rounded_rect(l.inspector_panel, 7, pal.panel);
        surf.draw_rounded_outline(
            l.inspector_panel,
            7,
            if matches!(state.focus, FocusArea::Tone(_)) { pal.accent } else { pal.line },
        );

        // Section 1: Resize & Transform
        fonts::draw_text(&mut surf, font, Weight::Bold, 12, 590, 84, "RESIZE & TRANSFORM", pal.accent, l.inspector_panel);
        for (i, &pct) in SCALES.iter().enumerate() {
            let lbl = format!("{}%", pct);
            draw_pill(
                &mut surf,
                font,
                l.scale_btns[i],
                &lbl,
                state.config.scale_pct == pct,
                hovered == Some(Hit::Scale(pct)),
                false,
                true,
                &pal,
            );
        }
        draw_pill(
            &mut surf,
            font,
            l.sampler_btn,
            if state.config.bilinear { "Bilinear" } else { "Nearest" },
            state.config.bilinear,
            hovered == Some(Hit::SamplerToggle),
            false,
            true,
            &pal,
        );
        let rot_lbl = if state.config.rotation == 0 {
            String::from("Rot 90")
        } else {
            format!("Rot {}d", state.config.rotation as u32 * 90)
        };
        draw_pill(
            &mut surf,
            font,
            l.rotate_btn,
            &rot_lbl,
            state.config.rotation != 0,
            hovered == Some(Hit::Rotate90),
            false,
            true,
            &pal,
        );
        draw_pill(
            &mut surf,
            font,
            l.flip_btn,
            "Flip H",
            state.config.flip_h,
            hovered == Some(Hit::FlipH),
            false,
            true,
            &pal,
        );

        surf.fill_rect(Rect::new(590, 193, 804, 194), pal.line);

        // Section 2: Filter Pipeline
        fonts::draw_text(&mut surf, font, Weight::Bold, 12, 590, 198, "FILTER PIPELINE", pal.violet, l.inspector_panel);
        for (i, &kind) in FilterKind::ALL.iter().enumerate() {
            draw_filter_chip(
                &mut surf,
                font,
                l.filter_btns[i],
                kind.label(),
                state.config.filter_enabled(kind),
                hovered == Some(Hit::Filter(kind)),
                &pal,
            );
        }

        surf.fill_rect(Rect::new(590, 281, 804, 282), pal.line);

        // Section 3: Tone Adjustments
        fonts::draw_text(&mut surf, font, Weight::Bold, 12, 590, 285, "TONE ADJUSTMENTS", pal.accent, l.inspector_panel);
        for (i, &slider) in ToneSlider::ALL.iter().enumerate() {
            draw_slider(
                &mut surf,
                font,
                slider,
                state.config.tone_value(slider),
                l.sliders[i],
                state.focus == FocusArea::Tone(slider),
                hovered,
                &pal,
            );
        }

        surf.fill_rect(Rect::new(590, 415, 804, 416), pal.line);

        // Section 4: Export Format
        fonts::draw_text(&mut surf, font, Weight::Bold, 12, 590, 420, "EXPORT FORMAT", pal.emerald, l.inspector_panel);
        for (i, &fmt) in ImageFormat::ALL.iter().enumerate() {
            draw_pill(
                &mut surf,
                font,
                l.format_btns[i],
                fmt.label(),
                state.config.format == fmt,
                hovered == Some(Hit::Format(fmt)),
                false,
                true,
                &pal,
            );
        }
        let is_png = state.config.format == ImageFormat::Png;
        let oxi_lbl = match state.config.format {
            ImageFormat::Png => {
                if state.config.oxi_opt {
                    "PNG: OxiOpt (Adaptive + G8)"
                } else {
                    "PNG: Fast (Sub Filter)"
                }
            }
            ImageFormat::Bmp => "BMP: 24-bit BI_RGB (Lossless)",
            ImageFormat::Ppm => "PPM: Binary P6 (Netpbm RGB)",
        };
        draw_pill(
            &mut surf,
            font,
            l.oxi_btn,
            oxi_lbl,
            is_png && state.config.oxi_opt,
            hovered == Some(Hit::OxiToggle),
            false,
            is_png,
            &pal,
        );
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            12,
            590,
            501,
            "Out: /home/.appdata/imgbatch/out/",
            pal.muted,
            l.pipeline_out_rect,
        );

        // --------------------------------------------------------------------
        // Bottom Status Bar
        // --------------------------------------------------------------------
        surf.fill_rounded_rect(l.status_bar, 5, pal.inset);
        surf.draw_rounded_outline(l.status_bar, 5, pal.line);

        let hints = "Tab:Focus  ^F:Find  [/]:Scale  ^S:Export";
        let hw = fonts::text_width(Weight::Regular, 12, hints);
        let status_clip_r = (l.status_bar.right - hw - 16).max(l.status_bar.left + 120);
        let status_clip = Rect::new(14, l.status_bar.top, status_clip_r, l.status_bar.bottom);
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            12,
            16,
            l.status_bar.top + 4,
            &state.status,
            pal.text,
            status_clip,
        );
        fonts::draw_text(
            &mut surf,
            font,
            Weight::Regular,
            12,
            l.status_bar.right - hw - 8,
            l.status_bar.top + 4,
            hints,
            pal.muted,
            l.status_bar,
        );

        drop(surf);
        let _ = client.commit_full(win);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        Window(i32, i32),
        Split,
        Slider(ToneSlider),
    }

    fn handle_click(state: &mut AppState, hit: Hit, px: i32, l: &Layout) -> bool {
        let ts = now_ms();
        let mut config_changed = true;
        match hit {
            Hit::Preset(p) => {
                state.apply_preset(p);
                let idx = Preset::ALL.iter().position(|&x| x == p).unwrap_or(0);
                state
                    .sem_log
                    .log_human(ts, NID_PRESET_BASE + idx as u32, "preset", p.label(), "click");
            }
            Hit::Reset => {
                state.reset_pipeline();
                state
                    .sem_log
                    .log_human(ts, NID_RESET, "reset", "Reset Pipeline", "neutral");
            }
            Hit::ScanHome => {
                state
                    .sem_log
                    .log_human(ts, NID_SCAN_HOME, "scan", "Scan /home", "click");
                scan_home_images(state, LogActor::Human);
                config_changed = false;
            }
            Hit::ToggleAll => {
                state.toggle_all_enabled();
                state.sem_log.log_human(
                    ts,
                    NID_TOGGLE_ALL,
                    "toggle_all",
                    "Toggle All",
                    &format!("{}/{}", state.enabled_count(), state.queue.len()),
                );
                config_changed = false;
            }
            Hit::ExportBatch => {
                state
                    .sem_log
                    .log_human(ts, NID_EXPORT_BATCH, "export", "Export Batch", "click");
                export_batch(state, LogActor::Human);
                config_changed = false;
            }
            Hit::QueueScrollUp => {
                state.scroll_queue(-1);
                state.sem_log.log_human(
                    ts,
                    NID_SCROLL_UP,
                    "scroll",
                    "Batch Queue List",
                    &format!("up offset={}", state.scroll),
                );
                config_changed = false;
            }
            Hit::QueueScrollDown => {
                state.scroll_queue(1);
                state.sem_log.log_human(
                    ts,
                    NID_SCROLL_DOWN,
                    "scroll",
                    "Batch Queue List",
                    &format!("down offset={}", state.scroll),
                );
                config_changed = false;
            }
            Hit::FilterBox => {
                state.set_focus(FocusArea::QueueFilter);
                state
                    .sem_log
                    .log_human(ts, NID_QUEUE_FILTER, "focus", "Queue Filter", "click");
                config_changed = false;
            }
            Hit::FilterClear => {
                state.clear_filter();
                state.focus = FocusArea::QueueList;
                state
                    .sem_log
                    .log_human(ts, NID_FILTER_CLEAR, "clear", "Queue Filter", "cleared");
                config_changed = false;
            }
            Hit::QueueCheck(idx) => {
                state.focus = FocusArea::QueueList;
                state.toggle_item_enabled(idx);
                let enabled = state.queue.get(idx).map(|q| q.enabled).unwrap_or(false);
                state.sem_log.log_human(
                    ts,
                    NID_QUEUE_CHECK_BASE,
                    "toggle",
                    "Queue Item",
                    &format!("idx={} enabled={}", idx, enabled),
                );
                config_changed = false;
            }
            Hit::QueueRow(idx) => {
                state.focus = FocusArea::QueueList;
                state.select_index(idx);
                let name = state
                    .selected_item()
                    .map(|q| q.name.clone())
                    .unwrap_or_default();
                state
                    .sem_log
                    .log_human(ts, NID_QUEUE_ITEM_BASE, "select", &name, &format!("idx={}", idx));
                config_changed = false;
            }
            Hit::AddSample => {
                state.focus = FocusArea::QueueList;
                state.add_extra_sample();
                state.sem_log.log_human(
                    ts,
                    NID_ADD_SAMPLE,
                    "queue.add",
                    "Add Sample",
                    &format!("len={}", state.queue.len()),
                );
                config_changed = false;
            }
            Hit::RemoveItem => {
                state.focus = FocusArea::QueueList;
                state.remove_selected();
                state.sem_log.log_human(
                    ts,
                    NID_REMOVE_ITEM,
                    "queue.remove",
                    "Remove Selected",
                    &format!("len={}", state.queue.len()),
                );
                config_changed = false;
            }
            Hit::ViewTab(mode) => {
                state.focus = FocusArea::Preview;
                state.set_view_mode(mode);
                let idx = ViewMode::ALL.iter().position(|&m| m == mode).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_VIEW_TAB_BASE + idx as u32,
                    "view",
                    mode.label(),
                    "select",
                );
            }
            Hit::ViewportSplit => {
                state.focus = FocusArea::Preview;
                if state.view_mode == ViewMode::Split {
                    state.set_split_from_x(px, l.viewport);
                } else {
                    state.set_view_mode(ViewMode::Split);
                    state.set_split_from_x(px, l.viewport);
                }
                state.sem_log.log_human(
                    ts,
                    NID_SPLIT_POS,
                    "split",
                    "Split Position (%)",
                    &format!("{}%", (state.split_permille + 5) / 10),
                );
            }
            Hit::Scale(pct) => {
                state.set_scale(pct);
                let idx = SCALES.iter().position(|&s| s == pct).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_SCALE_BASE + idx as u32,
                    "scale",
                    "Resize",
                    &format!("{}%", pct),
                );
            }
            Hit::SamplerToggle => {
                state.toggle_bilinear();
                state.sem_log.log_human(
                    ts,
                    NID_SAMPLER,
                    "sampler",
                    "Bilinear Sampler",
                    if state.config.bilinear { "bilinear" } else { "nearest" },
                );
            }
            Hit::Rotate90 => {
                state.rotate_90();
                state.sem_log.log_human(
                    ts,
                    NID_ROTATE,
                    "rotate",
                    "Rotate 90",
                    &format!("{}deg", (state.config.rotation as u32) * 90),
                );
            }
            Hit::FlipH => {
                state.toggle_flip_h();
                state.sem_log.log_human(
                    ts,
                    NID_FLIP_H,
                    "flip",
                    "Flip Horizontal",
                    if state.config.flip_h { "on" } else { "off" },
                );
            }
            Hit::Filter(f) => {
                state.toggle_filter(f);
                let idx = FilterKind::ALL.iter().position(|&x| x == f).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_FILTER_BASE + idx as u32,
                    "filter",
                    f.label(),
                    if state.config.filter_enabled(f) { "on" } else { "off" },
                );
            }
            Hit::SliderMinus(s) => {
                state.focus = FocusArea::Tone(s);
                state.nudge_tone(s, -1);
                let idx = ToneSlider::ALL.iter().position(|&t| t == s).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_TONE_BASE + (idx as u32) * 3,
                    "tone",
                    s.label(),
                    &format!("{}", state.config.tone_value(s)),
                );
            }
            Hit::SliderPlus(s) => {
                state.focus = FocusArea::Tone(s);
                state.nudge_tone(s, 1);
                let idx = ToneSlider::ALL.iter().position(|&t| t == s).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_TONE_BASE + (idx as u32) * 3 + 2,
                    "tone",
                    s.label(),
                    &format!("{}", state.config.tone_value(s)),
                );
            }
            Hit::SliderTrack(s) => {
                state.focus = FocusArea::Tone(s);
                let idx = ToneSlider::ALL.iter().position(|&t| t == s).unwrap_or(0);
                let val = slider_value_from_x(s, l.sliders[idx].track, px);
                state.set_tone(s, val);
                state.sem_log.log_human(
                    ts,
                    NID_TONE_BASE + (idx as u32) * 3 + 1,
                    "tone",
                    s.label(),
                    &format!("{}", val),
                );
            }
            Hit::Format(fmt) => {
                state.set_format(fmt);
                let idx = ImageFormat::ALL.iter().position(|&f| f == fmt).unwrap_or(0);
                state.sem_log.log_human(
                    ts,
                    NID_FORMAT_BASE + idx as u32,
                    "format",
                    fmt.label(),
                    "select",
                );
            }
            Hit::OxiToggle => {
                if state.config.format != ImageFormat::Png {
                    config_changed = false;
                }
                state.toggle_oxi_opt();
                state.sem_log.log_human(
                    ts,
                    NID_OXI_OPT,
                    "oxi",
                    "PNG OxiOpt",
                    if state.config.oxi_opt { "on" } else { "off" },
                );
            }
        }
        if config_changed {
            save_config(state, LogActor::Human);
        }
        true
    }

    fn handle_key(state: &mut AppState, vk: u16, mods: u32) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        // Global Ctrl shortcuts work regardless of active focus area
        if ctrl && !alt {
            match vk {
                0x53 => {
                    // Ctrl+S: Export Batch
                    state
                        .sem_log
                        .log_human(ts, NID_EXPORT_BATCH, "key.export", "Export Batch", "Ctrl+S");
                    export_batch(state, LogActor::Human);
                    return true;
                }
                0x46 => {
                    // Ctrl+F: Focus Queue Filter
                    state.set_focus(FocusArea::QueueFilter);
                    state
                        .sem_log
                        .log_human(ts, NID_QUEUE_FILTER, "key.focus", "Queue Filter", "Ctrl+F");
                    return true;
                }
                0x41 => {
                    // Ctrl+A: Toggle All queued items
                    state.toggle_all_enabled();
                    state
                        .sem_log
                        .log_human(ts, NID_TOGGLE_ALL, "key.toggle_all", "Toggle All", "Ctrl+A");
                    return true;
                }
                _ => return false,
            }
        }

        // Tab / Shift+Tab switches keyboard focus across panes/controls
        if vk == VK_TAB && !alt {
            state.cycle_focus(!shift);
            state
                .sem_log
                .log_human(ts, NID_APP_CTL, "key.focus", state.focus.label(), "Tab");
            return true;
        }

        // Focused text input: Queue Filter
        if state.focus == FocusArea::QueueFilter {
            match vk {
                VK_BACK => {
                    state.pop_filter_char();
                    state.sem_log.log_human(
                        ts,
                        NID_QUEUE_FILTER,
                        "edit",
                        "Queue Filter",
                        &state.filter_text.clone(),
                    );
                    return true;
                }
                VK_ESCAPE => {
                    if !state.filter_text.is_empty() {
                        state.clear_filter();
                        state
                            .sem_log
                            .log_human(ts, NID_QUEUE_FILTER, "clear", "Queue Filter", "Esc");
                    } else {
                        state.set_focus(FocusArea::QueueList);
                    }
                    return true;
                }
                VK_RETURN => {
                    state.set_focus(FocusArea::QueueList);
                    state.sem_log.log_human(
                        ts,
                        NID_QUEUE_FILTER,
                        "commit",
                        "Queue Filter",
                        &state.filter_text.clone(),
                    );
                    return true;
                }
                VK_UP => {
                    state.move_selection(-1);
                    return true;
                }
                VK_DOWN => {
                    state.move_selection(1);
                    return true;
                }
                _ => {
                    if !alt {
                        if let Some(ch) = vk_to_ascii(vk, mods) {
                            if (0x20..=0x7E).contains(&ch) {
                                state.push_filter_char(ch as char);
                                state.sem_log.log_human(
                                    ts,
                                    NID_QUEUE_FILTER,
                                    "edit",
                                    "Queue Filter",
                                    &state.filter_text.clone(),
                                );
                                return true;
                            }
                        }
                    }
                    return false;
                }
            }
        }

        match vk {
            VK_UP => {
                state.move_selection(-1);
                state.sem_log.log_human(
                    ts,
                    NID_QUEUE_SCROLL,
                    "key.nav",
                    "Batch Queue List",
                    &format!("sel={}", state.selected),
                );
                return true;
            }
            VK_DOWN => {
                state.move_selection(1);
                state.sem_log.log_human(
                    ts,
                    NID_QUEUE_SCROLL,
                    "key.nav",
                    "Batch Queue List",
                    &format!("sel={}", state.selected),
                );
                return true;
            }
            VK_LEFT => {
                if let FocusArea::Tone(slider) = state.focus {
                    state.nudge_tone(slider, -1);
                    save_config(state, LogActor::Human);
                    state.sem_log.log_human(
                        ts,
                        NID_TONE_BASE + 1,
                        "key.tone",
                        slider.label(),
                        &format!("{}", state.config.tone_value(slider)),
                    );
                } else {
                    state.set_split_permille(state.split_permille - 50);
                    save_config(state, LogActor::Human);
                    state.sem_log.log_human(
                        ts,
                        NID_SPLIT_POS,
                        "key.split",
                        "Split Position (%)",
                        &format!("{}%", (state.split_permille + 5) / 10),
                    );
                }
                return true;
            }
            VK_RIGHT => {
                if let FocusArea::Tone(slider) = state.focus {
                    state.nudge_tone(slider, 1);
                    save_config(state, LogActor::Human);
                    state.sem_log.log_human(
                        ts,
                        NID_TONE_BASE + 1,
                        "key.tone",
                        slider.label(),
                        &format!("{}", state.config.tone_value(slider)),
                    );
                } else {
                    state.set_split_permille(state.split_permille + 50);
                    save_config(state, LogActor::Human);
                    state.sem_log.log_human(
                        ts,
                        NID_SPLIT_POS,
                        "key.split",
                        "Split Position (%)",
                        &format!("{}%", (state.split_permille + 5) / 10),
                    );
                }
                return true;
            }
            VK_HOME => {
                match state.focus {
                    FocusArea::QueueList => {
                        let filtered = state.filtered_indices();
                        if let Some(&first) = filtered.first() {
                            state.select_index(first);
                        }
                    }
                    FocusArea::Preview => {
                        state.set_split_permille(150);
                        save_config(state, LogActor::Human);
                    }
                    FocusArea::Tone(slider) => {
                        let (lo, _, _) = slider.range();
                        state.set_tone(slider, lo);
                        save_config(state, LogActor::Human);
                    }
                    FocusArea::QueueFilter => {}
                }
                return true;
            }
            VK_END => {
                match state.focus {
                    FocusArea::QueueList => {
                        let filtered = state.filtered_indices();
                        if let Some(&last) = filtered.last() {
                            state.select_index(last);
                        }
                    }
                    FocusArea::Preview => {
                        state.set_split_permille(850);
                        save_config(state, LogActor::Human);
                    }
                    FocusArea::Tone(slider) => {
                        let (_, hi, _) = slider.range();
                        state.set_tone(slider, hi);
                        save_config(state, LogActor::Human);
                    }
                    FocusArea::QueueFilter => {}
                }
                return true;
            }
            VK_DELETE => {
                state.remove_selected();
                state
                    .sem_log
                    .log_human(ts, NID_REMOVE_ITEM, "key.remove", "Batch Queue List", "Del");
                return true;
            }
            VK_SPACE => {
                match state.focus {
                    FocusArea::Preview => {
                        let cur = ViewMode::ALL
                            .iter()
                            .position(|&m| m == state.view_mode)
                            .unwrap_or(0);
                        state.set_view_mode(ViewMode::ALL[(cur + 1) % ViewMode::ALL.len()]);
                        save_config(state, LogActor::Human);
                        state.sem_log.log_human(
                            ts,
                            NID_PREVIEW_SUMMARY,
                            "key.view",
                            state.view_mode.label(),
                            "Space",
                        );
                    }
                    FocusArea::Tone(slider) => {
                        state.set_tone(slider, 0);
                        save_config(state, LogActor::Human);
                    }
                    _ => {
                        state.toggle_item_enabled(state.selected);
                    }
                }
                return true;
            }
            VK_ESCAPE => {
                if !state.filter_text.is_empty() {
                    state.clear_filter();
                } else if state.focus != FocusArea::QueueList {
                    state.set_focus(FocusArea::QueueList);
                } else {
                    state.reset_pipeline();
                    save_config(state, LogActor::Human);
                    state
                        .sem_log
                        .log_human(ts, NID_RESET, "key.reset", "Reset Pipeline", "Esc");
                }
                return true;
            }
            VK_RETURN => {
                state
                    .sem_log
                    .log_human(ts, NID_EXPORT_BATCH, "key.export", "Export Batch", "Enter");
                export_batch(state, LogActor::Human);
                return true;
            }
            _ => {}
        }

        if alt {
            return false;
        }
        let Some(ch) = vk_to_ascii(vk, mods) else {
            return false;
        };
        let low = ch.to_ascii_lowercase();
        let mut save = true;
        match low {
            b'1' => state.set_view_mode(ViewMode::Split),
            b'2' => state.set_view_mode(ViewMode::SideBySide),
            b'3' => state.set_view_mode(ViewMode::After),
            b'4' => state.set_view_mode(ViewMode::Before),
            b'g' => state.toggle_filter(FilterKind::Grayscale),
            b's' => state.toggle_filter(FilterKind::Sepia),
            b'i' => state.toggle_filter(FilterKind::Invert),
            b'h' => state.toggle_filter(FilterKind::Sharpen),
            b'b' => state.toggle_filter(FilterKind::Blur),
            b'd' => state.toggle_filter(FilterKind::Edges),
            b'[' => state.step_scale(-1),
            b']' => state.step_scale(1),
            b'r' => state.rotate_90(),
            b'f' => state.toggle_flip_h(),
            b'p' => {
                let next = state.config.format.next();
                state.set_format(next);
            }
            b'o' => {
                scan_home_images(state, LogActor::Human);
                save = false;
            }
            b'e' => {
                export_batch(state, LogActor::Human);
                save = false;
            }
            b'0' => state.reset_pipeline(),
            b'a' => {
                state.add_extra_sample();
                save = false;
            }
            _ => return false,
        }
        state.sem_log.log_human(
            ts,
            NID_APP_CTL,
            "key.shortcut",
            "ImgBatch",
            &format!("'{}'", low as char),
        );
        if save {
            save_config(state, LogActor::Human);
        }
        true
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "ImgBatch")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        let l = layout();
        let mut state = AppState::new();
        load_saved_config(&mut state);

        let mut hovered: Option<Hit> = None;
        let mut drag: Option<DragMode> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_app(&mut client, &mut win, &font, &state, hovered);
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
                        let ts = now_ms();
                        let pre_tree = build_semantic_tree(&state, &l);
                        let mut effect = SemanticEffect::None;
                        let mut log = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("imgbatch"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) =
                                    handle_semantic_act_with_effect(&mut state, nid, action);
                                if outcome == SemanticOutcome::Ok {
                                    effect = eff;
                                }
                                outcome
                            },
                        );
                        let domain_log = core::mem::replace(&mut state.sem_log, log);
                        merge_semantic_log(&mut state.sem_log, &domain_log);
                        match effect {
                            SemanticEffect::None => {}
                            SemanticEffect::PersistConfig => {
                                save_config(&mut state, LogActor::Agent);
                            }
                            SemanticEffect::ScanHome => {
                                scan_home_images(&mut state, LogActor::Agent);
                            }
                            SemanticEffect::ExportBatch => {
                                export_batch(&mut state, LogActor::Agent);
                            }
                        }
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
                        if k.vk == VK_ESCAPE && drag.is_some() {
                            drag = None;
                            redraw = true;
                        } else {
                            redraw |= handle_key(&mut state, k.vk, k.modifiers);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let filtered = state.filtered_indices();
                            if let Some(hit) = hit_test(
                                &l,
                                p.x,
                                p.y,
                                state.scroll,
                                &filtered,
                                !state.filter_text.is_empty(),
                            ) {
                                redraw |= handle_click(&mut state, hit, p.x, &l);
                                drag = match hit {
                                    Hit::ViewportSplit => Some(DragMode::Split),
                                    Hit::SliderTrack(s) => Some(DragMode::Slider(s)),
                                    _ => None,
                                };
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
                            Some(DragMode::Split) => {
                                let prev = state.split_permille;
                                state.set_split_from_x(p.x, l.viewport);
                                if state.split_permille != prev {
                                    redraw = true;
                                }
                            }
                            Some(DragMode::Slider(s)) => {
                                let idx = ToneSlider::ALL.iter().position(|&t| t == s).unwrap_or(0);
                                let val = slider_value_from_x(s, l.sliders[idx].track, p.x);
                                if val != state.config.tone_value(s) {
                                    state.set_tone(s, val);
                                    redraw = true;
                                }
                            }
                            None => {
                                let filtered = state.filtered_indices();
                                let next_h = hit_test(
                                    &l,
                                    p.x,
                                    p.y,
                                    state.scroll,
                                    &filtered,
                                    !state.filter_text.is_empty(),
                                );
                                if next_h != hovered {
                                    hovered = next_h;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            let ts = now_ms();
                            match drag {
                                Some(DragMode::Slider(s)) => {
                                    save_config(&mut state, LogActor::Human);
                                    let idx = ToneSlider::ALL
                                        .iter()
                                        .position(|&t| t == s)
                                        .unwrap_or(0);
                                    state.sem_log.log_human(
                                        ts,
                                        NID_TONE_BASE + (idx as u32) * 3 + 1,
                                        "slider.commit",
                                        s.label(),
                                        &format!("{}", state.config.tone_value(s)),
                                    );
                                }
                                Some(DragMode::Split) => {
                                    save_config(&mut state, LogActor::Human);
                                    state.sem_log.log_human(
                                        ts,
                                        NID_SPLIT_POS,
                                        "split.commit",
                                        "Split Position (%)",
                                        &format!("{}%", (state.split_permille + 5) / 10),
                                    );
                                }
                                _ => {}
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if l.queue_panel.contains_point(p.x, p.y) {
                                let step = if p.wheel > 0 { -1 } else { 1 };
                                state.scroll_queue(step);
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_QUEUE_SCROLL,
                                    "wheel.scroll",
                                    "Batch Queue List",
                                    &format!("offset={}", state.scroll),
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
                draw_app(&mut client, &mut win, &font, &state, hovered);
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
        let l = engine::layout();
        let state = engine::AppState::new();
        println!("{}", semantic::schema_json(&state, &l));
    }
}
