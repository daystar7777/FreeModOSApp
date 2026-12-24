//! DayPlan — Native FreeModOS `uitk` daily planner, calendar, Pomodoro focus timer,
//! and RFC 5545 `.ics` schedule exporter.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;

#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            month_grid, next_time_slot, PlannerState, PomodoroPhase, ViewTab, MAX_TITLE_LEN,
        },
        layout::{self, Hit, HEIGHT, ICS_PREVIEW_LINES, TASK_VISIBLE_ROWS, WIDTH, WIN_X, WIN_Y},
        storage,
        ui::{self, PointerUi},
    };

    const TIMER_TICK_NS: u64 = 250_000_000; // 250 ms poll while Pomodoro is actively running

    struct App {
        state: PlannerState,
        ptr: PointerUi,
        drag: Option<(i32, i32)>,
        last_clock_ns: u64,
    }

    impl App {
        fn new() -> Self {
            let today = storage::read_rtc_today();
            let mut state = storage::load_planner_text()
                .and_then(|raw| PlannerState::deserialize(&raw, today))
                .unwrap_or_else(|| PlannerState::with_sample_data(today));
            state.saved_files = storage::list_appdata_files();
            Self {
                state,
                ptr: PointerUi::default(),
                drag: None,
                last_clock_ns: syscall::clock_ns(),
            }
        }

        fn persist_if_dirty(&mut self) {
            if !self.state.dirty {
                return;
            }
            let text = self.state.serialize();
            if storage::save_planner_text(&text) {
                self.state.dirty = false;
                self.state.saved_files = storage::list_appdata_files();
            } else {
                // Keep app usable even on read-only mounts without retrying every frame
                self.state.dirty = false;
            }
        }

        fn export_ics(&mut self) {
            let (ics, stats) = self.state.build_ics();
            match storage::export_ics_file(&ics) {
                Ok(bytes) => {
                    self.state.saved_files = storage::list_appdata_files();
                    self.state.status = format!(
                        "Exported {} VEVENT + {} VTODO ({} B) to {}",
                        stats.vevent_count,
                        stats.vtodo_count,
                        bytes,
                        storage::ICS_PATH
                    );
                }
                Err(msg) => {
                    self.state.status = format!("ICS export error: {msg}");
                }
            }
        }

        fn copy_ics(&mut self) {
            let (ics, stats) = self.state.build_ics();
            if clipboard::fs_set(clipboard::CF_UTF8, ics.as_bytes()).is_ok() {
                self.state.status = format!(
                    "Copied RFC 5545 .ics ({} VEVENT, {} VTODO, {} B) to clipboard",
                    stats.vevent_count, stats.vtodo_count, stats.byte_len
                );
            } else {
                self.state.status = String::from("Clipboard unavailable");
            }
        }

        fn save_now(&mut self) {
            let text = self.state.serialize();
            if storage::save_planner_text(&text) {
                self.state.dirty = false;
                self.state.saved_files = storage::list_appdata_files();
                self.state.status = format!("Saved planner state to {}", storage::STATE_PATH);
            } else {
                self.state.status = String::from("Unable to write /home/.appdata/dayplan/planner.txt");
            }
        }

        fn handle_click(&mut self, hit: Hit) {
            // Clicking anywhere other than QuickInput blurs draft text input
            if hit != Hit::QuickInput {
                self.state.draft_focused = false;
            }
            match hit {
                Hit::Tab(tab) => {
                    self.state.tab = tab;
                    if tab == ViewTab::Export {
                        self.state.saved_files = storage::list_appdata_files();
                    }
                    self.state.status = format!("Switched to {} view", tab.label());
                }
                Hit::TopToday | Hit::CalToday => {
                    self.state.goto_today();
                }
                Hit::TopExport | Hit::ExportWriteFile => {
                    self.export_ics();
                }
                Hit::CalPrev => {
                    self.state.step_month(-1);
                }
                Hit::CalNext => {
                    self.state.step_month(1);
                }
                Hit::CalDay(idx) => {
                    if idx < 42 {
                        let grid = month_grid(self.state.view_year, self.state.view_month);
                        self.state.select_date(grid[idx].date);
                        self.state.status =
                            format!("Selected {}", self.state.selected_date.format_header());
                    }
                }
                Hit::PomoToggle => {
                    self.state.pomodoro.toggle_run();
                    self.last_clock_ns = syscall::clock_ns();
                    self.state.status = if self.state.pomodoro.running {
                        format!(
                            "Pomodoro {} running — {}",
                            self.state.pomodoro.phase.label(),
                            self.state.pomodoro.format_mmss()
                        )
                    } else {
                        format!("Pomodoro paused at {}", self.state.pomodoro.format_mmss())
                    };
                }
                Hit::PomoReset => {
                    self.state.pomodoro.reset();
                    self.state.status =
                        format!("Timer reset to {}", self.state.pomodoro.format_mmss());
                }
                Hit::PomoSkip => {
                    self.state.pomodoro.skip_phase();
                    self.state.status = format!(
                        "Switched phase to {} ({})",
                        self.state.pomodoro.phase.label(),
                        self.state.pomodoro.format_mmss()
                    );
                }
                Hit::PomoOpenFull => {
                    self.state.tab = ViewTab::Focus;
                    self.state.status = String::from("Opened Focus Studio");
                }
                Hit::Filter(f) => {
                    self.state.filter = f;
                    self.state.task_scroll = 0;
                    self.state.ensure_valid_selection();
                }
                Hit::QuickInput => {
                    self.state.draft_focused = true;
                    self.state.status =
                        String::from("Type task title (optional HH:MM prefix) and press Enter");
                }
                Hit::QuickTime => {
                    self.state.draft_time = next_time_slot(self.state.draft_time);
                }
                Hit::QuickPrio => {
                    self.state.draft_priority = self.state.draft_priority.next();
                }
                Hit::QuickAdd => {
                    self.state.add_draft_task();
                }
                Hit::DraftCategory(cat) => {
                    self.state.draft_category = cat;
                }
                Hit::TaskCheck(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.toggle_task_done(id);
                }
                Hit::TaskPrio(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.cycle_task_priority(id);
                }
                Hit::TaskFocus(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.focus_task(id, false);
                }
                Hit::TaskDelete(id) => {
                    self.state.delete_task(id);
                }
                Hit::TaskSelect(id) => {
                    self.state.selected_task_id = Some(id);
                }
                Hit::DetailDecDur => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.adjust_task_duration(id, -15);
                    }
                }
                Hit::DetailIncDur => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.adjust_task_duration(id, 15);
                    }
                }
                Hit::DetailTag => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.cycle_task_category(id);
                    }
                }
                Hit::DetailTime => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.cycle_task_time(id);
                    }
                }
                Hit::DetailNextDay => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.reschedule_task_next_day(id);
                    }
                }
                Hit::DetailFocus => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.focus_task(id, true);
                    }
                }
                Hit::DetailToggle => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.toggle_task_done(id);
                    }
                }
                Hit::FocusPhase(idx) => {
                    let phase = match idx {
                        1 => PomodoroPhase::ShortBreak,
                        2 => PomodoroPhase::LongBreak,
                        _ => PomodoroPhase::Focus,
                    };
                    self.state.pomodoro.set_phase(phase);
                    self.state.status = format!(
                        "Selected {} ({})",
                        phase.label(),
                        self.state.pomodoro.format_mmss()
                    );
                }
                Hit::FocusMinus5 => {
                    self.state.pomodoro.adjust_current_minutes(-5);
                    self.state.dirty = true;
                }
                Hit::FocusPlus5 => {
                    self.state.pomodoro.adjust_current_minutes(5);
                    self.state.dirty = true;
                }
                Hit::FocusPreset(preset) => {
                    self.state.pomodoro.apply_preset(preset);
                    self.state.dirty = true;
                    self.state.status = format!("Applied {} timer preset", preset.label());
                }
                Hit::FocusMarkDone => {
                    if let Some(id) = self.state.pomodoro.active_task_id {
                        self.state.toggle_task_done(id);
                    }
                }
                Hit::FocusLogPom => {
                    self.state.log_manual_pomodoro();
                }
                Hit::FocusPickTask(id) => {
                    self.state.focus_task(id, false);
                }
                Hit::ExportScope(scope) => {
                    self.state.ics_options.scope = scope;
                    self.state.ics_scroll = 0;
                }
                Hit::ExportToggleVevent => {
                    self.state.ics_options.include_vevent = !self.state.ics_options.include_vevent;
                    self.state.ics_scroll = 0;
                }
                Hit::ExportToggleVtodo => {
                    self.state.ics_options.include_vtodo = !self.state.ics_options.include_vtodo;
                    self.state.ics_scroll = 0;
                }
                Hit::ExportToggleDone => {
                    self.state.ics_options.include_completed =
                        !self.state.ics_options.include_completed;
                    self.state.ics_scroll = 0;
                }
                Hit::ExportCopyClip => {
                    self.copy_ics();
                }
                Hit::ExportSaveNow => {
                    self.save_now();
                }
                Hit::ExportResetSample => {
                    let today = self.state.today;
                    let saved = self.state.saved_files.clone();
                    self.state = PlannerState::with_sample_data(today);
                    self.state.tab = ViewTab::Export;
                    self.state.saved_files = saved;
                    self.state.dirty = true;
                    self.state.status = String::from("Restored starter sample schedule");
                }
                Hit::ExportScrollUp => {
                    self.state.ics_scroll = self.state.ics_scroll.saturating_sub(5);
                }
                Hit::ExportScrollDown => {
                    let (ics, _) = self.state.build_ics();
                    let lines = ics.split("\r\n").filter(|l| !l.is_empty()).count();
                    let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                    self.state.ics_scroll = (self.state.ics_scroll + 5).min(max_s);
                }
            }
            self.persist_if_dirty();
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;

            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, 0) {
                    match ch {
                        b'e' | b'E' => {
                            self.export_ics();
                            return true;
                        }
                        b's' | b'S' => {
                            self.save_now();
                            return true;
                        }
                        _ => {}
                    }
                }
                return false;
            }

            if self.state.draft_focused {
                match vk {
                    VK_ESCAPE => {
                        self.state.draft_focused = false;
                        return true;
                    }
                    VK_RETURN => {
                        let added = self.state.add_draft_task();
                        if added {
                            self.persist_if_dirty();
                        }
                        return true;
                    }
                    VK_BACK => {
                        self.state.draft_title.pop();
                        return true;
                    }
                    _ => {
                        if let Some(ch) = key_char(vk, mods, input).or_else(|| {
                            vk_to_ascii(vk, mods)
                                .filter(|&b| (0x20..=0x7E).contains(&b))
                                .map(char::from)
                        }) {
                            if self.state.draft_title.chars().count() < MAX_TITLE_LEN {
                                self.state.draft_title.push(ch);
                                return true;
                            }
                        }
                        return false;
                    }
                }
            }

            match vk {
                VK_TAB => {
                    self.state.tab = self.state.tab.next();
                    if self.state.tab == ViewTab::Export {
                        self.state.saved_files = storage::list_appdata_files();
                    }
                    return true;
                }
                VK_LEFT => {
                    if self.state.tab == ViewTab::Planner {
                        self.state.step_day(-1);
                        return true;
                    }
                }
                VK_RIGHT => {
                    if self.state.tab == ViewTab::Planner {
                        self.state.step_day(1);
                        return true;
                    }
                }
                VK_UP => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(-1, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Export => {
                        self.state.ics_scroll = self.state.ics_scroll.saturating_sub(3);
                        return true;
                    }
                    ViewTab::Focus => {}
                },
                VK_DOWN => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(1, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Export => {
                        let (ics, _) = self.state.build_ics();
                        let lines = ics.split("\r\n").filter(|l| !l.is_empty()).count();
                        let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                        self.state.ics_scroll = (self.state.ics_scroll + 3).min(max_s);
                        return true;
                    }
                    ViewTab::Focus => {}
                },
                VK_SPACE => {
                    if self.state.tab == ViewTab::Focus {
                        self.handle_click(Hit::PomoToggle);
                        return true;
                    } else if self.state.tab == ViewTab::Planner {
                        if let Some(id) = self.state.selected_task_id {
                            self.state.toggle_task_done(id);
                            self.persist_if_dirty();
                            return true;
                        }
                    }
                }
                VK_DELETE => {
                    if self.state.tab == ViewTab::Planner {
                        if let Some(id) = self.state.selected_task_id {
                            self.state.delete_task(id);
                            self.persist_if_dirty();
                            return true;
                        }
                    }
                }
                _ => {}
            }

            if let Some(ch) = vk_to_ascii(vk, mods) {
                match ch {
                    b'1' => {
                        self.state.tab = ViewTab::Planner;
                        return true;
                    }
                    b'2' => {
                        self.state.tab = ViewTab::Focus;
                        return true;
                    }
                    b'3' => {
                        self.state.tab = ViewTab::Export;
                        self.state.saved_files = storage::list_appdata_files();
                        return true;
                    }
                    b'n' | b'N' | b'a' | b'A' | b'/' => {
                        self.state.tab = ViewTab::Planner;
                        self.state.draft_focused = true;
                        self.state.status =
                            String::from("New task input focused — type title and press Enter");
                        return true;
                    }
                    b'p' | b'P' => {
                        self.handle_click(Hit::PomoToggle);
                        return true;
                    }
                    b'r' | b'R' => {
                        self.handle_click(Hit::PomoReset);
                        return true;
                    }
                    b's' | b'S' if self.state.tab == ViewTab::Focus => {
                        self.handle_click(Hit::PomoSkip);
                        return true;
                    }
                    b't' | b'T' => {
                        self.state.goto_today();
                        return true;
                    }
                    b'f' | b'F' => {
                        if let Some(id) = self.state.selected_task_id {
                            self.state.focus_task(id, true);
                        } else {
                            self.state.tab = ViewTab::Focus;
                        }
                        return true;
                    }
                    b'e' | b'E' => {
                        self.export_ics();
                        return true;
                    }
                    b'[' => {
                        self.state.step_month(-1);
                        return true;
                    }
                    b']' => {
                        self.state.step_month(1);
                        return true;
                    }
                    b'j' | b'J' => {
                        if self.state.tab == ViewTab::Planner {
                            self.state.select_task_offset(1, TASK_VISIBLE_ROWS);
                            return true;
                        }
                    }
                    b'k' | b'K' => {
                        if self.state.tab == ViewTab::Planner {
                            self.state.select_task_offset(-1, TASK_VISIBLE_ROWS);
                            return true;
                        }
                    }
                    _ => {}
                }
            }
            false
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            if wheel == 0 {
                return false;
            }
            let dir: isize = if wheel > 0 { -1 } else { 1 };
            match self.state.tab {
                ViewTab::Planner if layout::TASK_LIST_AREA.contains_point(x, y) => {
                    self.state.scroll_tasks(dir, TASK_VISIBLE_ROWS);
                    true
                }
                ViewTab::Export if layout::EXPORT_CODE_VIEW.contains_point(x, y) => {
                    let (ics, _) = self.state.build_ics();
                    let lines = ics.split("\r\n").filter(|l| !l.is_empty()).count();
                    let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                    let next = (self.state.ics_scroll as isize + dir * 3)
                        .clamp(0, max_s as isize) as usize;
                    self.state.ics_scroll = next;
                    true
                }
                _ => false,
            }
        }

        fn draw(&self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.state, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIDTH, HEIGHT, WS_VISIBLE, 0, "DayPlan")
        else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
        app.draw(&mut client, &mut win, &font);

        loop {
            let mut redraw = false;

            // Advance live Pomodoro timer if running
            let now_ns = syscall::clock_ns();
            let delta_ns = now_ns.saturating_sub(app.last_clock_ns);
            app.last_clock_ns = now_ns;
            if app.state.pomodoro.running && app.state.tick_pomodoro_ns(delta_ns) {
                app.persist_if_dirty();
                redraw = true;
            }

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.persist_if_dirty();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.ptr = PointerUi::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.persist_if_dirty();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = layout::hit_test(p.x, p.y, &app.state);
                            app.ptr.hover = hit;
                            app.ptr.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (x, y) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (x, y) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, x, y);
                                }
                            } else {
                                let hover = layout::hit_test(p.x, p.y, &app.state);
                                if app.ptr.hover != hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                let cur = layout::hit_test(p.x, p.y, &app.state);
                                app.ptr.hover = cur;
                                if cur == Some(target) {
                                    app.handle_click(target);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            redraw |= app.handle_wheel(p.x, p.y, p.wheel);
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
            if client.is_disconnected() {
                return 0;
            }
            let wait_res = if app.state.pomodoro.running {
                client.wait_next(&[], TIMER_TICK_NS).map(|_| ())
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
