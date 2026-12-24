//! PDFCraft — Visual PDF 1.4 page organizer for FreeModOS (`uitk` native desktop app).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod pdf;
#[cfg(target_os = "none")]
mod render;
#[cfg(target_os = "none")]
mod storage;

#[cfg(target_os = "none")]
mod app {
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_CONTROL, MK_LBUTTON, MK_SHIFT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_UP,
        WS_VISIBLE,
    };

    use crate::{
        engine::{
            FocusField, HitTarget, PendingFsOp, Workbench, GRID_COLS, LAYOUT, WIN_H, WIN_W, WIN_X,
            WIN_Y,
        },
        render, storage,
    };

    struct App {
        wb: Workbench,
        win_drag: Option<(i32, i32)>,
        drag_start_pt: (i32, i32),
    }

    impl App {
        fn new() -> Self {
            let mut wb = Workbench::new();
            let disk = storage::list_saved_pdfs();
            wb.refresh_library_entries(&disk);
            Self {
                wb,
                win_drag: None,
                drag_start_pt: (0, 0),
            }
        }

        fn execute_fs_op(&mut self, op: PendingFsOp) {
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
                        let disk = storage::list_saved_pdfs();
                        self.wb.refresh_library_entries(&disk);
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
                        let disk = storage::list_saved_pdfs();
                        self.wb.refresh_library_entries(&disk);
                    }
                }
                PendingFsOp::LoadDiskFile { filename, merge } => {
                    if let Some(bytes) = storage::read_pdf_file(&filename) {
                        self.wb.on_disk_pdf_loaded(&filename, &bytes, merge);
                    } else {
                        self.wb.set_status(
                            crate::engine::StatusKind::Warning,
                            alloc::format!("Failed to read {}", filename),
                        );
                    }
                }
                PendingFsOp::RefreshDiskFiles => {
                    let disk = storage::list_saved_pdfs();
                    self.wb.refresh_library_entries(&disk);
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if self.wb.focus_field != FocusField::None {
                match vk {
                    VK_ESCAPE => {
                        self.wb.focus_field = FocusField::None;
                        return true;
                    }
                    VK_BACK => return self.wb.handle_text_char(0x7F),
                    VK_RETURN => return self.wb.handle_text_char(b'\r'),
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
                    return true;
                }
                VK_RIGHT => {
                    if shift {
                        self.wb.move_selected_right();
                    } else {
                        self.wb.navigate(1);
                    }
                    return true;
                }
                VK_UP => {
                    self.wb.navigate(-(GRID_COLS as isize));
                    return true;
                }
                VK_DOWN => {
                    self.wb.navigate(GRID_COLS as isize);
                    return true;
                }
                VK_PRIOR => {
                    self.wb.scroll_by(-1);
                    return true;
                }
                VK_NEXT => {
                    self.wb.scroll_by(1);
                    return true;
                }
                VK_DELETE | VK_BACK => {
                    self.wb.delete_selected();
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
                    self.execute_fs_op(fs_op);
                    return true;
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
                self.wb.library.len(),
            )
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(&mut surf, font, win.active, &self.wb);
            drop(surf);
            let _ = client.commit_full(win);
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
        app.draw(&mut client, &mut win, &font);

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
                        redraw |= app.handle_key(k.vk, k.modifiers);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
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
                                    }
                                }
                                redraw = true;
                            } else if let Some(target) = app.wb.pressed.take() {
                                let release_hit = app.hit(p.x, p.y);
                                app.wb.hover = release_hit;
                                if release_hit == Some(target) {
                                    let multi = (p.buttons & (MK_SHIFT | MK_CONTROL)) != 0;
                                    if let Some(op) = app.wb.handle_click(target, multi) {
                                        app.execute_fs_op(op);
                                    }
                                }
                                redraw = true;
                            }
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel > 0 {
                                app.wb.scroll_by(-1);
                            } else if p.wheel < 0 {
                                app.wb.scroll_by(1);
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
