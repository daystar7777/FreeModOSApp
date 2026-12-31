//! DesignStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! desktop publishing & multi-page editorial layout studio with Master Pages,
//! Facing-Page Spreads, Linked Text Frame Overflow, PDF 1.4, SVG 1.1, PNG, and `.dpub`.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{DesignEngine, FocusField, HitTarget, PendingIo, WIN_H, WIN_W, WIN_X, WIN_Y},
        semantic::{self, ids, NID_APP_CTL},
        ui,
    };

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn hit_node_meta(target: HitTarget) -> (u32, &'static str) {
        match target {
            HitTarget::BtnNew => (ids::BTN_NEW, "pub.new"),
            HitTarget::BtnSave => (ids::BTN_SAVE, "file.save"),
            HitTarget::BtnPdf => (ids::BTN_PDF, "export.pdf"),
            HitTarget::BtnSvg => (ids::BTN_SVG, "export.svg"),
            HitTarget::BtnPng => (ids::BTN_PNG, "export.png"),
            HitTarget::BtnAddPage => (ids::BTN_ADD_PAGE, "page.add"),
            HitTarget::BtnDupPage => (ids::BTN_DUP_PAGE, "page.dup"),
            HitTarget::BtnDelPage => (ids::BTN_DEL_PAGE, "page.delete"),
            HitTarget::BtnViewMode => (ids::BTN_VIEW_MODE, "view.toggle"),
            HitTarget::BtnGuides => (ids::BTN_GUIDES, "guides.toggle"),
            HitTarget::BtnCrop => (ids::BTN_CROP, "crop.toggle"),
            HitTarget::BtnPreset => (ids::BTN_PRESET, "preset.next"),
            HitTarget::BtnCols => (ids::BTN_COLS, "columns.cycle"),
            HitTarget::BtnUndo => (ids::BTN_UNDO, "undo"),
            HitTarget::BtnRedo => (ids::BTN_REDO, "redo"),
            HitTarget::BtnMaster => (ids::BTN_MASTER, "master.toggle"),
            HitTarget::BtnPageUp => (ids::BTN_PAGE_UP, "page.move_up"),
            HitTarget::BtnPageDown => (ids::BTN_PAGE_DOWN, "page.move_down"),
            HitTarget::PageCard(v) => (ids::PAGE_ITEM_BASE + v as u32, "page.select"),
            HitTarget::BtnPagesPrev => (ids::BTN_PAGES_PREV, "pages.up"),
            HitTarget::BtnPagesNext => (ids::BTN_PAGES_NEXT, "pages.down"),
            HitTarget::BtnAddText => (ids::BTN_ADD_TEXT, "frame.add_text"),
            HitTarget::BtnAddShape => (ids::BTN_ADD_SHAPE, "frame.add_shape"),
            HitTarget::BtnAddQuote => (ids::BTN_ADD_QUOTE, "frame.add_quote"),
            HitTarget::BtnAddImage => (ids::BTN_ADD_IMAGE, "frame.add_image"),
            HitTarget::BtnAddRule => (ids::BTN_ADD_RULE, "frame.add_rule"),
            HitTarget::Canvas => (ids::DOC_PUBLICATION, "canvas.click"),
            HitTarget::TabFrame => (ids::TAB_FRAME, "tab.frame"),
            HitTarget::TabLayout => (ids::TAB_LAYOUT, "tab.layout"),
            HitTarget::TabFiles => (ids::TAB_FILES, "tab.files"),
            HitTarget::FrameRow(v) => (ids::FRAME_ITEM_BASE + v as u32, "frame.select"),
            HitTarget::FrameTextInput => (ids::INPUT_FRAME_TEXT, "frame_text.focus"),
            HitTarget::BtnStyle => (ids::BTN_STYLE, "frame.style"),
            HitTarget::BtnAlignL => (ids::BTN_ALIGN_L, "frame.align_l"),
            HitTarget::BtnAlignC => (ids::BTN_ALIGN_C, "frame.align_c"),
            HitTarget::BtnAlignR => (ids::BTN_ALIGN_R, "frame.align_r"),
            HitTarget::BtnLinkFlow => (ids::BTN_LINK_FLOW, "frame.link"),
            HitTarget::BtnColorTarget => (ids::BTN_COLOR_TARGET, "frame.color_target"),
            HitTarget::BtnZDown => (ids::BTN_Z_DOWN, "frame.z_down"),
            HitTarget::BtnZUp => (ids::BTN_Z_UP, "frame.z_up"),
            HitTarget::Swatch(i) => (ids::SWATCH_BASE + i as u32, "frame.color"),
            HitTarget::BtnMoveL => (ids::BTN_MOVE_L, "frame.move_l"),
            HitTarget::BtnMoveU => (ids::BTN_MOVE_U, "frame.move_u"),
            HitTarget::BtnMoveD => (ids::BTN_MOVE_D, "frame.move_d"),
            HitTarget::BtnMoveR => (ids::BTN_MOVE_R, "frame.move_r"),
            HitTarget::BtnWDec => (ids::BTN_W_DEC, "frame.w_dec"),
            HitTarget::BtnWInc => (ids::BTN_W_INC, "frame.w_inc"),
            HitTarget::BtnHDec => (ids::BTN_H_DEC, "frame.h_dec"),
            HitTarget::BtnHInc => (ids::BTN_H_INC, "frame.h_inc"),
            HitTarget::BtnSnapCol => (ids::BTN_SNAP_COL, "frame.snap"),
            HitTarget::BtnDupFrame => (ids::BTN_DUP_FRAME, "frame.dup"),
            HitTarget::BtnDelFrame => (ids::BTN_DEL_FRAME, "frame.delete"),
            HitTarget::ChkMaster => (ids::CHK_MASTER, "master.toggle"),
            HitTarget::InputMasterHdr => (ids::INPUT_MASTER_HDR, "master_hdr.focus"),
            HitTarget::InputMasterFtr => (ids::INPUT_MASTER_FTR, "master_ftr.focus"),
            HitTarget::ChkFolio => (ids::CHK_FOLIO, "master.folio"),
            HitTarget::BtnPresetA4 => (ids::BTN_PRESET_A4, "preset.a4"),
            HitTarget::BtnPresetLetter => (ids::BTN_PRESET_LETTER, "preset.letter"),
            HitTarget::BtnPresetMag => (ids::BTN_PRESET_MAG, "preset.magazine"),
            HitTarget::BtnCol1 => (ids::BTN_COL_1, "columns.1"),
            HitTarget::BtnCol2 => (ids::BTN_COL_2, "columns.2"),
            HitTarget::BtnCol3 => (ids::BTN_COL_3, "columns.3"),
            HitTarget::BtnMarginDec => (ids::BTN_MARGIN_DEC, "margins.dec"),
            HitTarget::BtnMarginInc => (ids::BTN_MARGIN_INC, "margins.inc"),
            HitTarget::BtnGutterDec => (ids::BTN_GUTTER_DEC, "gutter.dec"),
            HitTarget::BtnGutterInc => (ids::BTN_GUTTER_INC, "gutter.inc"),
            HitTarget::ChkGuides => (ids::CHK_GUIDES, "guides.toggle"),
            HitTarget::ChkCrop => (ids::CHK_CROP, "crop.toggle"),
            HitTarget::ChkSpread => (ids::CHK_SPREAD, "view.toggle"),
            HitTarget::InputFilePath => (ids::INPUT_FILE_PATH, "file_path.focus"),
            HitTarget::BtnFilesSave => (ids::BTN_FILES_SAVE, "file.save"),
            HitTarget::BtnFilesPdf => (ids::BTN_FILES_PDF, "export.pdf"),
            HitTarget::BtnFilesSvg => (ids::BTN_FILES_SVG, "export.svg"),
            HitTarget::BtnFilesPng => (ids::BTN_FILES_PNG, "export.png"),
            HitTarget::BtnFilesRefresh => (ids::BTN_FILES_REFRESH, "file.refresh"),
            HitTarget::FileRow(v) => (ids::FILE_ITEM_BASE + v as u32, "file.open"),
        }
    }

    struct App {
        eng: DesignEngine,
        fs: NativeFs,
        win_drag: Option<(i32, i32)>,
    }

    impl App {
        fn new(args: &[u8]) -> Self {
            let mut eng = DesignEngine::new();
            let ts = now_ms();
            eng.set_clock_ms(ts);
            let mut fs = NativeFs::new();
            eng.execute_io_with_actor(&mut fs, PendingIo::RefreshFiles, LogActor::App);

            if let Ok(arg_str) = core::str::from_utf8(args) {
                for tok in arg_str.split(|c: char| c.is_ascii_whitespace() || c == '\0') {
                    if tok.starts_with('/') && tok.to_ascii_lowercase().ends_with(".dpub") {
                        eng.execute_io_with_actor(
                            &mut fs,
                            PendingIo::LoadDpub(String::from(tok)),
                            LogActor::Cli,
                        );
                        break;
                    }
                }
            }

            eng.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "designstudio",
                &format!(
                    "pages={} preset={}",
                    eng.page_count(),
                    eng.pub_doc.preset.name()
                ),
            );

            Self {
                eng,
                fs,
                win_drag: None,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            let ts = now_ms();
            self.eng.set_clock_ms(ts);
            self.eng.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "designstudio",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let lay = self.eng.layout();
            let vis_pages = self.eng.page_count().saturating_sub(self.eng.page_scroll);
            let vis_frames = self
                .eng
                .active_page()
                .frames
                .len()
                .saturating_sub(self.eng.frame_scroll);
            let vis_files = self.eng.home_files.len();
            lay.hit_test(x, y, self.eng.inspector_tab, vis_pages, vis_frames, vis_files)
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = now_ms();
            self.eng.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            if alt {
                return false;
            }

            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    match ch.to_ascii_lowercase() {
                        b's' => {
                            let path = self.eng.dpub_save_path();
                            self.eng.execute_io_with_actor(
                                &mut self.fs,
                                PendingIo::SaveDpub(path),
                                LogActor::Human,
                            );
                            return true;
                        }
                        b'e' => {
                            let path = self.eng.pdf_export_path();
                            self.eng.execute_io_with_actor(
                                &mut self.fs,
                                PendingIo::ExportPdf(path),
                                LogActor::Human,
                            );
                            return true;
                        }
                        b'm' => {
                            self.eng.toggle_view_mode();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_VIEW_MODE,
                                "shortcut.view",
                                "View Mode",
                                self.eng.view_mode.name(),
                            );
                            return true;
                        }
                        b'g' => {
                            self.eng.toggle_guides();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_GUIDES,
                                "shortcut.guides",
                                "Guides",
                                if self.eng.pub_doc.guides.show_guides {
                                    "on"
                                } else {
                                    "off"
                                },
                            );
                            return true;
                        }
                        b'z' => {
                            if self.eng.undo() {
                                self.eng.sem_log.log_human(
                                    ts,
                                    ids::BTN_UNDO,
                                    "shortcut.undo",
                                    "Publication",
                                    "undo",
                                );
                                return true;
                            }
                            return false;
                        }
                        b'y' => {
                            if self.eng.redo() {
                                self.eng.sem_log.log_human(
                                    ts,
                                    ids::BTN_REDO,
                                    "shortcut.redo",
                                    "Publication",
                                    "redo",
                                );
                                return true;
                            }
                            return false;
                        }
                        b'd' => {
                            self.eng.duplicate_page();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_DUP_PAGE,
                                "shortcut.dup",
                                "Page",
                                &format!("page={}", self.eng.current_page + 1),
                            );
                            return true;
                        }
                        b'n' => {
                            self.eng.new_publication();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_NEW,
                                "shortcut.new",
                                "Publication",
                                "blank",
                            );
                            return true;
                        }
                        _ => {}
                    }
                }
                return false;
            }

            if self.eng.focus != FocusField::None {
                let focus_nid = match self.eng.focus {
                    FocusField::FrameText => ids::INPUT_FRAME_TEXT,
                    FocusField::MasterHeader => ids::INPUT_MASTER_HDR,
                    FocusField::MasterFooter => ids::INPUT_MASTER_FTR,
                    FocusField::FilePath => ids::INPUT_FILE_PATH,
                    FocusField::None => NID_APP_CTL,
                };
                match vk {
                    VK_ESCAPE | VK_TAB => {
                        self.eng.focus = FocusField::None;
                        self.eng
                            .sem_log
                            .log_human(ts, focus_nid, "edit.blur", "Input", "blur");
                        return true;
                    }
                    VK_BACK => {
                        if self.eng.handle_text_char('\x7F') {
                            self.eng.sem_log.log_human(
                                ts,
                                focus_nid,
                                "edit.type",
                                "Input",
                                "backspace",
                            );
                            return true;
                        }
                        return false;
                    }
                    VK_RETURN => {
                        if self.eng.focus == FocusField::FilePath {
                            let path = self.eng.dpub_save_path();
                            self.eng.execute_io_with_actor(
                                &mut self.fs,
                                PendingIo::SaveDpub(path),
                                LogActor::Human,
                            );
                            self.eng.focus = FocusField::None;
                            return true;
                        }
                        if self.eng.focus != FocusField::FrameText {
                            self.eng.focus = FocusField::None;
                            self.eng
                                .sem_log
                                .log_human(ts, focus_nid, "edit.commit", "Input", "enter");
                            return true;
                        }
                        if self.eng.handle_text_char('\n') {
                            self.eng.sem_log.log_human(
                                ts,
                                focus_nid,
                                "edit.type",
                                "Input",
                                "newline",
                            );
                            return true;
                        }
                        return false;
                    }
                    _ => {
                        let typed = if let Some(c) = key_char(vk, mods, input) {
                            self.eng.handle_text_char(c)
                        } else if let Some(b) = vk_to_ascii(vk, mods) {
                            (0x20..=0x7E).contains(&b) && self.eng.handle_text_char(b as char)
                        } else {
                            false
                        };
                        if typed {
                            self.eng
                                .sem_log
                                .log_human(ts, focus_nid, "edit.type", "Input", "char");
                        }
                        return typed;
                    }
                }
            }

            let (changed, nid, verb) = match vk {
                VK_PRIOR => (self.eng.prev_page(), ids::DOC_PUBLICATION, "page.prev"),
                VK_NEXT => (self.eng.next_page(), ids::DOC_PUBLICATION, "page.next"),
                VK_HOME => (self.eng.select_page(0), ids::DOC_PUBLICATION, "page.first"),
                VK_END => {
                    let last = self.eng.page_count().saturating_sub(1);
                    (self.eng.select_page(last), ids::DOC_PUBLICATION, "page.last")
                }
                VK_DELETE => (
                    self.eng.delete_selected_frame(),
                    ids::BTN_DEL_FRAME,
                    "frame.delete",
                ),
                VK_LEFT => (self.eng.nudge_selected(-8, 0), ids::BTN_MOVE_L, "frame.nudge"),
                VK_RIGHT => (self.eng.nudge_selected(8, 0), ids::BTN_MOVE_R, "frame.nudge"),
                VK_UP => (self.eng.nudge_selected(0, -8), ids::BTN_MOVE_U, "frame.nudge"),
                VK_DOWN => (self.eng.nudge_selected(0, 8), ids::BTN_MOVE_D, "frame.nudge"),
                _ => (false, 0, ""),
            };
            if changed {
                self.eng
                    .sem_log
                    .log_human(ts, nid, verb, "Publication", &self.eng.status_msg);
            }
            changed
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.eng);
            drop(surf);
            let _ = client.commit_full(win);
        }

        fn publish_semantic(
            &self,
            client: &mut GuiClient,
            win: &ShmWindow,
            semantic_hash: &mut u64,
        ) {
            semantic::build_semantic_tree(&self.eng).commit_if_changed(client, win, semantic_hash);
        }
    }

    pub fn main(args: &[u8]) -> i32 {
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
            "DesignStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut app = App::new(args);
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        app.draw(&mut client, &mut win, &font);
        app.publish_semantic(&mut client, &win, &mut semantic_hash);
        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                let (prev_active, prev_focused) = (win.active, win.focused);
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
                        let ts = now_ms();
                        app.eng.set_clock_ms(ts);
                        let pre_tree = semantic::build_semantic_tree(&app.eng);
                        let act_id = act.act_id;
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.eng.sem_log,
                            SemanticLogger::new("designstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (out, op) =
                                    semantic::handle_semantic_act(&mut app.eng, nid, action);
                                if let Some(io) = op {
                                    app.eng.execute_io_with_actor(&mut app.fs, io, LogActor::Agent);
                                }
                                out
                            },
                        );
                        let inner = core::mem::replace(&mut app.eng.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut app.eng.sem_log, &inner, act_id);
                        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            app.draw(&mut client, &mut win, &font);
                            app.publish_semantic(&mut client, &win, &mut semantic_hash);
                            last_win_pos = (win.x, win.y);
                            redraw = false;
                        }
                    }
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.eng.hover = None;
                            app.eng.pressed = None;
                            app.win_drag = None;
                            app.eng.canvas_mouse_up();
                        }
                        if (win.active, win.focused) != (prev_active, prev_focused) {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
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
                            app.eng.hover = target;
                            app.eng.pressed = target;
                            if target == Some(HitTarget::Canvas) {
                                let ts = now_ms();
                                app.eng.set_clock_ms(ts);
                                if app.eng.canvas_mouse_down(p.x, p.y) {
                                    app.eng.sem_log.log_human(
                                        ts,
                                        ids::DOC_PUBLICATION,
                                        "canvas.select",
                                        "Publication Canvas",
                                        &format!(
                                            "pg={} frame={:?}",
                                            app.eng.current_page + 1,
                                            app.eng.selected_frame
                                        ),
                                    );
                                }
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
                            } else if app.eng.drag.is_some() {
                                redraw |= app.eng.canvas_mouse_drag(p.x, p.y);
                            } else {
                                let h = app.hit(p.x, p.y);
                                if h != app.eng.hover {
                                    app.eng.hover = h;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.win_drag = None;
                            let finished_drag = app.eng.drag;
                            app.eng.canvas_mouse_up();
                            if let Some(d) = finished_drag {
                                if d.snapshot_pushed {
                                    let ts = now_ms();
                                    app.eng.set_clock_ms(ts);
                                    if let Some(f) = app.eng.active_frame() {
                                        app.eng.sem_log.log_human(
                                            ts,
                                            ids::DOC_PUBLICATION,
                                            "canvas.drag",
                                            &f.short_label(),
                                            &format!("({},{}) {}x{}", f.x, f.y, f.w, f.h),
                                        );
                                    }
                                }
                            }
                            if let Some(target) = app.eng.pressed.take() {
                                let release = app.hit(p.x, p.y);
                                app.eng.hover = release;
                                if release == Some(target) {
                                    let ts = now_ms();
                                    app.eng.set_clock_ms(ts);
                                    if let Some(io) = app.eng.handle_click(target) {
                                        app.eng.execute_io_with_actor(
                                            &mut app.fs,
                                            io,
                                            LogActor::Human,
                                        );
                                    }
                                    let (nid, verb) = hit_node_meta(target);
                                    app.eng.sem_log.log_human(
                                        ts,
                                        nid,
                                        verb,
                                        "DesignStudio",
                                        &app.eng.status_msg,
                                    );
                                }
                                redraw = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            let ts = now_ms();
                            app.eng.set_clock_ms(ts);
                            let scrolled = if p.wheel > 0 {
                                app.eng.prev_page()
                            } else if p.wheel < 0 {
                                app.eng.next_page()
                            } else {
                                false
                            };
                            if scrolled {
                                app.eng.sem_log.log_human(
                                    ts,
                                    ids::DOC_PUBLICATION,
                                    "wheel.page",
                                    "Publication Canvas",
                                    &format!("page={}", app.eng.current_page + 1),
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
                app.draw(&mut client, &mut win, &font);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
                last_win_pos = (win.x, win.y);
            } else if (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                app.publish_semantic(&mut client, &win, &mut semantic_hash);
            }
            let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);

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
        let eng = engine::DesignEngine::new();
        println!("{}", semantic::schema_json(&eng));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use super::*;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use engine::{DesignEngine, InspectorTab, Layout, WIN_H, WIN_W};
    use export::{export_pdf, export_png, export_svg, parse_dpub, serialize_dpub};
    use model::{FrameKind, PagePreset, Publication, TextAlign, TextStyle, ViewMode};
    use semantic::{build_semantic_tree, handle_semantic_act, ids};
    use studio_io::{decode_png, parse_xml, MemoryFs};

    #[test]
    fn master_page_folios_and_showcase_structure() {
        let doc = Publication::showcase();
        assert_eq!(doc.pages.len(), 4);
        assert_eq!(doc.preset, PagePreset::Magazine);
        assert!(doc.master.enabled);
        assert!(doc.master.show_folio);
        assert_eq!(doc.master.folio_label(0), "01");
        assert_eq!(doc.master.folio_label(1), "02");
        assert_eq!(doc.master.folio_label(2), "03");
        assert_eq!(doc.master.folio_label(3), "04");

        // Facing-page spread pairing: Cover=[0], Feature Spread=[1,2], Back=[3]
        assert_eq!(doc.spread_indices(0, ViewMode::Spread), vec![0]);
        assert_eq!(doc.spread_indices(1, ViewMode::Spread), vec![1, 2]);
        assert_eq!(doc.spread_indices(2, ViewMode::Spread), vec![1, 2]);
        assert_eq!(doc.spread_indices(3, ViewMode::Spread), vec![3]);
        assert_eq!(doc.spread_indices(1, ViewMode::Single), vec![1]);
    }

    #[test]
    fn column_guides_mirror_margins_and_presets() {
        let mut doc = Publication::showcase();
        let (pw, ph) = doc.page_size_pt();
        assert_eq!((pw, ph), (540, 720));

        // 2-column verso vs recto mirror margins
        let verso_cols = doc.guides.column_rects(pw, ph, true);
        let recto_cols = doc.guides.column_rects(pw, ph, false);
        assert_eq!(verso_cols.len(), 2);
        assert_eq!(recto_cols.len(), 2);
        assert_eq!(verso_cols[0].0, doc.guides.margin_outer);
        assert_eq!(recto_cols[0].0, doc.guides.margin_inner);
        assert_eq!(verso_cols[1].0 - (verso_cols[0].0 + verso_cols[0].2), doc.guides.gutter);

        // 1-column and 3-column presets
        doc.guides.columns = 3;
        let cols3 = doc.guides.column_rects(595, 842, false);
        assert_eq!(cols3.len(), 3);
        assert!(cols3[0].2 > 100 && cols3[1].2 > 100 && cols3[2].2 > 100);

        doc.guides.columns = 1;
        let cols1 = doc.guides.column_rects(612, 792, false);
        assert_eq!(cols1.len(), 1);
        assert_eq!(cols1[0].2, 612 - doc.guides.margin_inner - doc.guides.margin_outer);
    }

    #[test]
    fn linked_text_frame_overflow_across_columns_and_pages() {
        let mut doc = Publication::showcase();
        let flows = doc.resolve_all_flows();

        // Showcase links Frame #203 (Pg 2 Col 1) -> #204 (Pg 2 Col 2) -> #302 (Pg 3 Col 1)
        let f203 = Publication::flow_for(&flows, 203).expect("flow for 203");
        let f204 = Publication::flow_for(&flows, 204).expect("flow for 204");
        let f302 = Publication::flow_for(&flows, 302).expect("flow for 302");

        assert_eq!(f203.linked_from, None);
        assert_eq!(f203.linked_to, Some(204));
        assert!(!f203.lines.is_empty());

        assert_eq!(f204.linked_from, Some(203));
        assert_eq!(f204.linked_to, Some(302));
        assert!(!f204.lines.is_empty(), "Overflow must fill Column 2 (#204)");

        assert_eq!(f302.linked_from, Some(204));
        assert_eq!(f302.linked_to, None);
        assert!(!f302.lines.is_empty(), "Overflow must continue onto Page 3 (#302)");
        assert!(!f302.overset, "Full 3-frame chain should absorb entire feature story cleanly");

        // Shrink frame #302 drastically -> must trigger overset detection
        let f302_mut = doc.pages[2].frames.iter_mut().find(|f| f.id == 302).unwrap();
        f302_mut.h = 28;
        let flows_tight = doc.resolve_all_flows();
        let f302_tight = Publication::flow_for(&flows_tight, 302).unwrap();
        assert!(f302_tight.overset);
        assert!(f302_tight.overset_lines > 0);
    }

    #[test]
    fn multipage_pdf_14_export_with_and_without_crop_marks() {
        let mut doc = Publication::showcase();
        let pdf_clean = export_pdf(&doc);
        assert!(pdf_clean.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_clean.ends_with(b"%%EOF\n"));
        let s_clean = String::from_utf8_lossy(&pdf_clean);
        assert!(s_clean.contains("/Count 4"));
        assert!(s_clean.contains("/MediaBox [0 0 540 720]"));

        // Enable bleed & crop marks -> MediaBox expands by 48pt (24pt per side)
        doc.guides.show_crop_marks = true;
        let pdf_crop = export_pdf(&doc);
        assert!(pdf_crop.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_crop.ends_with(b"%%EOF\n"));
        let s_crop = String::from_utf8_lossy(&pdf_crop);
        assert!(s_crop.contains("/Count 4"));
        assert!(s_crop.contains("/MediaBox [0 0 588 768]"));

        // A4 preset check
        doc.guides.show_crop_marks = false;
        doc.preset = PagePreset::A4;
        let pdf_a4 = export_pdf(&doc);
        assert!(String::from_utf8_lossy(&pdf_a4).contains("/MediaBox [0 0 595 842]"));
    }

    #[test]
    fn svg_11_single_and_facing_spread_export_valid_xml() {
        let mut doc = Publication::showcase();
        doc.guides.show_crop_marks = true;

        // Facing spread export on Page 2 (index 1) -> pairs Pages 2 & 3 side by side!
        let spread_bytes = export_svg(&doc, 1, ViewMode::Spread);
        let spread_str = core::str::from_utf8(&spread_bytes).expect("UTF-8 SVG");
        let root = parse_xml(spread_str).expect("valid SVG 1.1 XML");
        assert_eq!(root.local(), "svg");
        assert_eq!(root.attr("version"), Some("1.1"));
        // Width = 2 * 540 + 2 * 24 = 1128
        assert_eq!(root.attr("width"), Some("1128"));
        assert!(spread_str.contains("id=\"page-2\""));
        assert!(spread_str.contains("id=\"page-3\""));
        assert!(spread_str.contains("FREEMODOS EDITORIAL"));
        assert!(spread_str.contains("PREPRESS CHECKLIST"));

        // Single page export on Cover Page 1
        doc.guides.show_crop_marks = false;
        let single_bytes = export_svg(&doc, 0, ViewMode::Single);
        let single_str = core::str::from_utf8(&single_bytes).unwrap();
        let single_root = parse_xml(single_str).unwrap();
        assert_eq!(single_root.attr("width"), Some("572")); // 540 + 32
        assert!(single_str.contains("FREEMODOS DESIGN"));
    }

    #[test]
    fn png_preview_renders_valid_rgba_image() {
        let doc = Publication::showcase();
        let png_bytes = export_png(&doc, 0, ViewMode::Single);
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoded = decode_png(&png_bytes).expect("valid PNG");
        assert_eq!(decoded.width, 540 + 32);
        assert_eq!(decoded.height, 720 + 32);

        // Verify artwork has rich color diversity (navy masthead, crimson tag, paper, dark pasteboard)
        let mut unique = Vec::new();
        for &px in decoded.pixels.iter().step_by(37) {
            if !unique.contains(&px) {
                unique.push(px);
            }
            if unique.len() >= 10 {
                break;
            }
        }
        assert!(unique.len() >= 8, "PNG render should contain varied publication colors");
    }

    #[test]
    fn dpub_json_roundtrip_preserves_unicode_links_master_and_guides() {
        let mut orig = Publication::showcase();
        orig.title = String::from("프리모드OS 매거진 — Issue 05");
        orig.master.header_text = String::from("FREEMODOS 편집부 | 제5호");
        orig.guides.show_crop_marks = true;
        orig.guides.columns = 3;

        let json_bytes = serialize_dpub(&orig);
        let parsed = parse_dpub(&json_bytes).expect("valid .dpub parse");
        assert_eq!(parsed, orig);

        // Reject corrupt data cleanly
        assert!(parse_dpub(b"").is_err());
        assert!(parse_dpub(b"{\"format\":\"wrong\"}").is_err());
        assert!(parse_dpub(b"not valid json").is_err());
    }

    #[test]
    fn engine_page_frame_crud_drag_resize_zorder_and_24_undo_redo() {
        let mut eng = DesignEngine::new();
        assert_eq!(eng.page_count(), 4);

        // Add, duplicate, reorder, delete page + undo/redo
        eng.add_page();
        assert_eq!(eng.page_count(), 5);
        eng.duplicate_page();
        assert_eq!(eng.page_count(), 6);
        let moved_id = eng.active_page().id;
        assert!(eng.move_page_up());
        assert_eq!(eng.active_page().id, moved_id);
        assert!(eng.delete_page());
        assert_eq!(eng.page_count(), 5);
        assert!(eng.undo());
        assert_eq!(eng.page_count(), 6);
        assert!(eng.redo());
        assert_eq!(eng.page_count(), 5);

        // Frame CRUD, typography, alignment, Z-order, snap-to-column, link toggle
        eng.select_page(0);
        let before = eng.active_page().frames.len();
        eng.add_frame(FrameKind::Text);
        eng.add_frame(FrameKind::PullQuote);
        eng.add_frame(FrameKind::ImagePlaceholder);
        eng.add_frame(FrameKind::Rule);
        assert_eq!(eng.active_page().frames.len(), before + 4);

        assert!(eng.z_move_selected(false));
        assert!(eng.z_move_selected(true));
        assert!(eng.set_selected_align(TextAlign::Center));
        assert_eq!(eng.active_frame().unwrap().align, TextAlign::Center);
        assert!(eng.cycle_selected_style());
        assert!(eng.snap_selected_to_column());

        // Interactive canvas drag-to-move and SE corner resize handle
        eng.select_page(0);
        eng.select_frame(2); // Cover masthead #103 (x=56, y=82, w=432, h=42)
        let lay = eng.layout();
        let slots = lay.page_slots(&eng.pub_doc, 0, ViewMode::Single);
        let (pw, ph) = eng.pub_doc.page_size_pt();
        let f = eng.active_frame().unwrap().clone();
        let sr = Layout::map_pt_rect(slots[0].1, pw, ph, f.x, f.y, f.w, f.h);

        // Drag interior to move
        let cx = (sr.left + sr.right) / 2;
        let cy = (sr.top + sr.bottom) / 2;
        assert!(eng.canvas_mouse_down(cx, cy));
        assert!(eng.canvas_mouse_drag(cx + 15, cy + 12));
        eng.canvas_mouse_up();
        assert!(eng.active_frame().unwrap().y > f.y);

        // Drag SE corner handle to resize
        let f2 = eng.active_frame().unwrap().clone();
        let sr2 = Layout::map_pt_rect(slots[0].1, pw, ph, f2.x, f2.y, f2.w, f2.h);
        assert!(eng.canvas_mouse_down(sr2.right - 2, sr2.bottom - 2));
        assert!(eng.canvas_mouse_drag(sr2.right - 2, sr2.bottom + 14));
        eng.canvas_mouse_up();
        assert!(eng.active_frame().unwrap().h > f2.h);

        // Stress 24-level undo cap
        for _ in 0..30 {
            eng.nudge_selected(1, 0);
        }
        let mut undone = 0;
        while eng.undo() {
            undone += 1;
        }
        assert_eq!(undone, engine::MAX_UNDO);
    }

    #[test]
    fn semantic_tree_38_plus_controls_and_zero_coordinate_actions() {
        let mut eng = DesignEngine::new();
        let mut fs = MemoryFs::new();

        // Check Frame tab semantic tree v3: valid + >= 38 interactive controls + <= MAX_NODES
        let t_frame = build_semantic_tree(&eng);
        t_frame.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_frame.find(semantic::NID_APP_CTL).unwrap().label, "DesignStudio Control");
        assert_eq!(t_frame.find(ids::PAGE_ITEM_BASE).unwrap().parent_id, ids::LIST_PAGES);
        assert_eq!(t_frame.find(ids::FRAME_ITEM_BASE).unwrap().parent_id, ids::LIST_FRAMES);
        assert_eq!(t_frame.find(ids::DOC_PUBLICATION).unwrap().role, app_semantic::Role::Canvas);
        assert_eq!(t_frame.find(ids::BTN_COLS).unwrap().role, app_semantic::Role::Slider);
        let ic_frame = t_frame
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(ic_frame >= 38, "Frame tab must expose >=38 interactive controls (got {ic_frame})");

        // Zero-coordinate edits on Frame tab
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_FRAME_TEXT,
            SemanticAction::SetValue("SEMANTIC MASTHEAD"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_frame().unwrap().text, "SEMANTIC MASTHEAD");

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_VIEW_MODE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.view_mode, ViewMode::Spread);

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_CROP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.pub_doc.guides.show_crop_marks);

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_STYLE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_frame().unwrap().style, TextStyle::Heading);

        // Switch to Layout tab, verify v3 + >= 38 interactive controls & edit Master Page
        let (out, _) = handle_semantic_act(&mut eng, ids::TAB_LAYOUT, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.inspector_tab, InspectorTab::Layout);
        let t_layout = build_semantic_tree(&eng);
        t_layout.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_layout.find(ids::SLIDER_MARGIN).unwrap().role, app_semantic::Role::Slider);
        assert_eq!(t_layout.find(ids::SLIDER_GUTTER).unwrap().role, app_semantic::Role::Slider);
        let ic_layout = t_layout
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(ic_layout >= 38, "Layout tab must expose >=38 interactive controls (got {ic_layout})");

        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_MASTER_HDR,
            SemanticAction::SetValue("AGENT MASTER HEADER"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.pub_doc.master.header_text, "AGENT MASTER HEADER");

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_PRESET_A4, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.pub_doc.preset, PagePreset::A4);

        // Switch to Files tab, verify v3 + >= 38 interactive controls & export PDF/SVG/PNG + save/load .dpub
        let (out, op) = handle_semantic_act(&mut eng, ids::TAB_FILES, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        if let Some(io) = op {
            eng.execute_io(&mut fs, io);
        }
        let t_files = build_semantic_tree(&eng);
        t_files.assert_valid_v3(WIN_W, WIN_H);
        let ic_files = t_files
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(ic_files >= 38, "Files tab must expose >=38 interactive controls (got {ic_files})");

        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_FILE_PATH,
            SemanticAction::SetValue("/home/issue05.dpub"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        for (btn_id, expected_file) in [
            (ids::BTN_FILES_SAVE, "/home/issue05.dpub"),
            (ids::BTN_FILES_PDF, "/home/issue05.pdf"),
            (ids::BTN_FILES_SVG, "/home/issue05.svg"),
            (ids::BTN_FILES_PNG, "/home/issue05.png"),
        ] {
            let (out, op) = handle_semantic_act(&mut eng, btn_id, SemanticAction::Invoke);
            assert_eq!(out, SemanticOutcome::Ok);
            eng.execute_io(&mut fs, op.expect("expected PendingIo"));
            assert!(fs.files.iter().any(|(p, data)| p == expected_file && !data.is_empty()));
        }

        let t_files_after = build_semantic_tree(&eng);
        t_files_after.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_files_after.find(ids::FILE_ITEM_BASE).unwrap().parent_id, ids::LIST_FILES);

        // Reload `.dpub` via semantic file row
        let (out, op) = handle_semantic_act(&mut eng, ids::FILE_ITEM_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        eng.execute_io(&mut fs, op.unwrap());
        assert_eq!(eng.pub_doc.master.header_text, "AGENT MASTER HEADER");
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_setvalue_fallback_and_logger() {
        let mut eng = DesignEngine::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::SetValue("view spread"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.view_mode, ViewMode::Spread);

        // Focus on NID_APP_CTL
        let (out, _) = handle_semantic_act(&mut eng, semantic::NID_APP_CTL, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);

        // Layout, page, master, guides, crop, preset, columns, margins, gutter commands
        for cmd in [
            "pub.title \"Editorial Annual\"",
            "page.add",
            "page.dup",
            "page.move up",
            "page.select 1",
            "guides off",
            "guides on",
            "crop on",
            "preset a4",
            "columns 3",
            "margins =52",
            "gutter =22",
            "master on",
            "master.header \"ANNUAL EDITION\"",
            "master.footer \"FREEMODOS PRESS\"",
            "master.folio on",
        ] {
            let (out, _) = handle_semantic_act(
                &mut eng,
                semantic::NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command failed: {cmd}");
        }
        assert_eq!(eng.pub_doc.title, "Editorial Annual");
        assert_eq!(eng.pub_doc.preset, PagePreset::A4);
        assert_eq!(eng.pub_doc.guides.columns, 3);
        assert_eq!(eng.pub_doc.guides.margin_top, 52);
        assert_eq!(eng.pub_doc.guides.gutter, 22);

        // Frame CRUD, typography, alignment, link, color, Z-order, move, resize, snap, dup, delete
        for cmd in [
            "frame.add text",
            "frame.add shape",
            "frame.add quote",
            "frame.add image",
            "frame.add rule",
            "frame.select 0",
            "frame.text \"Lead Feature Headline\"",
            "frame.style display",
            "frame.align center",
            "frame.color fill #1E3A5F",
            "frame.color stroke 1",
            "frame.z up",
            "frame.move x=48 y=64",
            "frame.resize w=320 h=120",
            "frame.snap",
            "frame.dup",
            "frame.delete",
        ] {
            let (out, _) = handle_semantic_act(
                &mut eng,
                semantic::NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command failed: {cmd}");
        }

        // Scroll actions on LIST_PAGES, LIST_FRAMES, DOC_PUBLICATION
        assert_eq!(
            handle_semantic_act(&mut eng, ids::LIST_PAGES, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert!(eng.page_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut eng, ids::LIST_PAGES, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.page_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut eng, ids::LIST_FRAMES, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, ids::DOC_PUBLICATION, SemanticAction::Scroll("next")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_page, 1);

        // Adjust actions on BTN_COLS, SLIDER_MARGIN, SLIDER_GUTTER
        assert_eq!(
            handle_semantic_act(&mut eng, ids::BTN_COLS, SemanticAction::Adjust("dec")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.pub_doc.guides.columns, 2);

        assert_eq!(
            handle_semantic_act(&mut eng, semantic::NID_APP_CTL, SemanticAction::Command("tab layout")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, ids::SLIDER_MARGIN, SemanticAction::Adjust("+8")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.pub_doc.guides.margin_top, 60);
        assert_eq!(
            handle_semantic_act(&mut eng, ids::SLIDER_GUTTER, SemanticAction::Adjust("-4")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(eng.pub_doc.guides.gutter, 18);

        // Exports + file commands + help/schema/status + undo/redo/pub.new
        for cmd in [
            "file.save /home/v3_pub.dpub",
            "export.pdf /home/v3_pub.pdf",
            "export.svg /home/v3_pub.svg",
            "export.png /home/v3_pub.png",
        ] {
            let (out, op) = handle_semantic_act(
                &mut eng,
                semantic::NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "export command failed: {cmd}");
            eng.execute_io(&mut fs, op.expect("expected PendingIo"));
        }

        for cmd in ["help", "schema", "status", "undo", "redo", "page.delete", "pub.new"] {
            let (out, _) = handle_semantic_act(
                &mut eng,
                semantic::NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command failed: {cmd}");
        }

        // Dispatch via dispatch_action_logged & verify bounded/redacted logger contract
        let pre_tree = build_semantic_tree(&eng);
        let mut log_tmp = core::mem::replace(
            &mut eng.sem_log,
            app_semantic::SemanticLogger::new("designstudio"),
        );
        let res = app_semantic::dispatch_action_logged(
            semantic::NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("status")),
            &mut log_tmp,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act).0,
        );
        assert_eq!(res, SemanticOutcome::Ok);
        let inner = core::mem::replace(&mut eng.sem_log, log_tmp);
        semantic::merge_semantic_log(&mut eng.sem_log, &inner, 19);
        app_semantic::assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let eng = DesignEngine::new();
        let generated = semantic::schema_json(&eng);
        assert!(
            generated.len() <= app_semantic::SCHEMA_JSON_MAX,
            "schema_json exceeds 8 KiB: {} bytes",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"designstudio\""));
        for spec in semantic::COMMANDS {
            let needle = format!("\"verb\":\"{}\"", spec.verb);
            assert!(
                generated.contains(&needle),
                "schema_json missing verb {}",
                spec.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= app_semantic::SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "designstudio/semantic.schema.json must match semantic::schema_json(&DesignEngine::new())"
        );
    }

    #[test]
    fn write_sample_interop_v05_artifacts() {
        let dir = std::path::Path::new("/tmp/fmos_interop_v05/designstudio");
        std::fs::create_dir_all(dir).expect("create /tmp/fmos_interop_v05/designstudio");

        let mut doc = Publication::showcase();
        // Multi-page PDF 1.4 (4 pages with crisp bleed & crop marks!)
        doc.guides.show_crop_marks = true;
        let pdf_bytes = export_pdf(&doc);
        std::fs::write(dir.join("magazine.pdf"), &pdf_bytes).expect("write magazine.pdf");

        // Facing-page 2-up Feature Spread (Pages 2 & 3) as SVG 1.1
        let svg_bytes = export_svg(&doc, 1, ViewMode::Spread);
        std::fs::write(dir.join("spread.svg"), &svg_bytes).expect("write spread.svg");

        // Cover Page 1 raster PNG preview
        doc.guides.show_crop_marks = false;
        let png_bytes = export_png(&doc, 0, ViewMode::Single);
        std::fs::write(dir.join("page1.png"), &png_bytes).expect("write page1.png");

        // Full 4-page layout document in lossless `.dpub` JSON
        let dpub_bytes = serialize_dpub(&doc);
        std::fs::write(dir.join("magazine.dpub"), &dpub_bytes).expect("write magazine.dpub");

        assert!(dir.join("magazine.pdf").is_file());
        assert!(dir.join("spread.svg").is_file());
        assert!(dir.join("page1.png").is_file());
        assert!(dir.join("magazine.dpub").is_file());
    }

    #[test]
    fn cover_page_badge_spacing_and_full_short_labels() {
        let doc = Publication::showcase();
        let p1 = &doc.pages[0];
        let f101 = p1.frames.iter().find(|f| f.id == 101).unwrap();
        let f102 = p1.frames.iter().find(|f| f.id == 102).unwrap();
        let f103 = p1.frames.iter().find(|f| f.id == 103).unwrap();
        let f104 = p1.frames.iter().find(|f| f.id == 104).unwrap();
        let f105 = p1.frames.iter().find(|f| f.id == 105).unwrap();
        let f106 = p1.frames.iter().find(|f| f.id == 106).unwrap();
        let f107 = p1.frames.iter().find(|f| f.id == 107).unwrap();
        let f108 = p1.frames.iter().find(|f| f.id == 108).unwrap();

        // Defect 2B: Badge #102 widened & heightened cleanly with clear gap before #103
        assert!(f102.w >= 250 && f102.h >= 28);
        assert!(
            f102.y + f102.h + 8 <= f103.y,
            "badge #102 bottom {} must leave clear gap before #103 top {}",
            f102.y + f102.h,
            f103.y
        );
        // Backdrop #101 fully contains #102, #103, #104
        assert!(f101.y + f101.h >= f104.y + f104.h + 4);
        // No vertical overlaps among stacked cover blocks
        assert!(f103.y + f103.h <= f104.y);
        assert!(f101.y + f101.h < f105.y);
        assert!(f105.y + f105.h < f106.y);
        assert!(f106.y + f106.h < f107.y);
        assert!(f107.y + f107.h < f108.y);
        assert!(f108.y + f108.h <= 680);

        // Defect 2E: Frame::short_label does not bare-truncate at 16 chars
        assert_eq!(f102.short_label(), "#102 Shape: ISSUE 05 | EDITORIAL EDITION");
        assert!(f104.short_label().contains("Editorial Layout"));
    }
}
