//! FocusTimer — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Pomodoro workstation, multi-project time tracker, and 12-week focus heatmap studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod math;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{
        FocusDoc, CSV_EXPORT_PATH, HISTORY_JSON_PATH, MD_EXPORT_PATH, PDF_EXPORT_PATH,
    };
    use crate::export;
    use crate::layout::{self, UiTarget, WIN_H, WIN_W};
    use crate::math::{clockwise_angle_deg10, sin_cos_deg10};
    use crate::model::{
        date_for_day, format_hours_mins, format_hours_tenth, format_mmss, heatmap_level,
        TimerMode, HEATMAP_DAYS, MAX_DAILY_GOAL, MAX_DURATION_SECS, MAX_UNDO, MIN_DAILY_GOAL,
        MIN_DURATION_SECS, PROJECTS, PROJECT_COUNT, TODAY_IDX,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, NID_COMPLETE_LOG, NID_DEL_LAST, NID_DEMO,
        NID_DUR_MINUS, NID_DUR_PLUS, NID_EXPORT_CSV, NID_EXPORT_MD, NID_EXPORT_PDF,
        NID_GOAL_MINUS, NID_GOAL_PLUS, NID_HEATMAP_WK_BASE, NID_LOAD, NID_MODE_BASE,
        NID_PROJECT_BASE, NID_QUICK_15, NID_QUICK_25, NID_REDO, NID_RESET, NID_SAVE,
        NID_SESS_NEXT, NID_SESS_PREV, NID_SESS_ROW_BASE, NID_START_PAUSE, NID_TASK_INPUT,
        NID_TIMER_DISPLAY, NID_UNDO, NID_WEEKBAR_BASE,
    };

    #[test]
    fn showcase_initializes_paused_at_18_20_with_9d_streak_and_4_of_6_goal() {
        let doc = FocusDoc::new();
        assert!(!doc.running, "must open paused for <5ms startup and zero CPU idle");
        assert_eq!(doc.mode, TimerMode::Focus);
        assert_eq!(doc.duration_secs, 25 * 60);
        assert_eq!(doc.remaining_secs, 18 * 60 + 20);
        assert_eq!(format_mmss(doc.remaining_secs), "18:20");
        assert_eq!(format_mmss(doc.duration_secs), "25:00");
        assert_eq!(doc.active_project, 0);
        assert_eq!(PROJECTS[doc.active_project].name, "FreeModOS Core");
        assert_eq!(doc.daily_goal, 6);
        assert_eq!(doc.today_focus_sessions(), 4);
        assert_eq!(doc.current_streak(), 9, "showcase must have exact 9-day streak");
        assert_eq!(doc.best_streak(), 12, "showcase must have exact 12-day best streak");
        assert!(doc.seven_day_minutes() >= 600);
        assert!(doc.total_sessions() >= 100);
        assert_eq!(date_for_day(0).iso_string(), "2026-10-04");
        assert_eq!(date_for_day(TODAY_IDX).iso_string(), "2026-12-26");
        // All 5 projects have positive tracked time
        for p in 0..PROJECT_COUNT {
            assert!(doc.project_minutes(p) > 0, "project {p} must have non-zero time");
        }
    }

    #[test]
    fn integer_trigonometry_luts_match_cardinal_and_diagonal_angles() {
        assert_eq!(sin_cos_deg10(0), (0, 1024));
        assert_eq!(sin_cos_deg10(900), (1024, 0));
        assert_eq!(sin_cos_deg10(1800), (0, -1024));
        assert_eq!(sin_cos_deg10(2700), (-1024, 0));
        // 45 degrees: sin == cos == 724 (1024 / sqrt(2) = 724.08)
        let (s45, c45) = sin_cos_deg10(450);
        assert!((s45 - 724).abs() <= 1);
        assert!((c45 - 724).abs() <= 1);

        // Verify unit circle identity across full 360° sweep
        for d in (0..3600).step_by(35) {
            let (s, c) = sin_cos_deg10(d);
            let mag2 = (s as i64) * (s as i64) + (c as i64) * (c as i64);
            let expected = 1024i64 * 1024i64;
            assert!(
                (mag2 - expected).abs() < 4096,
                "angle {d}: mag2={mag2} drifted from {expected}"
            );
        }

        // Clockwise angles from 12 o'clock
        assert_eq!(clockwise_angle_deg10(0, -100), 0);
        assert_eq!(clockwise_angle_deg10(100, -100), 450);
        assert_eq!(clockwise_angle_deg10(100, 0), 900);
        assert_eq!(clockwise_angle_deg10(100, 100), 1350);
        assert_eq!(clockwise_angle_deg10(0, 100), 1800);
        assert_eq!(clockwise_angle_deg10(-100, 100), 2250);
        assert_eq!(clockwise_angle_deg10(-100, 0), 2700);
        assert_eq!(clockwise_angle_deg10(-100, -100), 3150);
    }

    #[test]
    fn pomodoro_countdown_auto_completes_and_logs_into_active_project() {
        let mut doc = FocusDoc::new();
        let before_today = doc.today_focus_sessions();
        let before_proj = doc.project_minutes(0);
        let before_total = doc.total_sessions();

        // Ticking while paused does nothing
        assert!(!doc.tick_second());
        assert_eq!(doc.remaining_secs, 18 * 60 + 20);

        // Start & tick down 2 seconds
        doc.toggle_running();
        assert!(doc.running);
        assert!(doc.tick_second());
        assert!(doc.tick_second());
        assert_eq!(doc.remaining_secs, 18 * 60 + 18);

        // Fast-forward to last second -> tick auto-completes and logs 25m Focus session
        doc.remaining_secs = 1;
        assert!(doc.tick_second());
        assert!(!doc.running, "auto-completion pauses cleanly");
        assert_eq!(doc.remaining_secs, doc.duration_secs);
        assert_eq!(doc.today_focus_sessions(), before_today + 1);
        assert_eq!(doc.project_minutes(0), before_proj + 25);
        assert_eq!(doc.total_sessions(), before_total + 1);
    }

    #[test]
    fn mode_switches_duration_adjusters_and_reset_work() {
        let mut doc = FocusDoc::new();

        doc.set_mode(TimerMode::DeepWork);
        assert_eq!(doc.duration_secs, 50 * 60);
        assert_eq!(doc.remaining_secs, 50 * 60);
        assert!(!doc.running);

        doc.adjust_duration_minutes(5);
        assert_eq!(doc.duration_secs, 55 * 60);
        assert_eq!(doc.remaining_secs, 55 * 60);

        doc.adjust_duration_minutes(-10);
        assert_eq!(doc.duration_secs, 45 * 60);
        assert_eq!(doc.remaining_secs, 45 * 60);

        // Clamp bounds check
        doc.set_mode(TimerMode::ShortBreak);
        assert_eq!(doc.duration_secs, 5 * 60);
        doc.adjust_duration_minutes(-5);
        assert_eq!(doc.duration_secs, MIN_DURATION_SECS);

        for _ in 0..30 {
            doc.adjust_duration_minutes(5);
        }
        assert_eq!(doc.duration_secs, MAX_DURATION_SECS);

        // Partial timer reset restores full duration and pauses
        doc.set_mode(TimerMode::LongBreak);
        assert_eq!(doc.duration_secs, 15 * 60);
        doc.toggle_running();
        doc.tick_second();
        assert_eq!(doc.remaining_secs, 15 * 60 - 1);
        doc.reset_timer();
        assert!(!doc.running);
        assert_eq!(doc.remaining_secs, 15 * 60);
    }

    #[test]
    fn project_totals_quick_log_daily_goal_and_streak_dynamics() {
        let mut doc = FocusDoc::new();
        doc.select_project(1); // Creator Apps
        let before_p1 = doc.project_minutes(1);
        let before_7d = doc.seven_day_minutes();

        doc.set_task_note("Sprite atlas exporter");
        doc.quick_log(15);
        assert_eq!(doc.project_minutes(1), before_p1 + 15);
        assert_eq!(doc.seven_day_minutes(), before_7d + 15);
        assert_eq!(doc.today_focus_sessions(), 5);
        assert_eq!(doc.sessions.last().unwrap().task, "Sprite atlas exporter");

        doc.quick_log(25);
        assert_eq!(doc.project_minutes(1), before_p1 + 40);
        assert_eq!(doc.today_focus_sessions(), 6);
        assert_eq!(doc.daily_goal_pct(), 100);

        // Daily goal clamps in 4..=12
        for _ in 0..10 {
            doc.adjust_daily_goal(1);
        }
        assert_eq!(doc.daily_goal, MAX_DAILY_GOAL);
        for _ in 0..15 {
            doc.adjust_daily_goal(-1);
        }
        assert_eq!(doc.daily_goal, MIN_DAILY_GOAL);

        // Deleting all today's focus sessions breaks today's streak to 0
        let mut d2 = FocusDoc::new();
        assert_eq!(d2.current_streak(), 9);
        for _ in 0..4 {
            assert!(d2.delete_last_session());
        }
        assert_eq!(d2.today_focus_sessions(), 0);
        assert_eq!(d2.current_streak(), 0);
        // Re-logging restores streak immediately to 9!
        d2.quick_log(25);
        assert_eq!(d2.current_streak(), 9);
    }

    #[test]
    fn heatmap_84_day_levels_and_formatting_helpers() {
        assert_eq!(heatmap_level(0), 0);
        assert_eq!(heatmap_level(1), 1);
        assert_eq!(heatmap_level(25), 1);
        assert_eq!(heatmap_level(26), 2);
        assert_eq!(heatmap_level(60), 2);
        assert_eq!(heatmap_level(61), 3);
        assert_eq!(heatmap_level(110), 3);
        assert_eq!(heatmap_level(111), 4);
        assert_eq!(heatmap_level(250), 4);

        let doc = FocusDoc::new();
        let mut seen_levels = [false; 5];
        for d in 0..HEATMAP_DAYS {
            seen_levels[doc.day_level(d) as usize] = true;
        }
        assert!(
            seen_levels.iter().all(|&s| s),
            "showcase 84-day heatmap must exhibit all 5 emerald levels 0..=4"
        );

        assert_eq!(format_hours_mins(45), "45m");
        assert_eq!(format_hours_mins(120), "2h");
        assert_eq!(format_hours_mins(125), "2h 05m");
        assert_eq!(format_hours_tenth(90), "1.5h");
        assert_eq!(format_hours_tenth(800), "13.3h");
    }

    #[test]
    fn undo_redo_bounded_16_levels_and_delete_last_restore() {
        let mut doc = FocusDoc::new();
        let init_sessions = doc.sessions.len();
        let init_p0 = doc.project_minutes(0);

        for i in 0..(MAX_UNDO + 4) {
            doc.set_task_note(&alloc::format!("Sprint #{i}"));
            doc.quick_log(15);
        }
        assert_eq!(doc.undo_stack.len(), MAX_UNDO);
        assert_eq!(doc.sessions.len(), init_sessions + MAX_UNDO + 4);

        // Undo 3 times, verify state unwinds accurately, then redo 2 times
        for _ in 0..3 {
            assert!(doc.undo());
        }
        assert_eq!(doc.sessions.len(), init_sessions + MAX_UNDO + 1);
        assert!(doc.can_redo());
        assert!(doc.redo());
        assert!(doc.redo());
        assert_eq!(doc.sessions.len(), init_sessions + MAX_UNDO + 3);

        // Delete last + Undo restores deleted session cleanly
        let before_del = doc.sessions.len();
        assert!(doc.delete_last_session());
        assert_eq!(doc.sessions.len(), before_del - 1);
        assert!(doc.undo());
        assert_eq!(doc.sessions.len(), before_del);

        // Fresh doc single log -> undo returns to exact initial project minutes
        let mut fresh = FocusDoc::new();
        fresh.complete_and_log();
        assert_eq!(fresh.project_minutes(0), init_p0 + 25);
        assert!(fresh.undo());
        assert_eq!(fresh.project_minutes(0), init_p0);
        assert!(fresh.redo());
        assert_eq!(fresh.project_minutes(0), init_p0 + 25);
    }

    #[test]
    fn csv_markdown_pdf_and_history_json_roundtrip_via_memory_fs() {
        let mut fs = MemoryFs::new();
        let mut doc = FocusDoc::new();
        doc.select_project(2); // Design & QA
        doc.set_task_note("Audit \"contrast\", padding & commas");
        doc.quick_log(25);

        // 1. Timesheet CSV
        export::save_timesheet_csv(&mut doc, &mut fs).unwrap();
        let csv_bytes = fs.read_file(CSV_EXPORT_PATH, 128 * 1024).unwrap();
        let csv = core::str::from_utf8(&csv_bytes).unwrap();
        assert!(csv.starts_with("Date,Project,Task,Duration Min,Mode\n"));
        assert!(csv.contains("\"Audit \"\"contrast\"\", padding & commas\""));
        assert!(csv.contains("Design & QA"));
        assert_eq!(csv.lines().count(), doc.sessions.len() + 1);

        // 2. Weekly Productivity Markdown
        export::save_weekly_markdown(&mut doc, &mut fs).unwrap();
        let md_bytes = fs.read_file(MD_EXPORT_PATH, 128 * 1024).unwrap();
        let md = core::str::from_utf8(&md_bytes).unwrap();
        assert!(md.contains("# FocusTimer"));
        assert!(md.contains("## Key Focus Metrics"));
        assert!(md.contains("## Project Time Distribution"));
        assert!(md.contains("## Last 7 Days Breakdown"));
        assert!(md.contains("FreeModOS Core"));
        assert!(md.contains("9 days"));

        // 3. A4 Productivity Summary PDF 1.4
        export::save_summary_pdf(&mut doc, &mut fs).unwrap();
        let pdf_bytes = fs.read_file(PDF_EXPORT_PATH, 256 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        assert!(pdf_bytes.len() > 1200, "PDF should contain full vector content stream");

        // 4. Persistent History JSON lossless round-trip
        doc.set_mode(TimerMode::DeepWork);
        doc.remaining_secs = 41 * 60 + 15;
        doc.adjust_daily_goal(2); // 8 sessions
        let snap_sessions = doc.sessions.clone();
        let snap_archive = doc.archive_days.clone();
        let snap_streak = doc.current_streak();
        let snap_p2 = doc.project_minutes(2);
        export::save_history_json(&mut doc, &mut fs).unwrap();
        let saved_json = fs.read_file(HISTORY_JSON_PATH, 256 * 1024).unwrap();
        assert!(core::str::from_utf8(&saved_json).unwrap().contains("\"archive_days\""));

        // Load into a fresh document and verify exact round-trip fidelity
        let mut restored = FocusDoc::new();
        export::load_history_json(&mut restored, &fs).unwrap();
        assert_eq!(restored.mode, TimerMode::DeepWork);
        assert_eq!(restored.duration_secs, 50 * 60);
        assert_eq!(restored.remaining_secs, 41 * 60 + 15);
        assert_eq!(restored.active_project, 2);
        assert_eq!(restored.daily_goal, 8);
        assert_eq!(restored.task_note, "Audit \"contrast\", padding & commas");
        assert_eq!(restored.sessions, snap_sessions);
        assert_eq!(restored.archive_days, snap_archive);
        assert_eq!(restored.current_streak(), snap_streak);
        assert_eq!(restored.project_minutes(2), snap_p2);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlaps_and_full_action_routing() {
        let mut fs = MemoryFs::new();
        let mut doc = FocusDoc::new();
        let tree = build_semantic_tree(&doc);

        // Built-in bounds, non-zero unique IDs, and label invariants
        tree.assert_valid(WIN_W, WIN_H);

        let nodes = tree.nodes();
        assert_eq!(nodes.len(), 62, "expected 62 semantic nodes");
        assert!(nodes.len() <= 96, "node count {} exceeds 96", nodes.len());
        let interactive = nodes.iter().filter(|n| (n.states & ST_INTERACTIVE) != 0).count();
        assert_eq!(interactive, 53, "expected 53 interactive controls");
        assert!(
            (35..=80).contains(&interactive),
            "interactive count {} must be in 35..=80",
            interactive
        );

        // Unique non-zero IDs + strictly pairwise non-overlapping rects across ALL nodes
        let mut ids = BTreeSet::new();
        for (i, a) in nodes.iter().enumerate() {
            assert!(ids.insert(a.id), "duplicate semantic node id {}", a.id);
            for b in &nodes[i + 1..] {
                assert!(
                    a.rect.intersect(b.rect).is_empty(),
                    "overlapping semantic rects: {} ('{}' {:?}) vs {} ('{}' {:?})",
                    a.id,
                    a.label,
                    a.rect,
                    b.id,
                    b.label,
                    b.rect
                );
            }
        }

        // Verify live timer readout appears cleanly
        let timer_node = tree.find(NID_TIMER_DISPLAY).unwrap();
        assert!(timer_node.value.contains("18:20 / 25:00"));

        // Verify semantic action mutations return Ok and update visible state
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TASK_INPUT, SemanticAction::SetValue("Build Wave v08")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.task_note, "Build Wave v08");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PROJECT_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_project, 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_MODE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.mode, TimerMode::DeepWork);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_PLUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.duration_secs, 55 * 60);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUR_MINUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.duration_secs, 50 * 60);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_START_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.running);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!doc.running);

        let before_sess = doc.sessions.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COMPLETE_LOG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sessions.len(), before_sess + 1);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_15, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_QUICK_25, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sessions.len(), before_sess + 3);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GOAL_PLUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.daily_goal, 7);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GOAL_MINUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.daily_goal, 6);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_HEATMAP_WK_BASE + 5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_day / 7, 5);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_WEEKBAR_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_day, HEATMAP_DAYS - 7 + 3);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SESS_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SESS_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SESS_ROW_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.selected_session_id.is_some());

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_LAST, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Exports & persistence via semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_CSV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Unknown node ID returns NotFound
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Hit-testing matches layout geometry
        let sp = layout::start_pause_rect();
        assert_eq!(
            layout::hit_ui(sp.left + 10, sp.top + 10, 4),
            Some(UiTarget::StartPause)
        );
        let cell = layout::heatmap_cell_rect(11, 6);
        assert_eq!(
            layout::hit_ui(cell.left + 4, cell.top + 4, 4),
            Some(UiTarget::HeatmapDay(TODAY_IDX))
        );
    }

    #[test]
    fn break_completion_logs_entry_without_inflating_focus_goal_or_project_minutes() {
        let mut doc = FocusDoc::new();
        let before_today = doc.today_focus_sessions();
        let before_proj = doc.project_minutes(0);
        let before_len = doc.sessions.len();

        doc.set_mode(TimerMode::ShortBreak);
        doc.complete_and_log();
        assert_eq!(doc.sessions.len(), before_len + 1);
        assert_eq!(doc.sessions.last().unwrap().mode, TimerMode::ShortBreak);
        assert_eq!(doc.today_focus_sessions(), before_today);
        assert_eq!(doc.project_minutes(0), before_proj);
    }

    #[test]
    fn empty_session_log_semantic_tree_remains_valid_and_safe() {
        let mut doc = FocusDoc::new();
        while doc.delete_last_session() {}
        assert!(doc.sessions.is_empty());
        assert!(!doc.delete_last_session());

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive),
            "empty session tree interactive count {interactive} must still be in 35..=80"
        );
    }
}
