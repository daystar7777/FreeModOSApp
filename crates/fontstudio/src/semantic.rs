//! OS-Native Semantic Control v3 tree builder (`<= 96` nodes per tab, reserved `NID_APP_CTL`
//! `id=1`, `CAP_*` bits, `Role::Slider` typography & kerning sliders, `Role::Canvas` specimen &
//! glyph outline previews, `Role::ScrollArea` parents with `parent_id` links, declarative
//! `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` dispatcher for FontStudio Pro.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_INVOKE, CAP_SELECT,
    ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{
    now_ms, AppState, CategoryFilter, FocusArea, Layout, MainTab, PangramPreset, FONTS_VISIBLE,
    GLYPHS_PER_PAGE,
};
use crate::sfnt::{format_html_entity, format_utf8_bytes, UnicodeBlock};

// ============================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ============================================================================

// Row 1 Toolbar (10..=18)
pub const NID_SCAN: u32 = 10;
pub const NID_EXP_PDF: u32 = 11;
pub const NID_EXP_SVG: u32 = 12;
pub const NID_EXP_CSS: u32 = 13;
pub const NID_EXP_PNG: u32 = 14;
pub const NID_FAV_TOGGLE: u32 = 15;
pub const NID_PREVIEW_THEME: u32 = 16;
pub const NID_FILENAME: u32 = 17;

// Left Sidebar (20..=49)
pub const NID_SEARCH: u32 = 20;
pub const NID_SEARCH_CLEAR: u32 = 21;
pub const NID_FAV_FILTER: u32 = 22;
pub const NID_CAT_BASE: u32 = 23; // 23..=28 (6 categories)
pub const NID_FONT_LIST: u32 = 30;
pub const NID_FONT_ITEM_BASE: u32 = 31; // 31..=38 (8 visible rows)
pub const NID_FONT_PREV: u32 = 40;
pub const NID_FONT_NEXT: u32 = 41;

// Workspace Tabs (50..=53)
pub const NID_TAB_WATERFALL: u32 = 50;
pub const NID_TAB_COMPARE: u32 = 51;
pub const NID_TAB_GLYPHS: u32 = 52;
pub const NID_TAB_METADATA: u32 = 53;

// Shared Sample & Presets (60..=66)
pub const NID_SAMPLE_TEXT: u32 = 60;
pub const NID_PRESET_BASE: u32 = 61; // 61..=64 (4 presets)
pub const NID_RESET_TYPO: u32 = 65;

// Waterfall Controls (70..=79, 86..=87)
pub const NID_SIZE_DEC: u32 = 70;
pub const NID_SIZE_INC: u32 = 71;
pub const NID_TRACK_DEC: u32 = 72;
pub const NID_TRACK_INC: u32 = 73;
pub const NID_LEAD_DEC: u32 = 74;
pub const NID_LEAD_INC: u32 = 75;
pub const NID_JUMP_COMPARE: u32 = 76;
pub const NID_JUMP_GLYPHS: u32 = 77;
pub const NID_WATERFALL_DOC: u32 = 78;
pub const NID_SLIDER_SIZE: u32 = 79;
pub const NID_SLIDER_TRACKING: u32 = 86;
pub const NID_SLIDER_LEADING: u32 = 87;

// Compare Controls (80..=85)
pub const NID_CMP_PREV: u32 = 80;
pub const NID_CMP_SWAP: u32 = 81;
pub const NID_CMP_NEXT: u32 = 82;
pub const NID_CMP_RESET: u32 = 83;
pub const NID_CMP_TO_GLYPHS: u32 = 84;
pub const NID_COMPARE_DOC: u32 = 85;

// Glyph Inspector Controls (90..=125)
pub const NID_BLOCK_BASE: u32 = 90; // 90..=96 (7 Unicode blocks)
pub const NID_GLYPH_PREV: u32 = 97;
pub const NID_GLYPH_NEXT: u32 = 98;
pub const NID_GLYPH_TO_WF: u32 = 99;
pub const NID_GLYPH_TO_META: u32 = 100;
pub const NID_GLYPH_GRID: u32 = 104;
pub const NID_GLYPH_CELL_BASE: u32 = 105; // 105..=120 (16 visible cells)
pub const NID_GLYPH_DOC: u32 = 122;

// Metadata Controls (129..=145)
pub const NID_META_COV_LIST: u32 = 129;
pub const NID_META_COV_BASE: u32 = 130; // 130..=136 (7 script coverage jump buttons)
pub const NID_META_DOC: u32 = 138;
pub const NID_META_TABLES: u32 = 139;

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<waterfall|compare|glyphs|metadata>",
        summary: "Switch active FontStudio workspace tab",
    },
    CommandSpec {
        verb: "font.select",
        args: "<idx|id|name>",
        summary: "Select font from catalog by slot, id, or family",
    },
    CommandSpec {
        verb: "font.scroll",
        args: "<up|down|page_up|page_down|top|bottom>",
        summary: "Scroll font catalog sidebar list",
    },
    CommandSpec {
        verb: "search",
        args: "[QUERY]",
        summary: "Filter font catalog by query (empty to clear)",
    },
    CommandSpec {
        verb: "category",
        args: "<all|sans|serif|mono|display|system>",
        summary: "Filter font catalog by typeface category",
    },
    CommandSpec {
        verb: "favorite",
        args: "<toggle|on|off|filter>",
        summary: "Star selected font or toggle favorites filter",
    },
    CommandSpec {
        verb: "scan",
        args: "",
        summary: "Scan /sys/fonts and /home for .ttf/.otf files",
    },
    CommandSpec {
        verb: "preview",
        args: "text=<T> | preset=<en|kr|code|num> | theme=<dark|light|toggle>",
        summary: "Update specimen preview text, preset, or theme",
    },
    CommandSpec {
        verb: "size",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set base specimen size (12..48px)",
    },
    CommandSpec {
        verb: "kerning",
        args: "<+N|-N|=N> | pair=<AB> val=<N>",
        summary: "Adjust tracking (-4..12px) or pair kerning (-200..200u)",
    },
    CommandSpec {
        verb: "leading",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set specimen line height (100..220%)",
    },
    CommandSpec {
        verb: "reset_typo",
        args: "",
        summary: "Reset typography size, kerning, leading & text",
    },
    CommandSpec {
        verb: "compare",
        args: "<prev|next|swap|reset|name>",
        summary: "Control side-by-side compare font B",
    },
    CommandSpec {
        verb: "glyph.block",
        args: "<latin|latin1|greek|box|math|hangul|cjk>",
        summary: "Switch Unicode block in Glyph Inspector",
    },
    CommandSpec {
        verb: "glyph.select",
        args: "<U+XXXX|char|cell>",
        summary: "Inspect glyph by codepoint, char, or cell index",
    },
    CommandSpec {
        verb: "glyph.page",
        args: "<prev|next|N>",
        summary: "Paginate Unicode glyph canvas grid",
    },
    CommandSpec {
        verb: "metrics",
        args: "[U+XXXX]",
        summary: "Inspect SFNT font and glyph metrics into status",
    },
    CommandSpec {
        verb: "filename",
        args: "<STEM>",
        summary: "Set export output filename stem",
    },
    CommandSpec {
        verb: "export",
        args: "<pdf|svg|css|png> [stem=<NAME>]",
        summary: "Export specimen as PDF, SVG, CSS, or PNG",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available FontStudio commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full font, metrics, kerning & glyph status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FontStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    format_schema_json("fontstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Replay entries from `src` into `dst` (bridging `dispatch_semantic_act_logged` with domain logs).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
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
            if e.sensitive { "" } else { &e.detail },
        );
    }
}

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let sel = state.selected_font();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let tab_name = match state.active_tab {
        MainTab::Waterfall => "Waterfall",
        MainTab::Compare => "Compare",
        MainTab::Glyphs => "Glyphs",
        MainTab::Metadata => "Metadata",
    };
    let ctl_summary = format!(
        "{} ({}) | {} | {}px trk:{:+} | U+{:04X}",
        sel.sfnt.family,
        tab_name,
        state.category.label(),
        state.settings.base_size_px,
        state.settings.tracking_px,
        state.selected_cp
    );
    tree.app_control(l.app_control, "FontStudio Control", &ctl_summary);

    // 1. Toolbar Row 1
    tree.button(NID_SCAN, l.btn_scan, "Scan /sys/fonts", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export PDF Specimen", true, false);
    tree.button(NID_EXP_SVG, l.btn_exp_svg, "Export SVG Poster", true, false);
    tree.button(NID_EXP_CSS, l.btn_exp_css, "Export CSS @font-face", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG Specimen", true, false);
    tree.checkbox(
        NID_FAV_TOGGLE,
        l.btn_fav_toggle,
        "Favorite Selected Font",
        sel.favorite,
        true,
    );
    tree.checkbox(
        NID_PREVIEW_THEME,
        l.btn_theme,
        "Dark Preview Theme",
        state.settings.dark_preview,
        true,
    );
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Export Filename",
        &state.export_stem,
        state.focus == FocusArea::Filename,
    );

    // 2. Left Sidebar
    tree.textbox(
        NID_SEARCH,
        l.search_box,
        "Search Fonts",
        &state.search_query,
        state.focus == FocusArea::Search,
    );
    tree.button(
        NID_SEARCH_CLEAR,
        l.btn_search_clear,
        "Clear Search",
        !state.search_query.is_empty(),
        false,
    );
    tree.checkbox(
        NID_FAV_FILTER,
        l.btn_fav_filter,
        "Favorites Only",
        state.favorites_only,
        true,
    );
    for (i, &cat) in CategoryFilter::ALL.iter().enumerate() {
        tree.button(
            NID_CAT_BASE + i as u32,
            l.cat_btns[i],
            cat.label(),
            true,
            state.category == cat,
        );
    }

    let filtered = state.filtered_indices();
    let list_val = format!("{} shown / {} total", filtered.len(), state.fonts.len());
    tree.scrollarea(NID_FONT_LIST, l.font_list_rect, "Font Catalog", &list_val);

    for slot in 0..FONTS_VISIBLE {
        let Some(idx) = filtered.get(state.font_scroll + slot).copied() else {
            break;
        };
        let f = &state.fonts[idx];
        let val = format!(
            "{} | {} | W{} | {}g{}",
            f.sfnt.flavor.badge(),
            f.category.label(),
            f.sfnt.weight_class,
            f.sfnt.num_glyphs,
            if f.favorite { " [Star]" } else { "" }
        );
        tree.list_item_in(
            NID_FONT_ITEM_BASE + slot as u32,
            NID_FONT_LIST,
            l.font_rows[slot],
            &f.sfnt.family,
            &val,
            f.id == state.selected_id,
        );
    }

    tree.button(
        NID_FONT_PREV,
        l.btn_font_prev,
        "Scroll Fonts Up",
        state.font_scroll > 0,
        false,
    );
    tree.button(
        NID_FONT_NEXT,
        l.btn_font_next,
        "Scroll Fonts Down",
        state.font_scroll + FONTS_VISIBLE < filtered.len(),
        false,
    );

    // 3. Workspace Tabs
    tree.tab(
        NID_TAB_WATERFALL,
        l.tab_waterfall,
        "Waterfall",
        state.active_tab == MainTab::Waterfall,
        false,
    );
    tree.tab(
        NID_TAB_COMPARE,
        l.tab_compare,
        "Compare",
        state.active_tab == MainTab::Compare,
        false,
    );
    tree.tab(
        NID_TAB_GLYPHS,
        l.tab_glyphs,
        "Glyph Inspector",
        state.active_tab == MainTab::Glyphs,
        false,
    );
    tree.tab(
        NID_TAB_METADATA,
        l.tab_metadata,
        "Metadata",
        state.active_tab == MainTab::Metadata,
        false,
    );

    // 4. Active Tab Controls
    match state.active_tab {
        MainTab::Waterfall => {
            tree.textbox(
                NID_SAMPLE_TEXT,
                l.sample_box,
                "Sample Specimen Text",
                &state.settings.sample_text,
                state.focus == FocusArea::SampleText,
            );
            for (i, &preset) in PangramPreset::ALL.iter().enumerate() {
                tree.button(
                    NID_PRESET_BASE + i as u32,
                    l.preset_btns[i],
                    preset.label(),
                    true,
                    state.settings.sample_text == preset.text(),
                );
            }
            tree.button(
                NID_RESET_TYPO,
                l.btn_reset_typo,
                "Reset Typography",
                true,
                false,
            );

            let sz_val = format!("{}px", state.settings.base_size_px);
            tree.push(
                NID_SIZE_DEC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.base_size_px > 12 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_size_dec,
                "Font Size -",
                &sz_val,
            );
            tree.slider(
                NID_SLIDER_SIZE,
                l.slider_size,
                "Font Size Slider",
                &sz_val,
                true,
                false,
            );
            tree.push(
                NID_SIZE_INC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.base_size_px < 48 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_size_inc,
                "Font Size +",
                &sz_val,
            );
            let trk_val = format!("{:+}px", state.settings.tracking_px);
            tree.push(
                NID_TRACK_DEC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.tracking_px > -4 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_track_dec,
                "Tracking -",
                &trk_val,
            );
            tree.slider(
                NID_SLIDER_TRACKING,
                l.slider_tracking,
                "Kerning / Tracking Slider",
                &trk_val,
                true,
                false,
            );
            tree.push(
                NID_TRACK_INC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.tracking_px < 12 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_track_inc,
                "Tracking +",
                &trk_val,
            );
            let ld_val = format!("{}%", state.settings.line_height_pct);
            tree.push(
                NID_LEAD_DEC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.line_height_pct > 100 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_lead_dec,
                "Line Height -",
                &ld_val,
            );
            tree.slider(
                NID_SLIDER_LEADING,
                l.slider_leading,
                "Line Height Slider",
                &ld_val,
                true,
                false,
            );
            tree.push(
                NID_LEAD_INC,
                Role::Button,
                ST_VISIBLE
                    | ST_INTERACTIVE
                    | CAP_INVOKE
                    | if state.settings.line_height_pct < 220 {
                        ST_ENABLED
                    } else {
                        0
                    },
                l.btn_lead_inc,
                "Line Height +",
                &ld_val,
            );
            tree.button(
                NID_JUMP_COMPARE,
                l.btn_jump_compare,
                "Compare Selected Font",
                true,
                false,
            );
            tree.button(
                NID_JUMP_GLYPHS,
                l.btn_jump_glyphs,
                "Inspect Font Glyphs",
                true,
                false,
            );

            let wf_val = format!(
                "{} {} | {}px trk:{:+} lead:{}% | {}",
                sel.sfnt.family,
                sel.sfnt.subfamily,
                state.settings.base_size_px,
                state.settings.tracking_px,
                state.settings.line_height_pct,
                if state.settings.dark_preview {
                    "Dark"
                } else {
                    "Light"
                }
            );
            tree.canvas(
                NID_WATERFALL_DOC,
                l.waterfall_canvas,
                "Waterfall Specimen Preview Canvas",
                &wf_val,
                state.focus == FocusArea::Viewport,
            );
        }
        MainTab::Compare => {
            tree.textbox(
                NID_SAMPLE_TEXT,
                l.sample_box,
                "Sample Specimen Text",
                &state.settings.sample_text,
                state.focus == FocusArea::SampleText,
            );
            for (i, &preset) in PangramPreset::ALL.iter().enumerate() {
                tree.button(
                    NID_PRESET_BASE + i as u32,
                    l.preset_btns[i],
                    preset.label(),
                    true,
                    state.settings.sample_text == preset.text(),
                );
            }
            tree.button(
                NID_RESET_TYPO,
                l.btn_reset_typo,
                "Reset Typography",
                true,
                false,
            );
            tree.button(
                NID_CMP_PREV,
                l.btn_cmp_prev,
                "Previous Compare Font",
                true,
                false,
            );
            tree.button(
                NID_CMP_SWAP,
                l.btn_cmp_swap,
                "Swap Compare A/B",
                true,
                false,
            );
            tree.button(
                NID_CMP_NEXT,
                l.btn_cmp_next,
                "Next Compare Font",
                true,
                false,
            );
            tree.button(
                NID_CMP_RESET,
                l.btn_cmp_reset,
                "Reset Compare Pair",
                true,
                false,
            );
            tree.button(
                NID_CMP_TO_GLYPHS,
                l.btn_cmp_to_glyphs,
                "Open Glyph Inspector",
                true,
                false,
            );

            let cmp = state.compare_font();
            let dw = cmp.sfnt.weight_class as i32 - sel.sfnt.weight_class as i32;
            let dg = cmp.sfnt.num_glyphs as i32 - sel.sfnt.num_glyphs as i32;
            let val = format!(
                "A:{} (W{},{}g) vs B:{} (W{},{}g) dW:{:+} dG:{:+}",
                sel.sfnt.family,
                sel.sfnt.weight_class,
                sel.sfnt.num_glyphs,
                cmp.sfnt.family,
                cmp.sfnt.weight_class,
                cmp.sfnt.num_glyphs,
                dw,
                dg
            );
            tree.canvas(
                NID_COMPARE_DOC,
                l.cmp_diff_box,
                "Side-by-Side Font Compare Canvas",
                &val,
                state.focus == FocusArea::Viewport,
            );
        }
        MainTab::Glyphs => {
            for (i, &block) in UnicodeBlock::ALL.iter().enumerate() {
                tree.button(
                    NID_BLOCK_BASE + i as u32,
                    l.block_btns[i],
                    block.label(),
                    true,
                    state.glyph_block == block,
                );
            }
            let cps = state.current_block_codepoints();
            let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
            tree.button(
                NID_GLYPH_PREV,
                l.btn_glyph_prev,
                "Previous Glyph Page",
                state.glyph_page > 0,
                false,
            );
            tree.button(
                NID_GLYPH_NEXT,
                l.btn_glyph_next,
                "Next Glyph Page",
                state.glyph_page < max_page,
                false,
            );
            tree.button(
                NID_GLYPH_TO_WF,
                l.btn_glyph_to_wf,
                "Back to Waterfall",
                true,
                false,
            );
            tree.button(
                NID_GLYPH_TO_META,
                l.btn_glyph_to_meta,
                "View SFNT Metadata",
                true,
                false,
            );

            let grid_val = format!(
                "{} p.{}/{} ({} glyphs)",
                state.glyph_block.label(),
                state.glyph_page + 1,
                max_page + 1,
                cps.len()
            );
            tree.scrollarea(
                NID_GLYPH_GRID,
                l.glyph_grid_rect,
                "Unicode Glyph Grid",
                &grid_val,
            );

            let start = state.glyph_page * GLYPHS_PER_PAGE;
            for i in 0..GLYPHS_PER_PAGE {
                let Some(&cp) = cps.get(start + i) else {
                    break;
                };
                let ch_s = char::from_u32(cp)
                    .map(|c| format!("{}", c))
                    .unwrap_or_else(|| String::from("?"));
                let lbl = format!("U+{:04X} {}", cp, ch_s);
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
                if cp == state.selected_cp {
                    st |= ST_SELECTED;
                }
                tree.push_child(
                    NID_GLYPH_CELL_BASE + i as u32,
                    NID_GLYPH_GRID,
                    Role::Button,
                    st,
                    l.glyph_cells[i],
                    &lbl,
                    &format_utf8_bytes(cp),
                );
            }

            let d = sel.sfnt.glyph_detail(state.selected_cp);
            let doc_val = format!(
                "U+{:04X} GID:{} Adv:{} LSB:{} Ctr:{} UTF8:{} {}",
                d.codepoint,
                d.glyph_id,
                d.advance_width,
                d.lsb,
                d.contours,
                format_utf8_bytes(d.codepoint),
                format_html_entity(d.codepoint)
            );
            tree.canvas(
                NID_GLYPH_DOC,
                l.glyph_detail_rect,
                "Glyph Metrics & Outline Canvas",
                &doc_val,
                state.focus == FocusArea::Viewport,
            );
        }
        MainTab::Metadata => {
            tree.list(
                NID_META_COV_LIST,
                l.meta_cov_panel,
                "Script Coverage",
                &format!("{} mapped codepoints", sel.sfnt.mapped_codepoint_count),
            );
            for (i, &block) in UnicodeBlock::ALL.iter().enumerate() {
                let pct = sel.sfnt.coverage.pct(block);
                let cnt = sel.sfnt.coverage.count(block);
                let lbl = format!("Inspect {} Glyphs", block.label());
                let val = format!("{}% ({})", pct, cnt);
                tree.push_child(
                    NID_META_COV_BASE + i as u32,
                    NID_META_COV_LIST,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT,
                    l.meta_cov_rows[i],
                    &lbl,
                    &val,
                );
            }
            let meta_val = format!(
                "{} | {} | UPM:{} Asc:{} Desc:{} W:{} Mono:{} Glyphs:{}",
                sel.sfnt.full_name,
                sel.sfnt.version,
                sel.sfnt.units_per_em,
                sel.sfnt.ascender,
                sel.sfnt.descender,
                sel.sfnt.weight_class,
                if sel.sfnt.is_monospace { "Y" } else { "N" },
                sel.sfnt.num_glyphs
            );
            tree.document(
                NID_META_DOC,
                l.meta_left_rect,
                "SFNT Font Metadata",
                &meta_val,
                state.focus == FocusArea::Viewport,
            );
            let tbl_val = format!(
                "{} SFNT tables | cmap fmt {}",
                sel.sfnt.tables.len(),
                sel.sfnt.cmap_format
            );
            tree.panel(
                NID_META_TABLES,
                l.meta_tables_rect,
                "SFNT Table Directory",
                &tbl_val,
            );
        }
    }

    // 5. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

fn parse_codepoint_arg(raw: &str) -> Option<u32> {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix("U+").or_else(|| s.strip_prefix("u+")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    let mut chars = s.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if !ch.is_ascii_digit() {
            return Some(ch as u32);
        }
    }
    None
}

fn parse_block_arg(raw: &str) -> Option<UnicodeBlock> {
    let s = raw.trim();
    if verb_eq(s, "latin") || verb_eq(s, "basic") || verb_eq(s, "basic_latin") || s == "0" {
        return Some(UnicodeBlock::BasicLatin);
    }
    if verb_eq(s, "latin1") || verb_eq(s, "latin-1") || s == "1" {
        return Some(UnicodeBlock::Latin1);
    }
    if verb_eq(s, "greek") || verb_eq(s, "cyrillic") || verb_eq(s, "greek_cyrillic") || s == "2" {
        return Some(UnicodeBlock::GreekCyrillic);
    }
    if verb_eq(s, "box") || verb_eq(s, "box_drawing") || s == "3" {
        return Some(UnicodeBlock::BoxDrawing);
    }
    if verb_eq(s, "math") || verb_eq(s, "symbols") || s == "4" {
        return Some(UnicodeBlock::MathSymbols);
    }
    if verb_eq(s, "hangul") || verb_eq(s, "korean") || s == "5" {
        return Some(UnicodeBlock::Hangul);
    }
    if verb_eq(s, "cjk") || s == "6" {
        return Some(UnicodeBlock::Cjk);
    }
    None
}

fn handle_command(state: &mut AppState, fs: &mut impl FsBackend, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        state
            .sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "fontstudio", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tab") {
        let next = if verb_eq(args, "waterfall") || args == "0" || args == "1" {
            Some(MainTab::Waterfall)
        } else if verb_eq(args, "compare") || args == "2" {
            Some(MainTab::Compare)
        } else if verb_eq(args, "glyphs") || verb_eq(args, "glyph") || args == "3" {
            Some(MainTab::Glyphs)
        } else if verb_eq(args, "metadata") || verb_eq(args, "meta") || args == "4" {
            Some(MainTab::Metadata)
        } else {
            None
        };
        let Some(t) = next else {
            state
                .sem_log
                .log_error(now_ms(), NID_APP_CTL, "tab", args, "unknown tab");
            return SemanticOutcome::Unsupported;
        };
        state.active_tab = t;
        if t == MainTab::Glyphs {
            state.sync_selected_glyph();
        }
        state.status = format!("Switched to {:?} view", t);
        state
            .sem_log
            .log_state(now_ms(), "tab", args, "selected");
        SemanticOutcome::Ok
    } else if verb_eq(verb, "font.select") {
        let spec = parse_kv_arg(args, "name")
            .or_else(|| parse_kv_arg(args, "id"))
            .unwrap_or(args)
            .trim();
        if spec.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(n) = spec.parse::<usize>() {
            if let Some(idx) = state.font_index_for_slot(n) {
                state.select_font_index(idx);
                return SemanticOutcome::Ok;
            }
            if let Some(pos) = state.fonts.iter().position(|f| f.id as usize == n) {
                state.select_font_index(pos);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        let low = spec.to_ascii_lowercase();
        if let Some(pos) = state
            .fonts
            .iter()
            .position(|f| f.sfnt.family.to_ascii_lowercase().contains(&low))
        {
            state.select_font_index(pos);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "font.scroll") {
        if state.scroll_fonts_arg(args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "q").unwrap_or(args);
        state.set_search(q);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "category") {
        let cat = if verb_eq(args, "all") {
            Some(CategoryFilter::All)
        } else if verb_eq(args, "sans") {
            Some(CategoryFilter::Sans)
        } else if verb_eq(args, "serif") {
            Some(CategoryFilter::Serif)
        } else if verb_eq(args, "mono") {
            Some(CategoryFilter::Mono)
        } else if verb_eq(args, "display") {
            Some(CategoryFilter::Display)
        } else if verb_eq(args, "system") {
            Some(CategoryFilter::System)
        } else {
            None
        };
        let Some(c) = cat else {
            return SemanticOutcome::Unsupported;
        };
        state.set_category(c);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "favorite") {
        if args.is_empty() || verb_eq(args, "toggle") {
            state.toggle_favorite_selected();
            SemanticOutcome::Ok
        } else if verb_eq(args, "on") {
            if !state.selected_font().favorite {
                state.toggle_favorite_selected();
            }
            SemanticOutcome::Ok
        } else if verb_eq(args, "off") {
            if state.selected_font().favorite {
                state.toggle_favorite_selected();
            }
            SemanticOutcome::Ok
        } else if verb_eq(args, "filter") {
            state.toggle_favorites_filter();
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scan") {
        state.scan_fonts(fs);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "preview") {
        let mut applied = false;
        if let Some(txt) = parse_kv_arg(args, "text") {
            state.settings.sample_text = String::from(txt);
            state.status = String::from("Updated sample specimen text");
            applied = true;
        }
        if let Some(preset) = parse_kv_arg(args, "preset") {
            let p = if verb_eq(preset, "en") || verb_eq(preset, "english") {
                Some(PangramPreset::English)
            } else if verb_eq(preset, "kr") || verb_eq(preset, "korean") {
                Some(PangramPreset::Korean)
            } else if verb_eq(preset, "code") {
                Some(PangramPreset::Code)
            } else if verb_eq(preset, "num") || verb_eq(preset, "numbers") {
                Some(PangramPreset::Numbers)
            } else {
                None
            };
            let Some(p) = p else {
                return SemanticOutcome::Unsupported;
            };
            state.apply_preset(p);
            applied = true;
        }
        if let Some(theme) = parse_kv_arg(args, "theme") {
            if verb_eq(theme, "toggle") {
                state.toggle_preview_theme();
            } else if verb_eq(theme, "dark") {
                state.settings.dark_preview = true;
                state.status = String::from("Preview theme: Dark");
            } else if verb_eq(theme, "light") {
                state.settings.dark_preview = false;
                state.status = String::from("Preview theme: Light Paper");
            } else {
                return SemanticOutcome::Unsupported;
            }
            applied = true;
        }
        if !applied && !args.is_empty() && !args.contains('=') {
            state.settings.sample_text = String::from(args);
            state.status = String::from("Updated sample specimen text");
            applied = true;
        }
        if applied {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "size") {
        let Some(next) = parse_adjust_delta(args, state.settings.base_size_px as i32, 4, 12, 48)
        else {
            return SemanticOutcome::Unsupported;
        };
        state.set_size_px(next as u16);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "kerning") {
        if let Some(pair) = parse_kv_arg(args, "pair") {
            let mut chs = pair.chars();
            let (Some(l), Some(r)) = (chs.next(), chs.next()) else {
                return SemanticOutcome::Unsupported;
            };
            let val_s = parse_kv_arg(args, "val")
                .or_else(|| parse_kv_arg(args, "value"))
                .unwrap_or("")
                .trim();
            let cur = state.kerning_pair(l, r) as i32;
            let next = if val_s.eq_ignore_ascii_case("inc")
                || val_s.eq_ignore_ascii_case("dec")
                || val_s.eq_ignore_ascii_case("min")
                || val_s.eq_ignore_ascii_case("max")
                || val_s.starts_with('=')
            {
                match parse_adjust_delta(val_s, cur, 5, -200, 200) {
                    Some(v) => v,
                    None => return SemanticOutcome::Unsupported,
                }
            } else if let Ok(v) = val_s.parse::<i32>() {
                v.clamp(-200, 200)
            } else {
                return SemanticOutcome::Unsupported;
            };
            state.set_kerning_pair(l, r, next as i16);
            return SemanticOutcome::Ok;
        }
        let Some(next) =
            parse_adjust_delta(args, state.settings.tracking_px as i32, 1, -4, 12)
        else {
            return SemanticOutcome::Unsupported;
        };
        state.set_tracking_px(next as i8);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "leading") {
        let Some(next) =
            parse_adjust_delta(args, state.settings.line_height_pct as i32, 10, 100, 220)
        else {
            return SemanticOutcome::Unsupported;
        };
        state.set_leading_pct(next as u16);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "reset_typo") {
        state.reset_typography();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "compare") {
        if verb_eq(args, "prev") {
            state.cycle_compare_font(-1);
            SemanticOutcome::Ok
        } else if verb_eq(args, "next") {
            state.cycle_compare_font(1);
            SemanticOutcome::Ok
        } else if verb_eq(args, "swap") {
            state.swap_compare_fonts();
            SemanticOutcome::Ok
        } else if verb_eq(args, "reset") {
            state.compare_id = state
                .fonts
                .iter()
                .find(|f| f.id != state.selected_id)
                .map(|f| f.id)
                .unwrap_or(state.selected_id);
            state.status = String::from("Reset compare pair");
            SemanticOutcome::Ok
        } else if !args.is_empty() {
            let low = args.to_ascii_lowercase();
            if let Some(f) = state
                .fonts
                .iter()
                .find(|f| f.sfnt.family.to_ascii_lowercase().contains(&low))
            {
                let fam = f.sfnt.family.clone();
                state.compare_id = f.id;
                state.active_tab = MainTab::Compare;
                state.status = format!("Compare Font B: {fam}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "glyph.block") {
        let Some(blk) = parse_block_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.active_tab = MainTab::Glyphs;
        state.set_glyph_block(blk);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "glyph.select") {
        if let Some(cp) = parse_codepoint_arg(args) {
            state.active_tab = MainTab::Glyphs;
            return if state.select_codepoint(cp) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            };
        }
        let Ok(cell) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if cell >= GLYPHS_PER_PAGE {
            return SemanticOutcome::Unsupported;
        }
        state.active_tab = MainTab::Glyphs;
        state.select_glyph_cell(cell);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "glyph.page") {
        state.active_tab = MainTab::Glyphs;
        if verb_eq(args, "prev") || verb_eq(args, "up") {
            state.glyph_page_step(-1);
            SemanticOutcome::Ok
        } else if verb_eq(args, "next") || verb_eq(args, "down") {
            state.glyph_page_step(1);
            SemanticOutcome::Ok
        } else if let Ok(p) = args.trim().parse::<usize>() {
            let cps = state.current_block_codepoints();
            let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
            state.glyph_page = p.min(max_page);
            if let Some(&first) = cps.get(state.glyph_page * GLYPHS_PER_PAGE) {
                state.selected_cp = first;
            }
            state.status = format!("Glyph page {}/{}", state.glyph_page + 1, max_page + 1);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "metrics") {
        if !args.is_empty() {
            if let Some(cp) = parse_codepoint_arg(args) {
                let _ = state.select_codepoint(cp);
            }
        }
        state.status = state.metrics_summary();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "filename") {
        if args.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_export_stem(args);
        state.status = format!("Export filename set to {}", state.export_stem);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        if let Some(stem) = parse_kv_arg(args, "stem") {
            state.set_export_stem(stem);
        }
        let (fmt, _) = parse_command_line(args);
        let fmt = parse_kv_arg(args, "format").unwrap_or(fmt);
        let res = if verb_eq(fmt, "pdf") {
            state.export_pdf(fs)
        } else if verb_eq(fmt, "svg") {
            state.export_svg(fs)
        } else if verb_eq(fmt, "css") {
            state.export_css(fs)
        } else if verb_eq(fmt, "png") {
            state.export_png(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        match res {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                state.status = format!("Export {fmt} failed: {e}");
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "help") {
        let verbs: String = COMMANDS
            .iter()
            .take(10)
            .map(|c| c.verb)
            .collect::<alloc::vec::Vec<_>>()
            .join(", ");
        state.status = format!("Commands ({}): {verbs}...", COMMANDS.len());
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let l = crate::engine::layout();
        let json = schema_json(state, &l);
        state.status = format!(
            "Schema v3: {} cmds, {} B (<= 8192 B)",
            COMMANDS.len(),
            json.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        state.status = format!(
            "{} | {}px trk:{:+} lead:{}% | log:{}",
            state.metrics_summary(),
            state.settings.base_size_px,
            state.settings.tracking_px,
            state.settings.line_height_pct,
            state.sem_log.len()
        );
        SemanticOutcome::Ok
    } else {
        state
            .sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.unknown", verb, "unsupported verb");
        SemanticOutcome::Unsupported
    }
}

pub fn handle_semantic_act(
    state: &mut AppState,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(state, fs, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => handle_command(state, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCAN => match action {
            SemanticAction::Invoke => {
                state.scan_fonts(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("PDF export failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_SVG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_svg(fs) {
                    state.status = format!("SVG export failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_CSS => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_css(fs) {
                    state.status = format!("CSS export failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("PNG export failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FAV_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_favorite_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREVIEW_THEME => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_preview_theme();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Filename;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_export_stem(v);
                state.status = format!("Export filename set to {}", state.export_stem);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEARCH => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_search(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEARCH_CLEAR => match action {
            SemanticAction::Invoke => {
                state.set_search("");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FAV_FILTER => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_favorites_filter();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CAT_BASE..NID_CAT_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_CAT_BASE) as usize;
                state.set_category(CategoryFilter::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FONT_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if state.scroll_fonts_arg(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FONT_ITEM_BASE..NID_FONT_ITEM_BASE + FONTS_VISIBLE as u32).contains(&id) => {
            let slot = (id - NID_FONT_ITEM_BASE) as usize;
            let Some(idx) = state.font_index_for_slot(slot) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_font_index(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    state.toggle_favorite_index(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => {
                    if state.scroll_fonts_arg(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_FONT_PREV => match action {
            SemanticAction::Invoke => {
                state.font_scroll = state.font_scroll.saturating_sub(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FONT_NEXT => match action {
            SemanticAction::Invoke => {
                let max_s = state.filtered_indices().len().saturating_sub(FONTS_VISIBLE);
                state.font_scroll = (state.font_scroll + 1).min(max_s);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_WATERFALL => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.active_tab = MainTab::Waterfall;
                state.status = String::from("Switched to Waterfall Specimen view");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_COMPARE => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.active_tab = MainTab::Compare;
                state.status = String::from("Switched to Side-by-Side Compare view");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_GLYPHS => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
                state.status = String::from("Switched to Unicode Glyph Inspector");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TAB_METADATA => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.active_tab = MainTab::Metadata;
                state.status = String::from("Switched to SFNT Metadata Inspector");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAMPLE_TEXT if matches!(state.active_tab, MainTab::Waterfall | MainTab::Compare) => {
            match action {
                SemanticAction::Focus => {
                    state.focus = FocusArea::SampleText;
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(v) => {
                    state.settings.sample_text = String::from(v);
                    state.status = String::from("Updated sample specimen text");
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if matches!(state.active_tab, MainTab::Waterfall | MainTab::Compare)
            && (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_PRESET_BASE) as usize;
                    state.apply_preset(PangramPreset::ALL[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_RESET_TYPO if matches!(state.active_tab, MainTab::Waterfall | MainTab::Compare) => {
            match action {
                SemanticAction::Invoke => {
                    state.reset_typography();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_SLIDER_SIZE if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(next) =
                    parse_adjust_delta(arg, state.settings.base_size_px as i32, 4, 12, 48)
                else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_size_px(next as u16);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLIDER_TRACKING if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(next) =
                    parse_adjust_delta(arg, state.settings.tracking_px as i32, 1, -4, 12)
                else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_tracking_px(next as i8);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLIDER_LEADING if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(next) =
                    parse_adjust_delta(arg, state.settings.line_height_pct as i32, 10, 100, 220)
                else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_leading_pct(next as u16);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SIZE_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_size(-4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SIZE_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_size(4);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACK_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_tracking(-1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACK_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_tracking(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEAD_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_leading(-10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEAD_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.step_leading(10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JUMP_COMPARE if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.active_tab = MainTab::Compare;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JUMP_GLYPHS if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_PREV if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => {
                state.cycle_compare_font(-1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_SWAP if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => {
                state.swap_compare_fonts();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_NEXT if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => {
                state.cycle_compare_font(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_RESET if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => {
                state.compare_id = state
                    .fonts
                    .iter()
                    .find(|f| f.id != state.selected_id)
                    .map(|f| f.id)
                    .unwrap_or(state.selected_id);
                state.status = String::from("Reset compare pair");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_TO_GLYPHS if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => {
                state.active_tab = MainTab::Glyphs;
                state.sync_selected_glyph();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.active_tab == MainTab::Glyphs
            && (NID_BLOCK_BASE..NID_BLOCK_BASE + 7).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_BLOCK_BASE) as usize;
                    state.set_glyph_block(UnicodeBlock::ALL[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_GLYPH_GRID if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") || s.eq_ignore_ascii_case("page_up") {
                    state.glyph_page_step(-1);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") || s.eq_ignore_ascii_case("page_down") {
                    state.glyph_page_step(1);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("top") {
                    state.glyph_page = 0;
                    state.sync_selected_glyph();
                    SemanticOutcome::Ok
                } else {
                    let cps = state.current_block_codepoints();
                    let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
                    if let Some(next) = parse_adjust_delta(s, state.glyph_page as i32, 1, 0, max_page as i32) {
                        state.glyph_page = next as usize;
                        state.sync_selected_glyph();
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
            }
            SemanticAction::Focus => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_PREV if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => {
                state.glyph_page_step(-1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_NEXT if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => {
                state.glyph_page_step(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_TO_WF if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => {
                state.active_tab = MainTab::Waterfall;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_TO_META if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => {
                state.active_tab = MainTab::Metadata;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if state.active_tab == MainTab::Glyphs
            && (NID_GLYPH_CELL_BASE..NID_GLYPH_CELL_BASE + GLYPHS_PER_PAGE as u32).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    let cell = (id - NID_GLYPH_CELL_BASE) as usize;
                    state.select_glyph_cell(cell);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if state.active_tab == MainTab::Metadata
            && (NID_META_COV_BASE..NID_META_COV_BASE + 7).contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_META_COV_BASE) as usize;
                    state.active_tab = MainTab::Glyphs;
                    state.set_glyph_block(UnicodeBlock::ALL[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_WATERFALL_DOC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => handle_command(state, fs, cmd),
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if s.eq_ignore_ascii_case("up") {
                    state.step_size(4);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("down") {
                    state.step_size(-4);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_COMPARE_DOC if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => handle_command(state, fs, cmd),
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
                    state.cycle_compare_font(-1);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
                    state.cycle_compare_font(1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_DOC if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => handle_command(state, fs, cmd),
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
                    state.glyph_page_step(-1);
                    SemanticOutcome::Ok
                } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
                    state.glyph_page_step(1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_META_DOC if state.active_tab == MainTab::Metadata => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(_) => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
