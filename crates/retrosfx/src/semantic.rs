//! RetroSFX — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router (`no_std + alloc`, zero float).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::bank::{now_ms, RetroSfxDoc};
use crate::layout::{
    self, UiTarget, APP_CTL_RECT, BANK_LIST_RECT, BANK_VISIBLE_ROWS, SCOPE_CARD_RECT,
    SPECTRUM_CARD_RECT, STATUS_RECT,
};
use crate::model::{FocusField, GeneratorKind, ParamId, Waveform, MAX_PATCHES};
use crate::synth::format_db_tenths;

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved)
pub const NID_AUDITION: u32 = 10;
pub const NID_EXPORT_WAV: u32 = 11;
pub const NID_EXPORT_ALL_WAV: u32 = 12;
pub const NID_SAVE_BANK: u32 = 13;
pub const NID_LOAD_BANK: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_BANK_PATH: u32 = 17;
pub const NID_RESET_BANK: u32 = 18;

pub const NID_GEN_BASE: u32 = 20; // 20..=27 (8 procedural generators)

pub const NID_BANK_LIST: u32 = 29; // ScrollArea parent for patch rows
pub const NID_PATCH_NEW: u32 = 30;
pub const NID_PATCH_DUP: u32 = 31;
pub const NID_PATCH_DEL: u32 = 32;
pub const NID_PATCH_NAME: u32 = 33;
pub const NID_PATCH_ROW_BASE: u32 = 34; // 34..=41 (up to 8 visible bank slots)

pub const NID_WAVE_BASE: u32 = 44; // 44..=48 (5 synth waveforms)

pub const NID_PARAM_DEC_BASE: u32 = 50; // 50..=61 (12 decrement steppers)
pub const NID_PARAM_VAL_BASE: u32 = 64; // 64..=75 (12 Role::Slider parameter controls)
pub const NID_PARAM_INC_BASE: u32 = 78; // 78..=89 (12 increment steppers)

pub const NID_SCOPE_PANEL: u32 = 92; // Role::Canvas oscilloscope
pub const NID_SPECTRUM_PANEL: u32 = 93;
pub const NID_STATUS: u32 = 94;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "audition",
        args: "",
        summary: "Synthesize and play active SFX patch",
    },
    CommandSpec {
        verb: "generate",
        args: "<coin|laser|explosion|powerup|hit|jump|blip|mutate>",
        summary: "Run procedural Bfxr generator",
    },
    CommandSpec {
        verb: "wave",
        args: "<square|sawtooth|triangle|sine|noise>",
        summary: "Select oscillator waveform",
    },
    CommandSpec {
        verb: "param",
        args: "<name> <+N|-N|=N|N|inc|dec|min|max>",
        summary: "Adjust any of 12 synth parameters",
    },
    CommandSpec {
        verb: "envelope",
        args: "[attack=<ms>] [sustain=<ms>] [punch=<pct>] [decay=<ms>]",
        summary: "Set ADSR envelope parameters",
    },
    CommandSpec {
        verb: "pitch",
        args: "[freq=<Hz>] [slide=<N>] [vibrato=<pct>] [arp=<st>]",
        summary: "Set pitch & modulation parameters",
    },
    CommandSpec {
        verb: "tone",
        args: "[duty=<pct>] [lp=<pct>] [bits=<4|8|16>] [gain=<pct>]",
        summary: "Set tone, filter & mix parameters",
    },
    CommandSpec {
        verb: "patch.select",
        args: "<idx|name>",
        summary: "Select patch in SFX bank",
    },
    CommandSpec {
        verb: "patch.new",
        args: "[NAME]",
        summary: "Create new SFX patch in bank",
    },
    CommandSpec {
        verb: "patch.dup",
        args: "",
        summary: "Duplicate active SFX patch",
    },
    CommandSpec {
        verb: "patch.del",
        args: "",
        summary: "Delete active SFX patch",
    },
    CommandSpec {
        verb: "patch.rename",
        args: "<NAME>",
        summary: "Rename active SFX patch",
    },
    CommandSpec {
        verb: "bank.scroll",
        args: "<up|down|top|bottom|+N|-N|=N>",
        summary: "Scroll SFX patch bank list",
    },
    CommandSpec {
        verb: "bank.path",
        args: "<PATH>",
        summary: "Set .sfx.json bank file path",
    },
    CommandSpec {
        verb: "bank.save",
        args: "[PATH]",
        summary: "Save patch bank to .sfx.json",
    },
    CommandSpec {
        verb: "bank.load",
        args: "[PATH]",
        summary: "Load patch bank from .sfx.json",
    },
    CommandSpec {
        verb: "bank.reset",
        args: "",
        summary: "Reset default 6-patch SFX bank",
    },
    CommandSpec {
        verb: "export.wav",
        args: "",
        summary: "Export active patch as 16-bit WAV",
    },
    CommandSpec {
        verb: "export.all",
        args: "",
        summary: "Batch export all bank WAVs",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last synth or bank edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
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
        summary: "Refresh synth & analysis status",
    },
];

pub fn visible_bank_count(doc: &RetroSfxDoc) -> usize {
    doc.patches
        .len()
        .saturating_sub(doc.bank_scroll)
        .min(BANK_VISIBLE_ROWS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for RetroSFX.
pub fn schema_json(doc: &RetroSfxDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("retrosfx", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Map a `UiTarget` to `(node_id, label)` for human interaction logging.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
pub fn target_node_info(target: UiTarget) -> (u32, &'static str) {
    match target {
        UiTarget::Audition => (NID_AUDITION, "Audition"),
        UiTarget::ExportWav => (NID_EXPORT_WAV, "Export WAV"),
        UiTarget::ExportAllWav => (NID_EXPORT_ALL_WAV, "Batch WAV"),
        UiTarget::SaveBank => (NID_SAVE_BANK, "Save Bank"),
        UiTarget::LoadBank => (NID_LOAD_BANK, "Load Bank"),
        UiTarget::Undo => (NID_UNDO, "Undo"),
        UiTarget::Redo => (NID_REDO, "Redo"),
        UiTarget::BankPathInput => (NID_BANK_PATH, "Bank Path"),
        UiTarget::ResetBank => (NID_RESET_BANK, "Reset Bank"),
        UiTarget::Generator(i) => (NID_GEN_BASE + i as u32, GeneratorKind::from_index(i).label()),
        UiTarget::PatchNew => (NID_PATCH_NEW, "New Patch"),
        UiTarget::PatchDup => (NID_PATCH_DUP, "Duplicate Patch"),
        UiTarget::PatchDel => (NID_PATCH_DEL, "Delete Patch"),
        UiTarget::PatchRow(r) => (NID_PATCH_ROW_BASE + r as u32, "Patch Row"),
        UiTarget::PatchNameInput => (NID_PATCH_NAME, "Patch Name"),
        UiTarget::WaveformBtn(i) => (NID_WAVE_BASE + i as u32, Waveform::from_index(i).label()),
        UiTarget::ParamDec(p) => (NID_PARAM_DEC_BASE + p.index() as u32, p.label()),
        UiTarget::ParamSlider(p) => (NID_PARAM_VAL_BASE + p.index() as u32, p.label()),
        UiTarget::ParamInc(p) => (NID_PARAM_INC_BASE + p.index() as u32, p.label()),
        UiTarget::ScopeCanvas => (NID_SCOPE_PANEL, "Oscilloscope"),
    }
}

/// Build the bounded (`<= 96` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &RetroSfxDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let active = doc.active_patch();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let ctl_summary = format!(
        "{}/{} {} | {} {}Hz {}ms | {}",
        doc.selected + 1,
        doc.patches.len(),
        active.name,
        active.params.waveform.tag(),
        active.params.base_freq_hz,
        doc.analysis.duration_ms,
        format_db_tenths(doc.analysis.peak_db_tenths)
    );
    tree.app_control(APP_CTL_RECT, "RetroSFX Control", &ctl_summary);

    // 1. Top Toolbar (9 interactive controls)
    tree.button(
        NID_AUDITION,
        layout::audition_btn_rect(),
        "Audition / Render Sound (Space)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_WAV,
        layout::export_wav_btn_rect(),
        "Export Active Patch WAV",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_ALL_WAV,
        layout::export_all_btn_rect(),
        "Batch Export All Bank WAVs",
        true,
        false,
    );
    tree.button(
        NID_SAVE_BANK,
        layout::save_bank_btn_rect(),
        "Save Patch Bank (.sfx.json)",
        true,
        false,
    );
    tree.button(
        NID_LOAD_BANK,
        layout::load_bank_btn_rect(),
        "Load Patch Bank (.sfx.json)",
        true,
        false,
    );
    tree.button(
        NID_UNDO,
        layout::undo_btn_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_btn_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );
    tree.textbox(
        NID_BANK_PATH,
        layout::bank_path_rect(),
        "Patch Bank File Path (.sfx.json)",
        &doc.bank_path,
        doc.focus == FocusField::BankPath,
    );
    tree.button(
        NID_RESET_BANK,
        layout::reset_bank_btn_rect(),
        "Reset Default 6-Patch Bank",
        true,
        false,
    );

    // 2. 8 Procedural SFX Generators
    for (i, kind) in GeneratorKind::ALL.iter().copied().enumerate() {
        let lbl = format!("Generate: {}", kind.label());
        tree.button(
            NID_GEN_BASE + i as u32,
            layout::generator_btn_rect(i),
            &lbl,
            true,
            false,
        );
    }

    // 3. SFX Bank Manager (New, Duplicate, Delete, ScrollArea + parented patch rows, Name)
    tree.button(
        NID_PATCH_NEW,
        layout::patch_new_rect(),
        "New SFX Patch",
        doc.patches.len() < MAX_PATCHES,
        false,
    );
    tree.button(
        NID_PATCH_DUP,
        layout::patch_dup_rect(),
        "Duplicate Active Patch",
        doc.patches.len() < MAX_PATCHES,
        false,
    );
    tree.button(
        NID_PATCH_DEL,
        layout::patch_del_rect(),
        "Delete Active Patch",
        doc.patches.len() > 1,
        false,
    );

    let vis = visible_bank_count(doc);
    let bank_val = format!(
        "{} patches (showing {}-{})",
        doc.patches.len(),
        doc.bank_scroll + 1,
        doc.bank_scroll + vis
    );
    tree.scrollarea(NID_BANK_LIST, BANK_LIST_RECT, "SFX Patch Bank", &bank_val);

    for row in 0..vis {
        let idx = doc.bank_scroll + row;
        let patch = &doc.patches[idx];
        let lbl = format!("Patch {}: {}", idx + 1, patch.name);
        let val = format!(
            "{} {}Hz {}ms",
            patch.params.waveform.tag(),
            patch.params.base_freq_hz,
            patch.params.total_duration_ms()
        );
        tree.list_item_in(
            NID_PATCH_ROW_BASE + row as u32,
            NID_BANK_LIST,
            layout::patch_row_rect(row),
            &lbl,
            &val,
            idx == doc.selected,
        );
    }

    tree.textbox(
        NID_PATCH_NAME,
        layout::patch_name_rect(),
        "Active Patch Name",
        &active.name,
        doc.focus == FocusField::PatchName,
    );

    // 4. 5 Synth Waveforms
    let active_params = active.params;
    for (i, wf) in Waveform::ALL.iter().copied().enumerate() {
        let lbl = format!("Waveform: {}", wf.label());
        tree.button(
            NID_WAVE_BASE + i as u32,
            layout::wave_btn_rect(i),
            &lbl,
            true,
            active_params.waveform == wf,
        );
    }

    // 5. 12 Synth Parameters (`-` stepper, Role::Slider with CAP_ADJUST|CAP_SET_VALUE, `+` stepper)
    for param in ParamId::ALL {
        let idx = param.index() as u32;
        let cur = param.get(&active_params);
        let dec_lbl = format!("Decrease {}", param.label());
        let inc_lbl = format!("Increase {}", param.label());
        let val_str = param.format_value(&active_params);

        tree.button(
            NID_PARAM_DEC_BASE + idx,
            layout::param_dec_rect(param),
            &dec_lbl,
            cur > param.min(),
            false,
        );
        tree.slider(
            NID_PARAM_VAL_BASE + idx,
            layout::param_slider_rect(param),
            param.label(),
            &val_str,
            true,
            false,
        );
        tree.button(
            NID_PARAM_INC_BASE + idx,
            layout::param_inc_rect(param),
            &inc_lbl,
            cur < param.max(),
            false,
        );
    }

    // 6. Interactive Oscilloscope Canvas, Spectral Readout & Status Bar
    let db = format_db_tenths(doc.analysis.peak_db_tenths);
    let scope_val = format!(
        "{} | {} ms | Peak {} | {} samples | ZC {}",
        active.name,
        doc.analysis.duration_ms,
        db,
        doc.analysis.sample_count,
        doc.analysis.zero_crossings
    );
    tree.canvas(
        NID_SCOPE_PANEL,
        SCOPE_CARD_RECT,
        "Oscilloscope & ADSR Envelope",
        &scope_val,
        false,
    );

    let b = doc.analysis.bands;
    let spec_val = format!(
        "120:{} 250:{} 500:{} 900:{} 1k5:{} 2k6:{} 4k2:{} 7k2:{}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]
    );
    tree.panel(
        NID_SPECTRUM_PANEL,
        SPECTRUM_CARD_RECT,
        "8-Band Spectral Energy",
        &spec_val,
    );

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Parse an integer from a semantic `SetValue` argument (tolerating units like `"880 Hz"` or `"+12 st"`).
fn parse_leading_i32(s: &str) -> Option<i32> {
    let trimmed = s.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut i = 0usize;
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    let start = i;
    let mut acc: i64 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        acc = acc.saturating_mul(10).saturating_add((bytes[i] - b'0') as i64);
        i += 1;
    }
    if i == start {
        return None;
    }
    let val = if neg { -acc } else { acc };
    Some(val.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
}

fn adjust_param_value(param: ParamId, cur: i32, arg: &str, allow_unit_suffix: bool) -> Option<i32> {
    let s = arg.trim();
    if s.is_empty() {
        return None;
    }
    if param == ParamId::BitcrushBits {
        if s.eq_ignore_ascii_case("inc") || s == "+1" {
            return Some(param.step_value(cur, 1));
        }
        if s.eq_ignore_ascii_case("dec") || s == "-1" {
            return Some(param.step_value(cur, -1));
        }
        if s.eq_ignore_ascii_case("min") {
            return Some(4);
        }
        if s.eq_ignore_ascii_case("max") {
            return Some(16);
        }
    }
    if let Some(v) = parse_adjust_delta(s, cur, param.step(), param.min(), param.max()) {
        return Some(param.clamp(v));
    }
    if allow_unit_suffix {
        if let Some(v) = parse_leading_i32(s) {
            return Some(param.clamp(v));
        }
    }
    None
}

fn parse_generator(arg: &str) -> Option<GeneratorKind> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "coin" | "pickup" | "pickup_coin" | "0" => Some(GeneratorKind::PickupCoin),
        "laser" | "shoot" | "laser_shoot" | "1" => Some(GeneratorKind::LaserShoot),
        "explosion" | "expl" | "boom" | "2" => Some(GeneratorKind::Explosion),
        "powerup" | "pwrup" | "power" | "3" => Some(GeneratorKind::PowerUp),
        "hit" | "hurt" | "hit_hurt" | "4" => Some(GeneratorKind::HitHurt),
        "jump" | "5" => Some(GeneratorKind::Jump),
        "blip" | "select" | "blip_select" | "6" => Some(GeneratorKind::BlipSelect),
        "mutate" | "mut" | "random" | "7" => Some(GeneratorKind::Mutate),
        _ => None,
    }
}

fn parse_param_id(name: &str) -> Option<ParamId> {
    match name.trim().to_ascii_lowercase().as_str() {
        "attack" | "attack_ms" | "atk" => Some(ParamId::AttackMs),
        "sustain" | "sustain_ms" | "sus" => Some(ParamId::SustainMs),
        "punch" | "punch_pct" => Some(ParamId::PunchPct),
        "decay" | "decay_ms" | "dec" => Some(ParamId::DecayMs),
        "freq" | "base_freq" | "base_freq_hz" | "hz" => Some(ParamId::BaseFreqHz),
        "slide" | "freq_slide" => Some(ParamId::FreqSlide),
        "vibrato" | "vibrato_depth" | "vib" => Some(ParamId::VibratoDepth),
        "arp" | "arp_step" | "arpeggio" => Some(ParamId::ArpStep),
        "duty" | "duty_pct" => Some(ParamId::DutyPct),
        "lp" | "lp_cutoff" | "lp_cutoff_pct" | "cutoff" => Some(ParamId::LpCutoffPct),
        "bits" | "bitcrush" | "bitcrush_bits" => Some(ParamId::BitcrushBits),
        "gain" | "gain_pct" | "vol" | "volume" => Some(ParamId::GainPct),
        _ => None,
    }
}

fn unquote_arg(raw: &str) -> &str {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"'))
            || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn execute_command<F: FsBackend>(
    doc: &mut RetroSfxDoc,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "audition") || verb_eq(verb, "play") {
        doc.audition();
        let name = doc.patches[doc.selected].name.clone();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "audition", &name, "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "generate") {
        let Some(kind) = parse_generator(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.apply_generator(kind);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "generate", kind.label(), &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "wave") {
        let Some(wf) = Waveform::from_json_name(&args.trim().to_ascii_lowercase()) else {
            return SemanticOutcome::Unsupported;
        };
        let _ = doc.set_waveform(wf);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "wave", wf.label(), wf.json_name());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "param") {
        let (pname, pval) = parse_command_line(args);
        let Some(param) = parse_param_id(pname) else {
            return SemanticOutcome::Unsupported;
        };
        let cur = param.get(&doc.active_patch().params);
        let Some(next) = adjust_param_value(param, cur, pval, true) else {
            return SemanticOutcome::Unsupported;
        };
        let _ = doc.set_param(param, next, true);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "param",
            param.label(),
            &param.format_value(&doc.active_patch().params),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "envelope") {
        let mut any = false;
        let specs = [
            ("attack", ParamId::AttackMs),
            ("sustain", ParamId::SustainMs),
            ("punch", ParamId::PunchPct),
            ("decay", ParamId::DecayMs),
        ];
        for &(k, param) in &specs {
            if let Some(v) = parse_kv_arg(args, k) {
                let cur = param.get(&doc.active_patch().params);
                let Some(next) = adjust_param_value(param, cur, v, true) else {
                    return SemanticOutcome::Unsupported;
                };
                if !any {
                    doc.push_undo();
                    any = true;
                }
                let _ = doc.set_param(param, next, false);
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "envelope", "ADSR", args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pitch") {
        let mut any = false;
        let specs = [
            ("freq", ParamId::BaseFreqHz),
            ("slide", ParamId::FreqSlide),
            ("vibrato", ParamId::VibratoDepth),
            ("arp", ParamId::ArpStep),
        ];
        for &(k, param) in &specs {
            if let Some(v) = parse_kv_arg(args, k) {
                let cur = param.get(&doc.active_patch().params);
                let Some(next) = adjust_param_value(param, cur, v, true) else {
                    return SemanticOutcome::Unsupported;
                };
                if !any {
                    doc.push_undo();
                    any = true;
                }
                let _ = doc.set_param(param, next, false);
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pitch", "Pitch", args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "tone") {
        let mut any = false;
        let specs = [
            ("duty", ParamId::DutyPct),
            ("lp", ParamId::LpCutoffPct),
            ("bits", ParamId::BitcrushBits),
            ("gain", ParamId::GainPct),
        ];
        for &(k, param) in &specs {
            if let Some(v) = parse_kv_arg(args, k) {
                let cur = param.get(&doc.active_patch().params);
                let Some(next) = adjust_param_value(param, cur, v, true) else {
                    return SemanticOutcome::Unsupported;
                };
                if !any {
                    doc.push_undo();
                    any = true;
                }
                let _ = doc.set_param(param, next, false);
            }
        }
        if !any {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tone", "Tone", args.trim());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "patch.select") {
        let s = unquote_arg(args);
        if s.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let idx = if let Ok(n) = s.parse::<usize>() {
            if n < doc.patches.len() {
                Some(n)
            } else {
                None
            }
        } else {
            let q = s.to_ascii_lowercase();
            doc.patches
                .iter()
                .position(|p| p.name.to_ascii_lowercase().contains(&q))
        };
        let Some(i) = idx else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_patch(i);
        let name = doc.patches[doc.selected].name.clone();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "patch.select",
            &name,
            &format!("idx={i}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "patch.new") {
        let _ = doc.new_patch();
        let name = unquote_arg(args);
        if !name.is_empty() {
            doc.set_active_name(name);
        }
        let pname = doc.patches[doc.selected].name.clone();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "patch.new", &pname, "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "patch.dup") {
        let _ = doc.duplicate_patch();
        let pname = doc.patches[doc.selected].name.clone();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "patch.dup", &pname, "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "patch.del") {
        let _ = doc.delete_patch();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "patch.del", "SFX Bank", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "patch.rename") {
        let name = unquote_arg(args);
        if name.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_active_name(name);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "patch.rename", "Patch Name", name);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bank.scroll") {
        if !doc.scroll_bank(args) {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "bank.scroll",
            "SFX Bank",
            &format!("offset={}", doc.bank_scroll),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bank.path") {
        let p = unquote_arg(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let clean: String = p
            .chars()
            .filter(|&c| (c as u32) >= 0x20 && c != '\x7F')
            .take(80)
            .collect();
        doc.bank_path = clean.clone();
        doc.status = format!("Bank path -> {}", doc.bank_path);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "bank.path", "Bank Path", &clean);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bank.save") {
        let p = unquote_arg(args);
        if !p.is_empty() {
            doc.bank_path = p
                .chars()
                .filter(|&c| (c as u32) >= 0x20 && c != '\x7F')
                .take(80)
                .collect();
        }
        if let Err(e) = doc.save_bank_json(fs) {
            doc.status = format!("Save bank failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "bank.save", &doc.bank_path, &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bank.load") {
        let p = unquote_arg(args);
        if !p.is_empty() {
            doc.bank_path = p
                .chars()
                .filter(|&c| (c as u32) >= 0x20 && c != '\x7F')
                .take(80)
                .collect();
        }
        if let Err(e) = doc.load_bank_json(fs) {
            doc.status = format!("Load bank failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "bank.load", &doc.bank_path, &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bank.reset") {
        doc.reset_bank();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "bank.reset", "SFX Bank", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.wav") {
        if let Err(e) = doc.export_active_wav(fs) {
            doc.status = format!("WAV export failed: {e}");
        }
        let pname = doc.patches[doc.selected].name.clone();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.wav", &pname, &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.all") {
        if let Err(e) = doc.export_all_wavs(fs) {
            doc.status = format!("Batch WAV export failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export.all", "SFX Bank", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        let _ = doc.undo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "SFX Bank", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        let _ = doc.redo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "SFX Bank", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): audition, generate, wave, param, envelope, pitch, tone, patch.*, bank.*, export.wav/all, undo, redo, schema, status",
            COMMANDS.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "retrosfx", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        let tree = build_semantic_tree(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} nodes, {} bytes",
            COMMANDS.len(),
            tree.len(),
            json.len()
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "schema", "retrosfx", &format!("{}B", json.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let p = doc.active_patch();
        doc.status = format!(
            "Patch {}/{}: {} ({} {}Hz {}ms, Peak {})",
            doc.selected + 1,
            doc.patches.len(),
            p.name,
            p.params.waveform.short_label(),
            p.params.base_freq_hz,
            doc.analysis.duration_ms,
            format_db_tenths(doc.analysis.peak_db_tenths)
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "retrosfx", "ok");
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Route an incoming `OP_SEMANTIC_ACT` command to `RetroSfxDoc` and `FsBackend`
/// across ALL 8 `SemanticAction` variants.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut RetroSfxDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        // Root Command/Action Controller (`NID_APP_CTL = 1`): Command + SetValue fallback
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_AUDITION => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.audition();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_active_wav(fs) {
                    doc.status = format!("WAV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ALL_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_all_wavs(fs) {
                    doc.status = format!("Batch WAV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_BANK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_bank_json(fs) {
                    doc.status = format!("Save bank failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_BANK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_bank_json(fs) {
                    doc.status = format!("Load bank failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                let _ = doc.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                let _ = doc.redo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BANK_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::BankPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                let clean: String = v
                    .chars()
                    .filter(|&c| (c as u32) >= 0x20 && c != '\x7F')
                    .take(80)
                    .collect();
                if !clean.trim().is_empty() {
                    doc.bank_path = clean;
                    doc.status = format!("Bank path -> {}", doc.bank_path);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_BANK => match action {
            SemanticAction::Invoke => {
                doc.reset_bank();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GEN_BASE..NID_GEN_BASE + 8).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let kind = GeneratorKind::from_index((id - NID_GEN_BASE) as usize);
                doc.apply_generator(kind);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BANK_LIST => match action {
            SemanticAction::Scroll(arg) => {
                if doc.scroll_bank(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_NEW => match action {
            SemanticAction::Invoke => {
                let _ = doc.new_patch();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_DUP => match action {
            SemanticAction::Invoke => {
                let _ = doc.duplicate_patch();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_DEL => match action {
            SemanticAction::Invoke => {
                let _ = doc.delete_patch();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_NAME => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::PatchName;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.set_active_name(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PATCH_ROW_BASE..NID_PATCH_ROW_BASE + BANK_VISIBLE_ROWS as u32).contains(&id) => {
            let row = (id - NID_PATCH_ROW_BASE) as usize;
            let idx = doc.bank_scroll + row;
            if idx >= doc.patches.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_patch(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => {
                    if doc.scroll_bank(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_WAVE_BASE..NID_WAVE_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                let wf = Waveform::from_index((id - NID_WAVE_BASE) as usize);
                let _ = doc.set_waveform(wf);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + 12).contains(&id) => match action {
            SemanticAction::Invoke => {
                if let Some(p) = ParamId::from_index((id - NID_PARAM_DEC_BASE) as usize) {
                    let _ = doc.step_param(p, -1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + 12).contains(&id) => match action {
            SemanticAction::Invoke => {
                if let Some(p) = ParamId::from_index((id - NID_PARAM_INC_BASE) as usize) {
                    let _ = doc.step_param(p, 1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_VAL_BASE..NID_PARAM_VAL_BASE + 12).contains(&id) => {
            let Some(p) = ParamId::from_index((id - NID_PARAM_VAL_BASE) as usize) else {
                return SemanticOutcome::NotFound;
            };
            let cur = p.get(&doc.active_patch().params);
            match action {
                SemanticAction::Adjust(arg) => {
                    if let Some(v) = adjust_param_value(p, cur, arg, false) {
                        let _ = doc.set_param(p, v, true);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::SetValue(arg) => {
                    if let Some(v) = adjust_param_value(p, cur, arg, true) {
                        let _ = doc.set_param(p, v, true);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Invoke => {
                    let _ = doc.step_param(p, 1);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SCOPE_PANEL => match action {
            SemanticAction::Invoke => {
                doc.audition();
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if s.eq_ignore_ascii_case("up") {
                    let _ = doc.step_param(ParamId::BaseFreqHz, 1);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("down") {
                    let _ = doc.step_param(ParamId::BaseFreqHz, -1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SPECTRUM_PANEL | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
