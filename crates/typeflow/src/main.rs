//! TypeFlow — Native FreeModOS `uitk` Monkeytype-inspired typing studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod drills;
mod engine;
mod layout;

#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::string::String;
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, VK_BACK, VK_ESCAPE, VK_F1, VK_RETURN, VK_TAB,
        WS_VISIBLE,
    };

    use crate::engine::{EditorFocus, SessionPhase, TypeFlowEngine};
    use crate::layout::{self, ActiveTab, Hit, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::{storage, ui};

    const RUNNING_TICK_TIMEOUT_NS: u64 = 200_000_000; // 200 ms for live countdown & WPM updates

    struct App {
        engine: TypeFlowEngine,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
    }

    impl App {
        fn new() -> Self {
            let mut engine = TypeFlowEngine::new();
            if let Some(raw_drills) = storage::load_custom_drills() {
                if engine.deserialize_custom_drills(&raw_drills) {
                    engine.load_current_passage();
                }
            }
            if let Some(raw_stats) = storage::load_stats() {
                if engine.deserialize_stats(&raw_stats) {
                    engine.status_msg = String::from("Loaded saved TypeFlow stats — start typing!");
                }
            }
            Self {
                engine,
                hover: None,
                pressed: None,
                drag: None,
                font: Font8x16::embedded(),
            }
        }

        fn flush_storage(&mut self) {
            if self.engine.dirty_stats {
                let blob = self.engine.serialize_stats();
                if storage::save_stats(&blob) {
                    self.engine.dirty_stats = false;
                } else {
                    // Don't retry infinitely if storage is read-only
                    self.engine.dirty_stats = false;
                }
            }
            if self.engine.dirty_drills {
                let blob = self.engine.serialize_custom_drills();
                if storage::save_custom_drills(&blob) {
                    self.engine.dirty_drills = false;
                } else {
                    self.engine.dirty_drills = false;
                }
            }
        }

        fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
            let drill_count = if self.engine.tab == ActiveTab::Drills {
                self.engine.filtered_drills().len()
            } else {
                0
            };
            layout::hit_test(self.engine.tab, x, y, self.engine.history.len(), drill_count)
        }

        fn handle_key(&mut self, vk: u16, mods: u32, now_ns: u64) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;

            // Global function-key tab switching (F1 / F2 / F3)
            if vk == VK_F1 {
                return self.engine.handle_hit(Hit::Tab(ActiveTab::Practice));
            }
            if vk == VK_F1 + 1 {
                return self.engine.handle_hit(Hit::Tab(ActiveTab::Analytics));
            }
            if vk == VK_F1 + 2 {
                return self.engine.handle_hit(Hit::Tab(ActiveTab::Drills));
            }

            if ctrl && !alt {
                match vk {
                    0x31 => return self.engine.handle_hit(Hit::Tab(ActiveTab::Practice)),
                    0x32 => return self.engine.handle_hit(Hit::Tab(ActiveTab::Analytics)),
                    0x33 => return self.engine.handle_hit(Hit::Tab(ActiveTab::Drills)),
                    0x52 => {
                        // Ctrl+R: restart test
                        self.engine.tab = ActiveTab::Practice;
                        self.engine.reset_session();
                        return true;
                    }
                    0x4E => {
                        // Ctrl+N: next snippet
                        self.engine.next_snippet();
                        return true;
                    }
                    0x50 => {
                        // Ctrl+P: previous snippet
                        self.engine.prev_snippet();
                        return true;
                    }
                    0x53 if self.engine.tab == ActiveTab::Drills => {
                        // Ctrl+S: save custom drill
                        return self.engine.save_custom_drill();
                    }
                    VK_BACK if self.engine.tab == ActiveTab::Practice => {
                        return self.engine.backspace(true);
                    }
                    _ => return false,
                }
            }
            if alt {
                return false;
            }

            // Tab-specific keyboard routing
            match self.engine.tab {
                ActiveTab::Practice => match vk {
                    VK_TAB => {
                        self.engine.reset_session();
                        true
                    }
                    VK_ESCAPE => {
                        self.engine.reset_session();
                        true
                    }
                    VK_BACK => self.engine.backspace(false),
                    VK_RETURN => {
                        if self.engine.phase == SessionPhase::Finished {
                            self.engine.reset_session();
                            true
                        } else if self.engine.category.is_code() {
                            self.engine.type_char('\n', now_ns)
                        } else {
                            false
                        }
                    }
                    _ => {
                        let Some(b) = vk_to_ascii(vk, mods) else {
                            return false;
                        };
                        if (0x20..=0x7E).contains(&b) {
                            self.engine.type_char(b as char, now_ns)
                        } else {
                            false
                        }
                    }
                },
                ActiveTab::Analytics => match vk {
                    VK_ESCAPE => {
                        self.engine.confirm_clear = false;
                        true
                    }
                    VK_TAB => self.engine.handle_hit(Hit::Tab(ActiveTab::Practice)),
                    _ => false,
                },
                ActiveTab::Drills => match vk {
                    VK_ESCAPE => {
                        self.engine.editor_focus = EditorFocus::None;
                        true
                    }
                    VK_TAB => {
                        self.engine.editor_focus = match self.engine.editor_focus {
                            EditorFocus::Title => EditorFocus::Body,
                            _ => EditorFocus::Title,
                        };
                        true
                    }
                    VK_BACK => self.engine.editor_backspace(),
                    VK_RETURN => {
                        if self.engine.editor_focus == EditorFocus::Body {
                            self.engine.editor_type_char('\n')
                        } else if self.engine.editor_focus == EditorFocus::Title {
                            self.engine.editor_focus = EditorFocus::Body;
                            true
                        } else {
                            false
                        }
                    }
                    _ => {
                        let Some(b) = vk_to_ascii(vk, mods) else {
                            return false;
                        };
                        if (0x20..=0x7E).contains(&b) {
                            self.engine.editor_type_char(b as char)
                        } else {
                            false
                        }
                    }
                },
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, now_ns: u64) {
            {
                let mut surf = client.surface_mut(win);
                ui::render(&mut surf, &self.font, win.active, &self.engine, self.hover, now_ns);
            }
            let _ = client.commit_full(win);
        }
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
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "TypeFlow — Typing Studio",
        ) else {
            return 2;
        };

        let mut app = App::new();
        app.draw(&mut client, &mut win, syscall::clock_ns());

        loop {
            let mut redraw = false;
            let now_ns = syscall::clock_ns();

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.flush_storage();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag = None;
                            app.pressed = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        redraw |= app.handle_key(k.vk, k.modifiers, syscall::clock_ns());
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.flush_storage();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                                continue;
                            }
                            app.hover = app.hit_at(p.x, p.y);
                            app.pressed = app.hover;
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let nh = app.hit_at(p.x, p.y);
                                if nh != app.hover {
                                    app.hover = nh;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.pressed.take() {
                                app.hover = app.hit_at(p.x, p.y);
                                if app.hover == Some(target) {
                                    redraw |= app.engine.handle_hit(target);
                                }
                            }
                            app.drag = None;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            redraw |= app.engine.tick(now_ns);
            app.flush_storage();

            if redraw {
                app.draw(&mut client, &mut win, syscall::clock_ns());
            }

            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() {
                return 0;
            }

            let wait_res = if app.engine.phase == SessionPhase::Running {
                client.wait_next(&[], RUNNING_TICK_TIMEOUT_NS).map(|_| ())
            } else {
                client.wait_forever()
            };
            if wait_res.is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}
