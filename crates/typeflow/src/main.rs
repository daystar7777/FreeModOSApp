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
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogEntry, SemanticLogger};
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
    use crate::semantic::{
        self, SemanticEffect, NID_APP_CTL, NODE_CAT_BASE, NODE_CLEAR_STATS, NODE_DRILLS_LIST,
        NODE_DRILL_FILTER_BASE, NODE_DRILL_ROW_BASE, NODE_DUR_BASE, NODE_EDITOR_BODY,
        NODE_EDITOR_TITLE, NODE_HEADER_RESET, NODE_HISTORY_ROW_BASE, NODE_NEW_CUSTOM,
        NODE_NEXT_SNIPPET, NODE_PRACTICE_DRILL, NODE_PREV_SNIPPET, NODE_QUICK_PRIMARY,
        NODE_QUICK_SECONDARY, NODE_RESTART_BTN, NODE_SAVE_CUSTOM, NODE_TAB_ANALYTICS,
        NODE_TAB_DRILLS, NODE_TAB_PRACTICE, NODE_TEMPLATE_BASE, NODE_TOGGLE_PUNCT,
        NODE_TYPING_AREA,
    };
    use crate::{storage, ui};

    const RUNNING_TICK_TIMEOUT_NS: u64 = 200_000_000; // 200 ms for live countdown & WPM updates

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn hit_node_id(hit: Hit) -> u32 {
        match hit {
            Hit::Tab(ActiveTab::Practice) => NODE_TAB_PRACTICE,
            Hit::Tab(ActiveTab::Analytics) => NODE_TAB_ANALYTICS,
            Hit::Tab(ActiveTab::Drills) => NODE_TAB_DRILLS,
            Hit::HeaderRestart => NODE_HEADER_RESET,
            Hit::Category(i) => NODE_CAT_BASE + i as u32,
            Hit::Duration(i) => NODE_DUR_BASE + i as u32,
            Hit::TogglePunct => NODE_TOGGLE_PUNCT,
            Hit::PrevSnippet => NODE_PREV_SNIPPET,
            Hit::NextSnippet => NODE_NEXT_SNIPPET,
            Hit::RestartBtn => NODE_RESTART_BTN,
            Hit::TypingArea => NODE_TYPING_AREA,
            Hit::QuickActionPrimary => NODE_QUICK_PRIMARY,
            Hit::QuickActionSecondary => NODE_QUICK_SECONDARY,
            Hit::HistoryRow(i) => NODE_HISTORY_ROW_BASE + i as u32,
            Hit::ClearHistoryBtn => NODE_CLEAR_STATS,
            Hit::DrillFilter(i) => NODE_DRILL_FILTER_BASE + i as u32,
            Hit::DrillRow(i) => NODE_DRILL_ROW_BASE + i as u32,
            Hit::EditorTitle => NODE_EDITOR_TITLE,
            Hit::EditorBody => NODE_EDITOR_BODY,
            Hit::SaveCustomBtn => NODE_SAVE_CUSTOM,
            Hit::PracticeDrillBtn => NODE_PRACTICE_DRILL,
            Hit::NewCustomBtn => NODE_NEW_CUSTOM,
            Hit::QuickTemplate(i) => NODE_TEMPLATE_BASE + i as u32,
        }
    }

    fn hit_verb(hit: Hit) -> &'static str {
        match hit {
            Hit::Tab(_) => "ui.tab",
            Hit::HeaderRestart | Hit::RestartBtn => "ui.restart",
            Hit::Category(_) => "ui.category",
            Hit::Duration(_) => "ui.duration",
            Hit::TogglePunct => "ui.toggle",
            Hit::PrevSnippet | Hit::NextSnippet => "ui.passage",
            Hit::TypingArea => "ui.focus",
            Hit::QuickActionPrimary | Hit::QuickActionSecondary => "ui.quick",
            Hit::HistoryRow(_) => "ui.history",
            Hit::ClearHistoryBtn => "ui.clear_stats",
            Hit::DrillFilter(_) => "ui.drill.filter",
            Hit::DrillRow(_) => "ui.drill.select",
            Hit::EditorTitle | Hit::EditorBody => "ui.editor.focus",
            Hit::SaveCustomBtn => "ui.drill.save",
            Hit::PracticeDrillBtn => "ui.drill.practice",
            Hit::NewCustomBtn => "ui.drill.new",
            Hit::QuickTemplate(_) => "ui.drill.template",
        }
    }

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
            let ts = now_ms();
            if let Some(raw_drills) = storage::load_custom_drills() {
                if engine.deserialize_custom_drills(&raw_drills) {
                    engine.load_current_passage();
                    let n = engine.custom_drills.len();
                    engine.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "drills.load",
                        "/home/.appdata/typeflow/custom_drills.txt",
                        &format!("{} drills", n),
                    );
                } else {
                    engine.sem_log.log_error(
                        ts,
                        0,
                        "drills.load",
                        "/home/.appdata/typeflow/custom_drills.txt",
                        "corrupt custom drills",
                    );
                }
            }
            if let Some(raw_stats) = storage::load_stats() {
                if engine.deserialize_stats(&raw_stats) {
                    engine.status_msg = String::from("Loaded saved TypeFlow stats — start typing!");
                    let runs = engine.history.len();
                    engine.sem_log.log_file(
                        ts,
                        LogActor::App,
                        "stats.load",
                        "/home/.appdata/typeflow/stats.txt",
                        &format!("{} runs", runs),
                    );
                } else {
                    engine.sem_log.log_error(
                        ts,
                        0,
                        "stats.load",
                        "/home/.appdata/typeflow/stats.txt",
                        "corrupt stats file",
                    );
                }
            }
            let start_detail = format!(
                "cat={} dur={} runs={}",
                engine.category.label(),
                engine.duration.label(),
                engine.history.len()
            );
            engine.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "typeflow",
                &start_detail,
            );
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

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.engine.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "typeflow",
                reason,
            );
            let _ = self.engine.sem_log.flush_to_os(client, wid);
        }

        fn flush_storage(&mut self, actor: LogActor) {
            let ts = now_ms();
            if self.engine.dirty_stats {
                let blob = self.engine.serialize_stats();
                if storage::save_stats(&blob) {
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "stats.save",
                        "/home/.appdata/typeflow/stats.txt",
                        &format!("{}B {} runs", blob.len(), self.engine.history.len()),
                    );
                } else {
                    self.engine.sem_log.log_error(
                        ts,
                        0,
                        "stats.save",
                        "/home/.appdata/typeflow/stats.txt",
                        "write failed",
                    );
                }
                self.engine.dirty_stats = false;
            }
            if self.engine.dirty_drills {
                let blob = self.engine.serialize_custom_drills();
                if storage::save_custom_drills(&blob) {
                    self.engine.sem_log.log_file(
                        ts,
                        actor,
                        "drills.save",
                        "/home/.appdata/typeflow/custom_drills.txt",
                        &format!("{}B {} drills", blob.len(), self.engine.custom_drills.len()),
                    );
                } else {
                    self.engine.sem_log.log_error(
                        ts,
                        0,
                        "drills.save",
                        "/home/.appdata/typeflow/custom_drills.txt",
                        "write failed",
                    );
                }
                self.engine.dirty_drills = false;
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

        fn handle_hit_logged(&mut self, target: Hit) -> bool {
            let changed = self.engine.handle_hit(target);
            if changed {
                let detail = self.engine.status_msg.clone();
                self.engine.sem_log.log_human(
                    now_ms(),
                    hit_node_id(target),
                    hit_verb(target),
                    self.engine.tab.label(),
                    &detail,
                );
            }
            changed
        }

        fn handle_key(&mut self, vk: u16, mods: u32, now_ns: u64) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let alt = (mods & MOD_ALT) != 0;
            let ts = now_ns / 1_000_000;

            // Global function-key tab switching (F1 / F2 / F3)
            if vk == VK_F1 {
                return self.handle_hit_logged(Hit::Tab(ActiveTab::Practice));
            }
            if vk == VK_F1 + 1 {
                return self.handle_hit_logged(Hit::Tab(ActiveTab::Analytics));
            }
            if vk == VK_F1 + 2 {
                return self.handle_hit_logged(Hit::Tab(ActiveTab::Drills));
            }

            if ctrl && !alt {
                match vk {
                    0x31 => return self.handle_hit_logged(Hit::Tab(ActiveTab::Practice)),
                    0x32 => return self.handle_hit_logged(Hit::Tab(ActiveTab::Analytics)),
                    0x33 => return self.handle_hit_logged(Hit::Tab(ActiveTab::Drills)),
                    0x52 => {
                        self.engine.tab = ActiveTab::Practice;
                        self.engine.reset_session();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_RESTART_BTN,
                            "ui.key.restart",
                            "Practice",
                            "ctrl+r",
                        );
                        return true;
                    }
                    0x4E => {
                        if self.engine.tab == ActiveTab::Drills {
                            return self.handle_hit_logged(Hit::NewCustomBtn);
                        }
                        self.engine.next_snippet();
                        let title = self.engine.current_title.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_NEXT_SNIPPET,
                            "ui.key.passage",
                            "Next Passage",
                            &title,
                        );
                        return true;
                    }
                    0x50 => {
                        self.engine.prev_snippet();
                        let title = self.engine.current_title.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_PREV_SNIPPET,
                            "ui.key.passage",
                            "Previous Passage",
                            &title,
                        );
                        return true;
                    }
                    0x46 if self.engine.tab == ActiveTab::Drills => {
                        let next_f = (self.engine.drill_filter + 1) % 5;
                        return self.handle_hit_logged(Hit::DrillFilter(next_f));
                    }
                    0x53 if self.engine.tab == ActiveTab::Drills => {
                        let ok = self.engine.save_custom_drill();
                        let detail = self.engine.status_msg.clone();
                        if ok {
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_SAVE_CUSTOM,
                                "ui.key.drill.save",
                                "Custom Drill",
                                &detail,
                            );
                        } else {
                            self.engine.sem_log.log_error(
                                ts,
                                NODE_SAVE_CUSTOM,
                                "ui.key.drill.save",
                                "Custom Drill",
                                &detail,
                            );
                        }
                        return true;
                    }
                    VK_RETURN if self.engine.tab == ActiveTab::Drills => {
                        return self.handle_hit_logged(Hit::PracticeDrillBtn);
                    }
                    VK_BACK if self.engine.tab == ActiveTab::Practice => {
                        let ok = self.engine.backspace(true);
                        if ok {
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_TYPING_AREA,
                                "ui.key.backspace",
                                "Typing Passage",
                                "word",
                            );
                        }
                        return ok;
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
                    VK_TAB | VK_ESCAPE => {
                        self.engine.reset_session();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_RESTART_BTN,
                            "ui.key.restart",
                            "Practice",
                            if vk == VK_TAB { "tab" } else { "esc" },
                        );
                        true
                    }
                    VK_LEFT if self.engine.phase != SessionPhase::Running => {
                        self.engine.prev_snippet();
                        let title = self.engine.current_title.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_PREV_SNIPPET,
                            "ui.key.passage",
                            "Previous Passage",
                            &title,
                        );
                        true
                    }
                    VK_RIGHT if self.engine.phase != SessionPhase::Running => {
                        self.engine.next_snippet();
                        let title = self.engine.current_title.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_NEXT_SNIPPET,
                            "ui.key.passage",
                            "Next Passage",
                            &title,
                        );
                        true
                    }
                    VK_BACK => {
                        let ok = self.engine.backspace(false);
                        if ok {
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_TYPING_AREA,
                                "ui.key.backspace",
                                "Typing Passage",
                                "char",
                            );
                        }
                        ok
                    }
                    VK_RETURN => {
                        if self.engine.phase == SessionPhase::Finished {
                            self.engine.reset_session();
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_RESTART_BTN,
                                "ui.key.restart",
                                "Practice",
                                "enter",
                            );
                            true
                        } else if self.engine.category.is_code() {
                            let ok = self.engine.type_char('\n', now_ns);
                            if ok {
                                let detail = format!(
                                    "{}/{}",
                                    self.engine.typed.len(),
                                    self.engine.target.len()
                                );
                                self.engine.sem_log.log_human(
                                    ts,
                                    NODE_TYPING_AREA,
                                    "ui.key.type",
                                    "Typing Passage",
                                    &detail,
                                );
                            }
                            ok
                        } else {
                            false
                        }
                    }
                    _ => {
                        let Some(b) = vk_to_ascii(vk, mods) else {
                            return false;
                        };
                        if (0x20..=0x7E).contains(&b) {
                            let prev_phase = self.engine.phase;
                            let ok = self.engine.type_char(b as char, now_ns);
                            if ok {
                                let detail = format!(
                                    "{}/{} {}wpm",
                                    self.engine.typed.len(),
                                    self.engine.target.len(),
                                    self.engine.current_wpm_x10(now_ns) / 10
                                );
                                self.engine.sem_log.log_human(
                                    ts,
                                    NODE_TYPING_AREA,
                                    "ui.key.type",
                                    "Typing Passage",
                                    &detail,
                                );
                                if prev_phase != SessionPhase::Finished
                                    && self.engine.phase == SessionPhase::Finished
                                {
                                    let fin = self.engine.status_msg.clone();
                                    self.engine.sem_log.log_state(
                                        ts,
                                        "run.finish",
                                        self.engine.category.label(),
                                        &fin,
                                    );
                                }
                            }
                            ok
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
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_CLEAR_STATS,
                                "ui.key.cancel",
                                "Clear Stats",
                                "cancelled",
                            );
                            true
                        } else {
                            false
                        }
                    }
                    VK_UP => {
                        let ok = self.engine.move_history_selection(-1);
                        if ok {
                            let detail = format!("row={}", self.engine.selected_history_row);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_HISTORY_ROW_BASE,
                                "ui.key.history",
                                "Recent Sessions",
                                &detail,
                            );
                        }
                        ok
                    }
                    VK_DOWN => {
                        let ok = self.engine.move_history_selection(1);
                        if ok {
                            let detail = format!("row={}", self.engine.selected_history_row);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_HISTORY_ROW_BASE,
                                "ui.key.history",
                                "Recent Sessions",
                                &detail,
                            );
                        }
                        ok
                    }
                    VK_TAB => self.handle_hit_logged(Hit::Tab(ActiveTab::Practice)),
                    _ => false,
                },
                ActiveTab::Drills => match vk {
                    VK_ESCAPE => {
                        self.engine.editor_focus = EditorFocus::None;
                        self.engine.status_msg = String::from(
                            "Browse drills with Up/Down, Enter to practice, Tab to edit",
                        );
                        self.engine.sem_log.log_human(
                            ts,
                            NODE_DRILLS_LIST,
                            "ui.key.blur",
                            "Drill Editor",
                            "browse",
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
                        let focus_nid = match self.engine.editor_focus {
                            EditorFocus::Title => NODE_EDITOR_TITLE,
                            EditorFocus::Body => NODE_EDITOR_BODY,
                            EditorFocus::None => NODE_DRILLS_LIST,
                        };
                        let detail = self.engine.status_msg.clone();
                        self.engine.sem_log.log_human(
                            ts,
                            focus_nid,
                            "ui.key.focus",
                            "Drill Editor",
                            &detail,
                        );
                        true
                    }
                    VK_UP if self.engine.editor_focus == EditorFocus::None => {
                        let ok = self.engine.move_drill_selection(-1);
                        if ok {
                            let detail = format!("row={}", self.engine.selected_drill_row);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_DRILLS_LIST,
                                "ui.key.drill",
                                "Drill Library",
                                &detail,
                            );
                        }
                        ok
                    }
                    VK_DOWN if self.engine.editor_focus == EditorFocus::None => {
                        let ok = self.engine.move_drill_selection(1);
                        if ok {
                            let detail = format!("row={}", self.engine.selected_drill_row);
                            self.engine.sem_log.log_human(
                                ts,
                                NODE_DRILLS_LIST,
                                "ui.key.drill",
                                "Drill Library",
                                &detail,
                            );
                        }
                        ok
                    }
                    VK_BACK => {
                        let ok = self.engine.editor_backspace();
                        if ok {
                            let nid = if self.engine.editor_focus == EditorFocus::Title {
                                NODE_EDITOR_TITLE
                            } else {
                                NODE_EDITOR_BODY
                            };
                            self.engine.sem_log.log_human(
                                ts,
                                nid,
                                "ui.key.edit",
                                "Drill Editor",
                                "backspace",
                            );
                        }
                        ok
                    }
                    VK_RETURN => {
                        if self.engine.editor_focus == EditorFocus::Body {
                            self.engine.editor_type_char('\n')
                        } else if self.engine.editor_focus == EditorFocus::Title {
                            self.engine.editor_focus = EditorFocus::Body;
                            self.engine.status_msg =
                                String::from("Editing drill text (Ctrl+S to save, Esc to browse)");
                            true
                        } else {
                            self.handle_hit_logged(Hit::PracticeDrillBtn)
                        }
                    }
                    _ => {
                        let Some(b) = vk_to_ascii(vk, mods) else {
                            return false;
                        };
                        if (0x20..=0x7E).contains(&b) {
                            let ok = self.engine.editor_type_char(b as char);
                            if ok {
                                let nid = if self.engine.editor_focus == EditorFocus::Title {
                                    NODE_EDITOR_TITLE
                                } else {
                                    NODE_EDITOR_BODY
                                };
                                self.engine.sem_log.log_human(
                                    ts,
                                    nid,
                                    "ui.key.edit",
                                    "Drill Editor",
                                    "type",
                                );
                            }
                            ok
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
        let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);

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
                        app.flush_storage(LogActor::Human);
                        app.log_exit(&mut client, win.wid, "close_request");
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
                            app.flush_storage(LogActor::Human);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, syscall::clock_ns());
                    }
                    UiEvent::SemanticAct(act) => {
                        let act_ns = syscall::clock_ns();
                        let pre_tree = semantic::build_semantic_tree(&app.engine, act_ns);
                        let mut effect = SemanticEffect::None;
                        let mut sem_log = core::mem::replace(
                            &mut app.engine.sem_log,
                            SemanticLogger::new("typeflow"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut sem_log,
                            act_ns / 1_000_000,
                            Some(&pre_tree),
                            |nid, action| {
                                let (out, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut app.engine,
                                    nid,
                                    action,
                                    act_ns,
                                );
                                effect = eff;
                                out
                            },
                        );
                        let extra: Vec<SemanticLogEntry> = app.engine.sem_log.entries().to_vec();
                        for e in extra {
                            sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                e.act_id,
                                e.kind,
                                e.level,
                                e.actor,
                                e.sensitive,
                                e.no_coalesce,
                                &e.verb,
                                &e.target,
                                &e.detail,
                            );
                        }
                        app.engine.sem_log = sem_log;
                        if effect == SemanticEffect::FlushStorage {
                            app.flush_storage(LogActor::Agent);
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.flush_storage(LogActor::Human);
                                app.log_exit(&mut client, win.wid, "close_button");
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
                                    redraw |= app.handle_hit_logged(target);
                                }
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if app.engine.tab == ActiveTab::Drills
                                && layout::drills_list_panel_rect().contains_point(p.x, p.y)
                            {
                                let step = if p.wheel > 0 { -2 } else { 2 };
                                if app.engine.scroll_drills(step) {
                                    let detail = format!("scroll={}", app.engine.drill_scroll);
                                    app.engine.sem_log.log_human(
                                        now_ms(),
                                        NODE_DRILLS_LIST,
                                        "ui.wheel",
                                        "Drill Library",
                                        &detail,
                                    );
                                    redraw = true;
                                }
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            let prev_phase = app.engine.phase;
            redraw |= app.engine.tick(now_ns);
            if prev_phase == SessionPhase::Running && app.engine.phase == SessionPhase::Finished {
                let fin = app.engine.status_msg.clone();
                app.engine.sem_log.log_state(
                    now_ns / 1_000_000,
                    "run.finish",
                    app.engine.category.label(),
                    &fin,
                );
            }
            app.flush_storage(LogActor::App);

            if redraw {
                let frame_ns = syscall::clock_ns();
                app.draw(&mut client, &mut win, frame_ns);
                app.publish_semantic(&mut client, &win, frame_ns);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win, syscall::clock_ns());
            }

            let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let eng = engine::TypeFlowEngine::new();
        println!("{}", semantic::schema_json(&eng, 0));
    }
}
