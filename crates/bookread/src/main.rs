//! BookRead — Native FreeModOS `uitk` Rust eBook reader (.epub, .md, .txt)
//! with chapter sidebar, Light/Sepia/Dark themes, font sizing, bookmarks, search,
//! and persistent reading positions under `/home/.appdata/bookread/`.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod epub;
mod library;
mod semantic;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
    use uitk::{
        file_picker::{self, PickerMode, PickerRequest},
        fonts::{self, Weight},
        vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
    };
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        FocusZone, HitTarget, Layout, LineStyle, LocalFileEntry, PendingOsAction, ReaderState,
        ReadingTheme, SidebarTab, ThemePalette, FONT_SIZES, LIBRARY_BOOK_ROW_H,
        LIBRARY_SECTION_H, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::epub::{self, BookFormat};
    use crate::semantic;

    const APPDATA_ROOT: &str = "/home/.appdata";
    const APPDATA_DIR: &str = "/home/.appdata/bookread";
    const STATE_PATH: &str = "/home/.appdata/bookread/state.tsv";
    const MAX_BOOK_BYTES: usize = 4 * 1024 * 1024;
    const MAX_STATE_BYTES: usize = 256 * 1024;

    // ========================================================================
    // Safe FreeModOS File I/O Helpers (never panic!)
    // ========================================================================

    fn ensure_appdata_dir() {
        let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
        let _ = syscall::mkdir(APPDATA_DIR.as_bytes());
    }

    fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let fd = syscall::open(path.as_bytes(), abi::O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let remaining = max_bytes.saturating_sub(out.len());
            if remaining == 0 {
                break;
            }
            let chunk = remaining.min(buf.len());
            match syscall::read(fd, &mut buf[..chunk]) {
                Ok(0) => break,
                Ok(n) => out.extend_from_slice(&buf[..n]),
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(out)
    }

    fn write_file_bytes(path: &str, data: &[u8]) -> bool {
        ensure_appdata_dir();
        let flags = abi::O_CREAT | abi::O_WRONLY | abi::O_TRUNC;
        let Ok(fd) = syscall::open(path.as_bytes(), flags) else {
            return false;
        };
        let ok = userlib::io::write_all(fd, data).is_ok();
        let _ = syscall::close(fd);
        ok
    }

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn log_exit(state: &mut ReaderState, client: &mut GuiClient, wid: u32, reason: &str) {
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
            "bookread",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn load_persisted_state(state: &mut ReaderState) {
        if let Some(raw) = read_file_bounded(STATE_PATH, MAX_STATE_BYTES) {
            match core::str::from_utf8(&raw) {
                Ok(text) => {
                    state.deserialize_state(text);
                    let detail = format!("{}B", raw.len());
                    state
                        .sem_log
                        .log_file(now_ms(), LogActor::App, "state.load", STATE_PATH, &detail);
                }
                Err(_) => {
                    state.sem_log.log_error(
                        now_ms(),
                        0,
                        "state.load",
                        STATE_PATH,
                        "invalid UTF-8 state",
                    );
                }
            }
        }
    }

    fn save_persisted_state(state: &mut ReaderState) {
        if !state.dirty_persist {
            return;
        }
        let data = state.serialize_state();
        if write_file_bytes(STATE_PATH, data.as_bytes()) {
            let detail = format!("{}B", data.len());
            state
                .sem_log
                .log_file(now_ms(), LogActor::App, "state.save", STATE_PATH, &detail);
        } else {
            state
                .sem_log
                .log_error(now_ms(), 0, "state.save", STATE_PATH, "write failed");
        }
        state.dirty_persist = false;
    }

    fn classify_local_ext(name: &str) -> Option<BookFormat> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".epub") {
            Some(BookFormat::Epub)
        } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
            Some(BookFormat::Markdown)
        } else if lower.ends_with(".txt") {
            Some(BookFormat::PlainText)
        } else {
            None
        }
    }

    fn scan_local_files() -> Vec<LocalFileEntry> {
        let dirs = [
            "/home",
            "/home/Documents",
            "/home/Downloads",
            "/home/.appdata/bookread",
        ];
        let mut found: Vec<LocalFileEntry> = Vec::new();
        for dir in dirs {
            let Ok(fd) = syscall::open(dir.as_bytes(), abi::O_RDONLY | abi::O_DIRECTORY) else {
                continue;
            };
            let mut ent = abi::DirEntryEx::EMPTY;
            let mut seen = 0usize;
            while seen < 64 {
                match syscall::readdir_ex(fd, &mut ent) {
                    Ok(true) => {
                        seen += 1;
                        if ent.is_dir != 0 {
                            continue;
                        }
                        let name = String::from_utf8_lossy(ent.name_bytes()).into_owned();
                        if name.starts_with('.') {
                            continue;
                        }
                        if let Some(fmt) = classify_local_ext(&name) {
                            let full_path = format!("{dir}/{name}");
                            if !found.iter().any(|f| f.path == full_path) {
                                found.push(LocalFileEntry {
                                    path: full_path,
                                    name,
                                    size: ent.size,
                                    format: fmt,
                                });
                            }
                        }
                    }
                    _ => break,
                }
            }
            let _ = syscall::close(fd);
        }
        found.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        found
    }

    fn open_local_file(state: &mut ReaderState, path: &str) {
        let ts = now_ms();
        let Some(bytes) = read_file_bounded(path, MAX_BOOK_BYTES) else {
            state
                .sem_log
                .log_error(ts, semantic::NODE_BTN_PICK_FILE, "file.open", path, "read failed");
            state.status_msg = format!("Could not read {path}");
            return;
        };
        match epub::load_book_bytes(path, &bytes) {
            Ok(book) => {
                let detail = format!("{} ({} ch)", book.title, book.chapters.len());
                state
                    .sem_log
                    .log_file(ts, LogActor::App, "file.open", path, &detail);
                state.add_or_open_book(book);
                rebuild_layout_with_fonts(state);
                save_persisted_state(state);
            }
            Err(err) => {
                state
                    .sem_log
                    .log_error(ts, semantic::NODE_BTN_PICK_FILE, "file.open", path, &err);
                state.status_msg = format!("Open failed: {err}");
            }
        }
    }

    fn process_pending_os_action(state: &mut ReaderState) {
        let Some(action) = state.pending_os_action.take() else {
            return;
        };
        match action {
            PendingOsAction::ScanLocalFiles => {
                state.local_files = scan_local_files();
                state.clamp_sidebar_cursor();
                let detail = format!("{} local files", state.local_files.len());
                state
                    .sem_log
                    .log_file(now_ms(), LogActor::App, "file.scan", "/home", &detail);
                if state.sidebar_tab == SidebarTab::Library {
                    state.status_msg = format!(
                        "Library: {} books, {} local files",
                        state.books.len(),
                        state.local_files.len()
                    );
                }
            }
            PendingOsAction::PickFile => {
                let req = PickerRequest {
                    mode: PickerMode::Open,
                    start_dir: "/home",
                    filter_exts: "epub,md,txt",
                    default_name: "",
                };
                match file_picker::pick_file(&req) {
                    Ok(Some(chosen)) => open_local_file(state, &chosen),
                    Ok(None) => {
                        state.sem_log.log_human(
                            now_ms(),
                            semantic::NODE_BTN_PICK_FILE,
                            "file.pick",
                            "File Picker",
                            "cancelled",
                        );
                        state.status_msg = String::from("File open cancelled");
                    }
                    Err(_) => {
                        state.local_files = scan_local_files();
                        state.sem_log.log_error(
                            now_ms(),
                            semantic::NODE_BTN_PICK_FILE,
                            "file.pick",
                            "/home",
                            "picker unavailable, fell back to scan",
                        );
                        state.status_msg = String::from("Scanned /home for local books");
                    }
                }
            }
            PendingOsAction::OpenLocalFile(path) => {
                open_local_file(state, &path);
            }
        }
    }

    fn rebuild_layout_with_fonts(state: &mut ReaderState) {
        state.rebuild_layout(|bold, px, s| {
            let weight = if bold { Weight::Bold } else { Weight::Regular };
            fonts::text_width(weight, px, s)
        });
    }

    // ========================================================================
    // Drawing Helpers
    // ========================================================================

    fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
        if max_w <= 8 || fonts::text_width(weight, px, text) <= max_w {
            return String::from(text);
        }
        let ell = "...";
        let ell_w = fonts::text_width(weight, px, ell);
        if ell_w >= max_w {
            return String::new();
        }
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            if fonts::text_width(weight, px, &next) + ell_w > max_w {
                break;
            }
            out = next;
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push_str(ell);
        out
    }

    #[inline]
    fn draw_text_in_row(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        weight: Weight,
        px: u16,
        x: i32,
        row_top: i32,
        row_h: i32,
        text: &str,
        color: Color,
        clip: Rect,
    ) -> i32 {
        let cell_top = row_top + (row_h - FONT_H) / 2;
        fonts::draw_text(surf, font, weight, px, x, cell_top, text, color, clip)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_btn(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        enabled: bool,
        p: &ThemePalette,
        swatch: Option<Color>,
    ) {
        let bg = if !enabled {
            p.chrome_bg
        } else if active {
            p.btn_active
        } else if hovered {
            p.btn_hover
        } else {
            p.btn_bg
        };
        let border = if active && enabled { p.accent } else { p.line };
        let fg = if !enabled {
            p.muted
        } else if active {
            p.btn_active_text
        } else {
            p.ink
        };
        surf.fill_rounded_rect(rect, 6, bg);
        surf.draw_rounded_outline(rect, 6, border);

        let weight = if active && enabled {
            Weight::Bold
        } else {
            Weight::Regular
        };
        let tw = fonts::text_width(weight, 12, label);
        if let Some(sw) = swatch {
            let total_w = 10 + 5 + tw;
            let start_x = rect.left + ((rect.width() - total_w) / 2).max(4);
            let cy = (rect.top + rect.bottom) / 2;
            let ring = if active { p.btn_active_text } else { p.line };
            surf.fill_circle(start_x + 4, cy, 5, ring, rect);
            surf.fill_circle(start_x + 4, cy, 4, sw, rect);
            draw_text_in_row(
                surf,
                font,
                weight,
                12,
                start_x + 13,
                rect.top,
                rect.height(),
                label,
                fg,
                rect,
            );
        } else {
            let tx = rect.left + ((rect.width() - tw) / 2).max(3);
            draw_text_in_row(
                surf,
                font,
                weight,
                12,
                tx,
                rect.top,
                rect.height(),
                label,
                fg,
                rect,
            );
        }
    }

    fn draw_bookmark_icon(surf: &mut SurfaceMut<'_>, x: i32, y: i32, filled: bool, color: Color) {
        // 8x11 notched ribbon icon
        if filled {
            surf.fill_rect(Rect::from_xywh(x, y, 8, 9), color);
            surf.fill_rect(Rect::from_xywh(x, y + 9, 3, 2), color);
            surf.fill_rect(Rect::from_xywh(x + 5, y + 9, 3, 2), color);
            surf.fill_rect(Rect::from_xywh(x, y + 11, 2, 1), color);
            surf.fill_rect(Rect::from_xywh(x + 6, y + 11, 2, 1), color);
        } else {
            surf.fill_rect(Rect::from_xywh(x, y, 8, 1), color);
            surf.fill_rect(Rect::from_xywh(x, y, 1, 11), color);
            surf.fill_rect(Rect::from_xywh(x + 7, y, 1, 11), color);
            surf.put_rgb(x + 1, y + 10, color);
            surf.put_rgb(x + 2, y + 9, color);
            surf.put_rgb(x + 3, y + 8, color);
            surf.put_rgb(x + 4, y + 8, color);
            surf.put_rgb(x + 5, y + 9, color);
            surf.put_rgb(x + 6, y + 10, color);
        }
    }

    fn draw_mini_book_cover(
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        accent_rgb: (u8, u8, u8),
        badge: &str,
        font: &Font8x16<'_>,
    ) {
        let base = Color::rgb(accent_rgb.0, accent_rgb.1, accent_rgb.2);
        let spine = Color::rgb(
            accent_rgb.0.saturating_sub(36),
            accent_rgb.1.saturating_sub(36),
            accent_rgb.2.saturating_sub(36),
        );
        let gold = Color::rgb(253, 230, 138);
        surf.fill_rounded_rect(rect, 5, base);
        surf.fill_rect(Rect::new(rect.left, rect.top + 2, rect.left + 7, rect.bottom - 2), spine);
        surf.fill_rect(Rect::new(rect.left + 7, rect.top + 1, rect.left + 8, rect.bottom - 1), gold);
        surf.fill_rect(
            Rect::new(rect.left + 12, rect.top + 12, rect.right - 6, rect.top + 14),
            gold,
        );
        surf.fill_rect(
            Rect::new(rect.left + 12, rect.top + 18, rect.right - 12, rect.top + 20),
            Color::rgb(255, 255, 255),
        );
        surf.draw_rounded_outline(rect, 5, Color::rgb(255, 240, 200));
        let short = if badge.len() > 4 { &badge[..4] } else { badge };
        let bw = fonts::text_width(Weight::Bold, 12, short);
        let bx = rect.left + 7 + ((rect.width() - 7 - bw) / 2).max(2);
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            bx,
            rect.bottom - 22,
            18,
            short,
            Color::rgb(255, 248, 225),
            rect,
        );
    }

    fn paint(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        active_win: bool,
        state: &ReaderState,
        hover: Option<HitTarget>,
    ) {
        let p = state.theme.palette();
        let l = state.layout();
        let book = state.current_book();
        let win_title = format!("BookRead — {}", book.title);

        widgets::draw_window_frame(surf, font, &win_title, active_win, true);

        // Fill client interior
        surf.fill_rect(
            Rect::new(1, crate::engine::TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1),
            p.page_surround,
        );

        // 1. Top Toolbar
        draw_toolbar(surf, font, &l, state, hover, &p);

        // 2. Left Sidebar (if open)
        if state.sidebar_open {
            draw_sidebar(surf, font, &l, state, hover, &p);
        }

        // 3. Reading Pane
        draw_reading_pane(surf, font, &l, state, hover, &p);

        // 4. Bottom Status Bar + Progress Bar
        draw_status_bar(surf, font, &l, state, &p);
    }

    fn draw_toolbar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        surf.fill_rect(l.toolbar, p.chrome_bg);
        surf.fill_rect(
            Rect::new(l.toolbar.left, l.toolbar.bottom - 1, l.toolbar.right, l.toolbar.bottom),
            p.line,
        );

        draw_pill_btn(
            surf,
            font,
            l.btn_toc,
            "TOC",
            state.sidebar_open,
            hover == Some(HitTarget::ToggleSidebar),
            true,
            p,
            None,
        );

        draw_pill_btn(
            surf,
            font,
            l.tab_chapters,
            "Chapters",
            state.sidebar_open && state.sidebar_tab == SidebarTab::Chapters,
            hover == Some(HitTarget::Tab(SidebarTab::Chapters)),
            true,
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.tab_bookmarks,
            "Bookmarks",
            state.sidebar_open && state.sidebar_tab == SidebarTab::Bookmarks,
            hover == Some(HitTarget::Tab(SidebarTab::Bookmarks)),
            true,
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.tab_library,
            "Library",
            state.sidebar_open && state.sidebar_tab == SidebarTab::Library,
            hover == Some(HitTarget::Tab(SidebarTab::Library)),
            true,
            p,
            None,
        );

        // Reading Theme Switcher (Light / Sepia / Dark) with authentic color swatches
        draw_pill_btn(
            surf,
            font,
            l.btn_theme_light,
            "Light",
            state.theme == ReadingTheme::Light,
            hover == Some(HitTarget::Theme(ReadingTheme::Light)),
            true,
            p,
            Some(Color::rgb(255, 255, 255)),
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_theme_sepia,
            "Sepia",
            state.theme == ReadingTheme::Sepia,
            hover == Some(HitTarget::Theme(ReadingTheme::Sepia)),
            true,
            p,
            Some(Color::rgb(245, 222, 179)),
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_theme_dark,
            "Dark",
            state.theme == ReadingTheme::Dark,
            hover == Some(HitTarget::Theme(ReadingTheme::Dark)),
            true,
            p,
            Some(Color::rgb(30, 41, 66)),
        );

        // Font size controls
        draw_pill_btn(
            surf,
            font,
            l.btn_font_down,
            "A-",
            false,
            hover == Some(HitTarget::FontDown),
            state.font_idx > 0,
            p,
            None,
        );
        surf.fill_rounded_rect(l.font_badge, 5, p.input_bg);
        surf.draw_rounded_outline(l.font_badge, 5, p.line);
        let sz_txt = format!("{}px", state.font_px());
        let sz_w = fonts::text_width(Weight::Bold, 12, &sz_txt);
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            l.font_badge.left + ((l.font_badge.width() - sz_w) / 2).max(2),
            l.font_badge.top,
            l.font_badge.height(),
            &sz_txt,
            p.ink,
            l.font_badge,
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_font_up,
            "A+",
            false,
            hover == Some(HitTarget::FontUp),
            state.font_idx + 1 < FONT_SIZES.len(),
            p,
            None,
        );

        // Bookmark toggle button with live ribbon icon (centered)
        let is_bm = state.current_bookmark_index().is_some();
        let bm_bg = if is_bm {
            p.btn_active
        } else if hover == Some(HitTarget::ToggleBookmark) {
            p.btn_hover
        } else {
            p.btn_bg
        };
        let bm_fg = if is_bm { p.btn_active_text } else { p.ink };
        let bm_lbl = if is_bm { "Saved" } else { "Mark" };
        let bm_wt = if is_bm { Weight::Bold } else { Weight::Regular };
        let bm_tw = fonts::text_width(bm_wt, 12, bm_lbl);
        let bm_total = 8 + 6 + bm_tw;
        let bm_sx = l.btn_bookmark.left + ((l.btn_bookmark.width() - bm_total) / 2).max(6);
        surf.fill_rounded_rect(l.btn_bookmark, 6, bm_bg);
        surf.draw_rounded_outline(l.btn_bookmark, 6, if is_bm { p.accent } else { p.line });
        draw_bookmark_icon(
            surf,
            bm_sx,
            l.btn_bookmark.top + 8,
            is_bm,
            if is_bm { Color::rgb(253, 224, 71) } else { p.accent },
        );
        draw_text_in_row(
            surf,
            font,
            bm_wt,
            12,
            bm_sx + 14,
            l.btn_bookmark.top,
            l.btn_bookmark.height(),
            bm_lbl,
            bm_fg,
            l.btn_bookmark,
        );

        // Open / Library shortcut button
        draw_pill_btn(
            surf,
            font,
            l.btn_open,
            "Open",
            false,
            hover == Some(HitTarget::OpenLibrary),
            true,
            p,
            None,
        );
    }

    fn draw_sidebar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        surf.fill_rect(l.sidebar, p.sidebar_bg);
        surf.fill_rect(
            Rect::new(l.sidebar.right - 1, l.sidebar.top, l.sidebar.right, l.sidebar.bottom),
            p.line,
        );

        match state.sidebar_tab {
            SidebarTab::Chapters => draw_chapters_tab(surf, font, l, state, hover, p),
            SidebarTab::Bookmarks => draw_bookmarks_tab(surf, font, l, state, hover, p),
            SidebarTab::Library => draw_library_tab(surf, font, l, state, hover, p),
        }
    }

    fn draw_chapters_tab(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        let book = state.current_book();

        // Book Summary Card
        surf.fill_rounded_rect(l.book_card, 8, p.sidebar_card);
        surf.draw_rounded_outline(l.book_card, 8, p.line);

        let cover = Rect::from_xywh(l.book_card.left + 8, l.book_card.top + 8, 44, 62);
        draw_mini_book_cover(surf, cover, book.accent_rgb, book.format.badge(), font);

        let meta_clip = Rect::new(
            cover.right + 10,
            l.book_card.top + 4,
            l.book_card.right - 8,
            l.book_card.bottom - 4,
        );
        let title_lines = crate::engine::wrap_text(&book.title, meta_clip.width(), |s| {
            fonts::text_width(Weight::Bold, 12, s)
        });
        for (ti, tline) in title_lines.iter().take(2).enumerate() {
            draw_text_in_row(
                surf,
                font,
                Weight::Bold,
                12,
                meta_clip.left,
                l.book_card.top + 6 + (ti as i32) * 15,
                15,
                tline,
                p.heading,
                meta_clip,
            );
        }
        draw_text_in_row(
            surf,
            font,
            Weight::Regular,
            12,
            meta_clip.left,
            l.book_card.top + 37,
            15,
            &book.author,
            p.muted,
            meta_clip,
        );
        let pct = state.book_progress_pct();
        let meta = format!(
            "Ch {}/{} • {}%",
            state.chapter_idx + 1,
            book.chapters.len(),
            pct
        );
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            meta_clip.left,
            l.book_card.top + 52,
            15,
            &meta,
            p.accent_text,
            meta_clip,
        );
        // Mini progress bar inside book card
        let pb = Rect::new(meta_clip.left, l.book_card.bottom - 9, meta_clip.right - 2, l.book_card.bottom - 5);
        surf.fill_rounded_rect(pb, 2, p.line);
        let fill_w = ((pb.width() as u32 * pct) / 100) as i32;
        if fill_w > 0 {
            surf.fill_rounded_rect(Rect::from_xywh(pb.left, pb.top, fill_w.max(4), pb.height()), 2, p.accent);
        }

        // In-book Search Box + < > buttons
        let is_search_focused = state.search_focused();
        surf.fill_rounded_rect(l.search_box, 6, p.input_bg);
        surf.draw_rounded_outline(
            l.search_box,
            6,
            if is_search_focused { p.accent } else { p.line },
        );
        if is_search_focused {
            let inner_ring = Rect::new(
                l.search_box.left + 1,
                l.search_box.top + 1,
                l.search_box.right - 1,
                l.search_box.bottom - 1,
            );
            surf.draw_rounded_outline(inner_ring, 5, p.accent);
        }
        let s_inner = Rect::new(
            l.search_box.left + 8,
            l.search_box.top + 2,
            l.search_box.right - 6,
            l.search_box.bottom - 2,
        );
        if state.search_query.is_empty() && !is_search_focused {
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                s_inner.left,
                s_inner.top,
                s_inner.height(),
                "Search in book...",
                p.muted,
                s_inner,
            );
        } else {
            let shown = if is_search_focused {
                format!("{}|", state.search_query)
            } else {
                state.search_query.clone()
            };
            let tw = fonts::text_width(Weight::Regular, 12, &shown);
            let tx = if tw > s_inner.width() {
                s_inner.right - tw
            } else {
                s_inner.left
            };
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                tx,
                s_inner.top,
                s_inner.height(),
                &shown,
                p.ink,
                s_inner,
            );
        }
        let has_hits = !state.search_hits.is_empty();
        draw_pill_btn(
            surf,
            font,
            l.search_prev,
            "<",
            false,
            hover == Some(HitTarget::SearchPrev),
            has_hits,
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.search_next,
            ">",
            false,
            hover == Some(HitTarget::SearchNext),
            has_hits,
            p,
            None,
        );

        // Chapter List
        let clip = l.chapter_list;
        let list_focused = state.focus == FocusZone::SidebarList;
        if list_focused {
            surf.draw_rounded_outline(clip, 6, p.accent);
        }
        for (idx, ch) in book.chapters.iter().enumerate() {
            let row = l.chapter_row_rect(idx, state.sidebar_scroll);
            if row.bottom <= clip.top || row.top >= clip.bottom {
                continue;
            }
            let vis = row.intersect(clip);
            let is_cur = idx == state.chapter_idx;
            let is_hov = hover == Some(HitTarget::ChapterRow(idx));
            let is_kbd = list_focused && state.sidebar_cursor == idx;
            if is_cur {
                surf.fill_rounded_rect(vis, 6, p.accent_soft);
                surf.fill_rounded_rect(
                    Rect::new(row.left, row.top + 5, row.left + 3, row.bottom - 5).intersect(clip),
                    1,
                    p.accent,
                );
            } else if is_hov || is_kbd {
                surf.fill_rounded_rect(vis, 6, p.btn_bg);
            }
            if is_kbd {
                surf.draw_rounded_outline(vis, 6, p.accent);
            }

            let num = format!("{:02}", idx + 1);
            draw_text_in_row(
                surf,
                font,
                Weight::Bold,
                12,
                row.left + 8,
                row.top,
                row.height(),
                &num,
                if is_cur { p.accent } else { p.muted },
                vis,
            );

            let has_bm = state.chapter_has_bookmark(idx);
            let title_clip = Rect::new(
                row.left + 27,
                row.top,
                row.right - if has_bm { 16 } else { 4 },
                row.bottom,
            )
            .intersect(clip);
            let title_w = if is_cur { Weight::Bold } else { Weight::Regular };
            let shown_title = fit_text_ellipsis(title_w, 12, &ch.title, title_clip.width());
            draw_text_in_row(
                surf,
                font,
                title_w,
                12,
                row.left + 27,
                row.top,
                row.height(),
                &shown_title,
                if is_cur { p.heading } else { p.ink },
                title_clip,
            );

            if has_bm {
                let cy = (row.top + row.bottom) / 2;
                surf.fill_circle(row.right - 10, cy, 3, p.ribbon, clip);
            }
        }
    }

    fn draw_bookmarks_tab(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        draw_pill_btn(
            surf,
            font,
            l.bm_add_btn,
            "+ Bookmark Current Page",
            true,
            hover == Some(HitTarget::AddBookmarkBtn),
            true,
            p,
            None,
        );

        let clip = l.bm_list;
        if state.focus == FocusZone::SidebarList {
            surf.draw_rounded_outline(clip, 6, p.accent);
        }
        if state.bookmarks.is_empty() {
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                clip.left + 12,
                clip.top + 16,
                20,
                "No bookmarks saved yet.",
                p.muted,
                clip,
            );
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                clip.left + 12,
                clip.top + 38,
                20,
                "Press B or click Mark above.",
                p.muted,
                clip,
            );
            return;
        }

        let list_focused = state.focus == FocusZone::SidebarList;
        for (idx, bm) in state.bookmarks.iter().enumerate() {
            let row = l.bookmark_row_rect(idx, state.sidebar_scroll);
            if row.bottom <= clip.top || row.top >= clip.bottom {
                continue;
            }
            let vis = row.intersect(clip);
            let is_hov = matches!(
                hover,
                Some(HitTarget::BookmarkJump(i)) | Some(HitTarget::BookmarkDelete(i)) if i == idx
            );
            let is_kbd = list_focused && state.sidebar_cursor == idx;
            surf.fill_rounded_rect(vis, 6, if is_hov || is_kbd { p.btn_hover } else { p.sidebar_card });
            surf.draw_rounded_outline(vis, 6, if is_kbd { p.accent } else { p.line });

            draw_bookmark_icon(surf, row.left + 8, row.top + 8, true, p.ribbon);
            let txt_clip = Rect::new(row.left + 22, row.top + 2, row.right - 26, row.bottom - 2).intersect(clip);
            let bm_ch = fit_text_ellipsis(Weight::Bold, 12, &bm.chapter_title, txt_clip.width());
            draw_text_in_row(
                surf,
                font,
                Weight::Bold,
                12,
                row.left + 22,
                row.top + 4,
                16,
                &bm_ch,
                p.heading,
                txt_clip,
            );
            let bm_bk = fit_text_ellipsis(Weight::Regular, 12, &bm.book_title, txt_clip.width());
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                row.left + 22,
                row.top + 20,
                14,
                &bm_bk,
                p.accent_text,
                txt_clip,
            );
            let ex_clip = Rect::new(row.left + 8, row.top + 34, row.right - 8, row.bottom - 2).intersect(clip);
            let bm_ex = fit_text_ellipsis(Weight::Regular, 12, &bm.excerpt, ex_clip.width());
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                row.left + 8,
                row.top + 35,
                16,
                &bm_ex,
                p.muted,
                ex_clip,
            );

            // Delete [x] target
            let del = l.bookmark_delete_rect(idx, state.sidebar_scroll);
            let del_hov = hover == Some(HitTarget::BookmarkDelete(idx));
            if del_hov {
                surf.fill_rounded_rect(del.intersect(clip), 4, p.danger);
            }
            draw_text_in_row(
                surf,
                font,
                Weight::Bold,
                12,
                del.left + 6,
                del.top,
                del.height(),
                "x",
                if del_hov { Color::rgb(255, 255, 255) } else { p.muted },
                del.intersect(clip),
            );
        }
    }

    fn draw_library_tab(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        draw_pill_btn(
            surf,
            font,
            l.lib_pick_btn,
            "Open File...",
            true,
            hover == Some(HitTarget::PickFileBtn),
            true,
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.lib_scan_btn,
            "Scan /home",
            false,
            hover == Some(HitTarget::RescanBtn),
            true,
            p,
            None,
        );

        let clip = l.lib_list;
        let list_focused = state.focus == FocusZone::SidebarList;
        if list_focused {
            surf.draw_rounded_outline(clip, 6, p.accent);
        }
        let mut y = clip.top - state.sidebar_scroll;

        // Section 1: Loaded / Built-in Books
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            clip.left + 6,
            y,
            LIBRARY_SECTION_H,
            "BOOKS ON SHELF",
            p.muted,
            clip,
        );
        y += LIBRARY_SECTION_H;

        for (i, book) in state.books.iter().enumerate() {
            let row = l.library_book_row_rect(i, state.sidebar_scroll);
            y += LIBRARY_BOOK_ROW_H;
            if row.bottom <= clip.top || row.top >= clip.bottom {
                continue;
            }
            let vis = row.intersect(clip);
            let is_cur = i == state.active_book;
            let is_hov = hover == Some(HitTarget::LibraryBook(i));
            let is_kbd = list_focused && state.sidebar_cursor == i;
            surf.fill_rounded_rect(
                vis,
                6,
                if is_cur {
                    p.accent_soft
                } else if is_hov || is_kbd {
                    p.btn_hover
                } else {
                    p.sidebar_card
                },
            );
            surf.draw_rounded_outline(vis, 6, if is_cur || is_kbd { p.accent } else { p.line });

            // Mini vertical book spine bar
            let spine = Rect::new(row.left + 6, row.top + 6, row.left + 12, row.bottom - 6).intersect(clip);
            surf.fill_rounded_rect(
                spine,
                2,
                Color::rgb(book.accent_rgb.0, book.accent_rgb.1, book.accent_rgb.2),
            );

            let tclip = Rect::new(row.left + 18, row.top + 2, row.right - 6, row.bottom - 2).intersect(clip);
            let bk_title = fit_text_ellipsis(Weight::Bold, 12, &book.title, tclip.width());
            draw_text_in_row(
                surf,
                font,
                Weight::Bold,
                12,
                row.left + 18,
                row.top + 4,
                16,
                &bk_title,
                p.heading,
                tclip,
            );
            let sub = format!(
                "{} • {} ch • {}%",
                book.author,
                book.chapters.len(),
                state.progress_pct_for_book(i)
            );
            let bk_sub = fit_text_ellipsis(Weight::Regular, 12, &sub, tclip.width());
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                row.left + 18,
                row.top + 23,
                16,
                &bk_sub,
                p.muted,
                tclip,
            );
        }

        y += 8;
        // Section 2: Discovered Local Files in /home
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            clip.left + 6,
            y,
            LIBRARY_SECTION_H,
            "LOCAL FILES (/home)",
            p.muted,
            clip,
        );
        y += LIBRARY_SECTION_H;

        if state.local_files.is_empty() {
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                clip.left + 6,
                y + 2,
                18,
                "No .epub/.md/.txt found yet.",
                p.muted,
                clip,
            );
            draw_text_in_row(
                surf,
                font,
                Weight::Regular,
                12,
                clip.left + 6,
                y + 22,
                18,
                "Use Open File or place in /home.",
                p.muted,
                clip,
            );
        } else {
            for (i, f) in state.local_files.iter().enumerate() {
                let row = l.library_file_row_rect(state.books.len(), i, state.sidebar_scroll);
                if row.bottom <= clip.top || row.top >= clip.bottom {
                    continue;
                }
                let vis = row.intersect(clip);
                let is_hov = hover == Some(HitTarget::LibraryLocalFile(i));
                let is_kbd = list_focused && state.sidebar_cursor == state.books.len() + i;
                surf.fill_rounded_rect(
                    vis,
                    6,
                    if is_hov || is_kbd { p.btn_hover } else { p.sidebar_card },
                );
                surf.draw_rounded_outline(vis, 6, if is_kbd { p.accent } else { p.line });

                let badge_rect = Rect::new(row.left + 6, row.top + 9, row.left + 44, row.top + 27);
                surf.fill_rounded_rect(badge_rect.intersect(clip), 4, p.accent_soft);
                let bt = f.format.badge();
                let bw = fonts::text_width(Weight::Bold, 12, bt);
                draw_text_in_row(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    badge_rect.left + ((badge_rect.width() - bw) / 2).max(2),
                    badge_rect.top,
                    badge_rect.height(),
                    bt,
                    p.accent_text,
                    badge_rect.intersect(clip),
                );

                let fclip = Rect::new(row.left + 50, row.top + 2, row.right - 6, row.bottom - 2).intersect(clip);
                draw_text_in_row(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    row.left + 50,
                    row.top + 3,
                    16,
                    &f.name,
                    p.ink,
                    fclip,
                );
                let kb = (f.size + 1023) / 1024;
                let info = format!("{kb} KB • {}", f.path);
                draw_text_in_row(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    row.left + 50,
                    row.top + 19,
                    16,
                    &info,
                    p.muted,
                    fclip,
                );
            }
        }
    }

    fn draw_reading_pane(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        hover: Option<HitTarget>,
        p: &ThemePalette,
    ) {
        surf.fill_rect(l.reading_pane, p.page_surround);

        // Elevated Reading Page Card
        surf.fill_rounded_rect(l.page_card, 10, p.page_bg);
        surf.draw_rounded_outline(l.page_card, 10, p.page_border);

        // Classic hanging Bookmark Ribbon if current reading spot is bookmarked
        if state.current_bookmark_index().is_some() {
            let rx = l.page_card.right - 34;
            let ry = l.page_card.top + 1;
            surf.fill_rect(Rect::from_xywh(rx, ry, 16, 22), p.ribbon);
            // Notched bottom tail
            for dy in 0..8 {
                let left_w = (8 - dy).max(0);
                surf.fill_rect(Rect::from_xywh(rx, ry + 22 + dy, left_w, 1), p.ribbon);
                surf.fill_rect(
                    Rect::from_xywh(rx + 16 - left_w, ry + 22 + dy, left_w, 1),
                    p.ribbon,
                );
            }
        }

        // Render visible wrapped lines
        let clip = l.page_text;
        let body_px = state.font_px();
        let h2_px = (body_px + 4).min(20);
        let h3_px = (body_px + 2).min(20);

        for line in &state.lines {
            let sy = clip.top + line.y - state.scroll_y;
            if sy + line.height <= clip.top || sy >= clip.bottom {
                continue;
            }

            // Highlight search match block
            if let Some(hb) = state.highlight_block {
                if line.block_idx == Some(hb) {
                    let hl = Rect::new(clip.left - 6, sy, clip.right + 6, sy + line.height).intersect(clip);
                    surf.fill_rounded_rect(hl, 4, p.match_bg);
                }
            }

            match line.style {
                LineStyle::ChapterKicker => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Bold,
                        12,
                        clip.left,
                        sy,
                        line.height,
                        &line.text,
                        p.accent,
                        clip,
                    );
                }
                LineStyle::ChapterTitle => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Bold,
                        20,
                        clip.left,
                        sy,
                        line.height,
                        &line.text,
                        p.heading,
                        clip,
                    );
                }
                LineStyle::ChapterRule => {
                    let rule = Rect::from_xywh(clip.left, sy + 4, 56, 3).intersect(clip);
                    surf.fill_rounded_rect(rule, 1, p.accent);
                }
                LineStyle::Heading2 => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Bold,
                        h2_px,
                        clip.left,
                        sy,
                        line.height,
                        &line.text,
                        p.heading,
                        clip,
                    );
                }
                LineStyle::Heading3 => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Bold,
                        h3_px,
                        clip.left,
                        sy,
                        line.height,
                        &line.text,
                        p.accent_text,
                        clip,
                    );
                }
                LineStyle::Paragraph => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Regular,
                        body_px,
                        clip.left,
                        sy,
                        line.height,
                        &line.text,
                        p.ink,
                        clip,
                    );
                }
                LineStyle::Quote => {
                    let bg = Rect::new(clip.left + 6, sy, clip.right - 4, sy + line.height).intersect(clip);
                    surf.fill_rect(bg, p.quote_bg);
                    let bar = Rect::new(clip.left + 6, sy, clip.left + 9, sy + line.height).intersect(clip);
                    surf.fill_rect(bar, p.accent);
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Regular,
                        body_px,
                        clip.left + 20,
                        sy,
                        line.height,
                        &line.text,
                        p.muted,
                        clip,
                    );
                }
                LineStyle::BulletFirst => {
                    let cy = sy + line.height / 2;
                    surf.fill_circle(clip.left + 7, cy, 3, p.accent, clip);
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Regular,
                        body_px,
                        clip.left + 18,
                        sy,
                        line.height,
                        &line.text,
                        p.ink,
                        clip,
                    );
                }
                LineStyle::BulletCont => {
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Regular,
                        body_px,
                        clip.left + 18,
                        sy,
                        line.height,
                        &line.text,
                        p.ink,
                        clip,
                    );
                }
                LineStyle::Code => {
                    let bg = Rect::new(clip.left + 4, sy, clip.right - 4, sy + line.height).intersect(clip);
                    surf.fill_rect(bg, p.code_bg);
                    surf.draw_text_8x16(
                        font,
                        clip.left + 12,
                        sy + (line.height - FONT_H) / 2,
                        &line.text,
                        p.accent_text,
                        None,
                        clip,
                    );
                }
                LineStyle::Rule => {
                    let tw = fonts::text_width(Weight::Regular, 14, &line.text);
                    let tx = clip.left + (clip.width() - tw) / 2;
                    draw_text_in_row(
                        surf,
                        font,
                        Weight::Regular,
                        14,
                        tx,
                        sy,
                        line.height,
                        &line.text,
                        p.muted,
                        clip,
                    );
                }
                LineStyle::Spacer => {}
            }
        }

        // Scrollbar
        surf.fill_rounded_rect(l.scrollbar, 4, p.chrome_bg);
        let max_s = state.max_scroll();
        let track_h = l.scrollbar.height().max(1);
        let thumb_h = if state.content_height <= 0 || max_s == 0 {
            track_h
        } else {
            ((track_h as i64 * state.viewport_height() as i64) / state.content_height as i64)
                .clamp(28, track_h as i64) as i32
        };
        let thumb_y = if max_s <= 0 {
            l.scrollbar.top
        } else {
            l.scrollbar.top
                + (((track_h - thumb_h) as i64 * state.scroll_y as i64) / max_s as i64) as i32
        };
        let thumb = Rect::new(l.scrollbar.left + 1, thumb_y, l.scrollbar.right - 1, thumb_y + thumb_h);
        surf.fill_rounded_rect(thumb, 3, p.accent);

        // Bottom Chapter & Page Navigation Strip
        let ch_count = state.current_book().chapters.len();
        draw_pill_btn(
            surf,
            font,
            l.btn_prev_ch,
            "< Prev Chapter",
            false,
            hover == Some(HitTarget::PrevChapter),
            state.chapter_idx > 0,
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_prev_pg,
            "Pg-",
            false,
            hover == Some(HitTarget::PrevPage),
            state.can_page_up(),
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_next_pg,
            "Pg+",
            false,
            hover == Some(HitTarget::NextPage),
            state.can_page_down(),
            p,
            None,
        );
        draw_pill_btn(
            surf,
            font,
            l.btn_next_ch,
            "Next Chapter >",
            false,
            hover == Some(HitTarget::NextChapter),
            state.chapter_idx + 1 < ch_count,
            p,
            None,
        );

        let (cur_pg, tot_pg) = state.page_numbers();
        let mid_label = format!(
            "Page {cur_pg} of {tot_pg}  •  Ch {} / {ch_count}",
            state.chapter_idx + 1
        );
        let mid_rect = l.page_nav_mid();
        let mw = fonts::text_width(Weight::Regular, 12, &mid_label);
        let mx = mid_rect.left + ((mid_rect.width() - mw) / 2).max(2);
        draw_text_in_row(
            surf,
            font,
            Weight::Regular,
            12,
            mx,
            mid_rect.top,
            mid_rect.height(),
            &mid_label,
            p.muted,
            mid_rect,
        );
    }

    fn draw_status_bar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        l: &Layout,
        state: &ReaderState,
        p: &ThemePalette,
    ) {
        // Continuous thin reading progress bar
        surf.fill_rect(l.progress_bar, p.line);
        let pct = state.book_progress_pct();
        let fill_w = ((l.progress_bar.width() as u32 * pct) / 100) as i32;
        if fill_w > 0 {
            surf.fill_rect(
                Rect::from_xywh(
                    l.progress_bar.left,
                    l.progress_bar.top,
                    fill_w,
                    l.progress_bar.height(),
                ),
                p.accent,
            );
        }

        surf.fill_rect(l.status_bar, p.status_bg);

        let left_txt = format!(
            "{}%  •  ~{} min left  •  {} bookmarks",
            pct,
            state.est_minutes_left(),
            state.bookmarks.len()
        );
        let left_clip = l.status_left();
        draw_text_in_row(
            surf,
            font,
            Weight::Bold,
            12,
            left_clip.left,
            left_clip.top,
            left_clip.height(),
            &left_txt,
            p.accent_text,
            left_clip,
        );

        let mid_clip = l.status_mid();
        draw_text_in_row(
            surf,
            font,
            Weight::Regular,
            12,
            mid_clip.left,
            mid_clip.top,
            mid_clip.height(),
            &state.status_msg,
            p.ink,
            mid_clip,
        );

        let hint = "Space:Page  N/P:Ch  B:Mark  T:Theme";
        let hw = fonts::text_width(Weight::Regular, 12, hint);
        let right_clip = l.status_right();
        let right_x = (l.status_bar.right - hw - 12).max(right_clip.left);
        draw_text_in_row(
            surf,
            font,
            Weight::Regular,
            12,
            right_x,
            right_clip.top,
            right_clip.height(),
            hint,
            p.muted,
            right_clip,
        );
    }

    // ========================================================================
    // Event Handling
    // ========================================================================

    fn handle_click(state: &mut ReaderState, target: HitTarget) -> bool {
        let ts = now_ms();
        if target != HitTarget::SearchBox && state.focus == FocusZone::SearchBox {
            state.focus = FocusZone::ReadingPane;
        }
        match target {
            HitTarget::ToggleSidebar => {
                state.toggle_sidebar();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_TOGGLE_SIDEBAR,
                    "sidebar.toggle",
                    "Toggle Sidebar",
                    if state.sidebar_open { "open" } else { "closed" },
                );
            }
            HitTarget::Tab(tab) => {
                state.set_tab(tab);
                let (nid, name) = match tab {
                    SidebarTab::Chapters => (semantic::NODE_TAB_CHAPTERS, "Chapters"),
                    SidebarTab::Bookmarks => (semantic::NODE_TAB_BOOKMARKS, "Bookmarks"),
                    SidebarTab::Library => {
                        state.local_files = scan_local_files();
                        state.status_msg = format!(
                            "Library: {} books, {} local files",
                            state.books.len(),
                            state.local_files.len()
                        );
                        (semantic::NODE_TAB_LIBRARY, "Library")
                    }
                };
                state.sem_log.log_human(ts, nid, "tab.select", name, "click");
            }
            HitTarget::Theme(theme) => {
                state.set_theme(theme);
                let nid = match theme {
                    ReadingTheme::Light => semantic::NODE_BTN_THEME_LIGHT,
                    ReadingTheme::Sepia => semantic::NODE_BTN_THEME_SEPIA,
                    ReadingTheme::Dark => semantic::NODE_BTN_THEME_DARK,
                };
                state
                    .sem_log
                    .log_human(ts, nid, "theme.set", theme.name(), "click");
            }
            HitTarget::FontDown => {
                state.decrease_font();
                let detail = format!("{}px", state.font_px());
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_FONT_DOWN,
                    "font.dec",
                    "Font Size",
                    &detail,
                );
            }
            HitTarget::FontUp => {
                state.increase_font();
                let detail = format!("{}px", state.font_px());
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_FONT_UP,
                    "font.inc",
                    "Font Size",
                    &detail,
                );
            }
            HitTarget::ToggleBookmark => {
                let added = state.toggle_bookmark();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_BOOKMARK_TOGGLE,
                    "bookmark.toggle",
                    "Bookmark Page",
                    if added { "added" } else { "removed" },
                );
            }
            HitTarget::OpenLibrary => {
                state.local_files = scan_local_files();
                state.set_tab(SidebarTab::Library);
                state.status_msg = format!(
                    "Library: {} books, {} local files",
                    state.books.len(),
                    state.local_files.len()
                );
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_OPEN_LIBRARY,
                    "library.open",
                    "Open Library",
                    &format!("{} files", state.local_files.len()),
                );
            }
            HitTarget::SearchBox => {
                state.focus = FocusZone::SearchBox;
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_INPUT_SEARCH,
                    "focus",
                    "Search in book",
                    "editing",
                );
            }
            HitTarget::SearchPrev => {
                state.search_prev();
                let st = state.status_msg.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_SEARCH_PREV,
                    "search.prev",
                    "Search in book",
                    &st,
                );
            }
            HitTarget::SearchNext => {
                state.search_next();
                let st = state.status_msg.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_SEARCH_NEXT,
                    "search.next",
                    "Search in book",
                    &st,
                );
            }
            HitTarget::ChapterRow(idx) => {
                state.select_chapter(idx);
                state.focus = FocusZone::ReadingPane;
                let title = state.current_chapter().title.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::chapter_node_id(idx),
                    "chapter.select",
                    &title,
                    &format!("Ch {}", idx + 1),
                );
            }
            HitTarget::AddBookmarkBtn => {
                state.add_bookmark_here();
                let st = state.status_msg.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_ADD_BOOKMARK,
                    "bookmark.add",
                    "Bookmarks",
                    &st,
                );
            }
            HitTarget::BookmarkJump(idx) => {
                state.jump_to_bookmark(idx);
                state.focus = FocusZone::ReadingPane;
                let st = state.status_msg.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BOOKMARK_JUMP_BASE + idx as u32,
                    "bookmark.jump",
                    "Bookmarks",
                    &st,
                );
            }
            HitTarget::BookmarkDelete(idx) => {
                state.delete_bookmark(idx);
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BOOKMARK_DEL_BASE + idx as u32,
                    "bookmark.delete",
                    "Bookmarks",
                    &format!("idx={idx}"),
                );
            }
            HitTarget::PickFileBtn => {
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_PICK_FILE,
                    "file.pick",
                    "Open File",
                    "click",
                );
                state.pending_os_action = Some(PendingOsAction::PickFile);
                process_pending_os_action(state);
            }
            HitTarget::RescanBtn => {
                state.local_files = scan_local_files();
                state.clamp_sidebar_cursor();
                let detail = format!("{} local file(s)", state.local_files.len());
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_SCAN_HOME,
                    "file.scan",
                    "Scan Home Files",
                    &detail,
                );
                state.status_msg = format!("Found {} local file(s) in /home", state.local_files.len());
            }
            HitTarget::LibraryBook(idx) => {
                state.open_book_index(idx);
                state.set_tab(SidebarTab::Chapters);
                state.focus = FocusZone::ReadingPane;
                let title = state.current_book().title.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_LIB_BOOK_BASE + idx as u32,
                    "book.open",
                    &title,
                    "click",
                );
            }
            HitTarget::LibraryLocalFile(idx) => {
                if let Some(path) = state.local_files.get(idx).map(|f| f.path.clone()) {
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_LIB_FILE_BASE + idx as u32,
                        "file.open",
                        &path,
                        "click",
                    );
                    open_local_file(state, &path);
                    state.focus = FocusZone::ReadingPane;
                }
            }
            HitTarget::PrevChapter => {
                state.prev_chapter();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_PREV_CHAPTER,
                    "chapter.prev",
                    "Reading Pane",
                    &format!("Ch {}", state.chapter_idx + 1),
                );
            }
            HitTarget::NextChapter => {
                state.next_chapter();
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_BTN_NEXT_CHAPTER,
                    "chapter.next",
                    "Reading Pane",
                    &format!("Ch {}", state.chapter_idx + 1),
                );
            }
            HitTarget::PrevPage => {
                state.page_up();
                let st = state.status_msg.clone();
                state
                    .sem_log
                    .log_human(ts, semantic::NODE_BTN_PREV_PAGE, "page.prev", "Reading Pane", &st);
            }
            HitTarget::NextPage => {
                state.page_down();
                let st = state.status_msg.clone();
                state
                    .sem_log
                    .log_human(ts, semantic::NODE_BTN_NEXT_PAGE, "page.next", "Reading Pane", &st);
            }
            HitTarget::Scrollbar(rel_y) => {
                state.scroll_to_track_y(rel_y);
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_SCROLLBAR,
                    "scroll.track",
                    "Reading Scrollbar",
                    &format!("y={}", state.scroll_y),
                );
            }
            HitTarget::ReadingCanvas => {
                state.focus = FocusZone::ReadingPane;
                state.sem_log.log_human(
                    ts,
                    semantic::NODE_DOCUMENT_PAGE,
                    "focus",
                    "Reading Pane",
                    "click",
                );
            }
        }
        if state.layout_dirty {
            rebuild_layout_with_fonts(state);
        }
        save_persisted_state(state);
        true
    }

    fn handle_key(state: &mut ReaderState, vk: u16, mods: u32) -> bool {
        let ts = now_ms();
        // Global Ctrl shortcuts work regardless of active focus zone.
        if mods & MOD_CTRL != 0 {
            if let Some(ch) = vk_to_ascii(vk, 0) {
                match ch {
                    b'f' | b'F' => {
                        state.set_tab(SidebarTab::Chapters);
                        state.focus = FocusZone::SearchBox;
                        state.status_msg =
                            String::from("Search focused — type query, Enter for next match");
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_INPUT_SEARCH,
                            "shortcut",
                            "Ctrl+F",
                            "focus search",
                        );
                        return true;
                    }
                    b's' | b'S' => {
                        state.save_current_position();
                        state.dirty_persist = true;
                        save_persisted_state(state);
                        state.status_msg = String::from("Reading progress & bookmarks saved");
                        state.sem_log.log_human(
                            ts,
                            semantic::NID_APP_CTL,
                            "shortcut",
                            "Ctrl+S",
                            "save",
                        );
                        return true;
                    }
                    b'b' | b'B' => {
                        let added = state.toggle_bookmark();
                        save_persisted_state(state);
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_BTN_BOOKMARK_TOGGLE,
                            "shortcut",
                            "Ctrl+B",
                            if added { "bookmarked" } else { "removed" },
                        );
                        return true;
                    }
                    b'1' => {
                        state.set_tab(SidebarTab::Chapters);
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_TAB_CHAPTERS,
                            "shortcut",
                            "Ctrl+1",
                            "Chapters",
                        );
                        return true;
                    }
                    b'2' => {
                        state.set_tab(SidebarTab::Bookmarks);
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_TAB_BOOKMARKS,
                            "shortcut",
                            "Ctrl+2",
                            "Bookmarks",
                        );
                        return true;
                    }
                    b'3' => {
                        state.local_files = scan_local_files();
                        state.set_tab(SidebarTab::Library);
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_TAB_LIBRARY,
                            "shortcut",
                            "Ctrl+3",
                            "Library",
                        );
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        // FocusZone::SearchBox text editing & navigation
        if state.search_focused() {
            match vk {
                VK_ESCAPE => {
                    state.focus = FocusZone::ReadingPane;
                    state.status_msg = if state.search_query.is_empty() {
                        String::from("Focus: Reading pane")
                    } else {
                        String::from("Search unfocused (press Esc again to clear)")
                    };
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SEARCH,
                        "search.blur",
                        "Search in book",
                        "esc",
                    );
                    return true;
                }
                VK_TAB => {
                    state.cycle_focus(mods & MOD_SHIFT != 0);
                    return true;
                }
                VK_RETURN => {
                    if mods & MOD_SHIFT != 0 {
                        state.search_prev();
                    } else {
                        state.search_next();
                    }
                    let q = state.search_query.clone();
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SEARCH,
                        "search.step",
                        "Search in book",
                        &q,
                    );
                    if state.layout_dirty {
                        rebuild_layout_with_fonts(state);
                    }
                    return true;
                }
                VK_DOWN => {
                    state.search_next();
                    if state.layout_dirty {
                        rebuild_layout_with_fonts(state);
                    }
                    return true;
                }
                VK_UP => {
                    state.search_prev();
                    if state.layout_dirty {
                        rebuild_layout_with_fonts(state);
                    }
                    return true;
                }
                VK_BACK => {
                    let mut q = state.search_query.clone();
                    q.pop();
                    state.set_search_query(q.clone());
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_INPUT_SEARCH,
                        "search.edit",
                        "Search in book",
                        &q,
                    );
                    if state.layout_dirty {
                        rebuild_layout_with_fonts(state);
                    }
                    return true;
                }
                _ => {
                    if let Some(b) = vk_to_ascii(vk, mods) {
                        if b.is_ascii_graphic() || b == b' ' {
                            if state.search_query.len() < 48 {
                                let mut q = state.search_query.clone();
                                q.push(b as char);
                                state.set_search_query(q.clone());
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NODE_INPUT_SEARCH,
                                    "search.edit",
                                    "Search in book",
                                    &q,
                                );
                                if state.layout_dirty {
                                    rebuild_layout_with_fonts(state);
                                }
                                return true;
                            }
                        }
                    }
                    return false;
                }
            }
        }

        // FocusZone::SidebarList keyboard list navigation
        if state.sidebar_open && state.focus == FocusZone::SidebarList {
            match vk {
                VK_TAB => {
                    state.cycle_focus(mods & MOD_SHIFT != 0);
                    return true;
                }
                VK_ESCAPE => {
                    state.focus = FocusZone::ReadingPane;
                    state.status_msg = String::from("Focus: Reading pane");
                    return true;
                }
                VK_DOWN => {
                    state.move_sidebar_cursor(1);
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_LIST_SIDEBAR,
                        "list.move",
                        "Sidebar",
                        &format!("cursor={}", state.sidebar_cursor),
                    );
                    return true;
                }
                VK_UP => {
                    state.move_sidebar_cursor(-1);
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_LIST_SIDEBAR,
                        "list.move",
                        "Sidebar",
                        &format!("cursor={}", state.sidebar_cursor),
                    );
                    return true;
                }
                VK_RETURN | VK_SPACE => {
                    state.activate_sidebar_cursor();
                    let st = state.status_msg.clone();
                    state.sem_log.log_human(
                        ts,
                        semantic::NODE_LIST_SIDEBAR,
                        "list.activate",
                        "Sidebar",
                        &st,
                    );
                    return true;
                }
                VK_DELETE | VK_BACK if state.sidebar_tab == SidebarTab::Bookmarks => {
                    if !state.bookmarks.is_empty() {
                        state.delete_bookmark(state.sidebar_cursor);
                        state.sem_log.log_human(
                            ts,
                            semantic::NODE_LIST_SIDEBAR,
                            "bookmark.delete",
                            "Bookmarks",
                            "key",
                        );
                    }
                    return true;
                }
                VK_RIGHT => {
                    let next = match state.sidebar_tab {
                        SidebarTab::Chapters => SidebarTab::Bookmarks,
                        SidebarTab::Bookmarks => SidebarTab::Library,
                        SidebarTab::Library => SidebarTab::Chapters,
                    };
                    if next == SidebarTab::Library {
                        state.local_files = scan_local_files();
                    }
                    state.set_tab(next);
                    return true;
                }
                VK_LEFT => {
                    let prev = match state.sidebar_tab {
                        SidebarTab::Chapters => SidebarTab::Library,
                        SidebarTab::Bookmarks => SidebarTab::Chapters,
                        SidebarTab::Library => SidebarTab::Bookmarks,
                    };
                    if prev == SidebarTab::Library {
                        state.local_files = scan_local_files();
                    }
                    state.set_tab(prev);
                    return true;
                }
                _ => {}
            }
        }

        let mut handled = true;
        match vk {
            VK_DOWN => {
                state.scroll_by(36);
                state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "down");
            }
            VK_UP => {
                state.scroll_by(-36);
                state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "up");
            }
            VK_NEXT | VK_SPACE | VK_RETURN => {
                state.page_down();
                state.sem_log.log_human(ts, semantic::NODE_BTN_NEXT_PAGE, "key.page", "Reading Pane", "next");
            }
            VK_PRIOR => {
                state.page_up();
                state.sem_log.log_human(ts, semantic::NODE_BTN_PREV_PAGE, "key.page", "Reading Pane", "prev");
            }
            VK_HOME => {
                state.scroll_y = 0;
                state.save_current_position();
                state.status_msg = String::from("Top of chapter");
                state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "top");
            }
            VK_END => {
                state.scroll_y = state.max_scroll();
                state.save_current_position();
                state.status_msg = String::from("End of chapter");
                state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "bottom");
            }
            VK_RIGHT => {
                state.next_chapter();
                state.sem_log.log_human(ts, semantic::NODE_BTN_NEXT_CHAPTER, "shortcut", "Right", "next chapter");
            }
            VK_LEFT => {
                state.prev_chapter();
                state.sem_log.log_human(ts, semantic::NODE_BTN_PREV_CHAPTER, "shortcut", "Left", "prev chapter");
            }
            VK_TAB => {
                state.cycle_focus(mods & MOD_SHIFT != 0);
                state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "focus.cycle", "BookRead", "tab");
            }
            VK_ESCAPE => {
                if !state.search_query.is_empty() {
                    state.set_search_query(String::new());
                    state.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "search.clear", "Search in book", "esc");
                } else {
                    handled = false;
                }
            }
            _ => {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    match ch {
                        b'j' | b'J' => {
                            state.scroll_by(42);
                            state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "j");
                        }
                        b'k' | b'K' => {
                            state.scroll_by(-42);
                            state.sem_log.log_human(ts, semantic::NODE_DOCUMENT_PAGE, "key.scroll", "Reading Pane", "k");
                        }
                        b'n' | b'N' => {
                            state.next_chapter();
                            state.sem_log.log_human(ts, semantic::NODE_BTN_NEXT_CHAPTER, "shortcut", "N", "next chapter");
                        }
                        b'p' | b'P' => {
                            state.prev_chapter();
                            state.sem_log.log_human(ts, semantic::NODE_BTN_PREV_CHAPTER, "shortcut", "P", "prev chapter");
                        }
                        b'b' | b'B' => {
                            let added = state.toggle_bookmark();
                            state.sem_log.log_human(ts, semantic::NODE_BTN_BOOKMARK_TOGGLE, "shortcut", "B", if added { "added" } else { "removed" });
                        }
                        b't' | b'T' => {
                            state.cycle_theme();
                            state.sem_log.log_human(ts, semantic::NODE_BTN_THEME_DARK, "shortcut", "T", state.theme.name());
                        }
                        b's' | b'S' => {
                            state.toggle_sidebar();
                            state.sem_log.log_human(ts, semantic::NODE_BTN_TOGGLE_SIDEBAR, "shortcut", "S", if state.sidebar_open { "open" } else { "closed" });
                        }
                        b'+' | b'=' | b']' => {
                            state.increase_font();
                            let d = format!("{}px", state.font_px());
                            state.sem_log.log_human(ts, semantic::NODE_BTN_FONT_UP, "shortcut", "+", &d);
                        }
                        b'-' | b'_' | b'[' => {
                            state.decrease_font();
                            let d = format!("{}px", state.font_px());
                            state.sem_log.log_human(ts, semantic::NODE_BTN_FONT_DOWN, "shortcut", "-", &d);
                        }
                        b'/' => {
                            state.set_tab(SidebarTab::Chapters);
                            state.focus = FocusZone::SearchBox;
                            state.status_msg =
                                String::from("Search focused — type query, Enter for next match");
                            state.sem_log.log_human(ts, semantic::NODE_INPUT_SEARCH, "shortcut", "/", "focus search");
                        }
                        b'1' => {
                            state.set_tab(SidebarTab::Chapters);
                            state.sem_log.log_human(ts, semantic::NODE_TAB_CHAPTERS, "shortcut", "1", "Chapters");
                        }
                        b'2' => {
                            state.set_tab(SidebarTab::Bookmarks);
                            state.sem_log.log_human(ts, semantic::NODE_TAB_BOOKMARKS, "shortcut", "2", "Bookmarks");
                        }
                        b'3' => {
                            state.local_files = scan_local_files();
                            state.set_tab(SidebarTab::Library);
                            state.sem_log.log_human(ts, semantic::NODE_TAB_LIBRARY, "shortcut", "3", "Library");
                        }
                        _ => handled = false,
                    }
                } else {
                    handled = false;
                }
            }
        }

        if handled {
            if state.layout_dirty {
                rebuild_layout_with_fonts(state);
            }
            save_persisted_state(state);
        }
        handled
    }

    pub fn main(args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "BookRead")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut state = ReaderState::new();
        load_persisted_state(&mut state);
        state.local_files = scan_local_files();
        let start_detail = format!(
            "{} books, {} local files",
            state.books.len(),
            state.local_files.len()
        );
        state.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            false,
            "app.start",
            "bookread",
            &start_detail,
        );

        // If launched with a file path argument, open it cleanly.
        if let Ok(arg_str) = core::str::from_utf8(args) {
            let trimmed = arg_str.trim().trim_matches('"');
            if trimmed.starts_with('/') {
                open_local_file(&mut state, trimmed);
            }
        }
        if state.layout_dirty {
            rebuild_layout_with_fonts(&mut state);
        }

        let mut hover: Option<HitTarget> = None;
        let mut drag: Option<(i32, i32)> = None;
        let mut dragging_scrollbar = false;
        let mut semantic_hash: u64 = 0;

        let draw = |client: &mut GuiClient,
                    win: &mut ShmWindow,
                    state: &ReaderState,
                    hover: Option<HitTarget>| {
            let mut surf = client.surface_mut(win);
            paint(&mut surf, &font, win.active, state, hover);
            drop(surf);
            let _ = client.commit_full(win);
        };

        draw(&mut client, &mut win, &state, hover);
        semantic::build_semantic_tree(&state).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
        let mut last_win_pos = (win.x, win.y);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        state.save_current_position();
                        save_persisted_state(&mut state);
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        state.save_current_position();
                        save_persisted_state(&mut state);
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut log =
                            core::mem::replace(&mut state.sem_log, SemanticLogger::new("bookread"));
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            ts,
                            Some(&pre_tree),
                            |nid, action| semantic::handle_semantic_act(&mut state, nid, action),
                        );
                        let domain_log = core::mem::replace(&mut state.sem_log, log);
                        semantic::merge_semantic_log(&mut state.sem_log, &domain_log);
                        if mutated {
                            process_pending_os_action(&mut state);
                            if state.layout_dirty {
                                rebuild_layout_with_fonts(&mut state);
                            }
                            save_persisted_state(&mut state);
                            redraw = true;
                        }
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            drag = None;
                            dragging_scrollbar = false;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            state.save_current_position();
                            save_persisted_state(&mut state);
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        if handle_key(&mut state, k.vk, k.modifiers) {
                            process_pending_os_action(&mut state);
                            if state.layout_dirty {
                                rebuild_layout_with_fonts(&mut state);
                            }
                            save_persisted_state(&mut state);
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                state.save_current_position();
                                save_persisted_state(&mut state);
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                drag = Some((p.x, p.y));
                            } else if let Some(target) = state.hit_test(p.x, p.y) {
                                if matches!(target, HitTarget::Scrollbar(_)) {
                                    dragging_scrollbar = true;
                                }
                                redraw |= handle_click(&mut state, target);
                            } else {
                                state.focus = FocusZone::ReadingPane;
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
                            } else if dragging_scrollbar {
                                let sb = state.layout().scrollbar;
                                state.scroll_to_track_y(p.y - sb.top);
                                redraw = true;
                            } else {
                                let next_hover = state.hit_test(p.x, p.y);
                                if next_hover != hover {
                                    hover = next_hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if dragging_scrollbar {
                                state.sem_log.log_human(
                                    now_ms(),
                                    semantic::NODE_SCROLLBAR,
                                    "scroll.drag",
                                    "Reading Scrollbar",
                                    &format!("y={}", state.scroll_y),
                                );
                                save_persisted_state(&mut state);
                                dragging_scrollbar = false;
                            }
                            drag = None;
                        }
                        POINTER_KIND_WHEEL if p.wheel != 0 => {
                            let ts = now_ms();
                            let step = if p.wheel > 0 { -54 } else { 54 };
                            let l = state.layout();
                            if state.sidebar_open && l.sidebar.contains_point(p.x, p.y) {
                                state.scroll_sidebar_by(step);
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NODE_LIST_SIDEBAR,
                                    "wheel.scroll",
                                    "Sidebar",
                                    &format!("y={}", state.sidebar_scroll),
                                );
                            } else {
                                state.scroll_by(step);
                                state.sem_log.log_human(
                                    ts,
                                    semantic::NODE_DOCUMENT_PAGE,
                                    "wheel.scroll",
                                    "Reading Pane",
                                    &format!("y={}", state.scroll_y),
                                );
                                save_persisted_state(&mut state);
                            }
                            redraw = true;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                if state.layout_dirty {
                    rebuild_layout_with_fonts(&mut state);
                }
                draw(&mut client, &mut win, &state, hover);
                semantic::build_semantic_tree(&state).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                semantic::build_semantic_tree(&state).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
                last_win_pos = (win.x, win.y);
            }
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                state.save_current_position();
                save_persisted_state(&mut state);
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let mut st = engine::ReaderState::new();
        st.rebuild_layout(engine::estimate_text_width);
        println!("{}", semantic::schema_json(&st));
    }
}
