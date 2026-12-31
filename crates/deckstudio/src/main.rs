//! DeckStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` PowerPoint-compatible
//! `.pptx` presentation studio, layout engine, PDF 1.4 exporter & fullscreen presenter.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod model;
mod pptx;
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
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            DeckEngine, FocusField, HitTarget, PendingIo, WIN_H, WIN_W, WIN_X, WIN_Y,
        },
        semantic::{self, ids, NID_APP_CTL},
        ui,
    };

    const VK_F5: u16 = 0x74;

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn hit_node_meta(target: HitTarget) -> (u32, &'static str) {
        match target {
            HitTarget::BtnNew => (ids::BTN_NEW, "deck.new"),
            HitTarget::BtnOpen => (ids::BTN_OPEN, "tab.files"),
            HitTarget::BtnSave => (ids::BTN_SAVE, "file.save"),
            HitTarget::BtnPdf => (ids::BTN_PDF, "export.pdf"),
            HitTarget::BtnPresent => (ids::BTN_PRESENT, "present.on"),
            HitTarget::BtnAddSlide => (ids::BTN_ADD_SLIDE, "slide.add"),
            HitTarget::BtnDupSlide => (ids::BTN_DUP_SLIDE, "slide.dup"),
            HitTarget::BtnDelSlide => (ids::BTN_DEL_SLIDE, "slide.delete"),
            HitTarget::BtnTheme => (ids::BTN_THEME, "theme.next"),
            HitTarget::BtnLayout => (ids::BTN_LAYOUT, "slide.layout"),
            HitTarget::BtnAddText => (ids::BTN_ADD_TEXT, "elem.add_text"),
            HitTarget::BtnAddShape => (ids::BTN_ADD_SHAPE, "elem.add_shape"),
            HitTarget::BtnAddTable => (ids::BTN_ADD_TABLE, "elem.add_table"),
            HitTarget::BtnUndo => (ids::BTN_UNDO, "undo"),
            HitTarget::BtnRedo => (ids::BTN_REDO, "redo"),
            HitTarget::BtnSlideUp => (ids::BTN_SLIDE_UP, "slide.move_up"),
            HitTarget::BtnSlideDown => (ids::BTN_SLIDE_DOWN, "slide.move_down"),
            HitTarget::Thumb(v) => (ids::SLIDE_ITEM_BASE + v as u32, "slide.select"),
            HitTarget::BtnFilmPrev => (ids::BTN_FILM_PREV, "filmstrip.up"),
            HitTarget::BtnFilmNext => (ids::BTN_FILM_NEXT, "filmstrip.down"),
            HitTarget::Canvas => (ids::DOC_ACTIVE_SLIDE, "canvas.click"),
            HitTarget::NotesInput => (ids::INPUT_SPEAKER_NOTES, "notes.focus"),
            HitTarget::TabElement => (ids::TAB_ELEMENT, "tab.element"),
            HitTarget::TabFiles => (ids::TAB_FILES, "tab.files"),
            HitTarget::ElemRow(v) => (ids::ELEM_ITEM_BASE + v as u32, "elem.select"),
            HitTarget::ElemTextInput => (ids::INPUT_ELEM_TEXT, "elem_text.focus"),
            HitTarget::BtnFontDec => (ids::BTN_FONT_DEC, "elem.font_dec"),
            HitTarget::BtnFontInc => (ids::BTN_FONT_INC, "elem.font_inc"),
            HitTarget::BtnBold => (ids::CHK_BOLD, "elem.bold"),
            HitTarget::BtnCycleStyle => (ids::BTN_CYCLE_STYLE, "elem.style"),
            HitTarget::Swatch(i) => (ids::SWATCH_BASE + i as u32, "elem.color"),
            HitTarget::BtnMoveL => (ids::BTN_MOVE_L, "elem.move_l"),
            HitTarget::BtnMoveU => (ids::BTN_MOVE_U, "elem.move_u"),
            HitTarget::BtnMoveD => (ids::BTN_MOVE_D, "elem.move_d"),
            HitTarget::BtnMoveR => (ids::BTN_MOVE_R, "elem.move_r"),
            HitTarget::BtnWDec => (ids::BTN_W_DEC, "elem.w_dec"),
            HitTarget::BtnWInc => (ids::BTN_W_INC, "elem.w_inc"),
            HitTarget::BtnHDec => (ids::BTN_H_DEC, "elem.h_dec"),
            HitTarget::BtnHInc => (ids::BTN_H_INC, "elem.h_inc"),
            HitTarget::BtnRemoveElem => (ids::BTN_REMOVE_ELEM, "elem.delete"),
            HitTarget::FilePathInput => (ids::INPUT_FILE_PATH, "file_path.focus"),
            HitTarget::BtnFilesSave => (ids::BTN_FILES_SAVE, "file.save"),
            HitTarget::BtnFilesPdf => (ids::BTN_FILES_PDF, "export.pdf"),
            HitTarget::BtnFilesRefresh => (ids::BTN_FILES_REFRESH, "file.refresh"),
            HitTarget::FileRow(v) => (ids::FILE_ITEM_BASE + v as u32, "file.open"),
            HitTarget::PresPrev => (ids::BTN_PRES_PREV, "present.prev"),
            HitTarget::PresNext => (ids::BTN_PRES_NEXT, "present.next"),
            HitTarget::PresExit => (ids::BTN_PRES_EXIT, "present.exit"),
            HitTarget::PresCanvas => (ids::DOC_ACTIVE_SLIDE, "present.advance"),
        }
    }

    struct App {
        eng: DeckEngine,
        fs: NativeFs,
        win_drag: Option<(i32, i32)>,
    }

    impl App {
        fn new(args: &[u8]) -> Self {
            let mut eng = DeckEngine::new();
            let ts = now_ms();
            eng.set_clock_ms(ts);
            let mut fs = NativeFs::new();
            eng.execute_io_with_actor(&mut fs, PendingIo::RefreshFiles, LogActor::App);

            if let Ok(arg_str) = core::str::from_utf8(args) {
                for tok in arg_str.split(|c: char| c.is_ascii_whitespace() || c == '\0') {
                    if tok.starts_with('/') && tok.to_ascii_lowercase().ends_with(".pptx") {
                        eng.execute_io_with_actor(
                            &mut fs,
                            PendingIo::LoadFile(String::from(tok)),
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
                "deckstudio",
                &format!(
                    "slides={} theme={}",
                    eng.slide_count(),
                    eng.deck.theme.name()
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
                "deckstudio",
                reason,
            );
            let _ = self.eng.sem_log.flush_to_os(client, wid);
        }

        fn hit(&self, x: i32, y: i32) -> Option<HitTarget> {
            let lay = self.eng.layout();
            let vis_thumbs = self.eng.slide_count().saturating_sub(self.eng.film_scroll);
            let vis_elems = self
                .eng
                .active_slide()
                .elements
                .len()
                .saturating_sub(self.eng.elem_scroll);
            let vis_files = self.eng.home_files.len();
            lay.hit_test(
                x,
                y,
                self.eng.presenting,
                self.eng.inspector_tab,
                vis_thumbs,
                vis_elems,
                vis_files,
            )
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ts = now_ms();
            self.eng.set_clock_ms(ts);
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            if alt {
                return false;
            }

            if vk == VK_F5 {
                self.eng.toggle_presenter();
                self.eng.sem_log.log_human(
                    ts,
                    ids::BTN_PRESENT,
                    "shortcut.f5",
                    "Presenter",
                    if self.eng.presenting { "on" } else { "off" },
                );
                return true;
            }

            if self.eng.presenting {
                let changed = match vk {
                    VK_ESCAPE => {
                        self.eng.exit_presenter();
                        true
                    }
                    VK_RIGHT | VK_NEXT | VK_DOWN | VK_SPACE | VK_RETURN => {
                        if !self.eng.next_slide() {
                            self.eng.exit_presenter();
                        }
                        true
                    }
                    VK_LEFT | VK_PRIOR | VK_UP | VK_BACK => self.eng.prev_slide(),
                    VK_HOME => self.eng.select_slide(0),
                    VK_END => {
                        let last = self.eng.slide_count().saturating_sub(1);
                        self.eng.select_slide(last)
                    }
                    _ => false,
                };
                if changed {
                    self.eng.sem_log.log_human(
                        ts,
                        ids::DOC_ACTIVE_SLIDE,
                        "present.key",
                        "Presenter",
                        &format!("slide={}", self.eng.current_slide + 1),
                    );
                }
                return changed;
            }

            // Global Ctrl shortcuts
            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, mods) {
                    match ch.to_ascii_lowercase() {
                        b's' => {
                            let path = self.eng.pptx_save_path();
                            self.eng.execute_io_with_actor(
                                &mut self.fs,
                                PendingIo::SavePptx(path),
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
                        b'z' => {
                            if self.eng.undo() {
                                self.eng
                                    .sem_log
                                    .log_human(ts, ids::BTN_UNDO, "shortcut.undo", "Deck", "undo");
                                return true;
                            }
                            return false;
                        }
                        b'y' => {
                            if self.eng.redo() {
                                self.eng
                                    .sem_log
                                    .log_human(ts, ids::BTN_REDO, "shortcut.redo", "Deck", "redo");
                                return true;
                            }
                            return false;
                        }
                        b'd' => {
                            self.eng.duplicate_slide();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_DUP_SLIDE,
                                "shortcut.dup",
                                "Slide",
                                &format!("slide={}", self.eng.current_slide + 1),
                            );
                            return true;
                        }
                        b'n' => {
                            self.eng.new_deck();
                            self.eng.sem_log.log_human(
                                ts,
                                ids::BTN_NEW,
                                "shortcut.new",
                                "Deck",
                                "blank",
                            );
                            return true;
                        }
                        _ => {}
                    }
                }
                return false;
            }

            // Focused text fields
            if self.eng.focus != FocusField::None {
                let focus_nid = match self.eng.focus {
                    FocusField::ElementText => ids::INPUT_ELEM_TEXT,
                    FocusField::SpeakerNotes => ids::INPUT_SPEAKER_NOTES,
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
                            let path = self.eng.pptx_save_path();
                            self.eng.execute_io_with_actor(
                                &mut self.fs,
                                PendingIo::SavePptx(path),
                                LogActor::Human,
                            );
                            self.eng.focus = FocusField::None;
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

            // Unfocused navigation / element shortcuts
            let (changed, nid, verb) = match vk {
                VK_PRIOR => (self.eng.prev_slide(), ids::DOC_ACTIVE_SLIDE, "slide.prev"),
                VK_NEXT => (self.eng.next_slide(), ids::DOC_ACTIVE_SLIDE, "slide.next"),
                VK_HOME => (self.eng.select_slide(0), ids::DOC_ACTIVE_SLIDE, "slide.first"),
                VK_END => {
                    let last = self.eng.slide_count().saturating_sub(1);
                    (self.eng.select_slide(last), ids::DOC_ACTIVE_SLIDE, "slide.last")
                }
                VK_DELETE => (
                    self.eng.remove_selected_element(),
                    ids::BTN_REMOVE_ELEM,
                    "elem.delete",
                ),
                VK_LEFT => (self.eng.nudge_selected(-16, 0), ids::BTN_MOVE_L, "elem.nudge"),
                VK_RIGHT => (self.eng.nudge_selected(16, 0), ids::BTN_MOVE_R, "elem.nudge"),
                VK_UP => (self.eng.nudge_selected(0, -16), ids::BTN_MOVE_U, "elem.nudge"),
                VK_DOWN => (self.eng.nudge_selected(0, 16), ids::BTN_MOVE_D, "elem.nudge"),
                _ => (false, 0, ""),
            };
            if changed {
                self.eng
                    .sem_log
                    .log_human(ts, nid, verb, "Deck", &self.eng.status_msg);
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
            "DeckStudio Pro",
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
                            SemanticLogger::new("deckstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, op) =
                                    semantic::handle_semantic_act(&mut app.eng, nid, action);
                                if let Some(io) = op {
                                    app.eng.execute_io_with_actor(&mut app.fs, io, LogActor::Agent);
                                }
                                outcome
                            },
                        );
                        let inner = core::mem::replace(&mut app.eng.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut app.eng.sem_log, &inner, act_id);
                        let _ = app.eng.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.eng.hover = None;
                            app.eng.pressed = None;
                            app.win_drag = None;
                            app.eng.canvas_mouse_up();
                        }
                        redraw = true;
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
                                        ids::DOC_ACTIVE_SLIDE,
                                        "canvas.select",
                                        "Slide Canvas",
                                        &app.eng.status_msg,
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
                            } else if app.eng.drag_elem.is_some() {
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
                            let was_drag = app.eng.drag_elem.is_some();
                            app.eng.canvas_mouse_up();
                            if was_drag {
                                let ts = now_ms();
                                app.eng.set_clock_ms(ts);
                                if let Some(el) = app.eng.active_element() {
                                    app.eng.sem_log.log_human(
                                        ts,
                                        ids::DOC_ACTIVE_SLIDE,
                                        "canvas.drag",
                                        &el.short_label(),
                                        &format!("({},{})", el.x, el.y),
                                    );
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
                                        "DeckStudio",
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
                                app.eng.prev_slide()
                            } else if p.wheel < 0 {
                                app.eng.next_slide()
                            } else {
                                false
                            };
                            if scrolled {
                                app.eng.sem_log.log_human(
                                    ts,
                                    ids::DOC_ACTIVE_SLIDE,
                                    "wheel.slide",
                                    "Slide Canvas",
                                    &format!("slide={}", app.eng.current_slide + 1),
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
        let eng = engine::DeckEngine::new();
        println!("{}", semantic::schema_json(&eng));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use super::*;
    use app_semantic::{SemanticAction, SemanticOutcome};
    use engine::{DeckEngine, InspectorTab, PendingIo, WIN_H, WIN_W};
    use model::{Deck, ElementKind, LayoutKind, ShapeKind, TextRole, ThemeKind, EMU_SLIDE_H, EMU_SLIDE_W};
    use pptx::{export_pdf, parse_pptx, write_pptx};
    use semantic::{build_semantic_tree, handle_semantic_act, ids};
    use studio_io::{parse_xml, parse_zip, zip_find, MemoryFs};

    #[test]
    fn pptx_roundtrip_preserves_slides_geometry_shapes_tables_and_notes() {
        let orig = Deck::showcase();
        assert_eq!(orig.slides.len(), 4);

        let pptx_bytes = write_pptx(&orig);
        assert!(pptx_bytes.starts_with(b"PK\x03\x04"));

        // Verify raw OOXML 16:9 slide size in ppt/presentation.xml
        let entries = parse_zip(&pptx_bytes).expect("valid zip");
        let pres_xml = core::str::from_utf8(zip_find(&entries, "ppt/presentation.xml").unwrap()).unwrap();
        let pres = parse_xml(pres_xml).unwrap();
        let sz = pres.child("sldSz").unwrap();
        assert_eq!(sz.attr("cx"), Some(format!("{EMU_SLIDE_W}").as_str()));
        assert_eq!(sz.attr("cy"), Some(format!("{EMU_SLIDE_H}").as_str()));

        let parsed = parse_pptx(&pptx_bytes).expect("parse_pptx succeeded");
        assert_eq!(parsed.title, "FreeModOS Studio Deck");
        assert_eq!(parsed.slides.len(), 4);
        assert_eq!(parsed.slides[0].title_text(), "FreeModOS Studio Deck");
        assert!(parsed.slides[0].notes.contains("Presenter Mode"));
        assert_eq!(parsed.slides[1].title_text(), "Architecture & Key Capabilities");

        // Verify bullets & shapes on Slide 2
        let has_bullets = parsed.slides[1].elements.iter().any(|e| {
            matches!(
                &e.kind,
                ElementKind::TextBox {
                    role: TextRole::Bullets,
                    text,
                    ..
                } if text.contains("ECMA-376 OOXML")
            )
        });
        assert!(has_bullets, "Slide 2 bullets must roundtrip");

        let has_ellipse = parsed.slides[1].elements.iter().any(|e| {
            matches!(
                &e.kind,
                ElementKind::Shape {
                    shape: ShapeKind::Ellipse,
                    label,
                    ..
                } if label.contains("MIT Licensed")
            )
        });
        assert!(has_ellipse, "Slide 2 ellipse shape must roundtrip");

        // Verify Table on Slide 4
        let table = parsed.slides[3]
            .elements
            .iter()
            .find_map(|e| match &e.kind {
                ElementKind::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .expect("Slide 4 must contain table");
        assert_eq!(table.len(), 5);
        assert_eq!(table[0][0], "Capability");
        assert_eq!(table[1][1], "Native Read/Write");
        assert!(parsed.slides[3].notes.contains("python-pptx"));
    }

    #[test]
    fn pptx_roundtrip_preserves_utf8_korean_text_and_notes() {
        let mut deck = Deck::new_blank(ThemeKind::CleanPaper);
        deck.title = String::from("프리모드OS 발표자료");
        deck.author = String::from("데크스튜디오");
        deck.slides[0].notes = String::from("발표자 노트: 한글 UTF-8 완벽 지원!");
        if let Some(el) = deck.slides[0].elements.iter_mut().find(|e| matches!(e.kind, ElementKind::TextBox { .. })) {
            el.set_text_value("FreeModOS 한글 프레젠테이션");
        }
        let mut tbl_slide = deck.build_layout_slide(LayoutKind::DataTable, 2);
        tbl_slide.notes = String::from("두 번째 슬라이드 표 설명");
        for el in &mut tbl_slide.elements {
            if let ElementKind::Table { rows, .. } = &mut el.kind {
                rows[0][0] = String::from("항목");
                rows[1][0] = String::from("성능");
            }
        }
        deck.slides.push(tbl_slide);

        let bytes = write_pptx(&deck);
        let back = parse_pptx(&bytes).expect("Korean pptx parse");
        assert_eq!(back.title, "프리모드OS 발표자료");
        assert_eq!(back.slides.len(), 2);
        assert_eq!(back.slides[0].title_text(), "FreeModOS 한글 프레젠테이션");
        assert_eq!(back.slides[0].notes, "발표자 노트: 한글 UTF-8 완벽 지원!");
        assert_eq!(back.slides[1].notes, "두 번째 슬라이드 표 설명");
        let tbl_rows = back.slides[1]
            .elements
            .iter()
            .find_map(|e| match &e.kind {
                ElementKind::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        assert_eq!(tbl_rows[0][0], "항목");
        assert_eq!(tbl_rows[1][0], "성능");
    }

    #[test]
    fn pdf_export_creates_valid_multipage_16x9_pdf() {
        let deck = Deck::showcase();
        let pdf = export_pdf(&deck);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.contains("/Count 4"));
        assert!(s.contains("/MediaBox [0 0 960 540]"));
    }

    #[test]
    fn engine_slide_crud_reorder_theme_layout_presenter_and_undo_redo() {
        let mut eng = DeckEngine::new();
        assert_eq!(eng.slide_count(), 4);
        assert_eq!(eng.deck.theme, ThemeKind::MidnightPro);

        // Add & Duplicate & Reorder
        eng.add_slide(LayoutKind::TwoColumn);
        assert_eq!(eng.slide_count(), 5);
        assert_eq!(eng.current_slide, 1);

        eng.duplicate_slide();
        assert_eq!(eng.slide_count(), 6);
        assert_eq!(eng.current_slide, 2);

        let moved_id = eng.active_slide().id;
        assert!(eng.move_slide_up());
        assert_eq!(eng.current_slide, 1);
        assert_eq!(eng.active_slide().id, moved_id);
        assert!(eng.move_slide_down());
        assert_eq!(eng.current_slide, 2);

        // Delete slide & Undo/Redo
        assert!(eng.delete_slide());
        assert_eq!(eng.slide_count(), 5);
        assert!(eng.undo());
        assert_eq!(eng.slide_count(), 6);
        assert!(eng.redo());
        assert_eq!(eng.slide_count(), 5);

        // Cycle theme & layout
        eng.cycle_theme();
        assert_eq!(eng.deck.theme, ThemeKind::CleanPaper);
        let prev_layout = eng.active_slide().layout;
        eng.cycle_layout();
        assert_eq!(eng.active_slide().layout, prev_layout.next());

        // Element CRUD, nudge, resize, text edit
        let before_el = eng.active_slide().elements.len();
        eng.add_textbox();
        eng.add_shape();
        eng.add_table();
        assert_eq!(eng.active_slide().elements.len(), before_el + 3);
        let orig_x = eng.active_element().unwrap().x;
        let orig_w = eng.active_element().unwrap().w;
        assert!(eng.nudge_selected(20, 0));
        assert_eq!(eng.active_element().unwrap().x, orig_x + 20);
        assert!(eng.resize_selected(-20, 0));
        assert_eq!(eng.active_element().unwrap().w, orig_w - 20);
        assert!(eng.remove_selected_element());
        assert_eq!(eng.active_slide().elements.len(), before_el + 2);

        // Presenter Mode
        assert!(!eng.presenting);
        eng.enter_presenter();
        assert!(eng.presenting);
        eng.select_slide(0);
        assert!(eng.next_slide());
        assert_eq!(eng.current_slide, 1);
        assert!(eng.prev_slide());
        assert_eq!(eng.current_slide, 0);
        eng.exit_presenter();
        assert!(!eng.presenting);
    }

    #[test]
    fn memory_fs_save_refresh_load_and_pdf_export() {
        let mut eng = DeckEngine::new();
        let mut fs = MemoryFs::new();

        eng.execute_io(&mut fs, PendingIo::SavePptx(String::from("/home/q4_deck.pptx")));
        eng.execute_io(&mut fs, PendingIo::ExportPdf(String::from("/home/q4_deck.pdf")));
        eng.execute_io(&mut fs, PendingIo::RefreshFiles);

        assert_eq!(eng.home_files.len(), 1);
        assert_eq!(eng.home_files[0].name, "q4_deck.pptx");

        // Mutate deck then reload saved deck from MemoryFs
        eng.new_deck();
        assert_eq!(eng.slide_count(), 1);
        eng.execute_io(&mut fs, PendingIo::LoadFile(String::from("/home/q4_deck.pptx")));
        assert_eq!(eng.slide_count(), 4);
        assert_eq!(eng.deck.slides[0].title_text(), "FreeModOS Studio Deck");
    }

    #[test]
    fn semantic_tree_invariants_and_zero_coordinate_actions() {
        let mut eng = DeckEngine::new();
        let mut fs = MemoryFs::new();

        // 1. Validate Element tab semantic tree v3 (NID_APP_CTL, CAP_*, parent_id)
        let t_elem = build_semantic_tree(&eng);
        t_elem.assert_valid_v3(WIN_W, WIN_H);
        assert!(t_elem.len() <= app_semantic::MAX_NODES);
        assert_eq!(t_elem.find(semantic::NID_APP_CTL).unwrap().label, "DeckStudio Control");
        assert_eq!(t_elem.find(ids::SLIDE_ITEM_BASE).unwrap().parent_id, ids::LIST_SLIDES);
        assert_eq!(t_elem.find(ids::ELEM_ITEM_BASE).unwrap().parent_id, ids::LIST_ELEMENTS);
        assert_eq!(t_elem.find(ids::SLIDER_FONT_SIZE).unwrap().role, app_semantic::Role::Slider);
        assert_eq!(t_elem.find(ids::DOC_ACTIVE_SLIDE).unwrap().role, app_semantic::Role::Canvas);

        // 2. Edit element text and speaker notes via SetValue
        let (out, op) = handle_semantic_act(
            &mut eng,
            ids::INPUT_ELEM_TEXT,
            SemanticAction::SetValue("Agent Updated Title"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(op.is_none());
        assert_eq!(eng.active_element().unwrap().text_value(), "Agent Updated Title");

        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_SPEAKER_NOTES,
            SemanticAction::SetValue("Agent speaker note for Q&A"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_slide().notes, "Agent speaker note for Q&A");

        // 3. Add slide, cycle theme & layout via semantic invoke
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_ADD_SLIDE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.slide_count(), 5);

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_THEME, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.deck.theme, ThemeKind::CleanPaper);

        let (out, _) = handle_semantic_act(&mut eng, ids::CHK_BOLD, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);

        // 4. Enter & validate Presenter Mode semantic tree v3
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_PRESENT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.presenting);
        let t_pres = build_semantic_tree(&eng);
        t_pres.assert_valid_v3(WIN_W, WIN_H);

        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_PRES_NEXT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut eng, ids::BTN_PRES_EXIT, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.presenting);

        // 5. Switch to Files tab, set file path, save PPTX & export PDF
        let (out, op) = handle_semantic_act(&mut eng, ids::TAB_FILES, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.inspector_tab, InspectorTab::Files);
        if let Some(io) = op {
            eng.execute_io(&mut fs, io);
        }

        let t_files = build_semantic_tree(&eng);
        t_files.assert_valid_v3(WIN_W, WIN_H);

        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::INPUT_FILE_PATH,
            SemanticAction::SetValue("/home/agent_deck.pptx"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        let (out, op) = handle_semantic_act(&mut eng, ids::BTN_FILES_SAVE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, Some(PendingIo::SavePptx(String::from("/home/agent_deck.pptx"))));
        eng.execute_io(&mut fs, op.unwrap());

        let (out, op) = handle_semantic_act(&mut eng, ids::BTN_FILES_PDF, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(op, Some(PendingIo::ExportPdf(String::from("/home/agent_deck.pdf"))));
        eng.execute_io(&mut fs, op.unwrap());

        let t_files_after = build_semantic_tree(&eng);
        t_files_after.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(t_files_after.find(ids::FILE_ITEM_BASE).unwrap().parent_id, ids::LIST_FILES);
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_setvalue_fallback_and_logger() {
        let mut eng = DeckEngine::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL routes directly to command execution
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::SetValue("theme emerald"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.deck.theme, ThemeKind::EmeraldTech);

        // Focus on NID_APP_CTL
        let (out, _) = handle_semantic_act(&mut eng, semantic::NID_APP_CTL, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);

        // Deck, slide, theme, layout, notes commands
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("deck.title \"Q4 Platform Review\""),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.deck.title, "Q4 Platform Review");

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("slide.add kpi"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.slide_count(), 5);
        assert_eq!(eng.active_slide().layout, LayoutKind::KpiMetrics);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("slide.dup"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.slide_count(), 6);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("slide.move up"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("slide.layout two_col"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_slide().layout, LayoutKind::TwoColumn);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("slide.notes \"Key architecture takeaways\""),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_slide().notes, "Key architecture takeaways");

        // Element CRUD, font adjust, bold, style, color, move, resize, delete
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.add text"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.add shape"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.add table"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.select 0"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.selected_elem, Some(0));

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.text \"Semantic Control v3\""),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_element().unwrap().text_value(), "Semantic Control v3");

        // Adjust on SLIDER_FONT_SIZE + SetValue on SLIDER_FONT_SIZE + command elem.font
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::SLIDER_FONT_SIZE,
            SemanticAction::Adjust("=24"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_element().unwrap().font_size(), 24);
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::SLIDER_FONT_SIZE,
            SemanticAction::Adjust("+4"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_element().unwrap().font_size(), 28);
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.font dec"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.active_element().unwrap().font_size(), 26);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.bold on"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.active_element().unwrap().is_bold());

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.style"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.color #38BDF8"),
        );
        assert_eq!(out, SemanticOutcome::Ok);

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.move x=100 y=120"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!((eng.active_element().unwrap().x, eng.active_element().unwrap().y), (100, 120));

        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("elem.resize w=500 h=140"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!((eng.active_element().unwrap().w, eng.active_element().unwrap().h), (500, 140));

        // Scroll actions on LIST_SLIDES, LIST_ELEMENTS, DOC_ACTIVE_SLIDE
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::LIST_SLIDES,
            SemanticAction::Scroll("down"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.film_scroll > 0);
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::LIST_SLIDES,
            SemanticAction::Scroll("top"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.film_scroll, 0);

        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::LIST_ELEMENTS,
            SemanticAction::Scroll("down"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::DOC_ACTIVE_SLIDE,
            SemanticAction::Scroll("next"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::DOC_ACTIVE_SLIDE,
            SemanticAction::Command("present on"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(eng.presenting);
        let (out, _) = handle_semantic_act(
            &mut eng,
            ids::DOC_ACTIVE_SLIDE,
            SemanticAction::Scroll("prev"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("present off"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(!eng.presenting);

        // File I/O + help/schema/status commands
        let (out, op) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("file.save /home/cmd_deck.pptx"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        eng.execute_io(&mut fs, op.unwrap());

        let (out, op) = handle_semantic_act(
            &mut eng,
            semantic::NID_APP_CTL,
            SemanticAction::Command("export.pdf /home/cmd_deck.pdf"),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        eng.execute_io(&mut fs, op.unwrap());

        for cmd in ["help", "schema", "status", "undo", "redo", "elem.delete", "slide.delete", "deck.new"] {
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
            app_semantic::SemanticLogger::new("deckstudio"),
        );
        let res = app_semantic::dispatch_action_logged(
            semantic::NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("status")),
            &mut log_tmp,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act).0,
        );
        assert_eq!(res, SemanticOutcome::Ok);
        let inner = core::mem::replace(&mut eng.sem_log, log_tmp);
        semantic::merge_semantic_log(&mut eng.sem_log, &inner, 7);
        app_semantic::assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let eng = DeckEngine::new();
        let generated = semantic::schema_json(&eng);
        assert!(
            generated.len() <= app_semantic::SCHEMA_JSON_MAX,
            "schema_json exceeds 8 KiB: {} bytes",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"deckstudio\""));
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
            "deckstudio/semantic.schema.json must match semantic::schema_json(&DeckEngine::new())"
        );
    }

    #[test]
    fn all_themes_all_layouts_and_canvas_hit_drag() {
        let mut eng = DeckEngine::new();
        // Cycle through all 5 themes and ensure each builds a valid semantic v3 tree
        for _ in 0..ThemeKind::ALL.len() {
            eng.cycle_theme();
            build_semantic_tree(&eng).assert_valid_v3(WIN_W, WIN_H);
        }
        assert_eq!(eng.deck.theme, ThemeKind::MidnightPro);

        // Build and verify all 5 layouts
        for lay in [
            LayoutKind::TitleCover,
            LayoutKind::TitleBullets,
            LayoutKind::TwoColumn,
            LayoutKind::KpiMetrics,
            LayoutKind::DataTable,
        ] {
            eng.add_slide(lay);
            assert_eq!(eng.active_slide().layout, lay);
            assert!(!eng.active_slide().elements.is_empty());
        }

        // Verify canvas pointer selection and drag-to-move
        eng.select_slide(0);
        let lay = eng.layout();
        // Map Slide 1 title center (72+400, 146+50) -> canvas pixels
        let title_r = engine::Layout::map_logical_rect(lay.canvas, 72, 146, 816, 112);
        let cx = (title_r.left + title_r.right) / 2;
        let cy = (title_r.top + title_r.bottom) / 2;
        assert!(eng.canvas_mouse_down(cx, cy));
        assert!(eng.active_element().is_some());
        let orig_x = eng.active_element().unwrap().x;
        assert!(eng.canvas_mouse_drag(cx + 25, cy + 10));
        assert!(eng.active_element().unwrap().x > orig_x);
        eng.canvas_mouse_up();
        assert!(eng.undo());
        assert_eq!(eng.active_element().unwrap().x, orig_x);
    }

    #[test]
    fn parse_pptx_rejects_corrupt_data_gracefully() {
        assert!(parse_pptx(b"").is_err());
        assert!(parse_pptx(b"not a zip archive at all").is_err());
        let empty_zip = studio_io::write_zip(&[("readme.txt", b"hello", studio_io::ZipMethod::Store)]);
        assert!(parse_pptx(&empty_zip).is_err());
    }

    #[test]
    fn interop_dump_and_external_python_pptx_readback() {
        let dir = std::path::Path::new("/tmp/fmos_interop_deckstudio");
        if std::env::var("FMOS_DUMP_INTEROP").ok().as_deref() == Some("1") {
            std::fs::create_dir_all(dir).expect("create interop dir");
            let deck = Deck::showcase();
            let pptx_bytes = write_pptx(&deck);
            let pdf_bytes = export_pdf(&deck);
            std::fs::write(dir.join("sample.pptx"), &pptx_bytes).expect("write sample.pptx");
            std::fs::write(dir.join("sample.pdf"), &pdf_bytes).expect("write sample.pdf");
        }

        let ext = dir.join("external_from_python.pptx");
        if ext.is_file() {
            let bytes = std::fs::read(&ext).expect("read external_from_python.pptx");
            let parsed = parse_pptx(&bytes).expect("parse external python-pptx file");
            assert_eq!(parsed.slides.len(), 2, "expected 2 slides from external_from_python.pptx");
            assert_eq!(parsed.title, "Python-PPTX Interop Deck (한국어)");

            // Slide 1 checks: Korean title, bullets, RoundRect badge, Korean notes
            let s1_texts: String = parsed.slides[0]
                .elements
                .iter()
                .map(|e| e.text_value())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(s1_texts.contains("FreeModOS 한국어 프레젠테이션"), "missing S1 title: {s1_texts}");
            assert!(s1_texts.contains("Native OOXML compatibility"), "missing S1 bullet 1: {s1_texts}");
            assert!(s1_texts.contains("한글 UTF-8 완벽 라운드트립"), "missing S1 Korean bullet: {s1_texts}");
            assert!(s1_texts.contains("Verified Badge 배지"), "missing S1 badge: {s1_texts}");
            assert!(
                parsed.slides[0].elements.iter().any(|e| matches!(
                    &e.kind,
                    ElementKind::Shape { shape: ShapeKind::RoundRect, .. }
                )),
                "missing S1 RoundRect shape"
            );
            assert!(
                parsed.slides[0].notes.contains("한글 발표자 메모 테스트입니다"),
                "missing S1 Korean speaker notes: {}",
                parsed.slides[0].notes
            );

            // Slide 2 checks: Title, 3x3 table with Korean headers, Arrow shape, notes
            let s2_texts: String = parsed.slides[1]
                .elements
                .iter()
                .map(|e| e.text_value())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(s2_texts.contains("Quarterly Metrics & 분기 지표"), "missing S2 title: {s2_texts}");
            let tbl_rows = parsed.slides[1]
                .elements
                .iter()
                .find_map(|e| match &e.kind {
                    ElementKind::Table { rows, .. } => Some(rows),
                    _ => None,
                })
                .expect("S2 must contain parsed table");
            assert_eq!(tbl_rows.len(), 3);
            assert_eq!(tbl_rows[0], vec!["Metric", "Q1 결과", "Q2 목표"]);
            assert_eq!(tbl_rows[2], vec!["OOXML Score", "100%", "100%"]);
            assert!(
                parsed.slides[1].elements.iter().any(|e| matches!(
                    &e.kind,
                    ElementKind::Shape { shape: ShapeKind::Arrow, .. }
                )),
                "missing S2 Arrow shape"
            );
            assert!(
                parsed.slides[1].notes.contains("Review Q1/Q2 table metrics"),
                "missing S2 speaker notes: {}",
                parsed.slides[1].notes
            );
        }
    }
}
