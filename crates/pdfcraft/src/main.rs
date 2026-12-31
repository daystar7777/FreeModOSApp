//! PDFCraft — Visual PDF 1.4 page organizer for FreeModOS (`uitk` native desktop app).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod pdf;
#[cfg(target_os = "none")]
mod render;
mod semantic;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use alloc::format;
    use app_semantic::{LogActor, LogKind, LogLevel, NID_APP_CTL};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_CONTROL, MK_LBUTTON, MK_SHIFT, MOD_ALT, MOD_CTRL,
        MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL,
        VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR,
        VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            FocusField, HitTarget, PendingFsOp, Workbench, GRID_COLS, LAYOUT, WIN_H, WIN_W, WIN_X,
            WIN_Y,
        },
        render,
        semantic::{self, ids},
        storage,
    };

    const VK_F2: u16 = 0x71;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct App {
        wb: Workbench,
        win_drag: Option<(i32, i32)>,
        drag_start_pt: (i32, i32),
    }

    impl App {
        fn new() -> Self {
            let mut wb = Workbench::new();
            let ts = now_ms();
            let disk = storage::list_saved_pdfs();
            wb.refresh_library_entries(&disk);
            wb.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "pdfcraft",
                &format!("pages={} lib={}", wb.pages.len(), wb.library.len()),
            );
            Self {
                wb,
                win_drag: None,
                drag_start_pt: (0, 0),
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.wb.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "pdfcraft",
                reason,
            );
            let _ = self.wb.sem_log.flush_to_os(client, wid);
        }

        fn execute_fs_op(&mut self, op: PendingFsOp, actor: LogActor) {
            let ts = now_ms();
            match op {
                PendingFsOp::ExportSingle {
                    filename,
                    bytes,
                    page_count,
                    obj_count,
                    kind_label,
                } => {
                    let ok = storage::write_pdf_file(&filename, &bytes);
                    self.wb.on_export_single_done(
                        ok,
                        kind_label,
                        &filename,
                        bytes.len(),
                        page_count,
                        obj_count,
                    );
                    if ok {
                        self.wb.sem_log.log_file(
                            ts,
                            actor,
                            "pdf.export",
                            &filename,
                            &format!("{}B {}p {}", bytes.len(), page_count, kind_label),
                        );
                        let disk = storage::list_saved_pdfs();
                        self.wb.refresh_library_entries(&disk);
                    } else {
                        self.wb.sem_log.log_error(
                            ts,
                            ids::BTN_EXPORT,
                            "pdf.export",
                            &filename,
                            "write failed",
                        );
                    }
                }
                PendingFsOp::ExportSplitParts { parts } => {
                    let mut written = 0usize;
                    let mut total_bytes = 0usize;
                    for (fname, bytes, _count) in &parts {
                        if storage::write_pdf_file(fname, bytes) {
                            written += 1;
                            total_bytes += bytes.len();
                        }
                    }
                    self.wb.on_split_export_done(written, total_bytes);
                    if written > 0 {
                        self.wb.sem_log.log_file(
                            ts,
                            actor,
                            "pdf.split_export",
                            &self.wb.output_filename(),
                            &format!("{} parts {}B", written, total_bytes),
                        );
                        let disk = storage::list_saved_pdfs();
                        self.wb.refresh_library_entries(&disk);
                    } else {
                        self.wb.sem_log.log_error(
                            ts,
                            ids::BTN_SPLIT_EXPORT,
                            "pdf.split_export",
                            &self.wb.output_filename(),
                            "write failed",
                        );
                    }
                }
                PendingFsOp::LoadDiskFile { filename, merge } => {
                    if let Some(bytes) = storage::read_pdf_file(&filename) {
                        let prev_pages = self.wb.pages.len();
                        self.wb.on_disk_pdf_loaded(&filename, &bytes, merge);
                        self.wb.sem_log.log_file(
                            ts,
                            actor,
                            if merge { "pdf.merge" } else { "pdf.open" },
                            &filename,
                            &format!("{}B pages {}->{}", bytes.len(), prev_pages, self.wb.pages.len()),
                        );
                    } else {
                        self.wb.set_status(
                            crate::engine::StatusKind::Warning,
                            format!("Failed to read {}", filename),
                        );
                        self.wb.sem_log.log_error(
                            ts,
                            ids::BTN_LIB_LOAD,
                            "pdf.read",
                            &filename,
                            "read failed",
                        );
                    }
                }
                PendingFsOp::RefreshDiskFiles => {
                    let disk = storage::list_saved_pdfs();
                    let count = disk.len();
                    self.wb.refresh_library_entries(&disk);
                    self.wb.sem_log.log_file(
                        ts,
                        actor,
                        "pdf.refresh",
                        storage::APPDATA_DIR,
                        &format!("{} saved pdfs", count),
                    );
                }
            }
        }

        fn log_click(&mut self, target: HitTarget) {
            let ts = now_ms();
            let (nid, verb, lbl) = match target {
                HitTarget::BtnNewPage => (ids::BTN_NEW_PAGE, "page.add", "Add New Page"),
                HitTarget::BtnMerge => (ids::BTN_MERGE, "lib.merge", "Merge Document"),
                HitTarget::BtnRotL => (ids::BTN_ROT_L, "page.rotate", "Rotate Left"),
                HitTarget::BtnRotR => (ids::BTN_ROT_R, "page.rotate", "Rotate Right"),
                HitTarget::BtnMoveLeft => (ids::BTN_MOVE_L, "page.move", "Move Earlier"),
                HitTarget::BtnMoveRight => (ids::BTN_MOVE_R, "page.move", "Move Later"),
                HitTarget::BtnDuplicate => (ids::BTN_DUP, "page.dup", "Duplicate"),
                HitTarget::BtnSplitToggle => (ids::BTN_SPLIT, "split.toggle", "Toggle Split"),
                HitTarget::BtnDelete => (ids::BTN_DEL, "page.delete", "Delete"),
                HitTarget::BtnUndo => (ids::BTN_UNDO, "undo", "Undo"),
                HitTarget::BtnReverse => (ids::BTN_REVERSE, "page.reverse", "Reverse"),
                HitTarget::BtnExport => (ids::BTN_EXPORT, "export", "Export PDF"),
                HitTarget::InputDocName => (ids::INPUT_DOC_NAME, "focus", "Output Filename"),
                HitTarget::BtnSelectAll => (ids::BTN_SEL_ALL, "page.select", "Select All"),
                HitTarget::BtnSelectOdd => (ids::BTN_SEL_ODD, "page.select", "Select Odd"),
                HitTarget::BtnSelectEven => (ids::BTN_SEL_EVEN, "page.select", "Select Even"),
                HitTarget::BtnSelectInvert => (ids::BTN_SEL_INV, "page.select", "Invert"),
                HitTarget::BtnExtractSelected => (ids::BTN_EXTRACT, "extract", "Extract PDF"),
                HitTarget::BtnSplitExport => (ids::BTN_SPLIT_EXPORT, "split.export", "Split Export"),
                HitTarget::BtnLibUp => (ids::BTN_LIB_UP, "scroll", "Library Up"),
                HitTarget::BtnLibDown => (ids::BTN_LIB_DN, "scroll", "Library Down"),
                HitTarget::BtnRefreshLib => (ids::BTN_REFRESH_LIB, "lib.refresh", "Refresh Library"),
                HitTarget::LibRow(_) => (ids::INFO_LIBRARY_LIST, "lib.select", "Library Row"),
                HitTarget::BtnLibLoad => (ids::BTN_LIB_LOAD, "lib.open", "Open Document"),
                HitTarget::BtnLibMerge => (ids::BTN_LIB_MERGE, "lib.merge", "Merge Document"),
                HitTarget::BtnScrollUp => (ids::BTN_SCROLL_UP, "scroll", "Pages Up"),
                HitTarget::BtnScrollDown => (ids::BTN_SCROLL_DN, "scroll", "Pages Down"),
                HitTarget::PageCard(_) => (ids::INFO_CANVAS_HEADER, "page.select", "Page Card"),
                HitTarget::PageCheck(_) => (ids::INFO_CANVAS_HEADER, "page.toggle", "Page Check"),
                HitTarget::PageSplitBar(_) => (ids::INFO_CANVAS_HEADER, "split.toggle", "Split Bar"),
                HitTarget::InputPageTitle => (ids::INPUT_PAGE_TITLE, "focus", "Page Title"),
                HitTarget::BtnSizeA4 => (ids::BTN_SIZE_A4, "page.size", "A4"),
                HitTarget::BtnSizeLetter => (ids::BTN_SIZE_LETTER, "page.size", "Letter"),
                HitTarget::BtnSizeSlide => (ids::BTN_SIZE_SLIDE, "page.size", "16:9 Slide"),
                HitTarget::BtnInspRotL => (ids::BTN_INSP_ROT_L, "page.rotate", "Rotate -90"),
                HitTarget::BtnInspRotR => (ids::BTN_INSP_ROT_R, "page.rotate", "Rotate +90"),
                HitTarget::BtnInspRot180 => (ids::BTN_INSP_ROT_180, "page.rotate", "Rotate 180"),
                HitTarget::BtnInspCrop => (ids::BTN_INSP_CROP, "page.crop", "Crop Margin"),
                HitTarget::BtnInspSplit => (ids::BTN_INSP_SPLIT, "split.toggle", "Inspector Split"),
                HitTarget::BtnInspLayout => (ids::BTN_INSP_LAYOUT, "page.layout", "Page Layout"),
            };
            let detail = self.wb.status_text.clone();
            self.wb.sem_log.log_human(ts, nid, verb, lbl, &detail);
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ts = now_ms();
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & MOD_ALT) != 0;

            if alt {
                return false;
            }

            if vk == VK_TAB {
                self.wb.cycle_focus_field(shift);
                let detail = self.wb.status_text.clone();
                self.wb
                    .sem_log
                    .log_human(ts, NID_APP_CTL, "key.focus", "Focus Cycle", &detail);
                return true;
            }

            // Global Ctrl+S export works even while editing filename or page title.
            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    if ch.to_ascii_lowercase() == b's' {
                        self.wb.focus_field = FocusField::None;
                        if let Some(op) = self.wb.build_full_export() {
                            self.execute_fs_op(op, LogActor::Human);
                        }
                        return true;
                    }
                    if ch.to_ascii_lowercase() == b'l' {
                        self.wb.focus_doc_name();
                        self.wb
                            .sem_log
                            .log_human(ts, ids::INPUT_DOC_NAME, "key.focus", "Output Filename", "ctrl+l");
                        return true;
                    }
                    if self.wb.focus_field != FocusField::None && ch.to_ascii_lowercase() == b'u' {
                        match self.wb.focus_field {
                            FocusField::DocName => {
                                self.wb.doc_name.clear();
                                self.wb.sem_log.log_human(
                                    ts,
                                    ids::INPUT_DOC_NAME,
                                    "key.clear",
                                    "Output Filename",
                                    "cleared",
                                );
                            }
                            FocusField::PageTitle => {
                                if let Some(p) = self.wb.pages.get_mut(self.wb.focused_page) {
                                    p.spec.title.clear();
                                    self.wb.dirty = true;
                                }
                                self.wb.sem_log.log_human(
                                    ts,
                                    ids::INPUT_PAGE_TITLE,
                                    "key.clear",
                                    "Page Title",
                                    "cleared",
                                );
                            }
                            FocusField::None => {}
                        }
                        return true;
                    }
                }
            }

            if vk == VK_F2 {
                self.wb.focus_page_title();
                self.wb
                    .sem_log
                    .log_human(ts, ids::INPUT_PAGE_TITLE, "key.focus", "Page Title", "f2");
                return true;
            }

            if self.wb.focus_field != FocusField::None {
                let field = self.wb.focus_field;
                match vk {
                    VK_ESCAPE => {
                        self.wb.focus_field = FocusField::None;
                        self.wb.set_status(
                            crate::engine::StatusKind::Info,
                            alloc::string::String::from("Finished editing"),
                        );
                        self.wb.sem_log.log_human(
                            ts,
                            if field == FocusField::DocName {
                                ids::INPUT_DOC_NAME
                            } else {
                                ids::INPUT_PAGE_TITLE
                            },
                            "edit.done",
                            "Text Input",
                            "escape",
                        );
                        return true;
                    }
                    VK_BACK => return self.wb.handle_text_char(0x7F),
                    VK_RETURN => {
                        let changed = self.wb.handle_text_char(b'\r');
                        if changed {
                            let detail = self.wb.status_text.clone();
                            self.wb.sem_log.log_human(
                                ts,
                                if field == FocusField::DocName {
                                    ids::INPUT_DOC_NAME
                                } else {
                                    ids::INPUT_PAGE_TITLE
                                },
                                "edit.commit",
                                "Text Input",
                                &detail,
                            );
                        }
                        return changed;
                    }
                    _ => {
                        if !ctrl {
                            if let Some(ch) = vk_to_ascii(vk, mods) {
                                return self.wb.handle_text_char(ch);
                            }
                        }
                        return false;
                    }
                }
            }

            match vk {
                VK_LEFT => {
                    if shift {
                        self.wb.move_selected_left();
                    } else {
                        self.wb.navigate(-1);
                    }
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INFO_CANVAS_HEADER, "key.nav", "Page Grid", &detail);
                    return true;
                }
                VK_RIGHT => {
                    if shift {
                        self.wb.move_selected_right();
                    } else {
                        self.wb.navigate(1);
                    }
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INFO_CANVAS_HEADER, "key.nav", "Page Grid", &detail);
                    return true;
                }
                VK_UP => {
                    self.wb.navigate(-(GRID_COLS as isize));
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INFO_CANVAS_HEADER, "key.nav", "Page Grid", &detail);
                    return true;
                }
                VK_DOWN => {
                    self.wb.navigate(GRID_COLS as isize);
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INFO_CANVAS_HEADER, "key.nav", "Page Grid", &detail);
                    return true;
                }
                VK_HOME => {
                    self.wb.select_single(0);
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INFO_CANVAS_HEADER, "key.nav", "Page Grid", "page 1");
                    return true;
                }
                VK_END => {
                    let last = self.wb.pages.len().saturating_sub(1);
                    self.wb.select_single(last);
                    self.wb.sem_log.log_human(
                        ts,
                        ids::INFO_CANVAS_HEADER,
                        "key.nav",
                        "Page Grid",
                        &format!("page {}", last + 1),
                    );
                    return true;
                }
                VK_PRIOR => {
                    self.wb.scroll_by(-1);
                    self.wb.sem_log.log_human(
                        ts,
                        ids::INFO_CANVAS_HEADER,
                        "key.scroll",
                        "Page Grid",
                        &format!("row {}", self.wb.scroll_row + 1),
                    );
                    return true;
                }
                VK_NEXT => {
                    self.wb.scroll_by(1);
                    self.wb.sem_log.log_human(
                        ts,
                        ids::INFO_CANVAS_HEADER,
                        "key.scroll",
                        "Page Grid",
                        &format!("row {}", self.wb.scroll_row + 1),
                    );
                    return true;
                }
                VK_RETURN => {
                    self.wb.focus_page_title();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::INPUT_PAGE_TITLE, "key.focus", "Page Title", "enter");
                    return true;
                }
                VK_DELETE | VK_BACK => {
                    self.wb.delete_selected();
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, ids::BTN_DEL, "key.delete", "Page Grid", &detail);
                    return true;
                }
                VK_ESCAPE => {
                    let idx = self.wb.focused_page;
                    self.wb.select_single(idx);
                    return true;
                }
                _ => {}
            }

            if let Some(ch) = vk_to_ascii(vk, mods) {
                let (changed, op) = self.wb.handle_shortcut_ascii(ch, ctrl);
                if let Some(fs_op) = op {
                    self.execute_fs_op(fs_op, LogActor::Human);
                    return true;
                }
                if changed {
                    let detail = self.wb.status_text.clone();
                    self.wb
                        .sem_log
                        .log_human(ts, NID_APP_CTL, "key.shortcut", "PDFCraft", &detail);
                }
                return changed;
            }
            false
        }

        fn hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            LAYOUT.hit_test(
                x,
                y,
                self.wb.scroll_row,
                self.wb.pages.len(),
                self.wb.lib_scroll,
                self.wb.library.len(),
            )
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(&mut surf, font, win.active, &self.wb);
            drop(surf);
            let _ = client.commit_full(win);
        }

        fn publish_semantic(
            &self,
            client: &mut GuiClient,
            win: &ShmWindow,
            semantic_hash: &mut u64,
        ) {
            semantic::build_semantic_tree(&self.wb).commit_if_changed(client, win, semantic_hash);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "PDFCraft")
        else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = App::new();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);
        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win, &mut semantic_hash);
        let _ = app.wb.sem_log.flush_to_os(&mut client, win.wid);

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
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.wb);
                        let mut pending_op: Option<PendingFsOp> = None;
                        let mut sem_log = core::mem::replace(
                            &mut app.wb.sem_log,
                            app_semantic::SemanticLogger::new("pdfcraft"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut sem_log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, op) =
                                    semantic::handle_semantic_act(&mut app.wb, nid, action);
                                pending_op = op;
                                outcome
                            },
                        );
                        app.wb.sem_log = sem_log;
                        if let Some(fs_op) = pending_op {
                            app.execute_fs_op(fs_op, LogActor::Agent);
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.wb.hover = None;
                            app.wb.pressed = None;
                            app.wb.drag_page = None;
                            app.wb.drag_over_page = None;
                            app.wb.drag_moved = false;
                            app.win_drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let target = app.hit(p.x, p.y);
                            app.wb.hover = target;
                            app.wb.pressed = target;
                            if let Some(HitTarget::PageCard(idx)) = target {
                                app.wb.drag_page = Some(idx);
                                app.wb.drag_over_page = Some(idx);
                                app.wb.drag_moved = false;
                                app.drag_start_pt = (p.x, p.y);
                            } else {
                                app.wb.drag_page = None;
                                app.wb.drag_over_page = None;
                                app.wb.drag_moved = false;
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.win_drag {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else if let Some(_src) = app.wb.drag_page {
                                let dist_x = (p.x - app.drag_start_pt.0).abs();
                                let dist_y = (p.y - app.drag_start_pt.1).abs();
                                if dist_x > 8 || dist_y > 8 {
                                    app.wb.drag_moved = true;
                                }
                                let over = match app.hit(p.x, p.y) {
                                    Some(HitTarget::PageCard(i)) | Some(HitTarget::PageCheck(i)) => {
                                        Some(i)
                                    }
                                    _ => None,
                                };
                                if over != app.wb.drag_over_page {
                                    app.wb.drag_over_page = over;
                                    redraw = true;
                                }
                            } else {
                                let h = app.hit(p.x, p.y);
                                if h != app.wb.hover {
                                    app.wb.hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.win_drag = None;
                            let drag_src = app.wb.drag_page.take();
                            let drag_dst = app.wb.drag_over_page.take();
                            let was_drag = app.wb.drag_moved;
                            app.wb.drag_moved = false;

                            if was_drag {
                                app.wb.pressed = None;
                                if let (Some(from), Some(to)) = (drag_src, drag_dst) {
                                    if from != to {
                                        app.wb.reorder_page(from, to);
                                        app.wb.sem_log.log_human(
                                            now_ms(),
                                            ids::INFO_CANVAS_HEADER,
                                            "page.reorder",
                                            "Page Grid",
                                            &format!("{} -> {}", from + 1, to + 1),
                                        );
                                    }
                                }
                                redraw = true;
                            } else if let Some(target) = app.wb.pressed.take() {
                                let release_hit = app.hit(p.x, p.y);
                                app.wb.hover = release_hit;
                                if release_hit == Some(target) {
                                    let multi = (p.buttons & (MK_SHIFT | MK_CONTROL)) != 0;
                                    if let Some(op) = app.wb.handle_click(target, multi) {
                                        app.log_click(target);
                                        app.execute_fs_op(op, LogActor::Human);
                                    } else {
                                        app.log_click(target);
                                    }
                                }
                                redraw = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            if LAYOUT.left_panel.contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    app.wb.scroll_lib_by(-1);
                                } else if p.wheel < 0 {
                                    app.wb.scroll_lib_by(1);
                                }
                                app.wb.sem_log.log_human(
                                    ts,
                                    ids::INFO_LIBRARY_LIST,
                                    "wheel.scroll",
                                    "Documents Library",
                                    &format!("offset={}", app.wb.lib_scroll),
                                );
                            } else {
                                if p.wheel > 0 {
                                    app.wb.scroll_by(-1);
                                } else if p.wheel < 0 {
                                    app.wb.scroll_by(1);
                                }
                                app.wb.sem_log.log_human(
                                    ts,
                                    ids::INFO_CANVAS_HEADER,
                                    "wheel.scroll",
                                    "Page Grid",
                                    &format!("row={}", app.wb.scroll_row + 1),
                                );
                            }
                            redraw = true;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
            }
            let _ = app.wb.sem_log.flush_to_os(&mut client, win.wid);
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
        let wb = engine::Workbench::new();
        println!("{}", semantic::schema_json(&wb));
    }
}
