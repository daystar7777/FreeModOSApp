//! ParticleStudio — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router (handles all 8 `SemanticAction` variants + `NID_APP_CTL`).
//! Publishes 91 bounded nodes (`<= 120`, strictly pairwise non-overlapping interactive rects,
//! 9 `Role::Slider` emitter parameter controls, `Role::Canvas` VFX stage, and `Role::ScrollArea`
//! timeline scrubber parenting all 24 frame dots).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, ParticleDocument};
use crate::layout::{self, STAGE_RECT, STATUS_RECT};
use crate::model::{
    BlendMode, ColorThemeId, EmitterShape, FocusField, ParamId, ParticleShape, PresetId,
    FRAME_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_EXPORT_GIF: u32 = 12;
pub const NID_EXPORT_SHEET: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;

pub const NID_PRESET_BASE: u32 = 20; // 20..=25 (6 presets)
pub const NID_EMITTER_SHAPE_BASE: u32 = 30; // 30..=32 (3 shapes)
pub const NID_PARTICLE_SHAPE_BASE: u32 = 34; // 34..=37 (4 shapes)
pub const NID_BLEND_MODE_BASE: u32 = 38; // 38..=39 (2 blend modes)
pub const NID_COLOR_THEME_BASE: u32 = 40; // 40..=45 (6 color themes)

pub const NID_PARAM_DEC_BASE: u32 = 50; // 50..=58 (9 param '-')
pub const NID_PARAM_INC_BASE: u32 = 60; // 60..=68 (9 param '+')
pub const NID_PATH_INPUT: u32 = 70;

pub const NID_PREV_FRAME: u32 = 72;
pub const NID_PLAY_PAUSE: u32 = 73;
pub const NID_NEXT_FRAME: u32 = 74;
pub const NID_FPS_12: u32 = 75;
pub const NID_FPS_24: u32 = 76;
pub const NID_LOOP: u32 = 77;
pub const NID_RESEED: u32 = 78;
pub const NID_TIMELINE_SCROLL: u32 = 79; // ScrollArea parent for 24 frame dots

pub const NID_FRAME_BASE: u32 = 80; // 80..=103 (24 timeline frame dots)

pub const NID_STAGE: u32 = 120;
pub const NID_STATUS: u32 = 121;
pub const NID_PARAM_SLIDER_BASE: u32 = 130; // 130..=138 (9 emitter parameter sliders)

/// Complete declarative Semantic Control v3 command surface for ParticleStudio.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<0..5|fire|sparks|portal|snow|rain|heal>",
        summary: "Load curated VFX preset",
    },
    CommandSpec {
        verb: "emitter",
        args: "<point|ring|line>",
        summary: "Set emitter shape",
    },
    CommandSpec {
        verb: "shape",
        args: "<soft_glow|spark|star|pixel_square>",
        summary: "Set particle sprite shape",
    },
    CommandSpec {
        verb: "blend",
        args: "<additive|alpha>",
        summary: "Set compositing blend mode",
    },
    CommandSpec {
        verb: "theme",
        args: "<0..5|inferno|plasma|gold|emerald|frost|sakura>",
        summary: "Apply 3-stop color ramp",
    },
    CommandSpec {
        verb: "param",
        args: "<spawn|life|speed|spread|dir|gravity|drag|size_start|size_end> <+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust emitter slider value",
    },
    CommandSpec {
        verb: "origin",
        args: "x=<0..255> y=<0..255>",
        summary: "Move emitter stage origin",
    },
    CommandSpec {
        verb: "bg",
        args: "<checker|dark|toggle>",
        summary: "Toggle stage background",
    },
    CommandSpec {
        verb: "play",
        args: "",
        summary: "Start timeline playback",
    },
    CommandSpec {
        verb: "pause",
        args: "",
        summary: "Pause timeline playback",
    },
    CommandSpec {
        verb: "toggle_play",
        args: "",
        summary: "Toggle play/pause state",
    },
    CommandSpec {
        verb: "frame",
        args: "<1..24|prev|next|+N|-N|min|max>",
        summary: "Scrub active timeline frame",
    },
    CommandSpec {
        verb: "fps",
        args: "<12|24>",
        summary: "Set playback speed FPS",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle looping playback",
    },
    CommandSpec {
        verb: "reseed",
        args: "[SEED]",
        summary: "Reseed deterministic PRNG",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last emitter edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE_PATH>",
        summary: "Set .emitter.json file path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .emitter.json config",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .emitter.json config",
    },
    CommandSpec {
        verb: "export",
        args: "<gif|sheet|png>",
        summary: "Export GIF89a, 6x4 sheet, or PNG",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh emitter & stage status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ParticleStudio.
pub fn schema_json(doc: &ParticleDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("particlestudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Build the deterministic bounded OS-Native Semantic Tree v3 (91 nodes, 90 interactive controls).
pub fn build_semantic_tree(doc: &ParticleDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | F{}/{} {}fps {} | {}pt | {}",
        doc.preset.name(),
        doc.current_frame + 1,
        FRAME_COUNT,
        doc.fps,
        if doc.playing { "PLAY" } else { "PAUSE" },
        doc.cached_particle_count(),
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "ParticleStudio Control", &ctl_summary);

    // 0b. Center Particle Stage Canvas (emit early so Canvas always appears in compact <=8KiB schema)
    let stage_val = format!(
        "{} | F{}/{} {}fps | {} {} {} | Origin ({},{})",
        doc.preset.name(),
        doc.current_frame + 1,
        FRAME_COUNT,
        doc.fps,
        doc.config.emitter_shape.name(),
        doc.config.particle_shape.short_label(),
        doc.config.blend_mode.name(),
        doc.config.origin_x,
        doc.config.origin_y,
    );
    let mut stage_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        stage_st |= ST_FOCUSED;
    }
    tree.push(
        NID_STAGE,
        Role::Canvas,
        stage_st,
        STAGE_RECT,
        "Particle VFX Stage",
        &stage_val,
    );

    // 1. Top Toolbar (7 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Emitter (.emitter.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Emitter (.emitter.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a", true, false);
    tree.button(
        NID_EXPORT_SHEET,
        layout::export_sheet_rect(),
        "Export 6x4 PNG Spritesheet",
        true,
        false,
    );
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export Single Frame PNG", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    // 2. Left Panel — Presets, Shapes, Blend, Color Ramp Themes (21 interactive controls)
    for (i, preset) in PresetId::ALL.iter().copied().enumerate() {
        let lbl = format!("Preset: {}", preset.name());
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.preset == preset,
        );
    }

    for (i, shape) in EmitterShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Emitter Shape: {}", shape.name());
        tree.button(
            NID_EMITTER_SHAPE_BASE + i as u32,
            layout::emitter_shape_rect(i),
            &lbl,
            true,
            doc.config.emitter_shape == shape,
        );
    }

    for (i, shape) in ParticleShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Particle Shape: {}", shape.name());
        tree.button(
            NID_PARTICLE_SHAPE_BASE + i as u32,
            layout::particle_shape_rect(i),
            &lbl,
            true,
            doc.config.particle_shape == shape,
        );
    }

    for (i, mode) in BlendMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Blend Mode: {}", mode.name());
        tree.button(
            NID_BLEND_MODE_BASE + i as u32,
            layout::blend_mode_rect(i),
            &lbl,
            true,
            doc.config.blend_mode == mode,
        );
    }

    for (i, theme) in ColorThemeId::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Ramp: {}", theme.full_name());
        tree.button(
            NID_COLOR_THEME_BASE + i as u32,
            layout::color_theme_rect(i),
            &lbl,
            true,
            doc.config.color_theme == theme,
        );
    }

    // 3. Right Panel — 9 Emitter Parameters (-, Slider, +) + Config Path (28 interactive controls)
    for (i, param) in ParamId::ALL.iter().copied().enumerate() {
        let cur = doc.config.get_param(param);
        let (mn, mx, _) = param.bounds_step();
        let val_s = param.format_value(cur);
        let dec_lbl = format!("Decrease {} ({})", param.name(), val_s);
        let inc_lbl = format!("Increase {} ({})", param.name(), val_s);
        let can_dec = param == ParamId::DirDeg || cur > mn;
        let can_inc = param == ParamId::DirDeg || cur < mx;
        tree.button(NID_PARAM_DEC_BASE + i as u32, layout::param_dec_rect(i), &dec_lbl, can_dec, false);
        tree.slider(
            NID_PARAM_SLIDER_BASE + i as u32,
            layout::param_bar_rect(i),
            param.name(),
            &val_s,
            true,
            false,
        );
        tree.button(NID_PARAM_INC_BASE + i as u32, layout::param_inc_rect(i), &inc_lbl, can_inc, false);
    }
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Emitter Config Path",
        &doc.config_path,
        doc.focus == FocusField::ConfigPath,
    );

    // 4. Bottom Timeline Transport (7) + ScrollArea parent (1) + 24 Frame Dots (24)
    tree.button(NID_PREV_FRAME, layout::prev_frame_rect(), "Previous Frame", true, false);
    let play_lbl = if doc.playing {
        "Pause Playback (Space)"
    } else {
        "Play Playback (Space)"
    };
    tree.button(NID_PLAY_PAUSE, layout::play_pause_rect(), play_lbl, true, doc.playing);
    tree.button(NID_NEXT_FRAME, layout::next_frame_rect(), "Next Frame", true, false);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);
    tree.button(NID_FPS_24, layout::fps24_rect(), "24 FPS", true, doc.fps == 24);
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    tree.button(NID_RESEED, layout::reseed_rect(), "Reseed PRNG", true, false);

    let timeline_val = format!(
        "Frame {}/{} | {}fps | {}",
        doc.current_frame + 1,
        FRAME_COUNT,
        doc.fps,
        if doc.playing { "Playing" } else { "Paused" }
    );
    tree.push(
        NID_TIMELINE_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        layout::timeline_scroll_rect(),
        "Timeline Scrubber",
        &timeline_val,
    );

    for f in 0..FRAME_COUNT {
        let lbl = format!("Frame {}", f + 1);
        let val = if f == doc.current_frame { "active" } else { "" };
        tree.list_item_in(
            NID_FRAME_BASE + f as u32,
            NID_TIMELINE_SCROLL,
            layout::frame_dot_rect(f),
            &lbl,
            val,
            doc.current_frame == f,
        );
    }

    // 5. Status Label (1 non-interactive)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn adjust_param_value(doc: &mut ParticleDocument, param: ParamId, arg: &str) -> bool {
    let cur = doc.config.get_param(param);
    let (mn, mx, step) = param.bounds_step();
    if let Some(next) = parse_adjust_delta(arg, cur, step, mn, mx) {
        doc.set_param_with_undo(param, next, true);
        true
    } else {
        false
    }
}

fn scrub_timeline_arg(doc: &mut ParticleDocument, arg: &str) -> bool {
    let s = arg.trim();
    if s.eq_ignore_ascii_case("prev") || s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("left") {
        doc.prev_frame();
        return true;
    }
    if s.eq_ignore_ascii_case("next") || s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("right") {
        doc.next_frame();
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") || s.eq_ignore_ascii_case("start") {
        doc.select_frame(0);
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.select_frame(FRAME_COUNT - 1);
        return true;
    }
    let cur1 = (doc.current_frame + 1) as i32;
    if let Some(f1) = parse_adjust_delta(s, cur1, 1, 1, FRAME_COUNT as i32) {
        doc.select_frame((f1 - 1) as usize);
        return true;
    }
    false
}

fn exec_app_command(
    doc: &mut ParticleDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    let outcome = if verb_eq(verb, "preset") {
        let a = args.trim();
        let pid = PresetId::from_str_id(a)
            .or_else(|| a.parse::<usize>().ok().and_then(PresetId::from_index));
        if let Some(id) = pid {
            doc.select_preset(id);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "emitter") {
        if let Some(sh) = EmitterShape::from_str_id(args) {
            doc.set_emitter_shape(sh);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "shape") {
        if let Some(sh) = ParticleShape::from_str_id(args) {
            doc.set_particle_shape(sh);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "blend") {
        if let Some(bm) = BlendMode::from_str_id(args) {
            doc.set_blend_mode(bm);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "theme") {
        if let Some(th) = ColorThemeId::from_str_id(args) {
            doc.set_color_theme(th);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "param") {
        let (pname, val_s) = parse_command_line(args);
        match ParamId::from_str_id(pname) {
            Some(p) if adjust_param_value(doc, p, val_s) => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "origin") {
        let x_kv = parse_kv_arg(args, "x").and_then(|s| s.parse::<i32>().ok());
        let y_kv = parse_kv_arg(args, "y").and_then(|s| s.parse::<i32>().ok());
        let coords = match (x_kv, y_kv) {
            (Some(x), Some(y)) => Some((x, y)),
            _ => {
                let mut it = args.split_whitespace();
                match (
                    it.next().and_then(|s| s.parse::<i32>().ok()),
                    it.next().and_then(|s| s.parse::<i32>().ok()),
                ) {
                    (Some(x), Some(y)) => Some((x, y)),
                    _ => None,
                }
            }
        };
        if let Some((x, y)) = coords {
            doc.set_origin(x, y, true);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "bg") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_checker_bg();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("checker") {
            doc.set_checker_bg(true);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("dark") {
            doc.set_checker_bg(false);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "play") {
        doc.set_playing(true);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "pause") {
        doc.set_playing(false);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "toggle_play") {
        doc.toggle_play();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "frame") {
        if scrub_timeline_arg(doc, args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "fps") {
        match args.trim().parse::<u8>() {
            Ok(12) => {
                doc.set_fps(12);
                SemanticOutcome::Ok
            }
            Ok(24) => {
                doc.set_fps(24);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "loop") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            doc.toggle_loop();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("on") {
            if !doc.loop_playback {
                doc.toggle_loop();
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("off") {
            if doc.loop_playback {
                doc.toggle_loop();
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "reseed") {
        let a = args.trim();
        if a.is_empty() {
            doc.reseed();
            SemanticOutcome::Ok
        } else if let Ok(s) = a.parse::<u32>() {
            doc.set_seed(s);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "undo") {
        doc.undo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "redo") {
        doc.redo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            SemanticOutcome::Unsupported
        } else {
            doc.config_path = String::from(p);
            doc.status = format!("Config path set: {}", doc.config_path);
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "save") {
        if let Err(e) = doc.save_config_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "load") {
        if let Err(e) = doc.load_config_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("gif") {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("sheet") || a.eq_ignore_ascii_case("spritesheet") {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Sheet export failed: {e}");
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("png") || a.eq_ignore_ascii_case("frame") {
            if let Err(e) = doc.export_frame_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): preset, emitter, shape, blend, theme, param, origin, bg, play, pause, frame, fps, loop, reseed, save, load, export, schema, status",
            COMMANDS.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: particlestudio v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | F{}/{} {}fps {} | {} {} {} | Origin ({},{}) | {}pt",
            doc.preset.name(),
            doc.current_frame + 1,
            FRAME_COUNT,
            doc.fps,
            if doc.playing { "PLAY" } else { "PAUSE" },
            doc.config.emitter_shape.name(),
            doc.config.particle_shape.short_label(),
            doc.config.blend_mode.name(),
            doc.config.origin_x,
            doc.config.origin_y,
            doc.cached_particle_count()
        );
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    };

    if outcome == SemanticOutcome::Ok {
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, verb, "ParticleStudio Control", args);
    } else {
        doc.sem_log
            .log_error(ts, NID_APP_CTL, "cmd.reject", verb, args);
    }
    outcome
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ParticleDocument` and `FsBackend`.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut ParticleDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                exec_app_command(doc, fs, raw)
            }
            SemanticAction::Invoke => exec_app_command(doc, fs, "status"),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_config_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_config_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GIF if is_click => {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Sheet export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_frame_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PresetId::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            if let Some(pid) = PresetId::from_index((id - NID_PRESET_BASE) as usize) {
                doc.select_preset(pid);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_EMITTER_SHAPE_BASE
            ..NID_EMITTER_SHAPE_BASE + EmitterShape::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let shape = EmitterShape::ALL[(id - NID_EMITTER_SHAPE_BASE) as usize];
            doc.set_emitter_shape(shape);
            SemanticOutcome::Ok
        }
        id if (NID_PARTICLE_SHAPE_BASE
            ..NID_PARTICLE_SHAPE_BASE + ParticleShape::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let shape = ParticleShape::ALL[(id - NID_PARTICLE_SHAPE_BASE) as usize];
            doc.set_particle_shape(shape);
            SemanticOutcome::Ok
        }
        id if (NID_BLEND_MODE_BASE..NID_BLEND_MODE_BASE + BlendMode::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            let mode = BlendMode::ALL[(id - NID_BLEND_MODE_BASE) as usize];
            doc.set_blend_mode(mode);
            SemanticOutcome::Ok
        }
        id if (NID_COLOR_THEME_BASE..NID_COLOR_THEME_BASE + ColorThemeId::ALL.len() as u32)
            .contains(&id)
            && is_click =>
        {
            if let Some(theme) = ColorThemeId::from_index((id - NID_COLOR_THEME_BASE) as usize) {
                doc.set_color_theme(theme);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + ParamId::ALL.len() as u32)
            .contains(&id) =>
        {
            let param = ParamId::ALL[(id - NID_PARAM_DEC_BASE) as usize];
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.nudge_param(param, -1);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) | SemanticAction::Adjust(s) => {
                    if adjust_param_value(doc, param, s) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_SLIDER_BASE..NID_PARAM_SLIDER_BASE + ParamId::ALL.len() as u32)
            .contains(&id) =>
        {
            let param = ParamId::ALL[(id - NID_PARAM_SLIDER_BASE) as usize];
            match action {
                SemanticAction::Adjust(s) | SemanticAction::SetValue(s) => {
                    if adjust_param_value(doc, param, s) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + ParamId::ALL.len() as u32)
            .contains(&id) =>
        {
            let param = ParamId::ALL[(id - NID_PARAM_INC_BASE) as usize];
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.nudge_param(param, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(s) | SemanticAction::Adjust(s) => {
                    if adjust_param_value(doc, param, s) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.config_path = String::from(v.trim());
                doc.status = format!("Config path set: {}", doc.config_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ConfigPath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_FRAME if is_click => {
            doc.prev_frame();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        NID_NEXT_FRAME if is_click => {
            doc.next_frame();
            SemanticOutcome::Ok
        }
        NID_FPS_12 if is_click => {
            doc.set_fps(12);
            SemanticOutcome::Ok
        }
        NID_FPS_24 if is_click => {
            doc.set_fps(24);
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_RESEED if is_click => {
            doc.reseed();
            SemanticOutcome::Ok
        }
        NID_TIMELINE_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if scrub_timeline_arg(doc, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FRAME_BASE..NID_FRAME_BASE + FRAME_COUNT as u32).contains(&id) => {
            let f = (id - NID_FRAME_BASE) as usize;
            if is_click {
                doc.select_frame(f);
                SemanticOutcome::Ok
            } else if matches!(action, SemanticAction::Focus) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_STAGE => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                match doc.exec_stage_command(cmd) {
                    Ok(()) => SemanticOutcome::Ok,
                    Err(e) => {
                        doc.status = format!("Stage cmd error: {e}");
                        SemanticOutcome::Unsupported
                    }
                }
            }
            SemanticAction::Scroll(arg) => {
                if scrub_timeline_arg(doc, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                doc.set_origin(128, 128, true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
