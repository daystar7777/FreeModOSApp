//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for FontStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Exposes 37..57 labeled interactive controls per tab (<= 96 total nodes), unique non-zero IDs,
//! in-bounds rects, and full agentic/accessibility control over font catalog browsing, search,
//! categories, favorites, waterfall/compare/glyph/metadata views, pangram presets, typography
//! sliders, `/sys/fonts` scanning, and PDF/SVG/CSS/PNG specimen exports.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::engine::{
    AppState, CategoryFilter, FocusArea, Layout, MainTab, PangramPreset, FONTS_VISIBLE,
    GLYPHS_PER_PAGE,
};
use crate::sfnt::{format_html_entity, format_utf8_bytes, UnicodeBlock};

// ============================================================================
// Stable Semantic Node IDs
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

// Waterfall Controls (70..=79)
pub const NID_SIZE_DEC: u32 = 70;
pub const NID_SIZE_INC: u32 = 71;
pub const NID_TRACK_DEC: u32 = 72;
pub const NID_TRACK_INC: u32 = 73;
pub const NID_LEAD_DEC: u32 = 74;
pub const NID_LEAD_INC: u32 = 75;
pub const NID_JUMP_COMPARE: u32 = 76;
pub const NID_JUMP_GLYPHS: u32 = 77;
pub const NID_WATERFALL_DOC: u32 = 78;

// Compare Controls (80..=89)
pub const NID_CMP_PREV: u32 = 80;
pub const NID_CMP_SWAP: u32 = 81;
pub const NID_CMP_NEXT: u32 = 82;
pub const NID_CMP_RESET: u32 = 83;
pub const NID_CMP_TO_GLYPHS: u32 = 84;
pub const NID_COMPARE_DOC: u32 = 85;

// Glyph Inspector Controls (90..=129)
pub const NID_BLOCK_BASE: u32 = 90; // 90..=96 (7 Unicode blocks)
pub const NID_GLYPH_PREV: u32 = 97;
pub const NID_GLYPH_NEXT: u32 = 98;
pub const NID_GLYPH_TO_WF: u32 = 99;
pub const NID_GLYPH_TO_META: u32 = 100;
pub const NID_GLYPH_CELL_BASE: u32 = 105; // 105..=120 (16 visible cells)
pub const NID_GLYPH_DOC: u32 = 122;

// Metadata Controls (130..=145)
pub const NID_META_COV_BASE: u32 = 130; // 130..=136 (7 script coverage jump buttons)
pub const NID_META_DOC: u32 = 138;
pub const NID_META_TABLES: u32 = 139;

// Status Bar (150)
pub const NID_STATUS: u32 = 150;

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let sel = state.selected_font();

    // 1. Toolbar Row 1
    tree.button(NID_SCAN, l.btn_scan, "Scan /sys/fonts", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export PDF Specimen", true, false);
    tree.button(NID_EXP_SVG, l.btn_exp_svg, "Export SVG Poster", true, false);
    tree.button(NID_EXP_CSS, l.btn_exp_css, "Export CSS @font-face", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export PNG Specimen", true, false);
    tree.checkbox(NID_FAV_TOGGLE, l.btn_fav_toggle, "Favorite Selected Font", sel.favorite, true);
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
    tree.list(NID_FONT_LIST, l.font_list_rect, "Font Catalog", &list_val);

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
        tree.list_item(
            NID_FONT_ITEM_BASE + slot as u32,
            l.font_rows[slot],
            &f.sfnt.family,
            &val,
            f.id == state.selected_id,
        );
    }

    tree.button(NID_FONT_PREV, l.btn_font_prev, "Scroll Fonts Up", state.font_scroll > 0, false);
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
            tree.button(NID_RESET_TYPO, l.btn_reset_typo, "Reset Typography", true, false);

            let sz_val = format!("{}px", state.settings.base_size_px);
            tree.push(
                NID_SIZE_DEC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.base_size_px > 12 { ST_ENABLED } else { 0 },
                l.btn_size_dec,
                "Font Size -",
                &sz_val,
            );
            tree.push(
                NID_SIZE_INC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.base_size_px < 48 { ST_ENABLED } else { 0 },
                l.btn_size_inc,
                "Font Size +",
                &sz_val,
            );
            let trk_val = format!("{:+}px", state.settings.tracking_px);
            tree.push(
                NID_TRACK_DEC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.tracking_px > -4 { ST_ENABLED } else { 0 },
                l.btn_track_dec,
                "Tracking -",
                &trk_val,
            );
            tree.push(
                NID_TRACK_INC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.tracking_px < 12 { ST_ENABLED } else { 0 },
                l.btn_track_inc,
                "Tracking +",
                &trk_val,
            );
            let ld_val = format!("{}%", state.settings.line_height_pct);
            tree.push(
                NID_LEAD_DEC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.line_height_pct > 100 { ST_ENABLED } else { 0 },
                l.btn_lead_dec,
                "Line Height -",
                &ld_val,
            );
            tree.push(
                NID_LEAD_INC,
                Role::Button,
                ST_VISIBLE | ST_INTERACTIVE | if state.settings.line_height_pct < 220 { ST_ENABLED } else { 0 },
                l.btn_lead_inc,
                "Line Height +",
                &ld_val,
            );
            tree.button(NID_JUMP_COMPARE, l.btn_jump_compare, "Compare Selected Font", true, false);
            tree.button(NID_JUMP_GLYPHS, l.btn_jump_glyphs, "Inspect Font Glyphs", true, false);

            let wf_val = format!(
                "{} {} | {}px trk:{:+} lead:{}% | {}",
                sel.sfnt.family,
                sel.sfnt.subfamily,
                state.settings.base_size_px,
                state.settings.tracking_px,
                state.settings.line_height_pct,
                if state.settings.dark_preview { "Dark" } else { "Light" }
            );
            tree.document(
                NID_WATERFALL_DOC,
                l.waterfall_canvas,
                "Waterfall Specimen Preview",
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
            tree.button(NID_RESET_TYPO, l.btn_reset_typo, "Reset Typography", true, false);
            tree.button(NID_CMP_PREV, l.btn_cmp_prev, "Previous Compare Font", true, false);
            tree.button(NID_CMP_SWAP, l.btn_cmp_swap, "Swap Compare A/B", true, false);
            tree.button(NID_CMP_NEXT, l.btn_cmp_next, "Next Compare Font", true, false);
            tree.button(NID_CMP_RESET, l.btn_cmp_reset, "Reset Compare Pair", true, false);
            tree.button(NID_CMP_TO_GLYPHS, l.btn_cmp_to_glyphs, "Open Glyph Inspector", true, false);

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
            tree.document(
                NID_COMPARE_DOC,
                l.cmp_diff_box,
                "Side-by-Side Font Comparison",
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
            tree.button(NID_GLYPH_PREV, l.btn_glyph_prev, "Previous Glyph Page", state.glyph_page > 0, false);
            tree.button(NID_GLYPH_NEXT, l.btn_glyph_next, "Next Glyph Page", state.glyph_page < max_page, false);
            tree.button(NID_GLYPH_TO_WF, l.btn_glyph_to_wf, "Back to Waterfall", true, false);
            tree.button(NID_GLYPH_TO_META, l.btn_glyph_to_meta, "View SFNT Metadata", true, false);

            let start = state.glyph_page * GLYPHS_PER_PAGE;
            for i in 0..GLYPHS_PER_PAGE {
                let Some(&cp) = cps.get(start + i) else {
                    break;
                };
                let ch_s = char::from_u32(cp)
                    .map(|c| format!("{}", c))
                    .unwrap_or_else(|| String::from("?"));
                let lbl = format!("U+{:04X} {}", cp, ch_s);
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
                if cp == state.selected_cp {
                    st |= ST_SELECTED;
                }
                tree.push(
                    NID_GLYPH_CELL_BASE + i as u32,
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
            tree.document(
                NID_GLYPH_DOC,
                l.glyph_detail_rect,
                "Selected Glyph Metrics",
                &doc_val,
                state.focus == FocusArea::Viewport,
            );
        }
        MainTab::Metadata => {
            for (i, &block) in UnicodeBlock::ALL.iter().enumerate() {
                let pct = sel.sfnt.coverage.pct(block);
                let cnt = sel.sfnt.coverage.count(block);
                let lbl = format!("Inspect {} Glyphs", block.label());
                let val = format!("{}% ({})", pct, cnt);
                tree.push(
                    NID_META_COV_BASE + i as u32,
                    Role::Button,
                    ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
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
            let tbl_val = format!("{} SFNT tables | cmap fmt {}", sel.sfnt.tables.len(), sel.sfnt.cmap_format);
            tree.panel(NID_META_TABLES, l.meta_tables_rect, "SFNT Table Directory", &tbl_val);
        }
    }

    // 5. Status Bar
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

pub fn handle_semantic_act(
    state: &mut AppState,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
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
        NID_SIZE_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_size(-4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SIZE_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_size(4); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACK_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_tracking(-1); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACK_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_tracking(1); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEAD_DEC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_leading(-10); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LEAD_INC if state.active_tab == MainTab::Waterfall => match action {
            SemanticAction::Invoke => { state.step_leading(10); SemanticOutcome::Ok }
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
            SemanticAction::Invoke => { state.cycle_compare_font(-1); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_SWAP if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => { state.swap_compare_fonts(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMP_NEXT if state.active_tab == MainTab::Compare => match action {
            SemanticAction::Invoke => { state.cycle_compare_font(1); SemanticOutcome::Ok }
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
        id if state.active_tab == MainTab::Glyphs && (NID_BLOCK_BASE..NID_BLOCK_BASE + 7).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    let idx = (id - NID_BLOCK_BASE) as usize;
                    state.set_glyph_block(UnicodeBlock::ALL[idx]);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_GLYPH_PREV if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => { state.glyph_page_step(-1); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GLYPH_NEXT if state.active_tab == MainTab::Glyphs => match action {
            SemanticAction::Invoke => { state.glyph_page_step(1); SemanticOutcome::Ok }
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
        NID_WATERFALL_DOC | NID_COMPARE_DOC | NID_GLYPH_DOC | NID_META_DOC => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Viewport;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
