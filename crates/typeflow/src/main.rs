//! TypeFlow — Native FreeModOS `uitk` Monkeytype-inspired typing studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod drills;
mod engine;
mod layout;
mod semantic;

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
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN, VK_ESCAPE,
        VK_F1, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{EditorFocus, SessionPhase, TypeFlowEngine};
    use crate::layout::{self, ActiveTab, Hit, DRILL_VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::{semantic, storage, ui};

    const RUNNING_TICK_TIMEOUT_NS: u64 = 200_000_000; // 200 ms for live countdown & WPM updates

    struct App {
        engine: TypeFlowEngine,
        hover: Option<Hit>,
        pressed: Option<Hit>,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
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
                semantic_hash: 0,
                last_win_pos: (WIN_X, WIN_Y),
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
                self.engine
                    .filtered_drills()
                    .len()
                    .saturating_sub(self.engine.drill_scroll)
                    .min(DRILL_VISIBLE_ROWS)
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
                        // Ctrl+N: new custom drill in Drills tab, next passage elsewhere
                        if self.engine.tab == ActiveTab::Drills {
                            return self.engine.handle_hit(Hit::NewCustomBtn);
                        }
                        self.engine.next_snippet();
                        return true;
                    }
                    0x50 => {
                        // Ctrl+P: previous snippet
                        self.engine.prev_snippet();
                        return true;
                    }
                    0x46 if self.engine.tab == ActiveTab::Drills => {
                        // Ctrl+F: cycle drill category filter
                        let next_f = (self.engine.drill_filter + 1) % 5;
                        return self.engine.handle_hit(Hit::DrillFilter(next_f));
                    }
                    0x53 if self.engine.tab == ActiveTab::Drills => {
                        // Ctrl+S: save custom drill
                        let _ = self.engine.save_custom_drill();
                        return true;
                    }
                    VK_RETURN if self.engine.tab == ActiveTab::Drills => {
                        // Ctrl+Enter: save & launch selected/edited drill into Practice
                        return self.engine.handle_hit(Hit::PracticeDrillBtn);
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
                    VK_LEFT if self.engine.phase != SessionPhase::Running => {
                        self.engine.prev_snippet();
                        true
                    }
                    VK_RIGHT if self.engine.phase != SessionPhase::Running => {
                        self.engine.next_snippet();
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
                        if self.engine.confirm_clear {
                            self.engine.confirm_clear = false;
                            self.engine.status_msg = String::from("Clear cancelled");
                            true
                        } else {
                            false
                        }
                    }
                    VK_UP => self.engine.move_history_selection(-1),
                    VK_DOWN => self.engine.move_history_selection(1),
                    VK_TAB => self.engine.handle_hit(Hit::Tab(ActiveTab::Practice)),
                    _ => false,
                },
                ActiveTab::Drills => match vk {
                    VK_ESCAPE => {
                        self.engine.editor_focus = EditorFocus::None;
                        self.engine.status_msg = String::from(
                            "Browse drills with Up/Down, Enter to practice, Tab to edit",
                        );
                        true
                    }
                    VK_TAB => {
                        self.engine.editor_focus = match self.engine.editor_focus {
                            EditorFocus::None => EditorFocus::Title,
                            EditorFocus::Title => EditorFocus::Body,
                            EditorFocus::Body => EditorFocus::None,
                        };
                        self.engine.status_msg = match self.engine.editor_focus {
                            EditorFocus::Title => {
                                String::from("Editing drill title (Tab for body, Ctrl+S to save)")
                            }
                            EditorFocus::Body => {
                                String::from("Editing drill text (Ctrl+S to save, Esc to browse)")
                            }
                            EditorFocus::None => String::from(
                                "Browse drills with Up/Down, Enter to practice, Tab to edit",
                            ),
                        };
                        true
                    }
                    VK_UP if self.engine.editor_focus == EditorFocus::None => {
                        self.engine.move_drill_selection(-1)
                    }
                    VK_DOWN if self.engine.editor_focus == EditorFocus::None => {
                        self.engine.move_drill_selection(1)
                    }
                    VK_BACK => self.engine.editor_backspace(),
                    VK_RETURN => {
                        if self.engine.editor_focus == EditorFocus::Body {
                            self.engine.editor_type_char('\n')
                        } else if self.engine.editor_focus == EditorFocus::Title {
                            self.engine.editor_focus = EditorFocus::Body;
                            self.engine.status_msg =
                                String::from("Editing drill text (Ctrl+S to save, Esc to browse)");
                            true
                        } else {
                            self.engine.handle_hit(Hit::PracticeDrillBtn)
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

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow, now_ns: u64) {
            let tree = semantic::build_semantic_tree(&self.engine, now_ns);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
            self.last_win_pos = (win.x, win.y);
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
        let init_ns = syscall::clock_ns();
        app.draw(&mut client, &mut win, init_ns);
        app.publish_semantic(&mut client, &win, init_ns);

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
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.flush_storage();
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, syscall::clock_ns());
                    }
                    UiEvent::SemanticAct(act) => {
                        let act_ns = syscall::clock_ns();
                        if app_semantic::dispatch_semantic_act(act, &win, &mut client, |nid, action| {
                            semantic::handle_semantic_act(&mut app.engine, nid, action, act_ns)
                        }) {
                            redraw = true;
                        }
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
                        POINTER_KIND_WHEEL => {
                            if app.engine.tab == ActiveTab::Drills
                                && layout::drills_list_panel_rect().contains_point(p.x, p.y)
                            {
                                let step = if p.wheel > 0 { -2 } else { 2 };
                                redraw |= app.engine.scroll_drills(step);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            redraw |= app.engine.tick(now_ns);
            app.flush_storage();

            if redraw {
                let frame_ns = syscall::clock_ns();
                app.draw(&mut client, &mut win, frame_ns);
                app.publish_semantic(&mut client, &win, frame_ns);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win, syscall::clock_ns());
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
