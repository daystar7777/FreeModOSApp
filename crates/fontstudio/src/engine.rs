//! Pure-Rust state machine, 6 built-in specimen profiles, `/sys/fonts` & `/home` disk scanner,
//! deterministic 900x600 layout geometry, hit-testing, and export dispatcher for FontStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use gui_core::Rect;
use studio_io::FsBackend;

/// Monotonic millisecond timestamp usable on both bare-metal FreeModOS and host tests.
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use core::sync::atomic::{AtomicU64, Ordering};
        static HOST_MS: AtomicU64 = AtomicU64::new(1000);
        HOST_MS.fetch_add(17, Ordering::Relaxed)
    }
}

use crate::export::{
    export_css_fontface, export_pdf_specimen, export_png_specimen, export_svg_specimen,
    SpecimenSettings,
};
use crate::sfnt::{
    compute_coverage, parse_sfnt, CmapRange, FontCategory, FontFlavor, ParsedSfnt, TableRecord,
    UnicodeBlock,
};

pub const WIN_X: i32 = 56;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const FONTS_VISIBLE: usize = 8;
pub const GLYPHS_PER_PAGE: usize = 16; // 4 x 4 grid
pub const MAX_FONT_FILE_BYTES: usize = 8 * 1024 * 1024;

/// Returns 6 strictly increasing waterfall specimen sizes anchored around `base` (12..=48px).
/// For the default `base = 16`, yields `[12, 14, 16, 20, 24, 32]`.
pub fn waterfall_sizes(base: u16) -> [u16; 6] {
    let b = base.clamp(12, 48);
    let top = b.saturating_add(16).clamp(28, 48);
    if b <= 24 {
        [12, 14, 16, 20, 24, top]
    } else if b < top {
        [12, 16, 20, 24, b, top]
    } else {
        [12, 16, 20, 24, 32, 48]
    }
}

/// Computes integer-scaled target `(width, height)` when upscaling from `actual_px` to `target_px`.
pub fn compute_scaled_dims(src_w: i32, src_h: i32, actual_px: u16, target_px: u16) -> (i32, i32) {
    let ap = (actual_px as i32).max(1);
    let tp = (target_px as i32).max(ap);
    let dst_w = ((src_w.max(1) * tp + ap / 2) / ap).max(1);
    let dst_h = ((src_h.max(1) * tp + ap / 2) / ap).max(1);
    (dst_w, dst_h)
}

/// UTF-8-safe pixel-width truncation with `".."` suffix so `measure(result) <= max_w`.
pub fn fit_ellipsis_with<F: FnMut(&str) -> i32>(
    text: &str,
    max_w: i32,
    mut measure: F,
) -> String {
    if max_w <= 0 || text.is_empty() {
        return String::new();
    }
    if measure(text) <= max_w {
        return String::from(text);
    }
    if measure("..") > max_w {
        return String::new();
    }
    let ends: Vec<usize> = text
        .char_indices()
        .map(|(i, ch)| i + ch.len_utf8())
        .collect();
    let mut lo = 0usize;
    let mut hi = ends.len();
    let mut best = 0usize;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let prefix = text[..ends[mid - 1]].trim_end();
        let cand = format!("{prefix}..");
        if measure(&cand) <= max_w {
            best = mid;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if best == 0 {
        String::from("..")
    } else {
        let prefix = text[..ends[best - 1]].trim_end();
        format!("{prefix}..")
    }
}

/// Pure-integer Q8 fixed-point bilinear alpha sampler over a 32-bpp grayscale-on-black scratch buffer.
/// When `sharpen` is true (2x..4x glyph upscaling), applies a gentle contrast ramp [32..224] -> [0..255]
/// to keep diagonal edges crisp without staircasing or dropping thin strokes.
#[allow(clippy::too_many_arguments)]
pub fn sample_alpha_bilinear(
    buf: &[u8],
    src_w: i32,
    src_h: i32,
    dx: i32,
    dy: i32,
    dst_w: i32,
    dst_h: i32,
    sharpen: bool,
) -> u8 {
    if src_w <= 0 || src_h <= 0 || dst_w <= 0 || dst_h <= 0 {
        return 0;
    }
    let max_fx = ((src_w - 1) as i64) * 256;
    let max_fy = ((src_h - 1) as i64) * 256;
    let fx = (((2 * dx as i64 + 1) * (src_w as i64) * 128) / (dst_w as i64) - 128).clamp(0, max_fx);
    let fy = (((2 * dy as i64 + 1) * (src_h as i64) * 128) / (dst_h as i64) - 128).clamp(0, max_fy);
    let sx0 = (fx >> 8) as usize;
    let sy0 = (fy >> 8) as usize;
    let sx1 = (sx0 + 1).min((src_w - 1) as usize);
    let sy1 = (sy0 + 1).min((src_h - 1) as usize);
    let wx = (fx & 255) as u32;
    let wy = (fy & 255) as u32;
    let sw = src_w as usize;

    let px_alpha = |x: usize, y: usize| -> u32 {
        let off = (y * sw + x) * 4;
        buf[off].max(buf[off + 1]).max(buf[off + 2]) as u32
    };
    let a00 = px_alpha(sx0, sy0);
    let a10 = px_alpha(sx1, sy0);
    let a01 = px_alpha(sx0, sy1);
    let a11 = px_alpha(sx1, sy1);

    let top = a00 * (256 - wx) + a10 * wx;
    let bot = a01 * (256 - wx) + a11 * wx;
    let raw = ((top * (256 - wy) + bot * wy + 32_768) >> 16).min(255);
    if !sharpen {
        return raw as u8;
    }
    if raw <= 32 {
        0
    } else if raw >= 224 {
        255
    } else {
        (((raw - 32) * 255 + 96) / 192).min(255) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Waterfall,
    Compare,
    Glyphs,
    Metadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryFilter {
    All,
    Sans,
    Serif,
    Mono,
    Display,
    System,
}

impl CategoryFilter {
    pub const ALL: [CategoryFilter; 6] = [
        Self::All,
        Self::Sans,
        Self::Serif,
        Self::Mono,
        Self::Display,
        Self::System,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Sans => "Sans",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
            Self::Display => "Display",
            Self::System => "System",
        }
    }

    pub fn matches(self, cat: FontCategory) -> bool {
        match self {
            Self::All => true,
            Self::Sans => cat == FontCategory::Sans,
            Self::Serif => cat == FontCategory::Serif,
            Self::Mono => cat == FontCategory::Mono,
            Self::Display => cat == FontCategory::Display,
            Self::System => cat == FontCategory::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PangramPreset {
    English,
    Korean,
    Code,
    Numbers,
}

impl PangramPreset {
    pub const ALL: [PangramPreset; 4] = [Self::English, Self::Korean, Self::Code, Self::Numbers];

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Korean => "KR",
            Self::Code => "Code",
            Self::Numbers => "Num",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::English => "Preset: English Pangram",
            Self::Korean => "Preset: Korean Pangram",
            Self::Code => "Preset: Code Glyphs",
            Self::Numbers => "Preset: Numbers & Symbols",
        }
    }

    pub const fn text(self) -> &'static str {
        match self {
            Self::English => "The quick brown fox jumps over the lazy dog 0123456789",
            Self::Korean => "다람쥐 헌 쳇바퀴에 타고파 0123456789",
            Self::Code => "0O1lI != => {} [] () :: -> /* fn main() */",
            Self::Numbers => "0123456789 +-*/= <>%$#@&?!.,:;\"'`~^|_\\",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Viewport,
    Search,
    SampleText,
    Filename,
}

#[derive(Debug, Clone)]
pub struct FontEntry {
    pub id: u32,
    pub sfnt: ParsedSfnt,
    pub category: FontCategory,
    pub source_path: String,
    pub is_builtin: bool,
    pub favorite: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Toolbar Row 1
    ScanFonts,
    ExportPdf,
    ExportSvg,
    ExportCss,
    ExportPng,
    FavToggle,
    ThemeToggle,
    FilenameBox,
    // Left Sidebar
    SearchBox,
    SearchClear,
    FavFilter,
    Category(usize),
    FontRow(usize),
    FontStar(usize),
    FontPrev,
    FontNext,
    // Main Tabs
    TabWaterfall,
    TabCompare,
    TabGlyphs,
    TabMetadata,
    // Shared Sample / Presets
    SampleBox,
    Preset(usize),
    ResetTypo,
    // Waterfall Sliders & Jumps
    SizeDec,
    SizeInc,
    TrackDec,
    TrackInc,
    LeadDec,
    LeadInc,
    JumpCompare,
    JumpGlyphs,
    // Compare Controls
    CmpPrev,
    CmpSwap,
    CmpNext,
    CmpReset,
    CmpToGlyphs,
    // Glyph Inspector Controls
    GlyphBlock(usize),
    GlyphPrevPage,
    GlyphNextPage,
    GlyphCell(usize),
    GlyphToWaterfall,
    GlyphToMetadata,
    // Metadata Script Coverage Jump
    MetaCovJump(usize),
    // Main Viewport Document
    Viewport,
}

pub struct Layout {
    // Reserved root NID_APP_CTL (id=1) titlebar command controller rect
    pub app_control: Rect,

    // Row 1 Toolbar
    pub toolbar: Rect,
    pub btn_scan: Rect,
    pub btn_exp_pdf: Rect,
    pub btn_exp_svg: Rect,
    pub btn_exp_css: Rect,
    pub btn_exp_png: Rect,
    pub btn_fav_toggle: Rect,
    pub btn_theme: Rect,
    pub filename_box: Rect,
    pub count_pill: Rect,

    // Left Sidebar
    pub sidebar: Rect,
    pub search_box: Rect,
    pub btn_search_clear: Rect,
    pub btn_fav_filter: Rect,
    pub cat_btns: [Rect; 6],
    pub font_list_rect: Rect,
    pub font_rows: [Rect; FONTS_VISIBLE],
    pub font_stars: [Rect; FONTS_VISIBLE],
    pub btn_font_prev: Rect,
    pub btn_font_next: Rect,

    // Right Main Panel
    pub main_panel: Rect,
    pub tab_waterfall: Rect,
    pub tab_compare: Rect,
    pub tab_glyphs: Rect,
    pub tab_metadata: Rect,
    pub hero_pill: Rect,
    pub font_banner: Rect,

    // Shared Sample Bar (Waterfall & Compare)
    pub sample_box: Rect,
    pub preset_btns: [Rect; 4],
    pub btn_reset_typo: Rect,

    // Waterfall Controls
    pub btn_size_dec: Rect,
    pub slider_size: Rect,
    pub btn_size_inc: Rect,
    pub btn_track_dec: Rect,
    pub slider_tracking: Rect,
    pub btn_track_inc: Rect,
    pub btn_lead_dec: Rect,
    pub slider_leading: Rect,
    pub btn_lead_inc: Rect,
    pub btn_jump_compare: Rect,
    pub btn_jump_glyphs: Rect,
    pub waterfall_canvas: Rect,

    // Compare Controls
    pub btn_cmp_prev: Rect,
    pub btn_cmp_swap: Rect,
    pub btn_cmp_next: Rect,
    pub btn_cmp_reset: Rect,
    pub btn_cmp_to_glyphs: Rect,
    pub cmp_card_a: Rect,
    pub cmp_card_b: Rect,
    pub cmp_diff_box: Rect,

    // Glyph Inspector Controls
    pub block_btns: [Rect; 7],
    pub btn_glyph_prev: Rect,
    pub btn_glyph_next: Rect,
    pub glyph_page_pill: Rect,
    pub btn_glyph_to_wf: Rect,
    pub btn_glyph_to_meta: Rect,
    pub glyph_grid_rect: Rect,
    pub glyph_cells: [Rect; GLYPHS_PER_PAGE],
    pub glyph_detail_rect: Rect,

    // Metadata Controls
    pub meta_left_rect: Rect,
    pub meta_cov_panel: Rect,
    pub meta_cov_rows: [Rect; 7],
    pub meta_tables_rect: Rect,

    // Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let mut cat_btns = [Rect::new(0, 0, 1, 1); 6];
    for i in 0..6 {
        let col = (i % 3) as i32;
        let row = (i / 3) as i32;
        cat_btns[i] = Rect::from_xywh(14 + col * 76, 114 + row * 26, 72, 22);
    }

    let mut font_rows = [Rect::new(0, 0, 1, 1); FONTS_VISIBLE];
    let mut font_stars = [Rect::new(0, 0, 1, 1); FONTS_VISIBLE];
    for i in 0..FONTS_VISIBLE {
        let ry = 172 + (i as i32) * 45;
        font_rows[i] = Rect::from_xywh(18, ry, 216, 42);
        font_stars[i] = Rect::from_xywh(206, ry + 8, 24, 26);
    }

    let preset_btns = [
        Rect::from_xywh(618, 156, 52, 26),
        Rect::from_xywh(674, 156, 52, 26),
        Rect::from_xywh(730, 156, 56, 26),
        Rect::from_xywh(790, 156, 52, 26),
    ];

    let mut block_btns = [Rect::new(0, 0, 1, 1); 7];
    for i in 0..7 {
        block_btns[i] = Rect::from_xywh(258 + (i as i32) * 90, 156, 86, 26);
    }

    let mut glyph_cells = [Rect::new(0, 0, 1, 1); GLYPHS_PER_PAGE];
    for i in 0..GLYPHS_PER_PAGE {
        let col = (i % 4) as i32;
        let row = (i / 4) as i32;
        glyph_cells[i] = Rect::from_xywh(264 + col * 90, 224 + row * 83, 84, 77);
    }

    let mut meta_cov_rows = [Rect::new(0, 0, 1, 1); 7];
    for i in 0..7 {
        meta_cov_rows[i] = Rect::from_xywh(608, 184 + (i as i32) * 26, 272, 22);
    }

    Layout {
        app_control: Rect::from_xywh(10, 4, 800, 24),

        toolbar: Rect::from_xywh(8, 38, 884, 34),
        btn_scan: Rect::from_xywh(14, 43, 108, 24),
        btn_exp_pdf: Rect::from_xywh(128, 43, 62, 24),
        btn_exp_svg: Rect::from_xywh(194, 43, 62, 24),
        btn_exp_css: Rect::from_xywh(260, 43, 62, 24),
        btn_exp_png: Rect::from_xywh(326, 43, 62, 24),
        btn_fav_toggle: Rect::from_xywh(396, 43, 72, 24),
        btn_theme: Rect::from_xywh(472, 43, 86, 24),
        filename_box: Rect::from_xywh(566, 43, 174, 24),
        count_pill: Rect::from_xywh(746, 43, 140, 24),

        sidebar: Rect::from_xywh(8, 78, 236, 488),
        search_box: Rect::from_xywh(14, 84, 152, 24),
        btn_search_clear: Rect::from_xywh(170, 84, 28, 24),
        btn_fav_filter: Rect::from_xywh(202, 84, 36, 24),
        cat_btns,
        font_list_rect: Rect::from_xywh(14, 168, 224, 364),
        font_rows,
        font_stars,
        btn_font_prev: Rect::from_xywh(14, 536, 108, 24),
        btn_font_next: Rect::from_xywh(130, 536, 108, 24),

        main_panel: Rect::from_xywh(252, 78, 640, 488),
        tab_waterfall: Rect::from_xywh(258, 84, 112, 26),
        tab_compare: Rect::from_xywh(374, 84, 112, 26),
        tab_glyphs: Rect::from_xywh(490, 84, 134, 26),
        tab_metadata: Rect::from_xywh(628, 84, 112, 26),
        hero_pill: Rect::from_xywh(746, 84, 140, 26),
        font_banner: Rect::from_xywh(258, 116, 628, 34),

        sample_box: Rect::from_xywh(258, 156, 356, 26),
        preset_btns,
        btn_reset_typo: Rect::from_xywh(846, 156, 40, 26),

        btn_size_dec: Rect::from_xywh(258, 188, 28, 24),
        slider_size: Rect::from_xywh(288, 188, 68, 24),
        btn_size_inc: Rect::from_xywh(358, 188, 28, 24),
        btn_track_dec: Rect::from_xywh(394, 188, 28, 24),
        slider_tracking: Rect::from_xywh(424, 188, 70, 24),
        btn_track_inc: Rect::from_xywh(496, 188, 28, 24),
        btn_lead_dec: Rect::from_xywh(532, 188, 28, 24),
        slider_leading: Rect::from_xywh(562, 188, 78, 24),
        btn_lead_inc: Rect::from_xywh(642, 188, 28, 24),
        btn_jump_compare: Rect::from_xywh(682, 188, 98, 24),
        btn_jump_glyphs: Rect::from_xywh(786, 188, 100, 24),
        waterfall_canvas: Rect::from_xywh(258, 218, 628, 342),

        btn_cmp_prev: Rect::from_xywh(458, 188, 72, 24),
        btn_cmp_swap: Rect::from_xywh(534, 188, 76, 24),
        btn_cmp_next: Rect::from_xywh(614, 188, 72, 24),
        btn_cmp_reset: Rect::from_xywh(692, 188, 78, 24),
        btn_cmp_to_glyphs: Rect::from_xywh(776, 188, 110, 24),
        cmp_card_a: Rect::from_xywh(258, 218, 310, 136),
        cmp_card_b: Rect::from_xywh(576, 218, 310, 136),
        cmp_diff_box: Rect::from_xywh(258, 360, 628, 200),

        block_btns,
        btn_glyph_prev: Rect::from_xywh(258, 188, 84, 24),
        btn_glyph_next: Rect::from_xywh(348, 188, 84, 24),
        glyph_page_pill: Rect::from_xywh(438, 188, 210, 24),
        btn_glyph_to_wf: Rect::from_xywh(654, 188, 112, 24),
        btn_glyph_to_meta: Rect::from_xywh(772, 188, 114, 24),
        glyph_grid_rect: Rect::from_xywh(258, 218, 368, 342),
        glyph_cells,
        glyph_detail_rect: Rect::from_xywh(632, 218, 254, 342),

        meta_left_rect: Rect::from_xywh(258, 156, 336, 404),
        meta_cov_panel: Rect::from_xywh(602, 156, 284, 216),
        meta_cov_rows,
        meta_tables_rect: Rect::from_xywh(602, 378, 284, 182),

        status_bar: Rect::from_xywh(8, 572, 884, 22),
    }
}

// ============================================================================
// 6 Built-in Rich Specimen Profiles
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn make_builtin_profile(
    id: u32,
    family: &str,
    subfamily: &str,
    category: FontCategory,
    flavor: FontFlavor,
    source_path: &str,
    version: &str,
    designer: &str,
    license: &str,
    vendor_id: &str,
    upm: u16,
    asc: i16,
    desc: i16,
    gap: i16,
    weight: u16,
    mono: bool,
    num_glyphs: u16,
    total_contours: u32,
    ranges_spec: &[(u32, u32)],
    favorite: bool,
) -> FontEntry {
    let mut cmap_ranges = Vec::with_capacity(ranges_spec.len());
    let mut next_gid = 1u16;
    for &(s, e) in ranges_spec {
        cmap_ranges.push(CmapRange {
            start: s,
            end: e,
            start_gid: next_gid,
        });
        next_gid = next_gid.wrapping_add(((e - s + 1).min(4096)) as u16);
    }
    cmap_ranges.sort_unstable_by_key(|r| r.start);
    let (mapped_codepoint_count, coverage) = compute_coverage(&cmap_ranges);

    let tables = vec![
        TableRecord { tag: *b"OS/2", checksum: 0x4F53_3200, offset: 220, length: 96 },
        TableRecord { tag: *b"cmap", checksum: 0x636D_6170, offset: 316, length: 512 },
        TableRecord { tag: *b"glyf", checksum: 0x676C_7966, offset: 1480, length: (num_glyphs as u32) * 32 },
        TableRecord { tag: *b"head", checksum: 0x6865_6164, offset: 828, length: 54 },
        TableRecord { tag: *b"hhea", checksum: 0x6868_6561, offset: 884, length: 36 },
        TableRecord { tag: *b"hmtx", checksum: 0x686D_7478, offset: 920, length: (num_glyphs as u32) * 4 },
        TableRecord { tag: *b"loca", checksum: 0x6C6F_6361, offset: 1120, length: (num_glyphs as u32 + 1) * 4 },
        TableRecord { tag: *b"maxp", checksum: 0x6D61_7870, offset: 1080, length: 32 },
        TableRecord { tag: *b"name", checksum: 0x6E61_6D65, offset: 1000, length: 240 },
        TableRecord { tag: *b"post", checksum: 0x706F_7374, offset: 1240, length: 32 },
    ];

    let sfnt = ParsedSfnt {
        flavor,
        family: String::from(family),
        subfamily: String::from(subfamily),
        full_name: format!("{} {}", family, subfamily),
        postscript_name: family.replace(' ', ""),
        version: String::from(version),
        designer: String::from(designer),
        license: String::from(license),
        vendor_id: String::from(vendor_id),
        units_per_em: upm,
        ascender: asc,
        descender: desc,
        line_gap: gap,
        x_height: (upm / 2) as i16,
        cap_height: ((upm as u32) * 72 / 100) as i16,
        weight_class: weight,
        width_class: 5,
        italic_angle_tenths: 0,
        is_italic: false,
        is_bold: weight >= 600,
        is_monospace: mono,
        num_glyphs,
        max_contours: 8,
        max_points: 64,
        total_glyf_contours: total_contours,
        glyf_nonempty_count: num_glyphs.saturating_sub(2) as u32,
        glyf_composite_count: (num_glyphs / 16) as u32,
        cmap_format: 12,
        mapped_codepoint_count,
        coverage,
        tables,
        cmap_ranges,
        glyph_metrics: Vec::new(),
        file_size: (num_glyphs as usize) * 44,
    };

    FontEntry {
        id,
        sfnt,
        category,
        source_path: String::from(source_path),
        is_builtin: true,
        favorite,
    }
}

pub fn builtin_profiles() -> Vec<FontEntry> {
    vec![
        make_builtin_profile(
            1,
            "System Sans",
            "Regular",
            FontCategory::System,
            FontFlavor::SystemPack,
            "/sys/fonts/mdsans-r16.mdf",
            "Version 2.100",
            "FreeModOS UI Typography Team",
            "SIL OFL 1.1 / MIT Profile",
            "FMOS",
            1000,
            880,
            -120,
            200,
            400,
            false,
            14820,
            34200,
            &[
                (0x0020, 0x007E),
                (0x00A0, 0x00FF),
                (0x0391, 0x03C9),
                (0x0410, 0x044F),
                (0x2010, 0x203E),
                (0x2190, 0x2265),
                (0x2500, 0x257F),
                (0x4E00, 0x52FF),
                (0xAC00, 0xD7A3),
            ],
            true,
        ),
        make_builtin_profile(
            2,
            "Mono Code",
            "Regular",
            FontCategory::Mono,
            FontFlavor::TrueType,
            "builtin://mono-code.ttf",
            "Version 1.420",
            "FreeModOS Dev Foundry",
            "MIT Open Font Profile",
            "FMDV",
            2048,
            1900,
            -480,
            0,
            400,
            true,
            1640,
            3980,
            &[
                (0x0020, 0x007E),
                (0x00A0, 0x00FF),
                (0x0391, 0x03C9),
                (0x0410, 0x044F),
                (0x2010, 0x203E),
                (0x2190, 0x22FF),
                (0x2500, 0x257F),
            ],
            true,
        ),
        make_builtin_profile(
            3,
            "Editorial Serif",
            "Regular",
            FontCategory::Serif,
            FontFlavor::TrueType,
            "builtin://editorial-serif.ttf",
            "Version 1.180",
            "FreeModOS Press",
            "MIT Open Font Profile",
            "FMPR",
            2048,
            1840,
            -460,
            180,
            400,
            false,
            1280,
            3120,
            &[
                (0x0020, 0x007E),
                (0x00A0, 0x00FF),
                (0x0391, 0x03C9),
                (0x2010, 0x2044),
                (0x2190, 0x221E),
            ],
            false,
        ),
        make_builtin_profile(
            4,
            "Hangul Gothic",
            "Medium",
            FontCategory::Sans,
            FontFlavor::OpenTypeCff,
            "builtin://hangul-gothic.otf",
            "Version 2.004",
            "Seoul NeoType Lab",
            "SIL OFL 1.1 / MIT Profile",
            "KRNT",
            1000,
            880,
            -120,
            160,
            500,
            false,
            16420,
            41800,
            &[
                (0x0020, 0x007E),
                (0x00A0, 0x00FF),
                (0x2010, 0x203E),
                (0x2190, 0x2265),
                (0x2500, 0x257F),
                (0x4E00, 0x57FF),
                (0xAC00, 0xD7A3),
            ],
            true,
        ),
        make_builtin_profile(
            5,
            "Display Bold",
            "ExtraBold",
            FontCategory::Display,
            FontFlavor::OpenTypeCff,
            "builtin://display-bold.otf",
            "Version 1.050",
            "FreeModOS Poster Guild",
            "MIT Open Font Profile",
            "FMPG",
            1000,
            920,
            -180,
            60,
            800,
            false,
            820,
            1960,
            &[
                (0x0020, 0x007E),
                (0x00A0, 0x00FF),
                (0x2010, 0x203E),
                (0x2190, 0x221E),
            ],
            false,
        ),
        make_builtin_profile(
            6,
            "Symbol Grid",
            "Regular",
            FontCategory::Display,
            FontFlavor::TrueType,
            "builtin://symbol-grid.ttf",
            "Version 1.300",
            "FreeModOS Technical Graphics",
            "MIT Open Font Profile",
            "FMTG",
            1000,
            850,
            -150,
            100,
            400,
            true,
            2048,
            5120,
            &[
                (0x0020, 0x007E),
                (0x0391, 0x03C9),
                (0x2010, 0x206F),
                (0x2190, 0x22FF),
                (0x2500, 0x257F),
            ],
            false,
        ),
    ]
}

// ============================================================================
// Application State
// ============================================================================

pub struct AppState {
    pub fonts: Vec<FontEntry>,
    pub next_font_id: u32,
    pub selected_id: u32,
    pub compare_id: u32,
    pub active_tab: MainTab,
    pub category: CategoryFilter,
    pub favorites_only: bool,
    pub search_query: String,
    pub font_scroll: usize,
    pub settings: SpecimenSettings,
    pub glyph_block: UnicodeBlock,
    pub glyph_page: usize,
    pub selected_cp: u32,
    pub export_stem: String,
    pub focus: FocusArea,
    pub disk_fonts_found: usize,
    pub kerning_pairs: Vec<(char, char, i16)>,
    pub sem_log: SemanticLogger,
    pub status: String,
}

impl AppState {
    pub fn new() -> Self {
        let fonts = builtin_profiles();
        let mut sem_log = SemanticLogger::new("fontstudio");
        sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "fontstudio",
            "6 built-in font profiles",
        );
        Self {
            fonts,
            next_font_id: 100,
            selected_id: 1,
            compare_id: 2,
            active_tab: MainTab::Waterfall,
            category: CategoryFilter::All,
            favorites_only: false,
            search_query: String::new(),
            font_scroll: 0,
            settings: SpecimenSettings::default(),
            glyph_block: UnicodeBlock::BasicLatin,
            glyph_page: 0,
            selected_cp: 0x0041, // 'A'
            export_stem: String::from("specimen"),
            focus: FocusArea::Viewport,
            disk_fonts_found: 0,
            kerning_pairs: vec![('A', 'V', -60), ('T', 'o', -40), ('W', 'a', -35)],
            sem_log,
            status: String::from("Ready — 6 built-in specimen profiles loaded"),
        }
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        let q = self.search_query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for (i, f) in self.fonts.iter().enumerate() {
            if !self.category.matches(f.category) {
                continue;
            }
            if self.favorites_only && !f.favorite {
                continue;
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {} {}",
                    f.sfnt.family, f.sfnt.subfamily, f.sfnt.designer, f.category.label(), f.source_path
                )
                .to_ascii_lowercase();
                if !hay.contains(&q) {
                    continue;
                }
            }
            out.push(i);
        }
        out
    }

    pub fn selected_font(&self) -> &FontEntry {
        self.fonts
            .iter()
            .find(|f| f.id == self.selected_id)
            .unwrap_or(&self.fonts[0])
    }

    pub fn selected_font_mut(&mut self) -> &mut FontEntry {
        let idx = self
            .fonts
            .iter()
            .position(|f| f.id == self.selected_id)
            .unwrap_or(0);
        &mut self.fonts[idx]
    }

    pub fn compare_font(&self) -> &FontEntry {
        self.fonts
            .iter()
            .find(|f| f.id == self.compare_id)
            .or_else(|| self.fonts.get(1))
            .unwrap_or(&self.fonts[0])
    }

    pub fn font_index_for_slot(&self, slot: usize) -> Option<usize> {
        let filtered = self.filtered_indices();
        filtered.get(self.font_scroll + slot).copied()
    }

    pub fn clamp_font_scroll(&mut self) {
        let n = self.filtered_indices().len();
        let max_scroll = n.saturating_sub(FONTS_VISIBLE);
        if self.font_scroll > max_scroll {
            self.font_scroll = max_scroll;
        }
    }

    pub fn select_font_index(&mut self, idx: usize) {
        if let Some(f) = self.fonts.get(idx) {
            self.selected_id = f.id;
            let fam = f.sfnt.family.clone();
            let sub = f.sfnt.subfamily.clone();
            let ng = f.sfnt.num_glyphs;
            self.sync_selected_glyph();
            self.status = format!("Selected {} {} ({} glyphs)", fam, sub, ng);
        }
    }

    pub fn toggle_favorite_selected(&mut self) {
        let fav = {
            let f = self.selected_font_mut();
            f.favorite = !f.favorite;
            (f.sfnt.family.clone(), f.favorite)
        };
        self.clamp_font_scroll();
        self.status = if fav.1 {
            format!("Starred '{}'", fav.0)
        } else {
            format!("Unstarred '{}'", fav.0)
        };
    }

    pub fn toggle_favorite_index(&mut self, idx: usize) {
        if let Some(f) = self.fonts.get_mut(idx) {
            f.favorite = !f.favorite;
            let fam = f.sfnt.family.clone();
            let fav = f.favorite;
            self.clamp_font_scroll();
            self.status = if fav {
                format!("Starred '{}'", fam)
            } else {
                format!("Unstarred '{}'", fam)
            };
        }
    }

    pub fn set_category(&mut self, cat: CategoryFilter) {
        self.category = cat;
        self.font_scroll = 0;
        let filtered = self.filtered_indices();
        if let Some(&first) = filtered.first() {
            if !filtered.iter().any(|&i| self.fonts[i].id == self.selected_id) {
                self.selected_id = self.fonts[first].id;
                self.sync_selected_glyph();
            }
        }
        self.status = format!("Filter: {} ({} fonts)", cat.label(), filtered.len());
    }

    pub fn toggle_favorites_filter(&mut self) {
        self.favorites_only = !self.favorites_only;
        self.font_scroll = 0;
        let count = self.filtered_indices().len();
        self.status = if self.favorites_only {
            format!("Showing favorites only ({} fonts)", count)
        } else {
            format!("Showing all fonts ({} fonts)", count)
        };
    }

    pub fn set_search(&mut self, q: &str) {
        self.search_query = String::from(q);
        self.font_scroll = 0;
        let count = self.filtered_indices().len();
        self.status = format!("Search '{}' -> {} matches", self.search_query, count);
    }

    pub fn apply_preset(&mut self, preset: PangramPreset) {
        self.settings.sample_text = String::from(preset.text());
        self.status = format!("Applied {}", preset.label());
    }

    pub fn step_size(&mut self, delta: i32) {
        let next = (self.settings.base_size_px as i32 + delta).clamp(12, 48) as u16;
        self.set_size_px(next);
    }

    pub fn set_size_px(&mut self, px: u16) {
        let next = px.clamp(12, 48);
        self.settings.base_size_px = next;
        self.status = format!("Base specimen size: {} px", next);
    }

    pub fn step_tracking(&mut self, delta: i32) {
        let next = (self.settings.tracking_px as i32 + delta).clamp(-4, 12) as i8;
        self.set_tracking_px(next);
    }

    pub fn set_tracking_px(&mut self, px: i8) {
        let next = px.clamp(-4, 12);
        self.settings.tracking_px = next;
        self.status = format!("Tracking / Kerning: {:+} px", next);
    }

    pub fn step_leading(&mut self, delta: i32) {
        let next = (self.settings.line_height_pct as i32 + delta).clamp(100, 220) as u16;
        self.set_leading_pct(next);
    }

    pub fn set_leading_pct(&mut self, pct: u16) {
        let next = pct.clamp(100, 220);
        self.settings.line_height_pct = next;
        self.status = format!("Line height: {}%", next);
    }

    pub fn set_kerning_pair(&mut self, left: char, right: char, val: i16) {
        let clamped = val.clamp(-200, 200);
        if let Some(slot) = self
            .kerning_pairs
            .iter_mut()
            .find(|(l, r, _)| *l == left && *r == right)
        {
            slot.2 = clamped;
        } else if self.kerning_pairs.len() < 32 {
            self.kerning_pairs.push((left, right, clamped));
        }
        self.status = format!("Kerning pair '{left}{right}': {clamped:+} u");
        self.sem_log.log_state(
            now_ms(),
            "kerning.pair",
            &format!("{left}{right}"),
            &format!("{clamped:+}"),
        );
    }

    pub fn kerning_pair(&self, left: char, right: char) -> i16 {
        self.kerning_pairs
            .iter()
            .find(|(l, r, _)| *l == left && *r == right)
            .map(|(_, _, v)| *v)
            .unwrap_or(0)
    }

    pub fn scroll_fonts_arg(&mut self, arg: &str) -> bool {
        let s = arg.trim();
        let max_s = self.filtered_indices().len().saturating_sub(FONTS_VISIBLE);
        if s.eq_ignore_ascii_case("up") {
            self.font_scroll = self.font_scroll.saturating_sub(1);
            return true;
        }
        if s.eq_ignore_ascii_case("down") {
            self.font_scroll = (self.font_scroll + 1).min(max_s);
            return true;
        }
        if s.eq_ignore_ascii_case("page_up") {
            self.font_scroll = self.font_scroll.saturating_sub(FONTS_VISIBLE);
            return true;
        }
        if s.eq_ignore_ascii_case("page_down") {
            self.font_scroll = (self.font_scroll + FONTS_VISIBLE).min(max_s);
            return true;
        }
        if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
            self.font_scroll = 0;
            return true;
        }
        if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
            self.font_scroll = max_s;
            return true;
        }
        if let Some(next) =
            app_semantic::parse_adjust_delta(s, self.font_scroll as i32, 1, 0, max_s as i32)
        {
            self.font_scroll = next as usize;
            return true;
        }
        false
    }

    pub fn select_codepoint(&mut self, cp: u32) -> bool {
        for &blk in &UnicodeBlock::ALL {
            let cps = self.selected_font().sfnt.codepoints_in_block(blk, 512);
            if let Some(pos) = cps.iter().position(|&c| c == cp) {
                self.glyph_block = blk;
                self.glyph_page = pos / GLYPHS_PER_PAGE;
                self.selected_cp = cp;
                self.status = format!("Inspecting U+{:04X} ({})", cp, blk.label());
                return true;
            }
        }
        if self.selected_font().sfnt.lookup_glyph_id(cp).is_some() {
            self.selected_cp = cp;
            self.status = format!(
                "Inspecting U+{:04X} ({})",
                cp,
                UnicodeBlock::from_codepoint(cp)
            );
            return true;
        }
        false
    }

    pub fn metrics_summary(&self) -> String {
        let sel = self.selected_font();
        let d = sel.sfnt.glyph_detail(self.selected_cp);
        format!(
            "{} | UPM:{} Asc:{} Desc:{} Gap:{} W:{} | U+{:04X} GID:{} Adv:{} LSB:{} Ctr:{} | {} kern",
            sel.sfnt.family,
            sel.sfnt.units_per_em,
            sel.sfnt.ascender,
            sel.sfnt.descender,
            sel.sfnt.line_gap,
            sel.sfnt.weight_class,
            d.codepoint,
            d.glyph_id,
            d.advance_width,
            d.lsb,
            d.contours,
            self.kerning_pairs.len()
        )
    }

    pub fn reset_typography(&mut self) {
        self.settings.base_size_px = 16;
        self.settings.tracking_px = 0;
        self.settings.line_height_pct = 140;
        self.settings.sample_text = String::from(PangramPreset::English.text());
        self.status = String::from("Reset specimen text & typography controls");
    }

    pub fn toggle_preview_theme(&mut self) {
        self.settings.dark_preview = !self.settings.dark_preview;
        self.status = if self.settings.dark_preview {
            String::from("Preview theme: Dark")
        } else {
            String::from("Preview theme: Light Paper")
        };
    }

    pub fn cycle_compare_font(&mut self, step: isize) {
        if self.fonts.is_empty() {
            return;
        }
        let cur = self
            .fonts
            .iter()
            .position(|f| f.id == self.compare_id)
            .unwrap_or(0) as isize;
        let n = self.fonts.len() as isize;
        let next = ((cur + step) % n + n) % n;
        self.compare_id = self.fonts[next as usize].id;
        let fam = self.fonts[next as usize].sfnt.family.clone();
        self.status = format!("Compare Font B: {}", fam);
    }

    pub fn swap_compare_fonts(&mut self) {
        core::mem::swap(&mut self.selected_id, &mut self.compare_id);
        self.sync_selected_glyph();
        let a = self.selected_font().sfnt.family.clone();
        let b = self.compare_font().sfnt.family.clone();
        self.status = format!("Swapped A ({}) <-> B ({})", a, b);
    }

    pub fn set_glyph_block(&mut self, block: UnicodeBlock) {
        self.glyph_block = block;
        self.glyph_page = 0;
        self.sync_selected_glyph();
        let count = self.current_block_codepoints().len();
        self.status = format!("Glyph block: {} ({} sampled)", block.label(), count);
    }

    pub fn current_block_codepoints(&self) -> Vec<u32> {
        self.selected_font()
            .sfnt
            .codepoints_in_block(self.glyph_block, 512)
    }

    pub fn sync_selected_glyph(&mut self) {
        let cps = self.current_block_codepoints();
        let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
        if self.glyph_page > max_page {
            self.glyph_page = max_page;
        }
        if !cps.contains(&self.selected_cp) {
            if let Some(&first) = cps.get(self.glyph_page * GLYPHS_PER_PAGE).or_else(|| cps.first()) {
                self.selected_cp = first;
            }
        }
    }

    pub fn glyph_page_step(&mut self, delta: isize) {
        let cps = self.current_block_codepoints();
        let max_page = cps.len().saturating_sub(1) / GLYPHS_PER_PAGE;
        let next = if delta < 0 {
            self.glyph_page.saturating_sub(delta.unsigned_abs())
        } else {
            (self.glyph_page + delta as usize).min(max_page)
        };
        self.glyph_page = next;
        if let Some(&first) = cps.get(self.glyph_page * GLYPHS_PER_PAGE) {
            self.selected_cp = first;
        }
        self.status = format!("Glyph page {}/{}", self.glyph_page + 1, max_page + 1);
    }

    pub fn select_glyph_cell(&mut self, cell_idx: usize) {
        let cps = self.current_block_codepoints();
        if let Some(&cp) = cps.get(self.glyph_page * GLYPHS_PER_PAGE + cell_idx) {
            self.selected_cp = cp;
            self.status = format!(
                "Inspecting U+{:04X} ({})",
                cp,
                UnicodeBlock::from_codepoint(cp)
            );
        }
    }

    pub fn set_export_stem(&mut self, raw: &str) {
        let mut clean = String::new();
        for ch in raw.chars().take(32) {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                clean.push(ch);
            }
        }
        let stem = clean
            .trim_end_matches(".pdf")
            .trim_end_matches(".svg")
            .trim_end_matches(".css")
            .trim_end_matches(".png");
        self.export_stem = if stem.is_empty() {
            String::from("specimen")
        } else {
            String::from(stem)
        };
    }

    /// Scan `/sys/fonts`, `/home/apps/doc-fonts`, `/home/fonts`, and `/home` for real `.ttf`/`.otf` files!
    pub fn scan_fonts(&mut self, fs: &impl FsBackend) -> usize {
        let dirs = ["/sys/fonts", "/home/apps/doc-fonts", "/home/fonts", "/home"];
        let mut parsed_new = 0usize;
        let mut total_disk = 0usize;

        // Keep built-ins; refresh disk-backed fonts cleanly
        let fav_paths: Vec<String> = self
            .fonts
            .iter()
            .filter(|f| !f.is_builtin && f.favorite)
            .map(|f| f.source_path.clone())
            .collect();
        self.fonts.retain(|f| f.is_builtin);

        for dir in dirs {
            let Ok(entries) = fs.list_dir(dir) else {
                continue;
            };
            for ent in entries {
                if ent.is_dir || total_disk >= 24 {
                    continue;
                }
                let lo = ent.name.to_ascii_lowercase();
                if !lo.ends_with(".ttf") && !lo.ends_with(".otf") {
                    continue;
                }
                let full_path = format!("{}/{}", dir.trim_end_matches('/'), ent.name);
                if self.fonts.iter().any(|f| f.source_path == full_path) {
                    continue;
                }
                let Ok(bytes) = fs.read_file(&full_path, MAX_FONT_FILE_BYTES) else {
                    continue;
                };
                if let Ok(sfnt) = parse_sfnt(&bytes) {
                    let cat = sfnt.infer_category(&full_path);
                    let id = self.next_font_id;
                    self.next_font_id += 1;
                    let favorite = fav_paths.iter().any(|p| p == &full_path);
                    self.fonts.push(FontEntry {
                        id,
                        sfnt,
                        category: cat,
                        source_path: full_path,
                        is_builtin: false,
                        favorite,
                    });
                    parsed_new += 1;
                    total_disk += 1;
                }
            }
        }

        self.disk_fonts_found = total_disk;
        if !self.fonts.iter().any(|f| f.id == self.selected_id) {
            self.selected_id = self.fonts[0].id;
        }
        if !self.fonts.iter().any(|f| f.id == self.compare_id) {
            self.compare_id = self.fonts.get(1).map(|f| f.id).unwrap_or(self.fonts[0].id);
        }
        self.clamp_font_scroll();
        self.status = if parsed_new > 0 {
            format!(
                "Scanned /sys/fonts & /home: loaded {} real SFNT font(s) ({} total)",
                parsed_new,
                self.fonts.len()
            )
        } else {
            format!(
                "Scanned /sys/fonts & /home: 0 .ttf/.otf found — {} built-in profiles ready",
                self.fonts.len()
            )
        };
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "fonts.scan",
            "/sys/fonts",
            &format!("found={} total={}", parsed_new, self.fonts.len()),
        );
        parsed_new
    }

    pub fn export_pdf(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let f = self.selected_font().clone();
        let bytes = export_pdf_specimen(&f.sfnt, f.category, &self.settings);
        let path = format!("/home/{}.pdf", self.export_stem);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(now_ms(), 11, "export.pdf", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported PDF specimen: {} ({} B)", path, bytes.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    pub fn export_svg(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let f = self.selected_font().clone();
        let svg = export_svg_specimen(&f.sfnt, f.category, &self.settings);
        let path = format!("/home/{}.svg", self.export_stem);
        if let Err(e) = fs.write_file(&path, svg.as_bytes()) {
            self.sem_log.log_error(now_ms(), 12, "export.svg", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported SVG poster: {} ({} B)", path, svg.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.svg",
            &path,
            &format!("{}B", svg.len()),
        );
        Ok(path)
    }

    pub fn export_css(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let f = self.selected_font().clone();
        let css = export_css_fontface(&f.sfnt, f.category, &f.source_path, &self.settings);
        let path = format!("/home/{}.css", self.export_stem);
        if let Err(e) = fs.write_file(&path, css.as_bytes()) {
            self.sem_log.log_error(now_ms(), 13, "export.css", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported CSS @font-face: {} ({} B)", path, css.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.css",
            &path,
            &format!("{}B", css.len()),
        );
        Ok(path)
    }

    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let f = self.selected_font().clone();
        let png = export_png_specimen(&f.sfnt, f.category, &self.settings);
        let path = format!("/home/{}.png", self.export_stem);
        if let Err(e) = fs.write_file(&path, &png) {
            self.sem_log.log_error(now_ms(), 14, "export.png", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported PNG specimen: {} ({} B)", path, png.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            &path,
            &format!("{}B", png.len()),
        );
        Ok(path)
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    // Row 1 Toolbar
    if l.btn_scan.contains_point(x, y) { return Some(Hit::ScanFonts); }
    if l.btn_exp_pdf.contains_point(x, y) { return Some(Hit::ExportPdf); }
    if l.btn_exp_svg.contains_point(x, y) { return Some(Hit::ExportSvg); }
    if l.btn_exp_css.contains_point(x, y) { return Some(Hit::ExportCss); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_fav_toggle.contains_point(x, y) { return Some(Hit::FavToggle); }
    if l.btn_theme.contains_point(x, y) { return Some(Hit::ThemeToggle); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    // Left Sidebar
    if l.search_box.contains_point(x, y) { return Some(Hit::SearchBox); }
    if l.btn_search_clear.contains_point(x, y) { return Some(Hit::SearchClear); }
    if l.btn_fav_filter.contains_point(x, y) { return Some(Hit::FavFilter); }
    for (i, r) in l.cat_btns.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(Hit::Category(i));
        }
    }
    for slot in 0..FONTS_VISIBLE {
        if state.font_index_for_slot(slot).is_some() {
            if l.font_stars[slot].contains_point(x, y) {
                return Some(Hit::FontStar(slot));
            }
            if l.font_rows[slot].contains_point(x, y) {
                return Some(Hit::FontRow(slot));
            }
        }
    }
    if l.btn_font_prev.contains_point(x, y) { return Some(Hit::FontPrev); }
    if l.btn_font_next.contains_point(x, y) { return Some(Hit::FontNext); }

    // Tabs
    if l.tab_waterfall.contains_point(x, y) { return Some(Hit::TabWaterfall); }
    if l.tab_compare.contains_point(x, y) { return Some(Hit::TabCompare); }
    if l.tab_glyphs.contains_point(x, y) { return Some(Hit::TabGlyphs); }
    if l.tab_metadata.contains_point(x, y) { return Some(Hit::TabMetadata); }

    match state.active_tab {
        MainTab::Waterfall => {
            if l.sample_box.contains_point(x, y) { return Some(Hit::SampleBox); }
            for (i, r) in l.preset_btns.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::Preset(i)); }
            }
            if l.btn_reset_typo.contains_point(x, y) { return Some(Hit::ResetTypo); }
            if l.btn_size_dec.contains_point(x, y) { return Some(Hit::SizeDec); }
            if l.btn_size_inc.contains_point(x, y) { return Some(Hit::SizeInc); }
            if l.btn_track_dec.contains_point(x, y) { return Some(Hit::TrackDec); }
            if l.btn_track_inc.contains_point(x, y) { return Some(Hit::TrackInc); }
            if l.btn_lead_dec.contains_point(x, y) { return Some(Hit::LeadDec); }
            if l.btn_lead_inc.contains_point(x, y) { return Some(Hit::LeadInc); }
            if l.btn_jump_compare.contains_point(x, y) { return Some(Hit::JumpCompare); }
            if l.btn_jump_glyphs.contains_point(x, y) { return Some(Hit::JumpGlyphs); }
            if l.waterfall_canvas.contains_point(x, y) { return Some(Hit::Viewport); }
        }
        MainTab::Compare => {
            if l.sample_box.contains_point(x, y) { return Some(Hit::SampleBox); }
            for (i, r) in l.preset_btns.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::Preset(i)); }
            }
            if l.btn_reset_typo.contains_point(x, y) { return Some(Hit::ResetTypo); }
            if l.btn_cmp_prev.contains_point(x, y) { return Some(Hit::CmpPrev); }
            if l.btn_cmp_swap.contains_point(x, y) { return Some(Hit::CmpSwap); }
            if l.btn_cmp_next.contains_point(x, y) { return Some(Hit::CmpNext); }
            if l.btn_cmp_reset.contains_point(x, y) { return Some(Hit::CmpReset); }
            if l.btn_cmp_to_glyphs.contains_point(x, y) { return Some(Hit::CmpToGlyphs); }
            if l.cmp_diff_box.contains_point(x, y)
                || l.cmp_card_a.contains_point(x, y)
                || l.cmp_card_b.contains_point(x, y)
            {
                return Some(Hit::Viewport);
            }
        }
        MainTab::Glyphs => {
            for (i, r) in l.block_btns.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::GlyphBlock(i)); }
            }
            if l.btn_glyph_prev.contains_point(x, y) { return Some(Hit::GlyphPrevPage); }
            if l.btn_glyph_next.contains_point(x, y) { return Some(Hit::GlyphNextPage); }
            if l.btn_glyph_to_wf.contains_point(x, y) { return Some(Hit::GlyphToWaterfall); }
            if l.btn_glyph_to_meta.contains_point(x, y) { return Some(Hit::GlyphToMetadata); }
            for (i, r) in l.glyph_cells.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::GlyphCell(i)); }
            }
            if l.glyph_detail_rect.contains_point(x, y) { return Some(Hit::Viewport); }
        }
        MainTab::Metadata => {
            for (i, r) in l.meta_cov_rows.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::MetaCovJump(i)); }
            }
            if l.meta_left_rect.contains_point(x, y) || l.meta_tables_rect.contains_point(x, y) {
                return Some(Hit::Viewport);
            }
        }
    }

    None
}
