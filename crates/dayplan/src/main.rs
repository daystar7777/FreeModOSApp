//! DayPlan — Native FreeModOS `uitk` daily planner, calendar, Pomodoro focus timer,
//! and RFC 5545 `.ics` schedule exporter.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod layout;
mod semantic;

#[cfg(target_os = "none")]
mod storage;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::{
        engine::{
            format_hhmm, month_grid, next_time_slot, truncate_chars, PlannerState, PomodoroPhase,
            TaskFilter, ViewTab, MAX_TITLE_LEN,
        },
        layout::{self, Hit, HEIGHT, ICS_PREVIEW_LINES, TASK_VISIBLE_ROWS, WIDTH, WIN_X, WIN_Y},
        semantic::{
            self, SideEffect, ID_BTN_TOP_TODAY, ID_CAL_DAY_BASE, ID_CAL_NEXT, ID_CAL_PREV,
            ID_CAT_WORK, ID_DETAIL_DEC_DUR, ID_DETAIL_FOCUS, ID_DETAIL_INC_DUR, ID_DETAIL_NEXT_DAY,
            ID_DETAIL_TAG, ID_DETAIL_TIME, ID_DETAIL_TOGGLE, ID_EXP_COPY, ID_EXP_OPT_DONE,
            ID_EXP_OPT_VEVENT, ID_EXP_OPT_VTODO, ID_EXP_PREVIEW_DOC, ID_EXP_RESET, ID_EXP_SAVE,
            ID_EXP_SCOPE_ALL, ID_EXP_SCROLL_DOWN, ID_EXP_SCROLL_UP, ID_EXP_WRITE, ID_FILTER_ALL,
            ID_FOCUS_LOG_POM, ID_FOCUS_MARK_DONE, ID_FOCUS_MINUS5, ID_FOCUS_PHASE_FOCUS,
            ID_FOCUS_PICK_BASE, ID_FOCUS_PLUS5, ID_FOCUS_PRESET_CLASSIC, ID_MINI_POMO_FULL,
            ID_MINI_POMO_RESET, ID_MINI_POMO_SKIP, ID_MINI_POMO_TOGGLE, ID_QUICK_ADD,
            ID_QUICK_INPUT, ID_QUICK_PRIO, ID_QUICK_TIME, ID_TAB_EXPORT, ID_TAB_FOCUS,
            ID_TAB_PLANNER, ID_TASK_CHECK_BASE, ID_TASK_DEL_BASE, ID_TASK_PRIO_BASE,
            ID_TASK_ROW_BASE, ID_TASK_SCROLL, NID_APP_CTL,
        },
        storage,
        ui::{self, PointerUi},
    };

    const TIMER_TICK_NS: u64 = 250_000_000; // 250 ms poll while Pomodoro is actively running

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    struct App {
        state: PlannerState,
        ptr: PointerUi,
        drag: Option<(i32, i32)>,
        last_clock_ns: u64,
        semantic_hash: u64,
    }

    impl App {
        fn new() -> Self {
            let today = storage::read_rtc_today();
            let loaded_raw = storage::load_planner_text();
            let mut loaded_from_disk = false;
            let mut state = loaded_raw
                .and_then(|raw| {
                    let parsed = PlannerState::deserialize(&raw, today);
                    if parsed.is_some() {
                        loaded_from_disk = true;
                    }
                    parsed
                })
                .unwrap_or_else(|| PlannerState::with_sample_data(today));
            state.saved_files = storage::list_appdata_files();
            let ts = now_ms();
            if loaded_from_disk {
                state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "planner.load",
                    storage::STATE_PATH,
                    &format!("{} tasks", state.tasks.len()),
                );
            }
            state.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "dayplan",
                &format!("date={} tasks={}", state.selected_date.format_iso(), state.tasks.len()),
            );
            Self {
                state,
                ptr: PointerUi::default(),
                drag: None,
                last_clock_ns: syscall::clock_ns(),
                semantic_hash: 0,
            }
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.persist_if_dirty();
            self.state.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "dayplan",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn sync_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            semantic::build_semantic_tree(&self.state).commit_if_changed(
                client,
                win,
                &mut self.semantic_hash,
            );
        }

        fn apply_side_effect(&mut self, eff: SideEffect, actor: LogActor) {
            match eff {
                SideEffect::None => {}
                SideEffect::SyncClock => {
                    self.last_clock_ns = syscall::clock_ns();
                }
                SideEffect::ExportIcs => {
                    self.export_ics(actor);
                }
                SideEffect::CopyIcs => {
                    self.copy_ics(actor);
                }
                SideEffect::SaveNow => {
                    self.save_now(actor);
                }
                SideEffect::RefreshFiles => {
                    self.state.saved_files = storage::list_appdata_files();
                }
            }
        }

        fn persist_if_dirty(&mut self) {
            if !self.state.dirty {
                return;
            }
            let ts = now_ms();
            let text = self.state.serialize();
            if storage::save_planner_text(&text) {
                self.state.dirty = false;
                self.state.saved_files = storage::list_appdata_files();
                self.state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "planner.autosave",
                    storage::STATE_PATH,
                    &format!("{}B {} tasks", text.len(), self.state.tasks.len()),
                );
            } else {
                // Keep app usable even on read-only mounts without retrying every frame
                self.state.dirty = false;
                self.state.sem_log.log_error(
                    ts,
                    ID_EXP_SAVE,
                    "planner.autosave",
                    storage::STATE_PATH,
                    "write failed",
                );
            }
        }

        fn export_ics(&mut self, actor: LogActor) {
            let ts = now_ms();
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
                    self.state.sem_log.log_file(
                        ts,
                        actor,
                        "export.ics",
                        storage::ICS_PATH,
                        &format!("{}B {}ev {}td", bytes, stats.vevent_count, stats.vtodo_count),
                    );
                }
                Err(msg) => {
                    self.state.status = format!("ICS export error: {msg}");
                    self.state
                        .sem_log
                        .log_error(ts, ID_EXP_WRITE, "export.ics", storage::ICS_PATH, msg);
                }
            }
        }

        fn copy_ics(&mut self, actor: LogActor) {
            let ts = now_ms();
            let (ics, stats) = self.state.build_ics();
            if clipboard::fs_set(clipboard::CF_UTF8, ics.as_bytes()).is_ok() {
                self.state.status = format!(
                    "Copied RFC 5545 .ics ({} VEVENT, {} VTODO, {} B) to clipboard",
                    stats.vevent_count, stats.vtodo_count, stats.byte_len
                );
                self.state.sem_log.record(
                    ts,
                    ID_EXP_COPY,
                    0,
                    LogKind::UiAct,
                    LogLevel::Action,
                    actor,
                    false,
                    false,
                    "copy.ics",
                    "clipboard",
                    &format!("{}B", stats.byte_len),
                );
            } else {
                self.state.status = String::from("Clipboard unavailable");
                self.state.sem_log.log_error(
                    ts,
                    ID_EXP_COPY,
                    "copy.ics",
                    "clipboard",
                    "clipboard unavailable",
                );
            }
        }

        fn save_now(&mut self, actor: LogActor) {
            let ts = now_ms();
            let text = self.state.serialize();
            if storage::save_planner_text(&text) {
                self.state.dirty = false;
                self.state.saved_files = storage::list_appdata_files();
                self.state.status = format!("Saved planner state to {}", storage::STATE_PATH);
                self.state.sem_log.log_file(
                    ts,
                    actor,
                    "planner.save",
                    storage::STATE_PATH,
                    &format!("{}B", text.len()),
                );
            } else {
                self.state.status = String::from("Unable to write /home/.appdata/dayplan/planner.txt");
                self.state.sem_log.log_error(
                    ts,
                    ID_EXP_SAVE,
                    "planner.save",
                    storage::STATE_PATH,
                    "write failed",
                );
            }
        }

        fn handle_click(&mut self, hit: Hit) {
            let ts = now_ms();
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
                    let nid = match tab {
                        ViewTab::Planner => ID_TAB_PLANNER,
                        ViewTab::Focus => ID_TAB_FOCUS,
                        ViewTab::Export => ID_TAB_EXPORT,
                    };
                    self.state
                        .sem_log
                        .log_human(ts, nid, "tab", tab.label(), "select");
                }
                Hit::TopToday | Hit::CalToday => {
                    self.state.goto_today();
                    self.state.sem_log.log_human(
                        ts,
                        ID_BTN_TOP_TODAY,
                        "date.today",
                        &self.state.selected_date.format_iso(),
                        "jump",
                    );
                }
                Hit::TopExport | Hit::ExportWriteFile => {
                    self.export_ics(LogActor::Human);
                }
                Hit::CalPrev => {
                    self.state.step_month(-1);
                    self.state.sem_log.log_human(
                        ts,
                        ID_CAL_PREV,
                        "month",
                        "Calendar",
                        &format!("{}-{:02}", self.state.view_year, self.state.view_month),
                    );
                }
                Hit::CalNext => {
                    self.state.step_month(1);
                    self.state.sem_log.log_human(
                        ts,
                        ID_CAL_NEXT,
                        "month",
                        "Calendar",
                        &format!("{}-{:02}", self.state.view_year, self.state.view_month),
                    );
                }
                Hit::CalDay(idx) => {
                    if idx < 42 {
                        let grid = month_grid(self.state.view_year, self.state.view_month);
                        let d = grid[idx].date;
                        self.state.select_date(d);
                        self.state.status =
                            format!("Selected {}", self.state.selected_date.format_header());
                        self.state.sem_log.log_human(
                            ts,
                            ID_CAL_DAY_BASE + u32::from(d.day),
                            "date.select",
                            &d.format_iso(),
                            "calendar",
                        );
                    }
                }
                Hit::PomoToggle => {
                    self.state.pomodoro.toggle_run();
                    self.last_clock_ns = syscall::clock_ns();
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = if self.state.pomodoro.running {
                        format!(
                            "Pomodoro {} running — {}",
                            self.state.pomodoro.phase.label(),
                            mmss
                        )
                    } else {
                        format!("Pomodoro paused at {}", mmss)
                    };
                    self.state.sem_log.log_human(
                        ts,
                        ID_MINI_POMO_TOGGLE,
                        "pomo.toggle",
                        self.state.pomodoro.phase.short_label(),
                        if self.state.pomodoro.running { "running" } else { "paused" },
                    );
                }
                Hit::PomoReset => {
                    self.state.pomodoro.reset();
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = format!("Timer reset to {mmss}");
                    self.state
                        .sem_log
                        .log_human(ts, ID_MINI_POMO_RESET, "pomo.reset", "Pomodoro", &mmss);
                }
                Hit::PomoSkip => {
                    self.state.pomodoro.skip_phase();
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = format!(
                        "Switched phase to {} ({mmss})",
                        self.state.pomodoro.phase.label()
                    );
                    self.state.sem_log.log_human(
                        ts,
                        ID_MINI_POMO_SKIP,
                        "pomo.skip",
                        self.state.pomodoro.phase.short_label(),
                        &mmss,
                    );
                }
                Hit::PomoOpenFull => {
                    self.state.tab = ViewTab::Focus;
                    self.state.status = String::from("Opened Focus Studio");
                    self.state
                        .sem_log
                        .log_human(ts, ID_MINI_POMO_FULL, "tab", "Focus", "open");
                }
                Hit::Filter(f) => {
                    self.state.filter = f;
                    self.state.task_scroll = 0;
                    self.state.ensure_valid_selection();
                    let count = self.state.visible_task_indices().len();
                    self.state.status = format!("Filter: {} ({count} shown)", f.label());
                    self.state.sem_log.log_human(
                        ts,
                        ID_FILTER_ALL,
                        "filter",
                        f.label(),
                        &format!("{count} shown"),
                    );
                }
                Hit::QuickInput => {
                    self.state.draft_focused = true;
                    self.state.status =
                        String::from("Type task title (optional HH:MM prefix) and press Enter");
                    self.state
                        .sem_log
                        .log_human(ts, ID_QUICK_INPUT, "focus", "New Task Title", "editing");
                }
                Hit::QuickTime => {
                    self.state.draft_time = next_time_slot(self.state.draft_time);
                    let slot = match self.state.draft_time {
                        Some(m) => format_hhmm(m),
                        None => String::from("Todo"),
                    };
                    self.state.status = format!("Draft time slot: {slot}");
                    self.state
                        .sem_log
                        .log_human(ts, ID_QUICK_TIME, "draft.time", "Draft", &slot);
                }
                Hit::QuickPrio => {
                    self.state.draft_priority = self.state.draft_priority.next();
                    self.state.status =
                        format!("Draft priority: {}", self.state.draft_priority.label());
                    self.state.sem_log.log_human(
                        ts,
                        ID_QUICK_PRIO,
                        "draft.priority",
                        "Draft",
                        self.state.draft_priority.label(),
                    );
                }
                Hit::QuickAdd => {
                    if self.state.add_draft_task() {
                        self.state.sem_log.log_human(
                            ts,
                            ID_QUICK_ADD,
                            "task.add",
                            "Agenda",
                            &self.state.status,
                        );
                    }
                }
                Hit::DraftCategory(cat) => {
                    self.state.draft_category = cat;
                    self.state.status = format!("Draft tag: {}", cat.label());
                    self.state
                        .sem_log
                        .log_human(ts, ID_CAT_WORK, "draft.category", "Draft", cat.label());
                }
                Hit::TaskCheck(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.toggle_task_done(id);
                    self.state.sem_log.log_human(
                        ts,
                        ID_TASK_CHECK_BASE,
                        "task.toggle",
                        &format!("task#{id}"),
                        &self.state.status,
                    );
                }
                Hit::TaskPrio(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.cycle_task_priority(id);
                    self.state.sem_log.log_human(
                        ts,
                        ID_TASK_PRIO_BASE,
                        "task.priority",
                        &format!("task#{id}"),
                        &self.state.status,
                    );
                }
                Hit::TaskFocus(id) => {
                    self.state.selected_task_id = Some(id);
                    self.state.focus_task(id, false);
                    self.state.sem_log.log_human(
                        ts,
                        ID_DETAIL_FOCUS,
                        "task.focus",
                        &format!("task#{id}"),
                        "linked",
                    );
                }
                Hit::TaskDelete(id) => {
                    self.state.delete_task(id);
                    self.state.sem_log.log_human(
                        ts,
                        ID_TASK_DEL_BASE,
                        "task.delete",
                        &format!("task#{id}"),
                        &self.state.status,
                    );
                }
                Hit::TaskSelect(id) => {
                    self.state.selected_task_id = Some(id);
                    if let Some(t) = self.state.selected_task() {
                        let title = truncate_chars(&t.title, 40);
                        self.state.status = format!("Selected: {title}");
                        self.state.sem_log.log_human(
                            ts,
                            ID_TASK_ROW_BASE,
                            "task.select",
                            &title,
                            &format!("id={id}"),
                        );
                    }
                }
                Hit::DetailDecDur => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.adjust_task_duration(id, -15);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_DEC_DUR,
                            "task.duration",
                            &format!("task#{id}"),
                            "-15m",
                        );
                    }
                }
                Hit::DetailIncDur => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.adjust_task_duration(id, 15);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_INC_DUR,
                            "task.duration",
                            &format!("task#{id}"),
                            "+15m",
                        );
                    }
                }
                Hit::DetailTag => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.cycle_task_category(id);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_TAG,
                            "task.category",
                            &format!("task#{id}"),
                            &self.state.status,
                        );
                    }
                }
                Hit::DetailTime => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.cycle_task_time(id);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_TIME,
                            "task.time",
                            &format!("task#{id}"),
                            &self.state.status,
                        );
                    }
                }
                Hit::DetailNextDay => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.reschedule_task_next_day(id);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_NEXT_DAY,
                            "task.reschedule",
                            &format!("task#{id}"),
                            "+1d",
                        );
                    }
                }
                Hit::DetailFocus => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.focus_task(id, true);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_FOCUS,
                            "task.focus",
                            &format!("task#{id}"),
                            "open",
                        );
                    }
                }
                Hit::DetailToggle => {
                    if let Some(id) = self.state.selected_task_id {
                        self.state.toggle_task_done(id);
                        self.state.sem_log.log_human(
                            ts,
                            ID_DETAIL_TOGGLE,
                            "task.toggle",
                            &format!("task#{id}"),
                            &self.state.status,
                        );
                    }
                }
                Hit::FocusPhase(idx) => {
                    let phase = match idx {
                        1 => PomodoroPhase::ShortBreak,
                        2 => PomodoroPhase::LongBreak,
                        _ => PomodoroPhase::Focus,
                    };
                    self.state.pomodoro.set_phase(phase);
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = format!("Selected {} ({mmss})", phase.label());
                    self.state.sem_log.log_human(
                        ts,
                        ID_FOCUS_PHASE_FOCUS + u32::from(idx),
                        "pomo.phase",
                        phase.short_label(),
                        &mmss,
                    );
                }
                Hit::FocusMinus5 => {
                    self.state.pomodoro.adjust_current_minutes(-5);
                    self.state.dirty = true;
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = format!(
                        "{} duration set to {mmss}",
                        self.state.pomodoro.phase.label()
                    );
                    self.state
                        .sem_log
                        .log_human(ts, ID_FOCUS_MINUS5, "pomo.duration", "Pomodoro", &mmss);
                }
                Hit::FocusPlus5 => {
                    self.state.pomodoro.adjust_current_minutes(5);
                    self.state.dirty = true;
                    let mmss = self.state.pomodoro.format_mmss();
                    self.state.status = format!(
                        "{} duration set to {mmss}",
                        self.state.pomodoro.phase.label()
                    );
                    self.state
                        .sem_log
                        .log_human(ts, ID_FOCUS_PLUS5, "pomo.duration", "Pomodoro", &mmss);
                }
                Hit::FocusPreset(preset) => {
                    self.state.pomodoro.apply_preset(preset);
                    self.state.dirty = true;
                    self.state.status = format!("Applied {} timer preset", preset.label());
                    self.state.sem_log.log_human(
                        ts,
                        ID_FOCUS_PRESET_CLASSIC + u32::from(preset.code()),
                        "pomo.preset",
                        preset.label(),
                        "applied",
                    );
                }
                Hit::FocusMarkDone => {
                    if let Some(id) = self.state.pomodoro.active_task_id {
                        self.state.toggle_task_done(id);
                        self.state.sem_log.log_human(
                            ts,
                            ID_FOCUS_MARK_DONE,
                            "task.toggle",
                            &format!("task#{id}"),
                            &self.state.status,
                        );
                    }
                }
                Hit::FocusLogPom => {
                    self.state.log_manual_pomodoro();
                    self.state.sem_log.log_human(
                        ts,
                        ID_FOCUS_LOG_POM,
                        "pomo.log",
                        "Pomodoro",
                        &format!("total={}", self.state.pomodoro.completed_today),
                    );
                }
                Hit::FocusPickTask(id) => {
                    self.state.focus_task(id, false);
                    self.state.sem_log.log_human(
                        ts,
                        ID_FOCUS_PICK_BASE,
                        "task.focus",
                        &format!("task#{id}"),
                        "picker",
                    );
                }
                Hit::ExportScope(scope) => {
                    self.state.ics_options.scope = scope;
                    self.state.ics_scroll = 0;
                    self.state.status = format!("Export scope: {}", scope.label());
                    self.state
                        .sem_log
                        .log_human(ts, ID_EXP_SCOPE_ALL, "ics.scope", scope.label(), "select");
                }
                Hit::ExportToggleVevent => {
                    self.state.ics_options.include_vevent = !self.state.ics_options.include_vevent;
                    self.state.ics_scroll = 0;
                    let on = self.state.ics_options.include_vevent;
                    self.state.status =
                        format!("Timed Events (VEVENT): {}", if on { "ON" } else { "OFF" });
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_OPT_VEVENT,
                        "ics.vevent",
                        "VEVENT",
                        if on { "on" } else { "off" },
                    );
                }
                Hit::ExportToggleVtodo => {
                    self.state.ics_options.include_vtodo = !self.state.ics_options.include_vtodo;
                    self.state.ics_scroll = 0;
                    let on = self.state.ics_options.include_vtodo;
                    self.state.status =
                        format!("Tasks & Checklists (VTODO): {}", if on { "ON" } else { "OFF" });
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_OPT_VTODO,
                        "ics.vtodo",
                        "VTODO",
                        if on { "on" } else { "off" },
                    );
                }
                Hit::ExportToggleDone => {
                    self.state.ics_options.include_completed =
                        !self.state.ics_options.include_completed;
                    self.state.ics_scroll = 0;
                    let on = self.state.ics_options.include_completed;
                    self.state.status =
                        format!("Include Completed: {}", if on { "ON" } else { "OFF" });
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_OPT_DONE,
                        "ics.done",
                        "Completed",
                        if on { "on" } else { "off" },
                    );
                }
                Hit::ExportCopyClip => {
                    self.copy_ics(LogActor::Human);
                }
                Hit::ExportSaveNow => {
                    self.save_now(LogActor::Human);
                }
                Hit::ExportResetSample => {
                    let today = self.state.today;
                    let saved = self.state.saved_files.clone();
                    let log = core::mem::replace(
                        &mut self.state.sem_log,
                        SemanticLogger::new("dayplan"),
                    );
                    self.state = PlannerState::with_sample_data(today);
                    self.state.tab = ViewTab::Export;
                    self.state.saved_files = saved;
                    self.state.sem_log = log;
                    self.state.dirty = true;
                    self.state.status = String::from("Restored starter sample schedule");
                    self.state
                        .sem_log
                        .log_human(ts, ID_EXP_RESET, "reset_sample", "DayPlan", "restored");
                }
                Hit::ExportScrollUp => {
                    self.state.ics_scroll = self.state.ics_scroll.saturating_sub(5);
                    self.state.status =
                        format!("Preview scrolled to line {}", self.state.ics_scroll + 1);
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_SCROLL_UP,
                        "ics.scroll",
                        "ICS Preview",
                        &format!("line={}", self.state.ics_scroll + 1),
                    );
                }
                Hit::ExportScrollDown => {
                    let lines = self.state.ics_line_count();
                    let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                    self.state.ics_scroll = (self.state.ics_scroll + 5).min(max_s);
                    self.state.status =
                        format!("Preview scrolled to line {}", self.state.ics_scroll + 1);
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_SCROLL_DOWN,
                        "ics.scroll",
                        "ICS Preview",
                        &format!("line={}", self.state.ics_scroll + 1),
                    );
                }
            }
            self.persist_if_dirty();
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if ctrl {
                if let Some(ch) = vk_to_ascii(vk, 0) {
                    match ch {
                        b'e' | b'E' => {
                            self.export_ics(LogActor::Human);
                            return true;
                        }
                        b's' | b'S' => {
                            self.save_now(LogActor::Human);
                            return true;
                        }
                        b'f' | b'F' | b'n' | b'N' => {
                            self.state.tab = ViewTab::Planner;
                            self.state.draft_focused = true;
                            self.state.status =
                                String::from("New task input focused — type title and press Enter");
                            return true;
                        }
                        b'1' => {
                            self.state.draft_focused = false;
                            self.state.tab = ViewTab::Planner;
                            self.state.status = String::from("Switched to Planner view");
                            return true;
                        }
                        b'2' => {
                            self.state.draft_focused = false;
                            self.state.tab = ViewTab::Focus;
                            self.state.status = String::from("Switched to Focus view");
                            return true;
                        }
                        b'3' => {
                            self.state.draft_focused = false;
                            self.state.tab = ViewTab::Export;
                            self.state.saved_files = storage::list_appdata_files();
                            self.state.status = String::from("Switched to Export .ICS view");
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
                        let had_text = !self.state.draft_title.is_empty();
                        self.state.draft_title.clear();
                        self.state.draft_focused = false;
                        self.state.status = if had_text {
                            String::from("Cleared draft and exited task input")
                        } else {
                            String::from("Exited task input")
                        };
                        return true;
                    }
                    VK_TAB => {
                        self.state.draft_focused = false;
                        self.state.status =
                            String::from("Focus moved to task list (Space: Done · Enter: Focus)");
                        return true;
                    }
                    VK_RETURN => {
                        let added = self.state.add_draft_task();
                        if added {
                            self.state.sem_log.log_human(
                                now_ms(),
                                ID_QUICK_INPUT,
                                "key.task_add",
                                "New Task Title",
                                &self.state.status,
                            );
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
                    self.state.tab = if shift {
                        self.state.tab.prev()
                    } else {
                        self.state.tab.next()
                    };
                    if self.state.tab == ViewTab::Export {
                        self.state.saved_files = storage::list_appdata_files();
                    }
                    self.state.status = format!("Switched to {} view", self.state.tab.label());
                    return true;
                }
                VK_ESCAPE => {
                    if self.state.tab != ViewTab::Planner {
                        self.state.tab = ViewTab::Planner;
                        self.state.status = String::from("Returned to Planner view");
                        return true;
                    } else if self.state.filter != TaskFilter::All {
                        self.state.filter = TaskFilter::All;
                        self.state.task_scroll = 0;
                        self.state.ensure_valid_selection();
                        self.state.status = String::from("Filter reset to All");
                        return true;
                    }
                }
                VK_RETURN => match self.state.tab {
                    ViewTab::Planner => {
                        if let Some(id) = self.state.selected_task_id {
                            self.state.focus_task(id, true);
                        } else {
                            self.state.draft_focused = true;
                            self.state.status =
                                String::from("New task input focused — type title and press Enter");
                        }
                        return true;
                    }
                    ViewTab::Focus => {
                        self.handle_click(Hit::PomoToggle);
                        return true;
                    }
                    ViewTab::Export => {
                        self.export_ics(LogActor::Human);
                        return true;
                    }
                },
                VK_LEFT => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.step_day(-1);
                        return true;
                    }
                    ViewTab::Focus => {
                        let phase = self.state.pomodoro.phase.prev();
                        self.state.pomodoro.set_phase(phase);
                        self.state.status = format!(
                            "Selected {} ({})",
                            phase.label(),
                            self.state.pomodoro.format_mmss()
                        );
                        return true;
                    }
                    ViewTab::Export => {}
                },
                VK_RIGHT => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.step_day(1);
                        return true;
                    }
                    ViewTab::Focus => {
                        let phase = self.state.pomodoro.phase.next();
                        self.state.pomodoro.set_phase(phase);
                        self.state.status = format!(
                            "Selected {} ({})",
                            phase.label(),
                            self.state.pomodoro.format_mmss()
                        );
                        return true;
                    }
                    ViewTab::Export => {}
                },
                VK_UP => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(-1, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Focus => {
                        return self.state.select_focus_picker_offset(-1);
                    }
                    ViewTab::Export => {
                        self.state.ics_scroll = self.state.ics_scroll.saturating_sub(3);
                        return true;
                    }
                },
                VK_DOWN => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(1, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Focus => {
                        return self.state.select_focus_picker_offset(1);
                    }
                    ViewTab::Export => {
                        let lines = self.state.ics_line_count();
                        let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                        self.state.ics_scroll = (self.state.ics_scroll + 3).min(max_s);
                        return true;
                    }
                },
                VK_HOME => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(-256, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Export => {
                        self.state.ics_scroll = 0;
                        self.state.status = String::from("Preview scrolled to top");
                        return true;
                    }
                    ViewTab::Focus => {}
                },
                VK_END => match self.state.tab {
                    ViewTab::Planner => {
                        self.state.select_task_offset(256, TASK_VISIBLE_ROWS);
                        return true;
                    }
                    ViewTab::Export => {
                        let lines = self.state.ics_line_count();
                        self.state.ics_scroll = lines.saturating_sub(ICS_PREVIEW_LINES);
                        self.state.status = String::from("Preview scrolled to bottom");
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
                        self.state.status = String::from("Switched to Planner view");
                        return true;
                    }
                    b'2' => {
                        self.state.tab = ViewTab::Focus;
                        self.state.status = String::from("Switched to Focus view");
                        return true;
                    }
                    b'3' => {
                        self.state.tab = ViewTab::Export;
                        self.state.saved_files = storage::list_appdata_files();
                        self.state.status = String::from("Switched to Export .ICS view");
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
                        self.export_ics(LogActor::Human);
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
            let ts = now_ms();
            let dir: isize = if wheel > 0 { -1 } else { 1 };
            match self.state.tab {
                ViewTab::Planner if layout::TASK_LIST_AREA.contains_point(x, y) => {
                    self.state.scroll_tasks(dir, TASK_VISIBLE_ROWS);
                    self.state.sem_log.log_human(
                        ts,
                        ID_TASK_SCROLL,
                        "wheel.scroll",
                        "Task List",
                        &format!("offset={}", self.state.task_scroll),
                    );
                    true
                }
                ViewTab::Export if layout::EXPORT_CODE_VIEW.contains_point(x, y) => {
                    let (ics, _) = self.state.build_ics();
                    let lines = ics.split("\r\n").filter(|l| !l.is_empty()).count();
                    let max_s = lines.saturating_sub(ICS_PREVIEW_LINES);
                    let next = (self.state.ics_scroll as isize + dir * 3)
                        .clamp(0, max_s as isize) as usize;
                    self.state.ics_scroll = next;
                    self.state.sem_log.log_human(
                        ts,
                        ID_EXP_PREVIEW_DOC,
                        "wheel.scroll",
                        "ICS Preview",
                        &format!("line={}", self.state.ics_scroll + 1),
                    );
                    true
                }
                _ => false,
            }
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, win.active, &self.state, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
            self.sync_semantic(client, win);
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
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            let mut moved = false;

            // Advance live Pomodoro timer if running
            let now_ns = syscall::clock_ns();
            let delta_ns = now_ns.saturating_sub(app.last_clock_ns);
            app.last_clock_ns = now_ns;
            let done_before = app.state.pomodoro.completed_today;
            if app.state.pomodoro.running && app.state.tick_pomodoro_ns(delta_ns) {
                if app.state.pomodoro.completed_today != done_before {
                    app.state.sem_log.log_state(
                        now_ms(),
                        "pomo.complete",
                        app.state.pomodoro.phase.short_label(),
                        &app.state.status,
                    );
                }
                app.persist_if_dirty();
                redraw = true;
            }

            for ev in client.drain_events() {
                let prev_pos = (win.x, win.y);
                client.apply_event_to_window(&mut win, &ev);
                if (win.x, win.y) != prev_pos {
                    moved = true;
                }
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
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.state);
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("dayplan"),
                        );
                        let mut effect = SideEffect::None;
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) = semantic::handle_semantic_act_with_effect(
                                    &mut app.state,
                                    nid,
                                    action,
                                );
                                effect = eff;
                                outcome
                            },
                        );
                        app.state.sem_log = log;
                        if mutated {
                            app.apply_side_effect(effect, LogActor::Agent);
                            app.persist_if_dirty();
                            redraw = true;
                        }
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
                                    moved = true;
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
            } else if moved {
                app.sync_semantic(&mut client, &win);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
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
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::PlannerState::with_sample_data(engine::DEFAULT_TODAY);
        println!("{}", semantic::schema_json(&st));
    }
}
