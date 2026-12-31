//! OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and direct `OP_SEMANTIC_ACT` router for ImgBatch.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SELECT, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::codecs::ImageFormat;
use crate::engine::{
    format_bytes, layout, now_ms, savings_pct, AppState, FilterKind, FocusArea, Layout, Preset,
    ToneSlider, ViewMode, QUEUE_VISIBLE_ROWS, SCALES,
};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved; app controls 10..139)
// ============================================================================

/// Preview view tabs: 10=Split, 11=Side-by-Side, 12=After, 13=Before.
pub const NID_VIEW_TAB_BASE: u32 = 10;

/// Toolbar presets: 20=Web Opt, 21=Mono, 22=Sepia, 23=Thumb, 24=X-Ray.
pub const NID_PRESET_BASE: u32 = 20;
pub const NID_RESET: u32 = 25;
pub const NID_SCAN_HOME: u32 = 26;
pub const NID_TOGGLE_ALL: u32 = 27;
pub const NID_EXPORT_BATCH: u32 = 28;

/// Resize & transform controls: 30..=35 scale presets, 36 sampler, 37 rotate, 38 flip.
pub const NID_SCALE_BASE: u32 = 30;
pub const NID_SAMPLER: u32 = 36;
pub const NID_ROTATE: u32 = 37;
pub const NID_FLIP_H: u32 = 38;

/// Export format controls: 40=PNG, 41=BMP, 42=PPM, 43=PNG OxiOpt.
pub const NID_FORMAT_BASE: u32 = 40;
pub const NID_OXI_OPT: u32 = 43;

/// Filter pipeline checkboxes: 50..=55.
pub const NID_FILTER_BASE: u32 = 50;

/// Queue action buttons: 56..=59.
pub const NID_ADD_SAMPLE: u32 = 56;
pub const NID_REMOVE_ITEM: u32 = 57;
pub const NID_SCROLL_UP: u32 = 58;
pub const NID_SCROLL_DOWN: u32 = 59;

/// Textboxes, sliders & value inputs: 60..=75.
pub const NID_QUEUE_FILTER: u32 = 60;
pub const NID_FILTER_CLEAR: u32 = 61;
pub const NID_TONE_BASE: u32 = 62; // 3 sliders * 3 nodes (minus, slider, plus) -> 62..=70
pub const NID_SPLIT_POS: u32 = 71;
pub const NID_QUEUE_SCROLL: u32 = 75;

/// Visible batch queue list rows (80..=85) and checkboxes (90..=95), parented under `NID_QUEUE_SCROLL`.
pub const NID_QUEUE_ITEM_BASE: u32 = 80;
pub const NID_QUEUE_CHECK_BASE: u32 = 90;

/// Output / readout / canvas / diagnostic nodes (120..=128).
pub const NID_STATUS: u32 = 120;
pub const NID_PREVIEW_SUMMARY: u32 = 121;
pub const NID_QUEUE_SUMMARY: u32 = 122;
pub const NID_METRICS_DIMS: u32 = 123;
pub const NID_METRICS_SIZE: u32 = 124;
pub const NID_METRICS_SAVINGS: u32 = 125;
pub const NID_HISTOGRAM: u32 = 126;
pub const NID_PIPELINE_CONFIG: u32 = 127;
pub const NID_QUEUE_COUNT: u32 = 128;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<webopt|mono|sepia|thumb|xray>",
        summary: "Apply a built-in batch pipeline preset",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset pipeline to 100% pass-through",
    },
    CommandSpec {
        verb: "scale",
        args: "<25|50|75|100|150|200|up|down|+N|-N>",
        summary: "Set or step output resize percentage",
    },
    CommandSpec {
        verb: "sampler",
        args: "<bilinear|nearest|toggle>",
        summary: "Select resize resampling algorithm",
    },
    CommandSpec {
        verb: "rotate",
        args: "<0|90|180|270|cw|ccw>",
        summary: "Rotate output image in 90-deg steps",
    },
    CommandSpec {
        verb: "flip",
        args: "<on|off|toggle>",
        summary: "Toggle horizontal flip",
    },
    CommandSpec {
        verb: "filter",
        args: "<gray|sepia|invert|sharpen|blur|edges> [on|off|toggle]",
        summary: "Toggle or set image filter stage",
    },
    CommandSpec {
        verb: "tone",
        args: "<contrast|brightness|saturation> <+N|-N|=N|inc|dec|min|max|reset>",
        summary: "Adjust tone slider value",
    },
    CommandSpec {
        verb: "format",
        args: "<png|bmp|ppm>",
        summary: "Set batch export output format",
    },
    CommandSpec {
        verb: "oxi",
        args: "<on|off|toggle>",
        summary: "Toggle PNG OxiOpt optimizer",
    },
    CommandSpec {
        verb: "view",
        args: "<split|side|after|before>",
        summary: "Switch preview comparison mode",
    },
    CommandSpec {
        verb: "split",
        args: "<+N|-N|=N|min|max|reset>",
        summary: "Adjust split divider percentage",
    },
    CommandSpec {
        verb: "queue.select",
        args: "<idx|next|prev|first|last>",
        summary: "Select item in batch queue",
    },
    CommandSpec {
        verb: "queue.toggle",
        args: "<idx|all|selected>",
        summary: "Toggle include/skip on queue item(s)",
    },
    CommandSpec {
        verb: "queue.filter",
        args: "<query|clear>",
        summary: "Filter batch queue by name or format",
    },
    CommandSpec {
        verb: "queue.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll visible queue viewport",
    },
    CommandSpec {
        verb: "queue.add",
        args: "",
        summary: "Add procedural sample image to queue",
    },
    CommandSpec {
        verb: "queue.remove",
        args: "",
        summary: "Remove selected image from queue",
    },
    CommandSpec {
        verb: "scan",
        args: "",
        summary: "Scan /home folders for images",
    },
    CommandSpec {
        verb: "export",
        args: "",
        summary: "Export all checked queue images",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh pipeline and batch queue status",
    },
];

/// Host/target side effect requested by a semantic action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    PersistConfig,
    ScanHome,
    ExportBatch,
}

/// Merge entries emitted into a temporary logger back into the main app logger.
#[allow(dead_code)]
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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ImgBatch.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("imgbatch", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn view_tab_semantic_label(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Split => "Split View",
        ViewMode::SideBySide => "Side-by-Side View",
        ViewMode::After => "After View",
        ViewMode::Before => "Before View",
    }
}

fn filter_semantic_label(kind: FilterKind) -> &'static str {
    match kind {
        FilterKind::Grayscale => "Filter: Grayscale",
        FilterKind::Sepia => "Filter: Sepia",
        FilterKind::Invert => "Filter: Invert",
        FilterKind::Sharpen => "Filter: Sharpen",
        FilterKind::Blur => "Filter: Blur",
        FilterKind::Edges => "Filter: Edges",
    }
}

fn format_signed(v: i32) -> String {
    if v > 0 {
        format!("+{}", v)
    } else {
        format!("{}", v)
    }
}

fn build_pipeline_summary(state: &AppState) -> String {
    let c = &state.config;
    let preset_tag = c.preset.map(|p| p.label()).unwrap_or("Custom");
    let sampler = if c.bilinear { "Bilinear" } else { "Nearest" };
    let mut mods = String::new();
    if c.rotation != 0 {
        mods.push_str(&format!(" R{}", (c.rotation as u32) * 90));
    }
    if c.flip_h {
        mods.push_str(" FlipH");
    }
    for f in FilterKind::ALL {
        if c.filter_enabled(f) {
            mods.push(' ');
            mods.push_str(f.label());
        }
    }
    if c.contrast != 0 {
        mods.push_str(&format!(" C{}", format_signed(c.contrast)));
    }
    if c.brightness != 0 {
        mods.push_str(&format!(" B{}", format_signed(c.brightness)));
    }
    if c.saturation != 0 {
        mods.push_str(&format!(" S{}", format_signed(c.saturation)));
    }
    let opt = if c.format == ImageFormat::Png {
        if c.oxi_opt {
            " OxiOpt"
        } else {
            " Fast"
        }
    } else {
        ""
    };
    format!(
        "{} | {}% {}{} | {}{}",
        preset_tag,
        c.scale_pct,
        sampler,
        mods,
        c.format.label(),
        opt
    )
}

/// Builds the complete, deterministic OS-native Semantic Control v3 tree from `AppState` and `Layout`.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let filtered = state.filtered_indices();
    let has_filter = !state.filter_text.is_empty();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{}/{} queued | {} | {}",
        state.enabled_count(),
        state.queue.len(),
        build_pipeline_summary(state),
        state.view_mode.label()
    );
    tree.app_control(l.app_control, "ImgBatch Control", &ctl_summary);

    // 1. Preview view tabs (10..=13)
    for (i, &mode) in ViewMode::ALL.iter().enumerate() {
        let selected = state.view_mode == mode;
        let focused = state.focus == FocusArea::Preview && selected;
        tree.tab(
            NID_VIEW_TAB_BASE + i as u32,
            l.view_tabs[i],
            view_tab_semantic_label(mode),
            selected,
            focused,
        );
    }

    // 2. Top toolbar presets & actions (20..=28)
    for (i, &preset) in Preset::ALL.iter().enumerate() {
        let lbl = format!("Preset: {}", preset.label());
        tree.button(
            NID_PRESET_BASE + i as u32,
            l.preset_btns[i],
            &lbl,
            true,
            state.config.preset == Some(preset),
        );
    }
    tree.button(NID_RESET, l.reset_btn, "Reset Pipeline", true, false);
    tree.button(NID_SCAN_HOME, l.scan_btn, "Scan /home", true, false);
    tree.button(
        NID_TOGGLE_ALL,
        l.toggle_all_btn,
        "Toggle All",
        !filtered.is_empty(),
        false,
    );
    tree.button(
        NID_EXPORT_BATCH,
        l.export_btn,
        "Export Batch",
        state.enabled_count() > 0,
        false,
    );

    // 3. Resize, transform & export format controls (30..=43)
    for (i, &pct) in SCALES.iter().enumerate() {
        let lbl = format!("Scale {}%", pct);
        tree.button(
            NID_SCALE_BASE + i as u32,
            l.scale_btns[i],
            &lbl,
            true,
            state.config.scale_pct == pct,
        );
    }
    tree.checkbox(
        NID_SAMPLER,
        l.sampler_btn,
        "Bilinear Sampler",
        state.config.bilinear,
        true,
    );
    {
        let rot_val = format!("{} deg", (state.config.rotation as u32) * 90);
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST;
        if state.config.rotation != 0 {
            st |= ST_SELECTED;
        }
        tree.push(NID_ROTATE, Role::Button, st, l.rotate_btn, "Rotate 90", &rot_val);
    }
    tree.checkbox(
        NID_FLIP_H,
        l.flip_btn,
        "Flip Horizontal",
        state.config.flip_h,
        true,
    );

    for (i, &fmt) in ImageFormat::ALL.iter().enumerate() {
        let lbl = format!("Format: {}", fmt.label());
        tree.button(
            NID_FORMAT_BASE + i as u32,
            l.format_btns[i],
            &lbl,
            true,
            state.config.format == fmt,
        );
    }
    let is_png = state.config.format == ImageFormat::Png;
    tree.checkbox(
        NID_OXI_OPT,
        l.oxi_btn,
        "PNG OxiOpt",
        is_png && state.config.oxi_opt,
        is_png,
    );

    // 4. Filter pipeline checkboxes (50..=55)
    for (i, &kind) in FilterKind::ALL.iter().enumerate() {
        tree.checkbox(
            NID_FILTER_BASE + i as u32,
            l.filter_btns[i],
            filter_semantic_label(kind),
            state.config.filter_enabled(kind),
            true,
        );
    }

    // 5. Queue action buttons (56..=59)
    tree.button(NID_ADD_SAMPLE, l.add_sample_btn, "Add Sample", true, false);
    tree.button(
        NID_REMOVE_ITEM,
        l.remove_btn,
        "Remove Selected",
        !filtered.is_empty(),
        false,
    );
    if filtered.len() > QUEUE_VISIBLE_ROWS {
        tree.button(
            NID_SCROLL_UP,
            l.queue_scroll_up,
            "Scroll Queue Up",
            state.scroll > 0,
            false,
        );
        tree.button(
            NID_SCROLL_DOWN,
            l.queue_scroll_down,
            "Scroll Queue Down",
            state.scroll + QUEUE_VISIBLE_ROWS < filtered.len(),
            false,
        );
    }

    // 6. Inputs & Sliders: Queue Filter, Clear Filter, Tone Sliders, Split Position (60..=75)
    let filter_rect = if has_filter {
        Rect::new(
            l.filter_box.left,
            l.filter_box.top,
            l.filter_clear_btn.left - 2,
            l.filter_box.bottom,
        )
    } else {
        l.filter_box
    };
    tree.textbox(
        NID_QUEUE_FILTER,
        filter_rect,
        "Queue Filter",
        &state.filter_text,
        state.focus == FocusArea::QueueFilter,
    );
    if has_filter {
        tree.button(NID_FILTER_CLEAR, l.filter_clear_btn, "Clear Filter", true, false);
    }

    for (i, &slider) in ToneSlider::ALL.iter().enumerate() {
        let base = NID_TONE_BASE + (i as u32) * 3;
        let sr = l.sliders[i];
        let (lo, hi, _) = slider.range();
        let val = state.config.tone_value(slider);
        tree.button(
            base,
            sr.minus,
            &format!("Decrease {}", slider.label()),
            val > lo,
            false,
        );
        tree.slider(
            base + 1,
            sr.track,
            &format!("{} ({}..{})", slider.label(), lo, hi),
            &format_signed(val),
            true,
            state.focus == FocusArea::Tone(slider),
        );
        tree.button(
            base + 2,
            sr.plus,
            &format!("Increase {}", slider.label()),
            val < hi,
            false,
        );
    }

    if state.view_mode == ViewMode::Split && !state.queue.is_empty() {
        let grip = l.split_grip_rect(state.split_permille);
        let pct_str = format!("{}%", (state.split_permille + 5) / 10);
        tree.slider(
            NID_SPLIT_POS,
            grip,
            "Split Position (%)",
            &pct_str,
            true,
            state.focus == FocusArea::Preview,
        );
    }

    // 7. Batch Queue ScrollArea container (75) + visible rows (80..=85) & checkboxes (90..=95)
    let vis_end = (state.scroll + QUEUE_VISIBLE_ROWS).min(filtered.len());
    let q_scroll_val = if filtered.is_empty() {
        String::from("0 items")
    } else {
        format!(
            "{}-{}/{} (sel #{})",
            state.scroll + 1,
            vis_end,
            filtered.len(),
            state.selected + 1
        )
    };
    tree.scrollarea(
        NID_QUEUE_SCROLL,
        l.queue_list_rect,
        "Batch Queue List",
        &q_scroll_val,
    );

    for row_i in 0..QUEUE_VISIBLE_ROWS {
        let Some(&idx) = filtered.get(state.scroll + row_i) else {
            break;
        };
        let item = &state.queue[idx];
        let r = l.queue_rows[row_i];
        let chk = l.queue_checks[row_i];
        let is_sel = idx == state.selected;
        let is_focused = state.focus == FocusArea::QueueList && is_sel;

        // Disambiguate if another visible row shares the same filename
        let dup_name = (0..QUEUE_VISIBLE_ROWS).any(|other_i| {
            other_i != row_i
                && filtered
                    .get(state.scroll + other_i)
                    .map(|&oi| state.queue[oi].name == item.name)
                    .unwrap_or(false)
        });
        let display_name = if dup_name {
            format!("{} (#{})", item.name, idx + 1)
        } else {
            item.name.clone()
        };

        let (ow, oh) = state.config.output_dims(item.image.width, item.image.height);
        let row_val = if let Some(exp_b) = item.last_export_bytes {
            format!(
                "{} | OK {} {}",
                if item.enabled { "Included" } else { "Skipped" },
                state.config.format.label(),
                format_bytes(exp_b)
            )
        } else {
            format!(
                "{} | {}x{}->{}x{}",
                if item.enabled { "Included" } else { "Skipped" },
                item.image.width,
                item.image.height,
                ow,
                oh
            )
        };

        let item_rect = Rect::new(chk.right + 2, r.top, r.right, r.bottom);
        let mut item_st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_TOGGLE;
        if is_sel {
            item_st |= ST_SELECTED;
        }
        if is_focused {
            item_st |= ST_FOCUSED;
        }
        tree.push_child(
            NID_QUEUE_ITEM_BASE + row_i as u32,
            NID_QUEUE_SCROLL,
            Role::ListItem,
            item_st,
            item_rect,
            &display_name,
            &row_val,
        );

        let mut chk_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
        if item.enabled {
            chk_st |= ST_CHECKED;
        }
        tree.push_child(
            NID_QUEUE_CHECK_BASE + row_i as u32,
            NID_QUEUE_SCROLL,
            Role::Checkbox,
            chk_st,
            chk,
            &format!("Include {}", display_name),
            "",
        );
    }

    // 8. Output / Canvas / Diagnostics / Status Readouts (120..=128)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);

    let preview_val = if let (Some(item), Some(prev)) = (state.selected_item(), &state.preview) {
        let split_extra = if state.view_mode == ViewMode::Split {
            format!(" {}%", (state.split_permille + 5) / 10)
        } else {
            String::new()
        };
        format!(
            "{} | {}x{}->{}x{} {} | {}{}",
            item.name,
            item.image.width,
            item.image.height,
            prev.processed.width,
            prev.processed.height,
            state.config.format.label(),
            state.view_mode.label(),
            split_extra
        )
    } else {
        String::from("No image selected (queue empty)")
    };
    tree.canvas(
        NID_PREVIEW_SUMMARY,
        l.viewport,
        "Image Preview Canvas",
        &preview_val,
        state.focus == FocusArea::Preview,
    );

    let raw_tot = state.total_source_bytes();
    let est_tot = state.estimated_batch_bytes();
    let delta_pct = savings_pct(raw_tot, est_tot);
    let delta_str = if delta_pct <= 0 {
        format!("{}%", delta_pct)
    } else {
        format!("+{}%", delta_pct)
    };
    let q_sum_val = format!(
        "{}/{} enabled | Raw {} -> Est {} ({})",
        state.enabled_count(),
        state.queue.len(),
        format_bytes(raw_tot),
        format_bytes(est_tot),
        delta_str
    );
    tree.label_val(NID_QUEUE_SUMMARY, l.queue_summary, "Queue Summary", &q_sum_val);

    if let (Some(item), Some(prev)) = (state.selected_item(), &state.preview) {
        let dims = format!(
            "{}x{} -> {}x{}",
            item.image.width, item.image.height, prev.processed.width, prev.processed.height
        );
        let enc = format!(
            "{} {}",
            state.config.format.label(),
            format_bytes(prev.encoded_bytes)
        );
        let item_delta = savings_pct(item.source_bytes, prev.encoded_bytes);
        let sav = if item_delta <= 0 {
            format!(
                "{}%{}",
                item_delta,
                if prev.png_grayscale_opt { " G8" } else { "" }
            )
        } else {
            format!("+{}%", item_delta)
        };
        tree.label_val(NID_METRICS_DIMS, l.metrics_c1, "Dimensions", &dims);
        tree.label_val(NID_METRICS_SIZE, l.metrics_c2, "Encoded Size", &enc);
        tree.label_val(NID_METRICS_SAVINGS, l.metrics_c3, "Savings vs Raw", &sav);

        let hist_val = format!(
            "Mean Luma {} | {} ops | Peak {}",
            prev.histogram.mean_luma,
            state.config.active_filter_count(),
            prev.histogram.peak
        );
        tree.label_val(NID_HISTOGRAM, l.histogram_box, "Histogram", &hist_val);
    } else {
        tree.label_val(NID_METRICS_DIMS, l.metrics_c1, "Dimensions", "none");
        tree.label_val(NID_METRICS_SIZE, l.metrics_c2, "Encoded Size", "0 B");
        tree.label_val(NID_METRICS_SAVINGS, l.metrics_c3, "Savings vs Raw", "0%");
        tree.label_val(NID_HISTOGRAM, l.histogram_box, "Histogram", "No preview");
    }

    tree.label_val(
        NID_PIPELINE_CONFIG,
        l.pipeline_out_rect,
        "Pipeline Config",
        &build_pipeline_summary(state),
    );

    let q_count_val = if has_filter {
        format!(
            "{}/{} enabled ({} shown)",
            state.enabled_count(),
            state.queue.len(),
            filtered.len()
        )
    } else {
        format!("{}/{} enabled", state.enabled_count(), state.queue.len())
    };
    tree.label_val(NID_QUEUE_COUNT, l.queue_header, "Queue Count", &q_count_val);

    tree
}

fn parse_signed_int(raw: &str) -> Option<i32> {
    let s = raw.trim().trim_end_matches('%').trim();
    if s.is_empty() {
        return None;
    }
    let s = s.strip_prefix('+').unwrap_or(s);
    s.parse::<i32>().ok()
}

fn parse_bool_mode(arg: &str) -> Option<Option<bool>> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(None)
    } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
        Some(Some(true))
    } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
        Some(Some(false))
    } else {
        None
    }
}

fn parse_filter_kind(raw: &str) -> Option<FilterKind> {
    let s = raw.trim();
    if verb_eq(s, "gray") || verb_eq(s, "grayscale") || verb_eq(s, "grey") {
        Some(FilterKind::Grayscale)
    } else if verb_eq(s, "sepia") {
        Some(FilterKind::Sepia)
    } else if verb_eq(s, "invert") || verb_eq(s, "inv") {
        Some(FilterKind::Invert)
    } else if verb_eq(s, "sharpen") || verb_eq(s, "sharp") {
        Some(FilterKind::Sharpen)
    } else if verb_eq(s, "blur") {
        Some(FilterKind::Blur)
    } else if verb_eq(s, "edges") || verb_eq(s, "edge") || verb_eq(s, "sobel") {
        Some(FilterKind::Edges)
    } else {
        None
    }
}

fn parse_tone_slider(raw: &str) -> Option<ToneSlider> {
    let s = raw.trim();
    if verb_eq(s, "contrast") || verb_eq(s, "c") {
        Some(ToneSlider::Contrast)
    } else if verb_eq(s, "brightness") || verb_eq(s, "bright") || verb_eq(s, "b") {
        Some(ToneSlider::Brightness)
    } else if verb_eq(s, "saturation") || verb_eq(s, "sat") || verb_eq(s, "s") {
        Some(ToneSlider::Saturation)
    } else {
        None
    }
}

fn parse_preset_arg(raw: &str) -> Option<Preset> {
    let s = raw.trim();
    if let Some(p) = Preset::from_key(&s.to_ascii_lowercase()) {
        return Some(p);
    }
    if verb_eq(s, "web") || verb_eq(s, "web_opt") || verb_eq(s, "webopt") {
        Some(Preset::WebOpt)
    } else if verb_eq(s, "mono") || verb_eq(s, "monochrome") {
        Some(Preset::Mono)
    } else if verb_eq(s, "sepia") {
        Some(Preset::Sepia)
    } else if verb_eq(s, "thumb") || verb_eq(s, "thumbnail") {
        Some(Preset::Thumb)
    } else if verb_eq(s, "xray") || verb_eq(s, "x-ray") {
        Some(Preset::XRay)
    } else if let Ok(idx) = s.parse::<usize>() {
        Preset::ALL.get(idx).copied()
    } else {
        None
    }
}

fn parse_view_arg(raw: &str) -> Option<ViewMode> {
    let s = raw.trim();
    if let Some(m) = ViewMode::from_key(&s.to_ascii_lowercase()) {
        return Some(m);
    }
    if verb_eq(s, "sidebyside") || verb_eq(s, "side-by-side") || verb_eq(s, "sbs") {
        Some(ViewMode::SideBySide)
    } else {
        None
    }
}

fn handle_queue_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vis_len = state.filtered_indices().len();
    let max_scroll = vis_len.saturating_sub(QUEUE_VISIBLE_ROWS);
    if verb_eq(s, "up") {
        state.scroll_queue(-1);
    } else if verb_eq(s, "down") {
        state.scroll_queue(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_queue(-(QUEUE_VISIBLE_ROWS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_queue(QUEUE_VISIBLE_ROWS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.scroll as i32, 1, 0, max_scroll as i32) {
        state.scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Queue scroll {}/{}", state.scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_split_adjust(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") || verb_eq(s, "center") {
        state.focus = FocusArea::Preview;
        state.set_split_permille(500);
        return SemanticOutcome::Ok;
    }
    let cur_pct = (state.split_permille + 5) / 10;
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    if let Some(next_pct) = parse_adjust_delta(clean, cur_pct, 5, 8, 92) {
        state.focus = FocusArea::Preview;
        state.set_split_permille(next_pct * 10);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_tone_adjust(state: &mut AppState, slider: ToneSlider, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") {
        state.focus = FocusArea::Tone(slider);
        state.set_tone(slider, 0);
        return SemanticOutcome::Ok;
    }
    let (lo, hi, step) = slider.range();
    let cur = state.config.tone_value(slider);
    if let Some(next) = parse_adjust_delta(s, cur, step, lo, hi) {
        state.focus = FocusArea::Tone(slider);
        state.set_tone(slider, next);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_canvas_scroll(state: &mut AppState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let s = raw.trim();
    if s.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    if verb_eq(s, "left") {
        state.focus = FocusArea::Preview;
        state.set_split_permille(state.split_permille - 50);
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }
    if verb_eq(s, "right") {
        state.focus = FocusArea::Preview;
        state.set_split_permille(state.split_permille + 50);
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }
    if verb_eq(s, "up") {
        state.move_selection(-1);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(s, "down") {
        state.move_selection(1);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") {
        state.focus = FocusArea::Preview;
        state.set_split_permille(500);
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }
    if handle_split_adjust(state, s) == SemanticOutcome::Ok {
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }
    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Execute a Semantic Control v3 command string against `AppState`.
pub fn execute_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }
    let ts = now_ms();

    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset_arg(args) else {
            state.sem_log.log_error(ts, NID_APP_CTL, "preset", "pipeline", args);
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.apply_preset(p);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", p.label(), &state.status);
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "reset") {
        state.reset_pipeline();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset", "pipeline", "neutral");
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "scale") {
        let a = args.trim().trim_end_matches('%').trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if verb_eq(a, "up") || verb_eq(a, "inc") {
            state.step_scale(1);
        } else if verb_eq(a, "down") || verb_eq(a, "dec") {
            state.step_scale(-1);
        } else if let Some(val) = parse_adjust_delta(a, state.config.scale_pct as i32, 25, 25, 200)
        {
            // Snap to nearest valid preset scale if within presets, or apply exact clamped percentage.
            let target = SCALES
                .iter()
                .copied()
                .min_by_key(|&s| (s as i32 - val).abs())
                .unwrap_or(100);
            state.set_scale(target);
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "scale",
            "resize",
            &format!("{}%", state.config.scale_pct),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "sampler") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            state.toggle_bilinear();
        } else if verb_eq(a, "bilinear") || verb_eq(a, "smooth") {
            if !state.config.bilinear {
                state.toggle_bilinear();
            }
        } else if verb_eq(a, "nearest") || verb_eq(a, "pixel") {
            if state.config.bilinear {
                state.toggle_bilinear();
            }
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "sampler",
            "resize",
            if state.config.bilinear { "bilinear" } else { "nearest" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "rotate") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cw") || verb_eq(a, "right") || a == "+90" || a == "+1" {
            state.rotate_90();
        } else if verb_eq(a, "ccw") || verb_eq(a, "left") || a == "-90" || a == "-1" {
            let next = (state.config.rotation + 3) & 3;
            state.set_rotation(next);
        } else if a == "0" || a == "0deg" {
            state.set_rotation(0);
        } else if a == "90" || a == "90deg" {
            state.set_rotation(1);
        } else if a == "180" || a == "180deg" {
            state.set_rotation(2);
        } else if a == "270" || a == "270deg" {
            state.set_rotation(3);
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "rotate",
            "transform",
            &format!("{}deg", (state.config.rotation as u32) * 90),
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "flip") {
        let Some(mode) = parse_bool_mode(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        match mode {
            None => state.toggle_flip_h(),
            Some(want) => {
                if state.config.flip_h != want {
                    state.toggle_flip_h();
                }
            }
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "flip",
            "transform",
            if state.config.flip_h { "on" } else { "off" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "filter") {
        let (kind_tok, rest) = parse_command_line(args);
        let Some(kind) = parse_filter_kind(kind_tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let Some(mode) = parse_bool_mode(rest) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        match mode {
            None => state.toggle_filter(kind),
            Some(want) => state.set_filter_enabled(kind, want),
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "filter",
            kind.label(),
            if state.config.filter_enabled(kind) { "on" } else { "off" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "tone") {
        let (slider_tok, val_tok) = parse_command_line(args);
        let Some(slider) = parse_tone_slider(slider_tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let out = handle_tone_adjust(state, slider, val_tok);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "tone",
                slider.label(),
                &format_signed(state.config.tone_value(slider)),
            );
            return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "format") {
        let key = args.trim().to_ascii_lowercase();
        let Some(fmt) = ImageFormat::from_key(&key) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.set_format(fmt);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "format", "export", fmt.label());
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "oxi") {
        if state.config.format != ImageFormat::Png {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let Some(mode) = parse_bool_mode(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        match mode {
            None => state.toggle_oxi_opt(),
            Some(want) => {
                if state.config.oxi_opt != want {
                    state.toggle_oxi_opt();
                }
            }
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "oxi",
            "PNG OxiOpt",
            if state.config.oxi_opt { "on" } else { "off" },
        );
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "view") {
        let Some(mode) = parse_view_arg(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.focus = FocusArea::Preview;
        state.set_view_mode(mode);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "view", "preview", mode.label());
        return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
    }

    if verb_eq(verb, "split") {
        let out = handle_split_adjust(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "split",
                "preview",
                &format!("{}%", (state.split_permille + 5) / 10),
            );
            return (SemanticOutcome::Ok, SemanticEffect::PersistConfig);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.select") {
        let a = args.trim();
        let filtered = state.filtered_indices();
        if filtered.is_empty() || a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if verb_eq(a, "next") {
            state.move_selection(1);
        } else if verb_eq(a, "prev") {
            state.move_selection(-1);
        } else if verb_eq(a, "first") {
            state.select_index(filtered[0]);
        } else if verb_eq(a, "last") {
            state.select_index(filtered[filtered.len() - 1]);
        } else if let Ok(idx) = a.parse::<usize>() {
            if let Some(&q_idx) = filtered.get(idx) {
                state.select_index(q_idx);
            } else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.focus = FocusArea::QueueList;
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "queue.select", "queue", a);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.toggle") {
        let a = args.trim();
        let filtered = state.filtered_indices();
        if filtered.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if a.is_empty() || verb_eq(a, "selected") {
            state.toggle_item_enabled(state.selected);
        } else if verb_eq(a, "all") {
            state.toggle_all_enabled();
        } else if let Ok(idx) = a.parse::<usize>() {
            if let Some(&q_idx) = filtered.get(idx) {
                state.toggle_item_enabled(q_idx);
            } else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "queue.toggle", "queue", a);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.filter") {
        let a = args.trim();
        let q = parse_kv_arg(a, "q").unwrap_or(a);
        if q.is_empty() || verb_eq(q, "clear") {
            state.clear_filter();
            state.focus = FocusArea::QueueList;
        } else {
            state.focus = FocusArea::QueueFilter;
            state.set_filter(q);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "queue.filter", "queue", q);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.scroll") {
        let out = handle_queue_scroll(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "queue.scroll", "queue", args.trim());
        }
        return (out, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.add") {
        state.add_extra_sample();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "queue.add",
            "queue",
            &format!("len={}", state.queue.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "queue.remove") {
        if state.filtered_indices().is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.remove_selected();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "queue.remove",
            "queue",
            &format!("len={}", state.queue.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "scan") {
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "scan", "/home", "requested");
        return (SemanticOutcome::Ok, SemanticEffect::ScanHome);
    }

    if verb_eq(verb, "export") {
        if state.enabled_count() == 0 {
            state.status = String::from("Nothing to export - enable at least one queue item");
            state.sem_log.log_error(ts, NID_EXPORT_BATCH, "export", "batch", "0 items enabled");
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "export",
            "batch",
            &format!("{} {}", state.enabled_count(), state.config.format.label()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::ExportBatch);
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: preset reset scale sampler rotate flip filter tone format oxi view split queue.* scan export",
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "imgbatch", "ok");
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let l = layout();
        let js = schema_json(state, &l);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "imgbatch",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let sel_name = state
            .selected_item()
            .map(|i| i.name.clone())
            .unwrap_or_else(|| String::from("none"));
        state.status = format!(
            "{}/{} enabled | sel:{} | {} | view:{}",
            state.enabled_count(),
            state.queue.len(),
            sel_name,
            build_pipeline_summary(state),
            state.view_mode.label()
        );
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "imgbatch", &sel_name);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    state.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, args);
    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Handles a semantic action on `AppState` and returns `(outcome, side_effect)`.
///
/// Bare-metal `main.rs` calls this inside `app_semantic::dispatch_semantic_act_logged`
/// and runs filesystem persistence/scan/export when requested by `SemanticEffect`.
pub fn handle_semantic_act_with_effect(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // 0. Reserved Root App Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 1. View tabs (10..=13)
    if (NID_VIEW_TAB_BASE..NID_VIEW_TAB_BASE + ViewMode::ALL.len() as u32).contains(&node_id) {
        let mode = ViewMode::ALL[(node_id - NID_VIEW_TAB_BASE) as usize];
        return match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.set_view_mode(mode);
                state.focus = FocusArea::Preview;
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            SemanticAction::Focus => {
                state.set_focus(FocusArea::Preview);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 2. Presets (20..=24)
    if (NID_PRESET_BASE..NID_PRESET_BASE + Preset::ALL.len() as u32).contains(&node_id) {
        let preset = Preset::ALL[(node_id - NID_PRESET_BASE) as usize];
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.apply_preset(preset);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 3. Toolbar actions (25..=28)
    match node_id {
        NID_RESET => {
            return match action {
                SemanticAction::Invoke => {
                    state.reset_pipeline();
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_SCAN_HOME => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::ScanHome),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_TOGGLE_ALL => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    if state.filtered_indices().is_empty() {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    } else {
                        state.toggle_all_enabled();
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_EXPORT_BATCH => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::ExportBatch),
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // 4. Scales (30..=35)
    if (NID_SCALE_BASE..NID_SCALE_BASE + SCALES.len() as u32).contains(&node_id) {
        let pct = SCALES[(node_id - NID_SCALE_BASE) as usize];
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.set_scale(pct);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            SemanticAction::Adjust(arg) => execute_command(state, &format!("scale {}", arg)),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 5. Transform & Format (36..=43)
    match node_id {
        NID_SAMPLER => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.toggle_bilinear();
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_ROTATE => {
            return match action {
                SemanticAction::Invoke => {
                    state.rotate_90();
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                }
                SemanticAction::Adjust(arg) => {
                    let s = arg.trim();
                    if verb_eq(s, "inc") || verb_eq(s, "cw") || s == "+1" || s == "+90" {
                        state.rotate_90();
                        (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                    } else if verb_eq(s, "dec") || verb_eq(s, "ccw") || s == "-1" || s == "-90" {
                        state.set_rotation((state.config.rotation + 3) & 3);
                        (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                    } else {
                        execute_command(state, &format!("rotate {}", s))
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_FLIP_H => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    state.toggle_flip_h();
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        nid if (NID_FORMAT_BASE..NID_FORMAT_BASE + ImageFormat::ALL.len() as u32).contains(&nid) => {
            let fmt = ImageFormat::ALL[(nid - NID_FORMAT_BASE) as usize];
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_format(fmt);
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_OXI_OPT => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    if state.config.format != ImageFormat::Png {
                        state.toggle_oxi_opt();
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    } else {
                        state.toggle_oxi_opt();
                        (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // 6. Filter pipeline checkboxes (50..=55)
    if (NID_FILTER_BASE..NID_FILTER_BASE + FilterKind::ALL.len() as u32).contains(&node_id) {
        let kind = FilterKind::ALL[(node_id - NID_FILTER_BASE) as usize];
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_filter(kind);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 7. Queue buttons (56..=59) & Queue ScrollArea (75)
    match node_id {
        NID_ADD_SAMPLE => {
            return match action {
                SemanticAction::Invoke => {
                    state.add_extra_sample();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_REMOVE_ITEM => {
            return match action {
                SemanticAction::Invoke => {
                    if state.filtered_indices().is_empty() {
                        (SemanticOutcome::Unsupported, SemanticEffect::None)
                    } else {
                        state.remove_selected();
                        (SemanticOutcome::Ok, SemanticEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_SCROLL_UP => {
            if state.filtered_indices().len() <= QUEUE_VISIBLE_ROWS {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            return match action {
                SemanticAction::Invoke => {
                    state.scroll_queue(-1);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (handle_queue_scroll(state, arg), SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_SCROLL_DOWN => {
            if state.filtered_indices().len() <= QUEUE_VISIBLE_ROWS {
                return (SemanticOutcome::NotFound, SemanticEffect::None);
            }
            return match action {
                SemanticAction::Invoke => {
                    state.scroll_queue(1);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (handle_queue_scroll(state, arg), SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NID_QUEUE_SCROLL => {
            return match action {
                SemanticAction::Scroll(arg) => {
                    (handle_queue_scroll(state, arg), SemanticEffect::None)
                }
                SemanticAction::Focus => {
                    state.set_focus(FocusArea::QueueList);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        _ => {}
    }

    // 8. Queue filter textbox & clear button (60..=61)
    if node_id == NID_QUEUE_FILTER {
        return match action {
            SemanticAction::SetValue(text) => {
                state.focus = FocusArea::QueueFilter;
                state.set_filter(text);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.set_focus(FocusArea::QueueFilter);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    if node_id == NID_FILTER_CLEAR {
        if state.filter_text.is_empty() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Invoke => {
                state.clear_filter();
                state.focus = FocusArea::QueueList;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 9. Tone sliders (62..=70)
    let tone_end = NID_TONE_BASE + (ToneSlider::ALL.len() as u32) * 3;
    if (NID_TONE_BASE..tone_end).contains(&node_id) {
        let rel = node_id - NID_TONE_BASE;
        let slider = ToneSlider::ALL[(rel / 3) as usize];
        let part = rel % 3;
        return match (part, action) {
            (0, SemanticAction::Invoke) => {
                state.focus = FocusArea::Tone(slider);
                state.nudge_tone(slider, -1);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            (2, SemanticAction::Invoke) => {
                state.focus = FocusArea::Tone(slider);
                state.nudge_tone(slider, 1);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            (1, SemanticAction::SetValue(text)) => {
                if let Some(v) = parse_signed_int(text) {
                    state.focus = FocusArea::Tone(slider);
                    state.set_tone(slider, v);
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            (1, SemanticAction::Adjust(arg)) => {
                let out = handle_tone_adjust(state, slider, arg);
                if out == SemanticOutcome::Ok {
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            (1, SemanticAction::Focus) => {
                state.set_focus(FocusArea::Tone(slider));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            (1, SemanticAction::Invoke) => {
                state.focus = FocusArea::Tone(slider);
                state.set_tone(slider, 0);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 10. Split position slider (71)
    if node_id == NID_SPLIT_POS {
        if state.view_mode != ViewMode::Split || state.queue.is_empty() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::SetValue(text) => {
                if let Some(v) = parse_signed_int(text) {
                    let permille = if v <= 100 { v * 10 } else { v };
                    state.focus = FocusArea::Preview;
                    state.set_split_permille(permille);
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Adjust(arg) => {
                let out = handle_split_adjust(state, arg);
                if out == SemanticOutcome::Ok {
                    (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus => {
                state.set_focus(FocusArea::Preview);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                state.focus = FocusArea::Preview;
                state.set_split_permille(500);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 11. Visible queue items (80..=85)
    if (NID_QUEUE_ITEM_BASE..NID_QUEUE_ITEM_BASE + QUEUE_VISIBLE_ROWS as u32).contains(&node_id) {
        if let SemanticAction::Scroll(arg) = action {
            return (handle_queue_scroll(state, arg), SemanticEffect::None);
        }
        let row_i = (node_id - NID_QUEUE_ITEM_BASE) as usize;
        let filtered = state.filtered_indices();
        let Some(&idx) = filtered.get(state.scroll + row_i) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.focus = FocusArea::QueueList;
                state.select_index(idx);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Toggle => {
                state.focus = FocusArea::QueueList;
                state.toggle_item_enabled(idx);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 12. Visible queue checkboxes (90..=95)
    if (NID_QUEUE_CHECK_BASE..NID_QUEUE_CHECK_BASE + QUEUE_VISIBLE_ROWS as u32).contains(&node_id) {
        let row_i = (node_id - NID_QUEUE_CHECK_BASE) as usize;
        let filtered = state.filtered_indices();
        let Some(&idx) = filtered.get(state.scroll + row_i) else {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        };
        return match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.focus = FocusArea::QueueList;
                state.toggle_item_enabled(idx);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 13. Interactive Preview Canvas & Readout nodes (120..=128)
    if node_id == NID_PREVIEW_SUMMARY {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(arg) => handle_canvas_scroll(state, arg),
            SemanticAction::Focus => {
                state.set_focus(FocusArea::Preview);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                let cur = ViewMode::ALL
                    .iter()
                    .position(|&m| m == state.view_mode)
                    .unwrap_or(0);
                state.focus = FocusArea::Preview;
                state.set_view_mode(ViewMode::ALL[(cur + 1) % ViewMode::ALL.len()]);
                (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    if (NID_STATUS..=NID_QUEUE_COUNT).contains(&node_id) {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    (SemanticOutcome::NotFound, SemanticEffect::None)
}

/// Pure host-testable semantic action entry point.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let (outcome, effect) = handle_semantic_act_with_effect(state, node_id, action);
    if outcome == SemanticOutcome::Ok && effect == SemanticEffect::ExportBatch {
        state.run_batch_export(|fname, _bytes| Ok(format!("/home/.appdata/imgbatch/out/{}", fname)));
    }
    outcome
}

// ============================================================================
// Host Unit Tests for Semantic Control v3 & Bounded Semantic Log v1
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{layout, WIN_H, WIN_W};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, CAP_ADJUST,
        CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_INTERACTIVE,
        ST_SELECTED,
    };

    #[test]
    fn semantic_tree_valid_v3_in_default_and_alternate_states() {
        let l = layout();
        let mut state = AppState::new();

        // 1. Default state (5 starter samples, Web Opt preset, Split view)
        let t_default = build_semantic_tree(&state, &l);
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_default.len() <= app_semantic::MAX_NODES);

        let ctl = t_default.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "ImgBatch Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let canvas = t_default.find(NID_PREVIEW_SUMMARY).unwrap();
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & CAP_COMMAND, 0);
        assert_ne!(canvas.states & CAP_SCROLL, 0);

        let split = t_default.find(NID_SPLIT_POS).unwrap();
        assert_eq!(split.role, Role::Slider);
        assert_ne!(split.states & CAP_ADJUST, 0);

        let contrast = t_default.find(NID_TONE_BASE + 1).unwrap();
        assert_eq!(contrast.role, Role::Slider);
        assert_ne!(contrast.states & CAP_ADJUST, 0);

        let q_scroll = t_default.find(NID_QUEUE_SCROLL).unwrap();
        assert_eq!(q_scroll.role, Role::ScrollArea);
        assert_ne!(q_scroll.states & CAP_SCROLL, 0);
        assert_eq!(
            t_default.find(NID_QUEUE_ITEM_BASE).unwrap().parent_id,
            NID_QUEUE_SCROLL
        );
        assert_eq!(
            t_default.find(NID_QUEUE_CHECK_BASE).unwrap().parent_id,
            NID_QUEUE_SCROLL
        );

        assert!(t_default.find(NID_STATUS).unwrap().value.contains("Web Opt"));
        assert!(t_default
            .find(NID_METRICS_DIMS)
            .unwrap()
            .value
            .contains("160x120 -> 120x90"));
        assert!(t_default.find(NID_FILTER_CLEAR).is_none());
        assert!(t_default.find(NID_SCROLL_UP).is_none());

        // 2. Alternate preset (Sepia -> BMP) + SideBySide view + Queue filter active
        state.apply_preset(Preset::Sepia);
        state.set_view_mode(ViewMode::SideBySide);
        state.set_filter("png");
        let t_filtered = build_semantic_tree(&state, &l);
        t_filtered.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_filtered.find(NID_FILTER_CLEAR).is_some());
        assert!(t_filtered.find(NID_SPLIT_POS).is_none());
        assert_eq!(t_filtered.find(NID_QUEUE_FILTER).unwrap().value, "png");
        assert_eq!(t_filtered.find(NID_OXI_OPT).unwrap().states & ST_ENABLED, 0);

        // 3. Zero-match filter state
        state.set_filter("zzz_nonexistent_image");
        let t_nomatch = build_semantic_tree(&state, &l);
        t_nomatch.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_nomatch.find(NID_QUEUE_ITEM_BASE).is_none());

        // 4. Overflow queue (> 6 visible rows) shows scroll buttons
        state.clear_filter();
        state.add_extra_sample();
        state.add_extra_sample();
        assert_eq!(state.queue.len(), 7);
        let t_overflow = build_semantic_tree(&state, &l);
        t_overflow.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_overflow.find(NID_SCROLL_UP).is_some());
        assert!(t_overflow.find(NID_SCROLL_DOWN).is_some());

        // 5. Empty queue state
        while !state.queue.is_empty() {
            state.remove_selected();
        }
        let t_empty = build_semantic_tree(&state, &l);
        t_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_empty.find(NID_EXPORT_BATCH).unwrap().states & ST_ENABLED, 0);
        assert_eq!(t_empty.find(NID_REMOVE_ITEM).unwrap().states & ST_ENABLED, 0);
    }

    #[test]
    fn all_interactive_labels_are_unique_and_descriptive() {
        let l = layout();
        let state = AppState::new();
        let tree = build_semantic_tree(&state, &l);
        let mut labels = alloc::vec::Vec::new();
        for node in tree.nodes() {
            if (node.states & ST_INTERACTIVE) != 0 {
                assert!(!node.label.trim().is_empty());
                assert!(
                    !labels.contains(&node.label),
                    "duplicate interactive semantic label: '{}'",
                    node.label
                );
                labels.push(node.label.clone());
            }
        }
        assert!(
            labels.len() >= 42,
            "expected rich interactive coverage, got {}",
            labels.len()
        );
    }

    #[test]
    fn semantic_act_invoke_select_toggle_set_value_focus_adjust_scroll_and_not_found() {
        let l = layout();
        let mut state = AppState::new();

        // Invoke preset (Mono -> Grayscale + Contrast +40 + Sharpen + PNG OxiOpt)
        assert_eq!(
            handle_semantic_act(&mut state, NID_PRESET_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(state.config.grayscale);
        assert_eq!(state.config.contrast, 40);

        // Select View Tab (After View)
        assert_eq!(
            handle_semantic_act(&mut state, NID_VIEW_TAB_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.view_mode, ViewMode::After);
        assert_eq!(state.focus, FocusArea::Preview);

        // Split handle is now NotFound in After view
        assert_eq!(
            handle_semantic_act(&mut state, NID_SPLIT_POS, SemanticAction::SetValue("35")),
            SemanticOutcome::NotFound
        );

        // Switch back to Split View and SetValue + Adjust on Split Position slider
        assert_eq!(
            handle_semantic_act(&mut state, NID_VIEW_TAB_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_SPLIT_POS, SemanticAction::SetValue("35%")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.split_permille, 350);
        assert_eq!(
            handle_semantic_act(&mut state, NID_SPLIT_POS, SemanticAction::Adjust("+15")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.split_permille, 500);

        // Toggle Filter checkbox (Invert) & Queue Item checkbox (row 1)
        assert_eq!(
            handle_semantic_act(&mut state, NID_FILTER_BASE + 2, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(state.config.invert);

        assert_eq!(
            handle_semantic_act(&mut state, NID_QUEUE_CHECK_BASE + 1, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!state.queue[1].enabled);
        assert_eq!(state.enabled_count(), 4);

        // SetValue on Queue Filter textbox -> filters to 2 PNG items
        assert_eq!(
            handle_semantic_act(&mut state, NID_QUEUE_FILTER, SemanticAction::SetValue("png")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.filtered_indices().len(), 2);
        assert_eq!(state.focus, FocusArea::QueueFilter);

        // Select second visible filtered item (botanical_leaf.png)
        assert_eq!(
            handle_semantic_act(&mut state, NID_QUEUE_ITEM_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.selected_item().unwrap().name, "botanical_leaf.png");

        // Invoke Clear Filter
        assert_eq!(
            handle_semantic_act(&mut state, NID_FILTER_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(state.filter_text.is_empty());
        assert_eq!(
            handle_semantic_act(&mut state, NID_FILTER_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Focus + SetValue + Adjust on Contrast tone slider (NID_TONE_BASE + 1 = 63)
        assert_eq!(
            handle_semantic_act(&mut state, NID_TONE_BASE + 1, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focus, FocusArea::Tone(ToneSlider::Contrast));
        assert_eq!(
            handle_semantic_act(&mut state, NID_TONE_BASE + 1, SemanticAction::SetValue("-30")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.contrast, -30);
        assert_eq!(
            handle_semantic_act(&mut state, NID_TONE_BASE + 1, SemanticAction::Adjust("+20")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.contrast, -10);
        assert_eq!(
            handle_semantic_act(&mut state, NID_TONE_BASE + 1, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.contrast, 0);
        assert_eq!(
            handle_semantic_act(&mut state, NID_TONE_BASE + 1, SemanticAction::SetValue("not_a_number")),
            SemanticOutcome::Unsupported
        );

        // Adjust on Rotate button
        assert_eq!(
            handle_semantic_act(&mut state, NID_ROTATE, SemanticAction::Adjust("cw")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.rotation, 1);
        assert_eq!(
            handle_semantic_act(&mut state, NID_ROTATE, SemanticAction::Adjust("ccw")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.rotation, 0);

        // Scroll on NID_QUEUE_SCROLL (after adding samples to exceed 6 rows)
        state.add_extra_sample();
        state.add_extra_sample();
        assert_eq!(
            handle_semantic_act(&mut state, NID_QUEUE_SCROLL, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut state, NID_QUEUE_SCROLL, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.scroll, 1);

        // Scroll on NID_PREVIEW_SUMMARY (Canvas)
        assert_eq!(
            handle_semantic_act(&mut state, NID_PREVIEW_SUMMARY, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.split_permille, 550);
        assert_eq!(
            handle_semantic_act(&mut state, NID_PREVIEW_SUMMARY, SemanticAction::Scroll("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.split_permille, 500);

        // Invoke Export Batch (simulated in host test)
        assert_eq!(
            handle_semantic_act(&mut state, NID_EXPORT_BATCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.total_exported_files, 6);
        assert!(state.status.contains("Exported 6 PNG files"));

        // Switch format to BMP -> PNG OxiOpt returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut state, NID_FORMAT_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.format, ImageFormat::Bmp);
        assert_eq!(
            handle_semantic_act(&mut state, NID_OXI_OPT, SemanticAction::Toggle),
            SemanticOutcome::Unsupported
        );

        // Verify semantic tree reflects all updated states accurately
        let tree = build_semantic_tree(&state, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree.find(NID_FILTER_BASE + 2).unwrap().states & ST_CHECKED, 0);
        assert_ne!(tree.find(NID_FORMAT_BASE + 1).unwrap().states & ST_SELECTED, 0);

        // Unknown node ID 999999 MUST return NotFound
        assert_eq!(
            handle_semantic_act(&mut state, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut state, 999_999, SemanticAction::SetValue("x")),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn v3_commands_on_app_ctl_and_set_value_fallback_cover_full_pipeline() {
        let l = layout();
        let mut state = AppState::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::SetValue("preset mono")),
            SemanticOutcome::Ok
        );
        assert!(state.config.grayscale);
        assert_eq!(state.config.contrast, 40);

        // Full command suite via NID_APP_CTL Command
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("reset")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.scale_pct, 100);
        assert_eq!(state.config.active_filter_count(), 0);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("scale 50")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.scale_pct, 50);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("scale up")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.scale_pct, 75);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("sampler nearest")),
            SemanticOutcome::Ok
        );
        assert!(!state.config.bilinear);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("rotate 180")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.rotation, 2);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("flip on")),
            SemanticOutcome::Ok
        );
        assert!(state.config.flip_h);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("filter edges on")),
            SemanticOutcome::Ok
        );
        assert!(state.config.edges);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("tone brightness +30")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.config.brightness, 30);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("format png")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("oxi off")),
            SemanticOutcome::Ok
        );
        assert!(!state.config.oxi_opt);

        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("view side")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.view_mode, ViewMode::SideBySide);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("view split")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("split =70")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.split_permille, 700);

        // Queue commands
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.add")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.queue.len(), 6);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.select first")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.selected, 0);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.toggle 0")),
            SemanticOutcome::Ok
        );
        assert!(!state.queue[0].enabled);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.filter png")),
            SemanticOutcome::Ok
        );
        assert!(!state.filter_text.is_empty());
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.filter clear")),
            SemanticOutcome::Ok
        );
        assert!(state.filter_text.is_empty());
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.scroll top")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("queue.remove")),
            SemanticOutcome::Ok
        );
        assert_eq!(state.queue.len(), 5);

        // Scan, export, help, schema, status
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_APP_CTL, SemanticAction::Command("scan")),
            (SemanticOutcome::Ok, SemanticEffect::ScanHome)
        );
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("export")),
            SemanticOutcome::Ok
        );
        assert!(state.total_exported_files > 0);
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(state.status.contains("preset"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(state.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );
        assert!(state.status.contains("enabled"));

        // Invalid commands return Unsupported cleanly
        for bad in ["", "bogus_verb", "preset unknown", "format gif", "rotate 45", "tone bogus +10"]
        {
            assert_eq!(
                handle_semantic_act(&mut state, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&state, &l).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let l = layout();
        let mut state = AppState::new();
        assert!(!state.sem_log.is_empty(), "app.start should be logged at init");
        assert_eq!(state.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&state, &l);
        let mut log = SemanticLogger::new("imgbatch");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("preset xray")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut state, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(state.config.edges);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().target, "ImgBatch Control");

        assert_logger_bounded_and_redacted(&mut state.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let l = layout();
        let state = AppState::new();
        let json = schema_json(&state, &l);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"imgbatch\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must stay strictly synced with schema_json()"
        );
    }

    #[test]
    fn focus_cycling_queue_filtering_effects_and_fingerprint_change() {
        let l = layout();
        let mut state = AppState::new();

        // Tab / Shift+Tab full focus ring cycle
        assert_eq!(state.focus, FocusArea::QueueList);
        for _ in 0..FocusArea::ORDER.len() {
            state.cycle_focus(true);
        }
        assert_eq!(state.focus, FocusArea::QueueList);
        state.cycle_focus(false);
        assert_eq!(state.focus, FocusArea::Tone(ToneSlider::Saturation));
        state.cycle_focus(true);
        assert_eq!(state.focus, FocusArea::QueueList);

        // Fingerprint determinism and change detection
        let fp1 = build_semantic_tree(&state, &l).fingerprint();
        let fp2 = build_semantic_tree(&state, &l).fingerprint();
        assert_eq!(fp1, fp2);

        // Side-effect routing verification
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_SCAN_HOME, SemanticAction::Invoke),
            (SemanticOutcome::Ok, SemanticEffect::ScanHome)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_EXPORT_BATCH, SemanticAction::Invoke),
            (SemanticOutcome::Ok, SemanticEffect::ExportBatch)
        );
        assert_eq!(
            handle_semantic_act_with_effect(&mut state, NID_ROTATE, SemanticAction::Invoke),
            (SemanticOutcome::Ok, SemanticEffect::PersistConfig)
        );
        assert_ne!(build_semantic_tree(&state, &l).fingerprint(), fp1);

        // Queue filter typing, backspace, scoped Toggle All, and safe Remove guard on 0 matches
        state.push_filter_char('b');
        state.push_filter_char('m');
        state.push_filter_char('p');
        assert_eq!(state.filtered_indices().len(), 2);
        state.toggle_all_enabled();
        assert_eq!(state.enabled_count(), 3);
        state.pop_filter_char();
        assert_eq!(state.filter_text, "bm");

        state.set_filter("no_such_file_xyz");
        assert!(state.filtered_indices().is_empty());
        let len_before = state.queue.len();
        assert_eq!(
            handle_semantic_act(&mut state, NID_REMOVE_ITEM, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(state.queue.len(), len_before);

        // Duplicate visible filename disambiguation keeps interactive labels unique
        state.clear_filter();
        let dup_img = state.queue[0].image.clone();
        assert!(state.add_loaded_file(
            String::from("alpine_sunset.png"),
            String::from("/home/Pictures/alpine_sunset.png"),
            ImageFormat::Png,
            1024,
            dup_img,
        ));
        let tree = build_semantic_tree(&state, &l);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let mut seen = alloc::vec::Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(!seen.contains(&n.label), "duplicate label '{}'", n.label);
                seen.push(n.label.clone());
            }
        }
    }
}
