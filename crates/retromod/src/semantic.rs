//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` router for RetroMod (`no_std + alloc`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::cores::{CoreInput, VideoFilter};
use crate::crc::{format_crc32, SystemKind};
use crate::engine::{
    RetroModEngine, ScreenMode, SidebarFilter, ViewMode, MAX_SAVE_SLOTS, VISIBLE_LIST_ROWS, WIN_H,
    WIN_W,
};
use crate::history::RunStatus;
use crate::input::{vk_name, ActionId, InputPreset};

// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved)
pub const NODE_SEARCH: u32 = 10;
pub const NODE_BTN_AUDIT: u32 = 11;
pub const NODE_BTN_KEYMAP: u32 = 12;
pub const NODE_BTN_DIP: u32 = 13;
pub const NODE_BTN_SHARE: u32 = 14;
pub const NODE_BTN_VIEW_TOGGLE: u32 = 15;
pub const NODE_BTN_COIN: u32 = 16;
pub const NODE_BTN_MODE: u32 = 17;

pub const NODE_SIDE_ALL: u32 = 20;
pub const NODE_SIDE_FAV: u32 = 21;
pub const NODE_SIDE_BUILTIN: u32 = 22;
pub const NODE_SIDE_ISSUES: u32 = 23;
pub const NODE_SIDE_CHIP8: u32 = 24;
pub const NODE_SIDE_GB: u32 = 25;
pub const NODE_SIDE_NES: u32 = 26;
pub const NODE_SIDE_SMS: u32 = 27;
pub const NODE_SIDE_GBA: u32 = 28;
pub const NODE_SIDE_SNES: u32 = 29;
pub const NODE_SIDE_HISTORY: u32 = 30;
pub const NODE_SIDE_FAILURES: u32 = 31;
pub const NODE_SIDE_STATS: u32 = 32;

pub const NODE_BTN_PLAY: u32 = 40;
pub const NODE_BTN_RESUME: u32 = 41;
pub const NODE_BTN_FAV: u32 = 42;
pub const NODE_BTN_STOP: u32 = 43;
pub const NODE_BTN_SAVE_SLOT: u32 = 44;
pub const NODE_BTN_LOAD_SLOT: u32 = 45;
pub const NODE_BTN_UNDO: u32 = 46;
pub const NODE_BTN_PAUSE: u32 = 47;
pub const NODE_VIEWPORT_CANVAS: u32 = 48;
pub const NODE_BTN_RESET: u32 = 49;
pub const NODE_BTN_FILTER: u32 = 50;
pub const NODE_SLIDER_SLOT: u32 = 51;
pub const NODE_CHK_FF: u32 = 52;
pub const NODE_CHK_REWIND: u32 = 53;

pub const NODE_LIST_SCROLL: u32 = 59;
pub const NODE_LIST_BASE: u32 = 60; // up to 16 visible rows (60..75), parent = NODE_LIST_SCROLL
pub const NODE_STATUS: u32 = 90;

// Keymap modal controls (100..127)
pub const NODE_KEYMAP_PRESET_BASE: u32 = 100; // 100..=104
pub const NODE_KEYMAP_SCOPE: u32 = 105;
pub const NODE_KEYMAP_LIST: u32 = 106;
pub const NODE_KEYMAP_CLOSE: u32 = 107;
pub const NODE_KEYMAP_ACT_BASE: u32 = 110; // 110..=127

// DIP switch modal controls (130..135)
pub const NODE_DIP_DIFF: u32 = 130;
pub const NODE_DIP_LIVES: u32 = 131;
pub const NODE_DIP_COINS: u32 = 132;
pub const NODE_DIP_FREEPLAY: u32 = 133;
pub const NODE_DIP_DEMOSOUND: u32 = 134;
pub const NODE_DIP_CLOSE: u32 = 135;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "search",
        args: "[TEXT]",
        summary: "Filter ROM library or history by query",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|favorites|builtin|issues|chip8|gb|nes|sms|gba|snes|history|failures|stats>",
        summary: "Select sidebar filter or history view",
    },
    CommandSpec {
        verb: "view",
        args: "<list|grid|toggle>",
        summary: "Switch library List/Grid view",
    },
    CommandSpec {
        verb: "audit",
        args: "",
        summary: "Run live F5 ROM audit & CRC32 check",
    },
    CommandSpec {
        verb: "select",
        args: "<idx|title>",
        summary: "Select ROM or history entry",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N|=N>",
        summary: "Scroll library or history list",
    },
    CommandSpec {
        verb: "play",
        args: "[idx|title]",
        summary: "Launch selected or matching ROM",
    },
    CommandSpec {
        verb: "resume",
        args: "[idx|title]",
        summary: "Auto-resume ROM from Slot 0",
    },
    CommandSpec {
        verb: "stop",
        args: "",
        summary: "Stop active session & auto-save",
    },
    CommandSpec {
        verb: "pause",
        args: "<on|off|toggle>",
        summary: "Pause or resume emulation",
    },
    CommandSpec {
        verb: "overlay",
        args: "<on|off|toggle>",
        summary: "Toggle in-game quick menu overlay",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset active emulator core (F3)",
    },
    CommandSpec {
        verb: "step",
        args: "[frames]",
        summary: "Step emulation by 1..120 frames",
    },
    CommandSpec {
        verb: "ff",
        args: "<on|off|toggle>",
        summary: "Toggle 2x fast-forward",
    },
    CommandSpec {
        verb: "rewind",
        args: "<on|off|toggle|frames>",
        summary: "Toggle or step state rewind",
    },
    CommandSpec {
        verb: "slot",
        args: "<0..7|+N|-N|inc|dec>",
        summary: "Select active save-state slot",
    },
    CommandSpec {
        verb: "state.save",
        args: "[slot]",
        summary: "Save state to active or given slot",
    },
    CommandSpec {
        verb: "state.load",
        args: "[slot]",
        summary: "Load state from active or given slot",
    },
    CommandSpec {
        verb: "state.undo",
        args: "",
        summary: "Undo last save/load state op",
    },
    CommandSpec {
        verb: "video.filter",
        args: "<nearest|crt|lcd|next>",
        summary: "Select CRT, LCD, or sharp filter",
    },
    CommandSpec {
        verb: "favorite",
        args: "",
        summary: "Toggle favorite on selected ROM",
    },
    CommandSpec {
        verb: "coin",
        args: "[1|2]",
        summary: "Insert arcade coin into slot 1 or 2",
    },
    CommandSpec {
        verb: "input.press",
        args: "<action>",
        summary: "Pulse logical gamepad/arcade button",
    },
    CommandSpec {
        verb: "keymap.open",
        args: "<on|off|toggle>",
        summary: "Open or close Keymap/Pad modal",
    },
    CommandSpec {
        verb: "keymap.preset",
        args: "<arcade|neogeo|shmup|handheld|2p>",
        summary: "Apply arcade/gamepad input preset",
    },
    CommandSpec {
        verb: "keymap.scope",
        args: "<global|per_game|toggle>",
        summary: "Switch global vs per-game keymap",
    },
    CommandSpec {
        verb: "keymap.turbo",
        args: "<action>",
        summary: "Cycle action turbo (Off/10/15/30Hz)",
    },
    CommandSpec {
        verb: "dip.open",
        args: "<on|off|toggle>",
        summary: "Open or close DIP switch modal",
    },
    CommandSpec {
        verb: "dip.set",
        args: "difficulty=<0..3> lives=<1..5> coins=<1..4> free_play=<on|off> demo_sound=<on|off>",
        summary: "Configure arcade DIP switches",
    },
    CommandSpec {
        verb: "share",
        args: "",
        summary: "Export legal .rmpack share bundle",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "Show command summary in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh emulator status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for RetroMod.
pub fn schema_json(eng: &RetroModEngine) -> String {
    let tree = build_semantic_tree(eng);
    format_schema_json("retromod", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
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
    }
}

fn screen_slug(screen: ScreenMode) -> &'static str {
    match screen {
        ScreenMode::Library => "library",
        ScreenMode::Playing => "playing",
        ScreenMode::KeymapModal => "keymap",
        ScreenMode::DipModal => "dip",
    }
}

pub fn build_semantic_tree(eng: &RetroModEngine) -> SemanticTree {
    let mut t = SemanticTree::new();
    let w = WIN_W as i32;
    let h = WIN_H as i32;

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let active_desc = if let Some(ref s) = eng.active {
        format!(
            "play={} f={} {}",
            s.rom_title,
            s.frame_count,
            if s.paused { "paused" } else { "run" }
        )
    } else {
        format!("roms={} runs={}", eng.roms.len(), eng.history.records.len())
    };
    let ctl_summary = format!(
        "screen={} {} | slot={} | credits={} | {}",
        screen_slug(eng.screen),
        active_desc,
        eng.active_slot,
        eng.input.credits,
        eng.video_filter.label()
    );
    t.app_control(Rect::from_xywh(0, 0, w, 32), "RetroMod Control", &ctl_summary);

    // 1. Toolbar controls (10..17)
    t.textbox(
        NODE_SEARCH,
        Rect::from_xywh(14, 38, 250, 26),
        "Search ROMs or History",
        &eng.search,
        eng.search_focused,
    );
    t.button(
        NODE_BTN_AUDIT,
        Rect::from_xywh(274, 38, 86, 26),
        "F5 Audit",
        true,
        false,
    );
    t.button(
        NODE_BTN_KEYMAP,
        Rect::from_xywh(368, 38, 92, 26),
        "Keymap/Pad",
        true,
        eng.screen == ScreenMode::KeymapModal,
    );
    t.button(
        NODE_BTN_DIP,
        Rect::from_xywh(468, 38, 72, 26),
        "DIP Sw",
        true,
        eng.screen == ScreenMode::DipModal,
    );
    t.button(
        NODE_BTN_SHARE,
        Rect::from_xywh(548, 38, 96, 26),
        "Share .rmpack",
        true,
        false,
    );
    t.button(
        NODE_BTN_VIEW_TOGGLE,
        Rect::from_xywh(652, 38, 84, 26),
        if eng.view_mode == ViewMode::List {
            "View: List"
        } else {
            "View: Grid"
        },
        true,
        false,
    );
    t.button(
        NODE_BTN_COIN,
        Rect::from_xywh(744, 38, 104, 26),
        &format!("Coin +1 ({})", eng.input.credits),
        true,
        eng.input.coin_hud_frames > 0,
    );
    t.button(
        NODE_BTN_MODE,
        Rect::from_xywh(856, 38, 92, 26),
        if eng.active.is_some() {
            "Toggle Playing"
        } else {
            "Library Mode"
        },
        eng.active.is_some(),
        eng.screen == ScreenMode::Playing,
    );

    match eng.screen {
        ScreenMode::Playing => {
            let (vp_val, paused, ff, rew) = if let Some(ref s) = eng.active {
                (
                    format!(
                        "{} [{}] {}x{} f={} {}",
                        s.rom_title,
                        s.core.system().short_label(),
                        s.fb_w,
                        s.fb_h,
                        s.frame_count,
                        if s.paused { "PAUSED" } else { "RUNNING" }
                    ),
                    s.paused,
                    s.fast_forward,
                    s.rewind_active,
                )
            } else {
                (String::from("Idle"), false, false, false)
            };
            t.button(NODE_BTN_STOP, Rect::from_xywh(20, 80, 100, 28), "Stop Game", true, false);
            t.button(
                NODE_BTN_PAUSE,
                Rect::from_xywh(126, 80, 90, 28),
                if paused { "Resume" } else { "Pause" },
                true,
                paused,
            );
            t.button(NODE_BTN_RESET, Rect::from_xywh(222, 80, 84, 28), "Reset F3", true, false);
            t.button(NODE_BTN_SAVE_SLOT, Rect::from_xywh(312, 80, 94, 28), "Save Slot", true, false);
            t.button(NODE_BTN_LOAD_SLOT, Rect::from_xywh(412, 80, 94, 28), "Load Slot", true, false);
            t.button(NODE_BTN_UNDO, Rect::from_xywh(512, 80, 84, 28), "Undo State", true, false);
            t.slider(
                NODE_SLIDER_SLOT,
                Rect::from_xywh(602, 80, 96, 28),
                "Save Slot",
                &format!("Slot {}", eng.active_slot),
                true,
                false,
            );
            t.button(
                NODE_BTN_FILTER,
                Rect::from_xywh(704, 80, 102, 28),
                &format!("Filter: {}", eng.video_filter.label()),
                true,
                false,
            );
            t.checkbox(NODE_CHK_FF, Rect::from_xywh(812, 80, 62, 28), "Fast 2x", ff, true);
            t.checkbox(NODE_CHK_REWIND, Rect::from_xywh(880, 80, 60, 28), "Rewind", rew, true);
            t.canvas(
                NODE_VIEWPORT_CANVAS,
                Rect::from_xywh(20, 114, w - 40, h - 148),
                "Emulator Viewport",
                &vp_val,
                true,
            );
        }
        ScreenMode::KeymapModal => {
            let crc = eng.selected_crc();
            let prof = eng.input.active_profile(crc);
            t.checkbox(
                NODE_KEYMAP_SCOPE,
                Rect::from_xywh(52, 92, 240, 24),
                "Per-Game Keymap",
                eng.per_game_keymap,
                true,
            );
            t.button(
                NODE_KEYMAP_CLOSE,
                Rect::from_xywh(780, 92, 120, 24),
                "Close Keymap",
                true,
                false,
            );
            for (i, &preset) in InputPreset::ALL.iter().enumerate() {
                t.button(
                    NODE_KEYMAP_PRESET_BASE + i as u32,
                    Rect::from_xywh(52 + (i as i32) * 168, 124, 160, 26),
                    preset.name(),
                    true,
                    prof.preset == preset,
                );
            }
            let list_val = format!(
                "{} | {} actions | {} conflicts",
                prof.preset.name(),
                ActionId::ALL.len(),
                prof.find_conflicts().len()
            );
            t.scrollarea(
                NODE_KEYMAP_LIST,
                Rect::from_xywh(48, 160, 864, 314),
                "Keymap Actions",
                &list_val,
            );
            for (i, &act) in ActionId::ALL.iter().enumerate() {
                let col = (i / 9) as i32;
                let row = (i % 9) as i32;
                let b = prof.bindings[act as usize];
                let val = format!(
                    "{}/{} [{}]",
                    vk_name(b.primary_vk),
                    vk_name(b.secondary_vk),
                    b.turbo.label()
                );
                t.list_item_in(
                    NODE_KEYMAP_ACT_BASE + i as u32,
                    NODE_KEYMAP_LIST,
                    Rect::from_xywh(52 + col * 432, 164 + row * 34, 418, 28),
                    act.label(),
                    &val,
                    i == eng.selected_action_row,
                );
            }
        }
        ScreenMode::DipModal => {
            let crc = eng.selected_crc();
            let dip = eng.input.dip_for(crc);
            t.slider(
                NODE_DIP_DIFF,
                Rect::from_xywh(200, 176, 460, 24),
                "DIP Difficulty",
                dip.difficulty_label(),
                true,
                false,
            );
            t.slider(
                NODE_DIP_LIVES,
                Rect::from_xywh(200, 208, 460, 24),
                "DIP Lives",
                &format!("{}", dip.lives),
                true,
                false,
            );
            t.slider(
                NODE_DIP_COINS,
                Rect::from_xywh(200, 240, 460, 24),
                "DIP Coins/Credit",
                &format!("{}", dip.coins_per_credit),
                true,
                false,
            );
            t.checkbox(
                NODE_DIP_FREEPLAY,
                Rect::from_xywh(200, 272, 460, 24),
                "DIP Free Play",
                dip.free_play,
                true,
            );
            t.checkbox(
                NODE_DIP_DEMOSOUND,
                Rect::from_xywh(200, 304, 460, 24),
                "DIP Demo Sound",
                dip.demo_sound,
                true,
            );
            t.button(
                NODE_DIP_CLOSE,
                Rect::from_xywh(200, 344, 180, 28),
                "Close DIP Switches",
                true,
                false,
            );
        }
        ScreenMode::Library => {
            // Sidebar tabs (20..32)
            let side_items: &[(u32, SidebarFilter, &str)] = &[
                (NODE_SIDE_ALL, SidebarFilter::AllAvailable, "Available ROMs"),
                (NODE_SIDE_FAV, SidebarFilter::Favorites, "Favorites"),
                (NODE_SIDE_BUILTIN, SidebarFilter::BuiltIn, "Built-in MIT"),
                (NODE_SIDE_ISSUES, SidebarFilter::AuditIssues, "Audit Issues"),
                (NODE_SIDE_CHIP8, SidebarFilter::System(SystemKind::Chip8), "System: CHIP-8"),
                (NODE_SIDE_GB, SidebarFilter::System(SystemKind::GameBoy), "System: GB/GBC"),
                (NODE_SIDE_NES, SidebarFilter::System(SystemKind::Nes), "System: NES"),
                (NODE_SIDE_SMS, SidebarFilter::System(SystemKind::SmsGg), "System: SMS/GG"),
                (NODE_SIDE_GBA, SidebarFilter::System(SystemKind::Gba), "System: GBA"),
                (NODE_SIDE_SNES, SidebarFilter::System(SystemKind::Snes), "System: SNES"),
                (NODE_SIDE_HISTORY, SidebarFilter::HistoryAll, "Execution History"),
                (NODE_SIDE_FAILURES, SidebarFilter::HistoryFailures, "Failure History"),
                (NODE_SIDE_STATS, SidebarFilter::Stats, "Play Statistics"),
            ];
            for (i, &(id, flt, lbl)) in side_items.iter().enumerate() {
                t.tab(
                    id,
                    Rect::from_xywh(10, 82 + (i as i32) * 28, 176, 24),
                    lbl,
                    eng.filter == flt,
                    false,
                );
            }

            if eng.filter == SidebarFilter::Stats {
                let total = eng.history.stats.len();
                let list_val = format!("{} tracked titles (scroll={})", total, eng.history_scroll);
                t.scrollarea(
                    NODE_LIST_SCROLL,
                    Rect::from_xywh(198, 74, 456, h - 104),
                    "Play Statistics List",
                    &list_val,
                );
                for (i, st) in eng
                    .history
                    .stats
                    .iter()
                    .skip(eng.history_scroll)
                    .take(VISIBLE_LIST_ROWS)
                    .enumerate()
                {
                    let abs_row = eng.history_scroll + i;
                    let val = format!(
                        "runs:{} fail:{} {}s {}c",
                        st.total_runs, st.fail_runs, st.total_play_sec, st.total_coins
                    );
                    t.list_item_in(
                        NODE_LIST_BASE + i as u32,
                        NODE_LIST_SCROLL,
                        Rect::from_xywh(204, 108 + (i as i32) * 28, 444, 25),
                        &st.rom_title,
                        &val,
                        abs_row == eng.selected_history_row,
                    );
                }
            } else if eng.is_history_view() {
                let rows = eng.visible_history_indices();
                let list_val = format!("{} records (scroll={})", rows.len(), eng.history_scroll);
                t.scrollarea(
                    NODE_LIST_SCROLL,
                    Rect::from_xywh(198, 74, 456, h - 104),
                    "History List",
                    &list_val,
                );
                for (i, &rec_idx) in rows
                    .iter()
                    .skip(eng.history_scroll)
                    .take(VISIBLE_LIST_ROWS)
                    .enumerate()
                {
                    let r = &eng.history.records[rec_idx];
                    let abs_row = eng.history_scroll + i;
                    let val = format!(
                        "{} | {} | {}s | {}c | {}",
                        r.status.code(),
                        r.system,
                        r.duration_sec,
                        r.coins_inserted,
                        r.error_code
                    );
                    t.list_item_in(
                        NODE_LIST_BASE + i as u32,
                        NODE_LIST_SCROLL,
                        Rect::from_xywh(204, 108 + (i as i32) * 28, 444, 25),
                        &r.rom_title,
                        &val,
                        abs_row == eng.selected_history_row,
                    );
                }
            } else {
                let vis = eng.visible_rom_indices();
                let list_val = format!("{} ROMs (scroll={})", vis.len(), eng.list_scroll);
                t.scrollarea(
                    NODE_LIST_SCROLL,
                    Rect::from_xywh(198, 74, 456, h - 104),
                    "ROM Library List",
                    &list_val,
                );
                for (i, &rom_idx) in vis
                    .iter()
                    .skip(eng.list_scroll)
                    .take(VISIBLE_LIST_ROWS)
                    .enumerate()
                {
                    let r = &eng.roms[rom_idx];
                    let abs_row = eng.list_scroll + i;
                    let val = format!(
                        "[{}] {} CRC:{}",
                        r.audit.symbol(),
                        r.system.short_label(),
                        format_crc32(r.crc32)
                    );
                    t.list_item_in(
                        NODE_LIST_BASE + i as u32,
                        NODE_LIST_SCROLL,
                        Rect::from_xywh(204, 108 + (i as i32) * 28, 444, 25),
                        &r.title,
                        &val,
                        abs_row == eng.selected_visible,
                    );
                }
                let has_sel = eng.selected_rom().is_some();
                t.button(
                    NODE_BTN_PLAY,
                    Rect::from_xywh(668, 234, 278, 32),
                    "Play Selected ROM",
                    has_sel,
                    false,
                );
                t.button(
                    NODE_BTN_RESUME,
                    Rect::from_xywh(668, 274, 134, 28),
                    "Auto-Resume",
                    has_sel,
                    false,
                );
                t.button(
                    NODE_BTN_FAV,
                    Rect::from_xywh(812, 274, 134, 28),
                    "Toggle Favorite",
                    has_sel,
                    false,
                );
                t.slider(
                    NODE_SLIDER_SLOT,
                    Rect::from_xywh(668, 314, 134, 24),
                    "Save Slot",
                    &format!("Slot {}", eng.active_slot),
                    true,
                    false,
                );
                t.button(
                    NODE_BTN_FILTER,
                    Rect::from_xywh(812, 314, 134, 24),
                    &format!("Filter: {}", eng.video_filter.label()),
                    true,
                    false,
                );
            }
        }
    }

    t.label_val(
        NODE_STATUS,
        Rect::from_xywh(10, h - 26, w - 20, 20),
        "Status",
        &eng.status_msg,
    );
    t
}

fn parse_bool_toggle(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("toggle") {
        Some(!current)
    } else if s.eq_ignore_ascii_case("on") || s.eq_ignore_ascii_case("true") || s == "1" {
        Some(true)
    } else if s.eq_ignore_ascii_case("off") || s.eq_ignore_ascii_case("false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_filter(arg: &str) -> Option<SidebarFilter> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "all" | "available" => Some(SidebarFilter::AllAvailable),
        "fav" | "favorites" => Some(SidebarFilter::Favorites),
        "builtin" | "mit" => Some(SidebarFilter::BuiltIn),
        "issues" | "audit" | "audit_issues" => Some(SidebarFilter::AuditIssues),
        "chip8" | "chip-8" => Some(SidebarFilter::System(SystemKind::Chip8)),
        "gb" | "gbc" | "gameboy" => Some(SidebarFilter::System(SystemKind::GameBoy)),
        "nes" => Some(SidebarFilter::System(SystemKind::Nes)),
        "sms" | "gg" | "smsgg" => Some(SidebarFilter::System(SystemKind::SmsGg)),
        "gba" => Some(SidebarFilter::System(SystemKind::Gba)),
        "snes" => Some(SidebarFilter::System(SystemKind::Snes)),
        "history" | "runs" => Some(SidebarFilter::HistoryAll),
        "failures" | "fails" => Some(SidebarFilter::HistoryFailures),
        "stats" | "statistics" => Some(SidebarFilter::Stats),
        _ => None,
    }
}

fn parse_preset(arg: &str) -> Option<InputPreset> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "arcade" | "arcade-6btn" | "mame" | "0" => Some(InputPreset::Arcade6Btn),
        "neogeo" | "neogeo-4btn" | "1" => Some(InputPreset::NeoGeo4Btn),
        "shmup" | "shmup-turbo" | "turbo" | "2" => Some(InputPreset::ShmupTurbo),
        "handheld" | "handheld-2btn" | "3" => Some(InputPreset::Handheld2Btn),
        "2p" | "local-2p" | "local2p" | "4" => Some(InputPreset::Local2PKeyboard),
        _ => None,
    }
}

fn parse_action_id(arg: &str) -> Option<ActionId> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "up" | "0" => Some(ActionId::Up),
        "down" | "1" => Some(ActionId::Down),
        "left" | "2" => Some(ActionId::Left),
        "right" | "3" => Some(ActionId::Right),
        "a" | "btna" | "fire1" | "4" => Some(ActionId::BtnA),
        "b" | "btnb" | "fire2" | "5" => Some(ActionId::BtnB),
        "x" | "btnx" | "fire3" | "6" => Some(ActionId::BtnX),
        "y" | "btny" | "fire4" | "7" => Some(ActionId::BtnY),
        "l1" | "btnl1" | "8" => Some(ActionId::BtnL1),
        "r1" | "btnr1" | "9" => Some(ActionId::BtnR1),
        "coin1" | "coin" | "select" | "10" => Some(ActionId::Coin1),
        "start1" | "start" | "11" => Some(ActionId::Start1),
        "coin2" | "12" => Some(ActionId::Coin2),
        "start2" | "13" => Some(ActionId::Start2),
        "service" | "14" => Some(ActionId::Service),
        "test" | "dip" | "testdip" | "15" => Some(ActionId::TestDip),
        "tilt" | "16" => Some(ActionId::Tilt),
        "macro1" | "macro" | "17" => Some(ActionId::Macro1),
        _ => None,
    }
}

fn resolve_rom_selection(eng: &RetroModEngine, arg: &str) -> Option<usize> {
    let s = arg.trim();
    if s.is_empty() {
        return eng.selected_rom_index();
    }
    let vis = eng.visible_rom_indices();
    if let Ok(idx) = s.parse::<usize>() {
        if let Some(&rom_idx) = vis.get(idx) {
            return Some(rom_idx);
        }
        return if idx < eng.roms.len() { Some(idx) } else { None };
    }
    let q = s.to_ascii_lowercase();
    eng.roms
        .iter()
        .position(|r| r.title.to_ascii_lowercase().contains(&q) || r.id.eq_ignore_ascii_case(&q))
}

fn execute_command(
    eng: &mut RetroModEngine,
    raw: &str,
    now_ms: u64,
    audio_ok: bool,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "search") {
        let q = args.trim().trim_matches('"').trim_matches('\'');
        eng.search = String::from(q);
        eng.selected_visible = 0;
        eng.list_scroll = 0;
        eng.selected_history_row = 0;
        eng.history_scroll = 0;
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "search", "Search", q);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "filter") {
        let Some(flt) = parse_filter(args) else {
            return SemanticOutcome::Unsupported;
        };
        eng.filter = flt;
        eng.screen = ScreenMode::Library;
        eng.selected_visible = 0;
        eng.list_scroll = 0;
        eng.selected_history_row = 0;
        eng.history_scroll = 0;
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "filter", "Sidebar", args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "view") {
        let a = args.trim().to_ascii_lowercase();
        match a.as_str() {
            "" | "toggle" => {
                eng.view_mode = if eng.view_mode == ViewMode::List {
                    ViewMode::Grid
                } else {
                    ViewMode::List
                };
            }
            "list" => eng.view_mode = ViewMode::List,
            "grid" => eng.view_mode = ViewMode::Grid,
            _ => return SemanticOutcome::Unsupported,
        }
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "view",
            "ViewMode",
            if eng.view_mode == ViewMode::List { "list" } else { "grid" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "audit") {
        eng.run_audit();
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "audit", "ROMs", &eng.last_audit_summary);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "select") {
        let s = args.trim();
        if s.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if eng.is_history_view() {
            let Ok(idx) = s.parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            let len = if eng.filter == SidebarFilter::Stats {
                eng.history.stats.len()
            } else {
                eng.visible_history_indices().len()
            };
            if idx >= len {
                return SemanticOutcome::Unsupported;
            }
            eng.selected_history_row = idx;
            eng.ensure_scroll_bounds();
        } else {
            let vis = eng.visible_rom_indices();
            if let Ok(idx) = s.parse::<usize>() {
                if idx >= vis.len() {
                    return SemanticOutcome::Unsupported;
                }
                eng.selected_visible = idx;
            } else {
                let q = s.to_ascii_lowercase();
                let Some(pos) = vis
                    .iter()
                    .position(|&ri| eng.roms[ri].title.to_ascii_lowercase().contains(&q))
                else {
                    return SemanticOutcome::Unsupported;
                };
                eng.selected_visible = pos;
            }
            eng.ensure_scroll_bounds();
        }
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "select", "List", s);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "scroll") {
        if !eng.scroll_active_list(args) {
            return SemanticOutcome::Unsupported;
        }
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "scroll", "List", args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "play") || verb_eq(verb, "resume") {
        let resume = verb_eq(verb, "resume");
        let Some(idx) = resolve_rom_selection(eng, args) else {
            return SemanticOutcome::Unsupported;
        };
        let title = eng.roms[idx].title.clone();
        let _ = eng.launch_rom(idx, now_ms, resume, audio_ok);
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            if resume { "resume" } else { "play" },
            &title,
            "ok",
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stop") {
        eng.stop_active_session(now_ms, RunStatus::Ok);
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "stop", "Emulator", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pause") {
        let Some(ref mut sess) = eng.active else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_bool_toggle(args, sess.paused) else {
            return SemanticOutcome::Unsupported;
        };
        sess.paused = next;
        eng.status_msg = String::from(if next { "Emulation paused" } else { "Emulation resumed" });
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "pause",
            "Emulator",
            if next { "paused" } else { "running" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "overlay") {
        let Some(ref mut sess) = eng.active else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_bool_toggle(args, sess.quick_overlay) else {
            return SemanticOutcome::Unsupported;
        };
        sess.quick_overlay = next;
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "overlay",
            "QuickMenu",
            if next { "open" } else { "closed" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reset") {
        let Some(ref mut sess) = eng.active else {
            return SemanticOutcome::Unsupported;
        };
        sess.core.reset();
        eng.status_msg = String::from("Core reset (F3)");
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "reset", "Core", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "step") {
        if eng.active.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let frames = if args.trim().is_empty() {
            1usize
        } else {
            let Ok(n) = args.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            n.clamp(1, 120)
        };
        let was_paused = eng.active.as_ref().map(|s| s.paused).unwrap_or(false);
        if let Some(ref mut s) = eng.active {
            s.paused = false;
            s.quick_overlay = false;
        }
        for i in 0..frames {
            let _ = eng.tick_emulation(now_ms + (i as u64) * 16);
        }
        if let Some(ref mut s) = eng.active {
            s.paused = was_paused;
        }
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "step",
            "Emulator",
            &format!("{frames} frames"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "ff") {
        let Some(ref mut sess) = eng.active else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_bool_toggle(args, sess.fast_forward) else {
            return SemanticOutcome::Unsupported;
        };
        sess.fast_forward = next;
        eng.status_msg = format!("Fast-Forward: {}", if next { "ON (2x)" } else { "OFF" });
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "ff",
            "Emulator",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "rewind") {
        if eng.active.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let a = args.trim();
        if let Ok(frames) = a.parse::<usize>() {
            let n = frames.clamp(1, 45);
            if let Some(ref mut s) = eng.active {
                s.rewind_active = true;
                s.paused = false;
            }
            for i in 0..n {
                let _ = eng.tick_emulation(now_ms + (i as u64) * 16);
            }
            if let Some(ref mut s) = eng.active {
                s.rewind_active = false;
            }
            eng.sem_log.log_cmd(
                now_ms,
                LogActor::Agent,
                0,
                "rewind",
                "Emulator",
                &format!("{n} steps"),
            );
            return SemanticOutcome::Ok;
        }
        let cur = eng.active.as_ref().map(|s| s.rewind_active).unwrap_or(false);
        let Some(next) = parse_bool_toggle(a, cur) else {
            return SemanticOutcome::Unsupported;
        };
        if let Some(ref mut s) = eng.active {
            s.rewind_active = next;
        }
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "rewind",
            "Emulator",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "slot") {
        let Some(v) = parse_adjust_delta(args, eng.active_slot as i32, 1, 0, (MAX_SAVE_SLOTS - 1) as i32)
        else {
            return SemanticOutcome::Unsupported;
        };
        eng.active_slot = v as usize;
        eng.status_msg = format!("Active Save Slot: {}", eng.active_slot);
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "slot",
            "Save Slot",
            &format!("{}", eng.active_slot),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "state.save") {
        let slot = if args.trim().is_empty() {
            eng.active_slot
        } else {
            let Ok(s) = args.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if s >= MAX_SAVE_SLOTS {
                return SemanticOutcome::Unsupported;
            }
            s
        };
        let _ = eng.save_state_slot(slot);
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "state.save",
            "Save Slot",
            &format!("slot={slot}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "state.load") {
        let slot = if args.trim().is_empty() {
            eng.active_slot
        } else {
            let Ok(s) = args.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if s >= MAX_SAVE_SLOTS {
                return SemanticOutcome::Unsupported;
            }
            s
        };
        let _ = eng.load_state_slot(slot);
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "state.load",
            "Save Slot",
            &format!("slot={slot}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "state.undo") {
        let _ = eng.undo_last_state();
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "state.undo", "Save Slot", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "video.filter") {
        let a = args.trim().to_ascii_lowercase();
        eng.video_filter = match a.as_str() {
            "" | "next" => eng.video_filter.next(),
            "nearest" | "sharp" => VideoFilter::Nearest,
            "crt" | "scanline" => VideoFilter::CrtScanline,
            "lcd" | "grid" => VideoFilter::LcdGrid,
            _ => return SemanticOutcome::Unsupported,
        };
        eng.status_msg = format!("Filter: {}", eng.video_filter.label());
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "video.filter",
            "Video",
            eng.video_filter.label(),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "favorite") {
        let _ = eng.toggle_favorite_selected();
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "favorite", "ROM", &eng.status_msg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "coin") {
        let slot = match args.trim() {
            "" | "1" => 0,
            "2" => 1,
            _ => return SemanticOutcome::Unsupported,
        };
        eng.insert_coin_action(slot);
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "coin",
            "Arcade",
            &format!("slot={} credits={}", slot + 1, eng.input.credits),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "input.press") {
        let Some(act) = parse_action_id(args) else {
            return SemanticOutcome::Unsupported;
        };
        if act == ActionId::Coin1 {
            eng.insert_coin_action(0);
        } else if act == ActionId::Coin2 {
            eng.insert_coin_action(1);
        } else if let Some(ref mut sess) = eng.active {
            let inp = CoreInput {
                actions: act.bit(),
                dip: eng.input.dip_for(sess.rom_crc),
            };
            let _ = sess.core.step_frame(inp, &mut sess.fb_rgbx, &mut sess.audio_pcm);
            sess.frame_count = sess.frame_count.saturating_add(1);
            eng.status_msg = format!("Input pulsed: {}", act.label());
        } else {
            eng.status_msg = format!("Input queued: {} (no active game)", act.label());
        }
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "input.press", "Input", act.label());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "keymap.open") {
        let cur = eng.screen == ScreenMode::KeymapModal;
        let Some(open) = parse_bool_toggle(args, cur) else {
            return SemanticOutcome::Unsupported;
        };
        eng.screen = if open {
            ScreenMode::KeymapModal
        } else {
            ScreenMode::Library
        };
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "keymap.open",
            "Keymap",
            if open { "open" } else { "closed" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "keymap.preset") {
        let Some(p) = parse_preset(args) else {
            return SemanticOutcome::Unsupported;
        };
        eng.apply_preset(p);
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "keymap.preset", "Keymap", p.id());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "keymap.scope") {
        let a = args.trim().to_ascii_lowercase();
        match a.as_str() {
            "" | "toggle" => eng.per_game_keymap = !eng.per_game_keymap,
            "global" => eng.per_game_keymap = false,
            "per_game" | "pergame" | "game" => eng.per_game_keymap = true,
            _ => return SemanticOutcome::Unsupported,
        }
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "keymap.scope",
            "Keymap",
            if eng.per_game_keymap { "per_game" } else { "global" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "keymap.turbo") {
        let Some(act) = parse_action_id(args) else {
            return SemanticOutcome::Unsupported;
        };
        eng.cycle_action_turbo(act);
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "keymap.turbo", act.label(), &eng.status_msg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "dip.open") {
        let cur = eng.screen == ScreenMode::DipModal;
        let Some(open) = parse_bool_toggle(args, cur) else {
            return SemanticOutcome::Unsupported;
        };
        eng.screen = if open {
            ScreenMode::DipModal
        } else {
            ScreenMode::Library
        };
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "dip.open",
            "DIP",
            if open { "open" } else { "closed" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "dip.set") {
        let crc = eng.selected_crc();
        let d = eng.input.dip_for_mut(crc);
        let mut applied = false;
        if let Some(v) = parse_kv_arg(args, "difficulty") {
            let Ok(n) = v.parse::<u8>() else {
                return SemanticOutcome::Unsupported;
            };
            d.difficulty = n.min(3);
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "lives") {
            let Ok(n) = v.parse::<u8>() else {
                return SemanticOutcome::Unsupported;
            };
            d.lives = n.clamp(1, 5);
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "coins") {
            let Ok(n) = v.parse::<u8>() else {
                return SemanticOutcome::Unsupported;
            };
            d.coins_per_credit = n.clamp(1, 4);
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "free_play") {
            let Some(b) = parse_bool_toggle(v, d.free_play) else {
                return SemanticOutcome::Unsupported;
            };
            d.free_play = b;
            applied = true;
        }
        if let Some(v) = parse_kv_arg(args, "demo_sound") {
            let Some(b) = parse_bool_toggle(v, d.demo_sound) else {
                return SemanticOutcome::Unsupported;
            };
            d.demo_sound = b;
            applied = true;
        }
        if !applied {
            return SemanticOutcome::Unsupported;
        }
        let summary = format!(
            "DIP: {} lives={} coins={} free={} demo={}",
            d.difficulty_label(),
            d.lives,
            d.coins_per_credit,
            d.free_play,
            d.demo_sound
        );
        eng.status_msg = summary.clone();
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "dip.set", "DIP", &summary);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "share") {
        let _ = eng.build_legal_share_pack();
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "share", ".rmpack", &eng.last_export_summary);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        eng.status_msg = format!(
            "Commands ({}): search, filter, audit, play, resume, stop, pause, step, slot, state.save/load/undo, coin, keymap.*, dip.*, share, schema, status",
            COMMANDS.len()
        );
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "help", "retromod", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(eng);
        let tree = build_semantic_tree(eng);
        eng.status_msg = format!(
            "Schema v3: {} cmds, {} nodes, {} bytes",
            COMMANDS.len(),
            tree.len(),
            json.len()
        );
        eng.sem_log.log_cmd(
            now_ms,
            LogActor::Agent,
            0,
            "schema",
            "retromod",
            &format!("{}B", json.len()),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        eng.status_msg = format!(
            "RetroMod [{}] | {} ROMs | {} runs ({} fails) | Slot {} | Credits {} | {}",
            screen_slug(eng.screen),
            eng.roms.len(),
            eng.history.records.len(),
            eng.history.failure_count(),
            eng.active_slot,
            eng.input.credits,
            eng.video_filter.label()
        );
        eng.sem_log.log_cmd(now_ms, LogActor::Agent, 0, "status", "retromod", "ok");
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    eng: &mut RetroModEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ms: u64,
    audio_ok: bool,
) -> SemanticOutcome {
    match (node_id, action) {
        // Root Command/Action Controller (`NID_APP_CTL = 1`): Command + SetValue fallback
        (NID_APP_CTL, SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd)) => {
            execute_command(eng, cmd, now_ms, audio_ok)
        }
        (NID_APP_CTL, SemanticAction::Focus) => SemanticOutcome::Ok,

        // Toolbar controls
        (NODE_SEARCH, SemanticAction::SetValue(v)) => {
            eng.search = String::from(v);
            eng.selected_visible = 0;
            eng.list_scroll = 0;
            eng.selected_history_row = 0;
            eng.history_scroll = 0;
            SemanticOutcome::Ok
        }
        (NODE_SEARCH, SemanticAction::Focus | SemanticAction::Invoke) => {
            eng.search_focused = true;
            SemanticOutcome::Ok
        }
        (NODE_BTN_AUDIT, SemanticAction::Invoke) => {
            eng.run_audit();
            SemanticOutcome::Ok
        }
        (NODE_BTN_KEYMAP, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.screen = if eng.screen == ScreenMode::KeymapModal {
                ScreenMode::Library
            } else {
                ScreenMode::KeymapModal
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_DIP, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.screen = if eng.screen == ScreenMode::DipModal {
                ScreenMode::Library
            } else {
                ScreenMode::DipModal
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_SHARE, SemanticAction::Invoke) => {
            let _ = eng.build_legal_share_pack();
            SemanticOutcome::Ok
        }
        (NODE_BTN_VIEW_TOGGLE, SemanticAction::Invoke | SemanticAction::Toggle) => {
            eng.view_mode = if eng.view_mode == ViewMode::List {
                ViewMode::Grid
            } else {
                ViewMode::List
            };
            SemanticOutcome::Ok
        }
        (NODE_BTN_COIN, SemanticAction::Invoke) => {
            eng.insert_coin_action(0);
            SemanticOutcome::Ok
        }
        (NODE_BTN_MODE, SemanticAction::Invoke | SemanticAction::Toggle) => {
            if eng.active.is_some() {
                eng.screen = if eng.screen == ScreenMode::Playing {
                    ScreenMode::Library
                } else {
                    ScreenMode::Playing
                };
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }

        // Sidebar tabs
        (NODE_SIDE_ALL..=NODE_SIDE_STATS, SemanticAction::Invoke | SemanticAction::Select) => {
            eng.filter = match node_id {
                NODE_SIDE_ALL => SidebarFilter::AllAvailable,
                NODE_SIDE_FAV => SidebarFilter::Favorites,
                NODE_SIDE_BUILTIN => SidebarFilter::BuiltIn,
                NODE_SIDE_ISSUES => SidebarFilter::AuditIssues,
                NODE_SIDE_CHIP8 => SidebarFilter::System(SystemKind::Chip8),
                NODE_SIDE_GB => SidebarFilter::System(SystemKind::GameBoy),
                NODE_SIDE_NES => SidebarFilter::System(SystemKind::Nes),
                NODE_SIDE_SMS => SidebarFilter::System(SystemKind::SmsGg),
                NODE_SIDE_GBA => SidebarFilter::System(SystemKind::Gba),
                NODE_SIDE_SNES => SidebarFilter::System(SystemKind::Snes),
                NODE_SIDE_HISTORY => SidebarFilter::HistoryAll,
                NODE_SIDE_FAILURES => SidebarFilter::HistoryFailures,
                _ => SidebarFilter::Stats,
            };
            eng.screen = ScreenMode::Library;
            eng.selected_visible = 0;
            eng.list_scroll = 0;
            eng.selected_history_row = 0;
            eng.history_scroll = 0;
            SemanticOutcome::Ok
        }

        // Library Inspector & Emulation controls
        (NODE_BTN_PLAY, SemanticAction::Invoke) => {
            if let Some(idx) = eng.selected_rom_index() {
                let _ = eng.launch_rom(idx, now_ms, false, audio_ok);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        (NODE_BTN_RESUME, SemanticAction::Invoke) => {
            if let Some(idx) = eng.selected_rom_index() {
                let _ = eng.launch_rom(idx, now_ms, true, audio_ok);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        (NODE_BTN_FAV, SemanticAction::Invoke | SemanticAction::Toggle) => {
            let _ = eng.toggle_favorite_selected();
            SemanticOutcome::Ok
        }
        (NODE_BTN_STOP, SemanticAction::Invoke) => {
            eng.stop_active_session(now_ms, RunStatus::Ok);
            SemanticOutcome::Ok
        }
        (NODE_BTN_PAUSE, SemanticAction::Invoke | SemanticAction::Toggle) => {
            if let Some(ref mut s) = eng.active {
                s.paused = !s.paused;
                eng.status_msg = String::from(if s.paused {
                    "Emulation paused"
                } else {
                    "Emulation resumed"
                });
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (NODE_BTN_RESET, SemanticAction::Invoke) => {
            if let Some(ref mut s) = eng.active {
                s.core.reset();
                eng.status_msg = String::from("Core reset (F3)");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (NODE_BTN_SAVE_SLOT, SemanticAction::Invoke) => {
            let slot = eng.active_slot;
            let _ = eng.save_state_slot(slot);
            SemanticOutcome::Ok
        }
        (NODE_BTN_LOAD_SLOT, SemanticAction::Invoke) => {
            let slot = eng.active_slot;
            let _ = eng.load_state_slot(slot);
            SemanticOutcome::Ok
        }
        (NODE_BTN_UNDO, SemanticAction::Invoke) => {
            let _ = eng.undo_last_state();
            SemanticOutcome::Ok
        }
        (NODE_BTN_FILTER, SemanticAction::Invoke) => {
            eng.video_filter = eng.video_filter.next();
            eng.status_msg = format!("Filter: {}", eng.video_filter.label());
            SemanticOutcome::Ok
        }
        (NODE_SLIDER_SLOT, SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg)) => {
            let Some(v) =
                parse_adjust_delta(arg, eng.active_slot as i32, 1, 0, (MAX_SAVE_SLOTS - 1) as i32)
            else {
                return SemanticOutcome::Unsupported;
            };
            eng.active_slot = v as usize;
            eng.status_msg = format!("Active Save Slot: {}", eng.active_slot);
            SemanticOutcome::Ok
        }
        (NODE_CHK_FF, SemanticAction::Toggle | SemanticAction::Invoke) => {
            if let Some(ref mut s) = eng.active {
                s.fast_forward = !s.fast_forward;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (NODE_CHK_REWIND, SemanticAction::Toggle | SemanticAction::Invoke) => {
            if let Some(ref mut s) = eng.active {
                s.rewind_active = !s.rewind_active;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }

        // Emulator Viewport Canvas (`Role::Canvas`, CAP_COMMAND | CAP_SCROLL)
        (NODE_VIEWPORT_CANVAS, SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd)) => {
            execute_command(eng, cmd, now_ms, audio_ok)
        }
        (NODE_VIEWPORT_CANVAS, SemanticAction::Scroll(arg)) => {
            if eng.active.is_none() {
                return SemanticOutcome::Unsupported;
            }
            let s = arg.trim();
            if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("rewind") {
                execute_command(eng, "rewind 1", now_ms, audio_ok)
            } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("step") {
                execute_command(eng, "step 1", now_ms, audio_ok)
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (NODE_VIEWPORT_CANVAS, SemanticAction::Focus) => SemanticOutcome::Ok,

        // Library / History ScrollArea & visible list rows
        (NODE_LIST_SCROLL, SemanticAction::Scroll(arg)) => {
            if eng.scroll_active_list(arg) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (NODE_LIST_SCROLL, SemanticAction::Focus) => {
            eng.search_focused = false;
            SemanticOutcome::Ok
        }
        (id, act) if (NODE_LIST_BASE..NODE_LIST_BASE + 16).contains(&id) => {
            let slot = (id - NODE_LIST_BASE) as usize;
            match act {
                SemanticAction::Scroll(arg) => {
                    if eng.scroll_active_list(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    if eng.is_history_view() {
                        let abs_row = eng.history_scroll + slot;
                        let len = if eng.filter == SidebarFilter::Stats {
                            eng.history.stats.len()
                        } else {
                            eng.visible_history_indices().len()
                        };
                        if abs_row >= len {
                            return SemanticOutcome::NotFound;
                        }
                        eng.selected_history_row = abs_row;
                        SemanticOutcome::Ok
                    } else {
                        let vis = eng.visible_rom_indices();
                        let abs_row = eng.list_scroll + slot;
                        if abs_row >= vis.len() {
                            return SemanticOutcome::NotFound;
                        }
                        eng.selected_visible = abs_row;
                        if matches!(act, SemanticAction::Invoke) {
                            if let Some(idx) = eng.selected_rom_index() {
                                let _ = eng.launch_rom(idx, now_ms, false, audio_ok);
                            }
                        }
                        SemanticOutcome::Ok
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Keymap modal controls
        (NODE_KEYMAP_SCOPE, SemanticAction::Toggle | SemanticAction::Invoke) => {
            eng.per_game_keymap = !eng.per_game_keymap;
            SemanticOutcome::Ok
        }
        (NODE_KEYMAP_CLOSE, SemanticAction::Invoke) => {
            eng.screen = ScreenMode::Library;
            SemanticOutcome::Ok
        }
        (id, SemanticAction::Invoke | SemanticAction::Select)
            if (NODE_KEYMAP_PRESET_BASE..NODE_KEYMAP_PRESET_BASE + 5).contains(&id) =>
        {
            let idx = (id - NODE_KEYMAP_PRESET_BASE) as usize;
            if let Some(&preset) = InputPreset::ALL.get(idx) {
                eng.apply_preset(preset);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        (NODE_KEYMAP_LIST, SemanticAction::Scroll(arg)) => {
            let s = arg.trim();
            if s.eq_ignore_ascii_case("up") {
                eng.selected_action_row = eng.selected_action_row.saturating_sub(1);
                SemanticOutcome::Ok
            } else if s.eq_ignore_ascii_case("down") {
                eng.selected_action_row = (eng.selected_action_row + 1).min(ActionId::ALL.len() - 1);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        (id, act) if (NODE_KEYMAP_ACT_BASE..NODE_KEYMAP_ACT_BASE + 18).contains(&id) => {
            let idx = (id - NODE_KEYMAP_ACT_BASE) as usize;
            let Some(&aid) = ActionId::ALL.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            match act {
                SemanticAction::Select | SemanticAction::Focus => {
                    eng.selected_action_row = idx;
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    eng.selected_action_row = idx;
                    eng.cycle_action_turbo(aid);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // DIP modal controls
        (NODE_DIP_DIFF, SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg)) => {
            let crc = eng.selected_crc();
            let d = eng.input.dip_for_mut(crc);
            let Some(v) = parse_adjust_delta(arg, d.difficulty as i32, 1, 0, 3) else {
                return SemanticOutcome::Unsupported;
            };
            d.difficulty = v as u8;
            SemanticOutcome::Ok
        }
        (NODE_DIP_LIVES, SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg)) => {
            let crc = eng.selected_crc();
            let d = eng.input.dip_for_mut(crc);
            let Some(v) = parse_adjust_delta(arg, d.lives as i32, 1, 1, 5) else {
                return SemanticOutcome::Unsupported;
            };
            d.lives = v as u8;
            SemanticOutcome::Ok
        }
        (NODE_DIP_COINS, SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg)) => {
            let crc = eng.selected_crc();
            let d = eng.input.dip_for_mut(crc);
            let Some(v) = parse_adjust_delta(arg, d.coins_per_credit as i32, 1, 1, 4) else {
                return SemanticOutcome::Unsupported;
            };
            d.coins_per_credit = v as u8;
            SemanticOutcome::Ok
        }
        (NODE_DIP_FREEPLAY, SemanticAction::Toggle | SemanticAction::Invoke) => {
            let crc = eng.selected_crc();
            let d = eng.input.dip_for_mut(crc);
            d.free_play = !d.free_play;
            SemanticOutcome::Ok
        }
        (NODE_DIP_DEMOSOUND, SemanticAction::Toggle | SemanticAction::Invoke) => {
            let crc = eng.selected_crc();
            let d = eng.input.dip_for_mut(crc);
            d.demo_sound = !d.demo_sound;
            SemanticOutcome::Ok
        }
        (NODE_DIP_CLOSE, SemanticAction::Invoke) => {
            eng.screen = ScreenMode::Library;
            SemanticOutcome::Ok
        }

        // Focus on remaining interactive controls
        (
            NODE_BTN_AUDIT
            | NODE_BTN_KEYMAP
            | NODE_BTN_DIP
            | NODE_BTN_SHARE
            | NODE_BTN_VIEW_TOGGLE
            | NODE_BTN_COIN
            | NODE_BTN_MODE
            | NODE_SIDE_ALL..=NODE_SIDE_STATS
            | NODE_BTN_PLAY..=NODE_CHK_REWIND
            | NODE_KEYMAP_PRESET_BASE..=NODE_KEYMAP_CLOSE
            | NODE_DIP_DIFF..=NODE_DIP_CLOSE,
            SemanticAction::Focus,
        ) => SemanticOutcome::Ok,

        // Read-only status label or unsupported action on known node
        (
            NID_APP_CTL
            | NODE_SEARCH..=NODE_BTN_MODE
            | NODE_SIDE_ALL..=NODE_SIDE_STATS
            | NODE_BTN_PLAY..=NODE_CHK_REWIND
            | NODE_LIST_SCROLL
            | NODE_STATUS
            | NODE_KEYMAP_PRESET_BASE..=NODE_KEYMAP_CLOSE
            | NODE_DIP_DIFF..=NODE_DIP_CLOSE,
            _,
        ) => SemanticOutcome::Unsupported,

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SCHEMA_JSON_MAX,
    };

    #[test]
    fn semantic_tree_valid_v3_across_all_screens() {
        let mut eng = RetroModEngine::new();

        // 1. Default Library screen
        let t_lib = build_semantic_tree(&eng);
        t_lib.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_lib.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(t_lib.find(NODE_LIST_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(t_lib.find(NODE_LIST_BASE).unwrap().parent_id, NODE_LIST_SCROLL);
        assert_eq!(t_lib.find(NODE_SLIDER_SLOT).unwrap().role, Role::Slider);

        // 2. Playing screen (with Role::Canvas + Save Slot Slider)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_PLAY, SemanticAction::Invoke, 200, true),
            SemanticOutcome::Ok
        );
        let t_play = build_semantic_tree(&eng);
        t_play.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_play.find(NODE_VIEWPORT_CANVAS).unwrap().role, Role::Canvas);

        // 3. Keymap modal
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_KEYMAP, SemanticAction::Invoke, 300, true),
            SemanticOutcome::Ok
        );
        let t_km = build_semantic_tree(&eng);
        t_km.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_km.find(NODE_KEYMAP_ACT_BASE).unwrap().parent_id, NODE_KEYMAP_LIST);

        // 4. DIP modal
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_DIP, SemanticAction::Invoke, 400, true),
            SemanticOutcome::Ok
        );
        let t_dip = build_semantic_tree(&eng);
        t_dip.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_dip.find(NODE_DIP_LIVES).unwrap().role, Role::Slider);

        // 5. Stop & inspect History + Stats
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_BTN_STOP, SemanticAction::Invoke, 5200, true),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SIDE_HISTORY, SemanticAction::Select, 5300, true),
            SemanticOutcome::Ok
        );
        let t_hist = build_semantic_tree(&eng);
        t_hist.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_hist.find(NODE_LIST_BASE).is_some());

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SIDE_STATS, SemanticAction::Select, 5400, true),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&eng).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_actions_cover_all_8_variants_and_commands() {
        let mut eng = RetroModEngine::new();

        // Scroll on ROM library list (13 built-in ROMs > 12 visible rows -> max_s = 1)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_LIST_SCROLL, SemanticAction::Scroll("down"), 100, true),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.list_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_LIST_SCROLL, SemanticAction::Scroll("top"), 110, true),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.list_scroll, 0);

        // Adjust on Save Slot slider
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SLIDER_SLOT, SemanticAction::Adjust("+3"), 120, true),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_slot, 4);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SLIDER_SLOT, SemanticAction::Adjust("dec"), 130, true),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.active_slot, 3);

        // SetValue fallback on NID_APP_CTL + Command coverage
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::SetValue("coin 1"),
                140,
                true
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.input.credits, 1);

        for cmd in [
            "search chip",
            "search",
            "filter chip8",
            "filter all",
            "view grid",
            "view list",
            "audit",
            "select 1",
            "scroll down",
            "scroll top",
            "favorite",
            "slot =2",
            "video.filter crt",
            "video.filter nearest",
            "keymap.open on",
            "keymap.preset shmup",
            "keymap.scope per_game",
            "keymap.turbo btna",
            "keymap.open off",
            "dip.open on",
            "dip.set difficulty=2 lives=4 coins=2 free_play=on demo_sound=off",
            "dip.open off",
            "share",
            "play 0",
            "step 12",
            "state.save 2",
            "step 8",
            "state.load 2",
            "state.undo",
            "pause on",
            "pause off",
            "overlay on",
            "overlay off",
            "ff on",
            "ff off",
            "rewind 2",
            "input.press start1",
            "reset",
            "stop",
            "resume 0",
            "stop",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut eng,
                    NID_APP_CTL,
                    SemanticAction::Command(cmd),
                    2000,
                    true
                ),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // DIP slider Adjust & Toggle controls
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DIP_LIVES, SemanticAction::Adjust("=5"), 2100, true),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.input.dip_for(eng.selected_crc()).lives, 5);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DIP_FREEPLAY, SemanticAction::Toggle, 2110, true),
            SemanticOutcome::Ok
        );

        // Bad commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_verb",
            "filter nonexistent",
            "view isometric",
            "slot bogus",
            "state.save 99",
            "video.filter vhs",
            "coin 9",
            "keymap.preset unknown",
            "dip.set nope=1",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut eng,
                    NID_APP_CTL,
                    SemanticAction::Command(bad),
                    2200,
                    true
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut eng = RetroModEngine::new();
        assert!(
            eng.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "RetroModEngine::new must log app.start"
        );

        let pre_tree = build_semantic_tree(&eng);
        let mut log_for_dispatch =
            core::mem::replace(&mut eng.sem_log, SemanticLogger::new("retromod"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("coin 1")),
            &mut log_for_dispatch,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act, 1000, true),
        );
        let inner = core::mem::replace(&mut eng.sem_log, log_for_dispatch);
        merge_semantic_log(&mut eng.sem_log, &inner);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.input.credits, 1);
        assert!(eng
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let eng = RetroModEngine::new();
        let json = schema_json(&eng);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"retromod\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_engine)"
        );
    }
}
