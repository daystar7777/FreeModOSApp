//! RetroSFX — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//! Exposes 68-70 interactive controls (71-73 total nodes, strictly `<= 96`)
//! with unique non-zero IDs, strictly in-bounds rects, and live state mutation.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::bank::RetroSfxDoc;
use crate::layout::{self, BANK_VISIBLE_ROWS, SCOPE_CARD_RECT, SPECTRUM_CARD_RECT, STATUS_RECT};
use crate::model::{FocusField, GeneratorKind, ParamId, Waveform, MAX_PATCHES};
use crate::synth::format_db_tenths;

// Stable unique non-zero semantic node IDs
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

pub const NID_PATCH_NEW: u32 = 30;
pub const NID_PATCH_DUP: u32 = 31;
pub const NID_PATCH_DEL: u32 = 32;
pub const NID_PATCH_NAME: u32 = 33;
pub const NID_PATCH_ROW_BASE: u32 = 34; // 34..=41 (up to 8 visible bank slots)

pub const NID_WAVE_BASE: u32 = 44; // 44..=48 (5 synth waveforms)

pub const NID_PARAM_DEC_BASE: u32 = 50; // 50..=61 (12 decrement steppers)
pub const NID_PARAM_VAL_BASE: u32 = 64; // 64..=75 (12 interactive value sliders/setters)
pub const NID_PARAM_INC_BASE: u32 = 78; // 78..=89 (12 increment steppers)

pub const NID_SCOPE_PANEL: u32 = 92;
pub const NID_SPECTRUM_PANEL: u32 = 93;
pub const NID_STATUS: u32 = 94;

pub fn visible_bank_count(doc: &RetroSfxDoc) -> usize {
    doc.patches
        .len()
        .saturating_sub(doc.bank_scroll)
        .min(BANK_VISIBLE_ROWS)
}

/// Build the bounded (`<= 96` nodes, ~68 interactive controls) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &RetroSfxDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
        tree.button(NID_GEN_BASE + i as u32, layout::generator_btn_rect(i), &lbl, true, false);
    }

    // 3. SFX Bank Manager (New, Duplicate, Delete, Name + up to 8 visible patch rows)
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
        tree.list_item(
            NID_PATCH_ROW_BASE + row as u32,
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
        &doc.active_patch().name,
        doc.focus == FocusField::PatchName,
    );

    // 4. 5 Synth Waveforms
    let active_params = doc.active_patch().params;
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

    // 5. 12 Synth Parameters (`-` stepper, interactive value slider/setter, `+` stepper)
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
        tree.textbox(
            NID_PARAM_VAL_BASE + idx,
            layout::param_slider_rect(param),
            param.label(),
            &val_str,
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

    // 6. Informational Panels & Status Bar (3 readouts)
    let db = format_db_tenths(doc.analysis.peak_db_tenths);
    let scope_val = format!(
        "{} | {} ms | Peak {} | {} samples | ZC {}",
        doc.active_patch().name,
        doc.analysis.duration_ms,
        db,
        doc.analysis.sample_count,
        doc.analysis.zero_crossings
    );
    tree.panel(NID_SCOPE_PANEL, SCOPE_CARD_RECT, "Oscilloscope & ADSR Envelope", &scope_val);

    let b = doc.analysis.bands;
    let spec_val = format!(
        "120:{} 250:{} 500:{} 900:{} 1k5:{} 2k6:{} 4k2:{} 7k2:{}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]
    );
    tree.panel(NID_SPECTRUM_PANEL, SPECTRUM_CARD_RECT, "8-Band Spectral Energy", &spec_val);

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

/// Route an incoming `OP_SEMANTIC_ACT` command to `RetroSfxDoc` and `FsBackend`.
/// Returns `SemanticOutcome::Ok` whenever the action mutates or focuses visible state.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut RetroSfxDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_AUDITION => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.audition();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_active_wav(fs) {
                    doc.status = format!("WAV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_ALL_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_all_wavs(fs) {
                    doc.status = format!("Batch WAV export failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_BANK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_bank_json(fs) {
                    doc.status = format!("Save bank failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_BANK => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_bank_json(fs) {
                    doc.status = format!("Load bank failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                let _ = doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                let _ = doc.redo();
                SemanticOutcome::Ok
            }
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
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GEN_BASE..NID_GEN_BASE + 8).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let kind = GeneratorKind::from_index((id - NID_GEN_BASE) as usize);
                doc.apply_generator(kind);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_NEW => match action {
            SemanticAction::Invoke => {
                let _ = doc.new_patch();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_DUP => match action {
            SemanticAction::Invoke => {
                let _ = doc.duplicate_patch();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATCH_DEL => match action {
            SemanticAction::Invoke => {
                let _ = doc.delete_patch();
                SemanticOutcome::Ok
            }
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
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_WAVE_BASE..NID_WAVE_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                let wf = Waveform::from_index((id - NID_WAVE_BASE) as usize);
                let _ = doc.set_waveform(wf);
                SemanticOutcome::Ok
            }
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
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PARAM_VAL_BASE..NID_PARAM_VAL_BASE + 12).contains(&id) => {
            let Some(p) = ParamId::from_index((id - NID_PARAM_VAL_BASE) as usize) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::SetValue(arg) => {
                    if let Some(v) = parse_leading_i32(arg) {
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_SPECTRUM_PANEL | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
