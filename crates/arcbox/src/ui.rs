//! Deterministic layout geometry, hit-testing, and dark-glass `uitk` renderer for ArcBox.
//!
//! Layout and hit-testing compile on BOTH host (`cargo test`) and FreeModOS bare-metal.
//! Rendering (`mod paint`) compiles on `target_os = "none"` with zero float arithmetic.
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

use crate::engine::SourceKind;

pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_TABLE_ROWS: usize = 10;
pub const TABLE_ROW_H: i32 = 24;
pub const VISIBLE_DISK_ROWS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarBtn {
    NewZip,
    AddSample,
    ExtractSelected,
    ExtractAll,
    VerifyIntegrity,
    CreateTar,
    RefreshHome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Toolbar(ToolbarBtn),
    SourceTab(SourceKind),
    DiskArchive(usize),
    SearchBox,
    SearchClear,
    TableRow(usize),
    PreviewTabContent,
    PreviewTabLog,
    PreviewBody,
}

#[derive(Debug, Clone)]
pub struct AppLayout {
    pub app_ctl_rect: Rect,
    pub toolbar_bg: Rect,
    pub btn_new_zip: Rect,
    pub btn_add_sample: Rect,
    pub btn_extract_sel: Rect,
    pub btn_extract_all: Rect,
    pub btn_verify: Rect,
    pub btn_create_tar: Rect,
    pub btn_refresh: Rect,

    pub sources_card: Rect,
    pub src_tabs: [(SourceKind, Rect); 4],

    pub disk_card: Rect,
    pub disk_rows: [Rect; VISIBLE_DISK_ROWS],

    pub stats_card: Rect,
    pub stats_summary_rect: Rect,
    pub stats_ratio_rect: Rect,
    pub stats_integrity_rect: Rect,

    pub archive_title_rect: Rect,
    pub search_box: Rect,
    pub search_clear: Rect,

    pub table_frame: Rect,
    pub table_header: Rect,
    pub table_body: Rect,
    pub table_rows: [Rect; VISIBLE_TABLE_ROWS],

    pub preview_frame: Rect,
    pub preview_header: Rect,
    pub preview_title: Rect,
    pub tab_preview: Rect,
    pub tab_log: Rect,
    pub preview_body: Rect,

    pub status_bar: Rect,
}

impl AppLayout {
    pub fn compute() -> Self {
        let app_ctl_rect = Rect::from_xywh(1, 0, (WIDTH as i32) - 2, TITLEBAR_H);
        let toolbar_bg = Rect::new(1, TITLEBAR_H, 819, 68);
        let ty0 = 37;
        let ty1 = 63;

        let btn_new_zip = Rect::new(8, ty0, 88, ty1);
        let btn_add_sample = Rect::new(94, ty0, 220, ty1);
        let btn_extract_sel = Rect::new(226, ty0, 354, ty1);
        let btn_extract_all = Rect::new(360, ty0, 454, ty1);
        let btn_verify = Rect::new(460, ty0, 586, ty1);
        let btn_create_tar = Rect::new(592, ty0, 688, ty1);
        let btn_refresh = Rect::new(694, ty0, 812, ty1);

        // Left sidebar (x = 8..206)
        let sources_card = Rect::new(8, 74, 206, 226);
        let src_tabs = [
            (SourceKind::DemoZip, Rect::new(14, 98, 200, 126)),
            (SourceKind::DemoTar, Rect::new(14, 130, 200, 158)),
            (SourceKind::HomeFiles, Rect::new(14, 162, 200, 190)),
            (SourceKind::RepoFmp, Rect::new(14, 194, 200, 222)),
        ];

        let disk_card = Rect::new(8, 232, 206, 362);
        let disk_rows = [
            Rect::new(14, 256, 200, 280),
            Rect::new(14, 282, 200, 306),
            Rect::new(14, 308, 200, 332),
            Rect::new(14, 334, 200, 358),
        ];

        let stats_card = Rect::new(8, 368, 206, 530);
        let stats_summary_rect = Rect::new(16, 394, 198, 444);
        let stats_ratio_rect = Rect::new(16, 448, 198, 480);
        let stats_integrity_rect = Rect::new(16, 484, 198, 524);

        // Right main pane (x = 214..812)
        let archive_title_rect = Rect::new(214, 74, 514, 104);
        let search_box = Rect::new(520, 74, 812, 104);
        let search_clear = Rect::new(788, 79, 808, 99);

        let table_frame = Rect::new(214, 110, 812, 374);
        let table_header = Rect::new(214, 110, 812, 134);
        let table_body = Rect::new(214, 134, 812, 374);
        let table_rows = core::array::from_fn(|i| {
            let y0 = 134 + (i as i32) * TABLE_ROW_H;
            Rect::new(215, y0, 811, y0 + TABLE_ROW_H)
        });

        let preview_frame = Rect::new(214, 380, 812, 530);
        let preview_header = Rect::new(214, 380, 812, 404);
        let preview_title = Rect::new(220, 382, 636, 402);
        let tab_preview = Rect::new(642, 382, 720, 402);
        let tab_log = Rect::new(724, 382, 808, 402);
        let preview_body = Rect::new(215, 405, 811, 529);

        let status_bar = Rect::new(1, 535, 819, 559);

        Self {
            app_ctl_rect,
            toolbar_bg,
            btn_new_zip,
            btn_add_sample,
            btn_extract_sel,
            btn_extract_all,
            btn_verify,
            btn_create_tar,
            btn_refresh,
            sources_card,
            src_tabs,
            disk_card,
            disk_rows,
            stats_card,
            stats_summary_rect,
            stats_ratio_rect,
            stats_integrity_rect,
            archive_title_rect,
            search_box,
            search_clear,
            table_frame,
            table_header,
            table_body,
            table_rows,
            preview_frame,
            preview_header,
            preview_title,
            tab_preview,
            tab_log,
            preview_body,
            status_bar,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32, has_filter: bool) -> Option<HitTarget> {
        let toolbar_btns = [
            (ToolbarBtn::NewZip, self.btn_new_zip),
            (ToolbarBtn::AddSample, self.btn_add_sample),
            (ToolbarBtn::ExtractSelected, self.btn_extract_sel),
            (ToolbarBtn::ExtractAll, self.btn_extract_all),
            (ToolbarBtn::VerifyIntegrity, self.btn_verify),
            (ToolbarBtn::CreateTar, self.btn_create_tar),
            (ToolbarBtn::RefreshHome, self.btn_refresh),
        ];
        for (btn, r) in toolbar_btns {
            if r.contains_point(x, y) {
                return Some(HitTarget::Toolbar(btn));
            }
        }
        for (src, r) in self.src_tabs {
            if r.contains_point(x, y) {
                return Some(HitTarget::SourceTab(src));
            }
        }
        for (i, r) in self.disk_rows.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(HitTarget::DiskArchive(i));
            }
        }
        if has_filter && self.search_clear.contains_point(x, y) {
            return Some(HitTarget::SearchClear);
        }
        if self.search_box.contains_point(x, y) {
            return Some(HitTarget::SearchBox);
        }
        for (i, r) in self.table_rows.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(HitTarget::TableRow(i));
            }
        }
        if self.tab_preview.contains_point(x, y) {
            return Some(HitTarget::PreviewTabContent);
        }
        if self.tab_log.contains_point(x, y) {
            return Some(HitTarget::PreviewTabLog);
        }
        if self.preview_body.contains_point(x, y) {
            return Some(HitTarget::PreviewBody);
        }
        None
    }
}

#[cfg(target_os = "none")]
pub mod paint {
    use alloc::{format, string::String};
    use gui_core::{Color, Font8x16, Rect, SurfaceMut};
    use uitk::{
        fonts::{self, Weight},
        widgets,
    };

    use super::{AppLayout, HitTarget, ToolbarBtn, TITLEBAR_H, VISIBLE_DISK_ROWS, VISIBLE_TABLE_ROWS};
    use crate::{
        archive::{
            bytes_to_hex, calc_ratio_saved_pct, entry_type_label, format_bytes, ArchiveFormat,
        },
        engine::{ArcBoxEngine, IntegrityState, PreviewTab, StatusKind},
    };

    // High-contrast dark-glass palette (matching FreeModOS desktop aesthetic)
    const BG_CANVAS: Color = Color::rgb(13, 18, 30);
    const BG_TOOLBAR: Color = Color::rgb(20, 27, 43);
    const BG_CARD: Color = Color::rgb(17, 24, 38);
    const BG_CARD_HDR: Color = Color::rgb(24, 34, 54);
    const BG_INSET: Color = Color::rgb(10, 14, 24);
    const BG_ROW_ALT: Color = Color::rgb(20, 28, 44);
    const BG_BTN: Color = Color::rgb(30, 41, 63);
    const BG_BTN_HOVER: Color = Color::rgb(42, 58, 88);
    const BG_BTN_PRIMARY: Color = Color::rgb(30, 64, 150);
    const BG_BTN_PRIMARY_HOV: Color = Color::rgb(37, 82, 186);
    const BG_TAB_ACTIVE: Color = Color::rgb(26, 66, 122);
    const BG_ROW_SEL: Color = Color::rgb(28, 76, 140);
    const BG_ROW_HOV: Color = Color::rgb(26, 37, 58);

    const BORDER_SUBTLE: Color = Color::rgb(40, 54, 80);
    const BORDER_BRIGHT: Color = Color::rgb(68, 94, 134);
    const ACCENT_CYAN: Color = Color::rgb(56, 189, 248);
    const ACCENT_BLUE: Color = Color::rgb(96, 165, 250);

    const TXT_PRIMARY: Color = Color::rgb(241, 246, 252);
    const TXT_SOFT: Color = Color::rgb(202, 216, 236);
    const TXT_MUTED: Color = Color::rgb(138, 158, 188);
    const TXT_DIM: Color = Color::rgb(96, 114, 144);

    const COL_SUCCESS: Color = Color::rgb(52, 211, 153);
    const COL_SUCCESS_BG: Color = Color::rgb(16, 64, 48);
    const COL_WARN: Color = Color::rgb(251, 191, 36);
    const COL_WARN_BG: Color = Color::rgb(68, 48, 14);
    const COL_DANGER: Color = Color::rgb(251, 113, 133);
    const COL_DANGER_BG: Color = Color::rgb(82, 20, 36);
    const COL_VIOLET: Color = Color::rgb(167, 139, 250);

    pub fn draw(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
        active_win: bool,
        hover: Option<HitTarget>,
    ) {
        widgets::draw_window_frame(surf, font, "ArcBox Archive Manager", active_win, true);
        let client = Rect::new(1, TITLEBAR_H, surf.width as i32 - 1, surf.height as i32 - 1);
        surf.fill_rect(client, BG_CANVAS);

        draw_toolbar(surf, font, layout, hover);
        draw_sidebar(surf, font, engine, layout, hover);
        draw_header_and_search(surf, font, engine, layout, hover);
        draw_table(surf, font, engine, layout, hover);
        draw_preview_panel(surf, font, engine, layout, hover);
        draw_status_bar(surf, font, engine, layout);
    }

    fn draw_toolbar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        layout: &AppLayout,
        hover: Option<HitTarget>,
    ) {
        surf.fill_rect(layout.toolbar_bg, BG_TOOLBAR);
        surf.fill_rect(
            Rect::new(
                layout.toolbar_bg.left,
                layout.toolbar_bg.bottom - 1,
                layout.toolbar_bg.right,
                layout.toolbar_bg.bottom,
            ),
            BORDER_SUBTLE,
        );

        let items = [
            (ToolbarBtn::NewZip, layout.btn_new_zip, "New ZIP", true),
            (ToolbarBtn::AddSample, layout.btn_add_sample, "Add sample.txt", false),
            (ToolbarBtn::ExtractSelected, layout.btn_extract_sel, "Extract Selected", false),
            (ToolbarBtn::ExtractAll, layout.btn_extract_all, "Extract All", false),
            (ToolbarBtn::VerifyIntegrity, layout.btn_verify, "Verify Integrity", false),
            (ToolbarBtn::CreateTar, layout.btn_create_tar, "Create TAR", false),
            (ToolbarBtn::RefreshHome, layout.btn_refresh, "Refresh /home", false),
        ];

        for (btn, rect, label, primary) in items {
            let hovered = hover == Some(HitTarget::Toolbar(btn));
            let bg = if primary {
                if hovered { BG_BTN_PRIMARY_HOV } else { BG_BTN_PRIMARY }
            } else if hovered {
                BG_BTN_HOVER
            } else {
                BG_BTN
            };
            let border = if primary {
                ACCENT_CYAN
            } else if hovered {
                BORDER_BRIGHT
            } else {
                BORDER_SUBTLE
            };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);
            let tw = fonts::text_width(Weight::Bold, 12, label);
            let tx = rect.left + ((rect.width() - tw) / 2).max(4);
            let ty = rect.top + (rect.height() - 14) / 2;
            fonts::draw_text(surf, font, Weight::Bold, 12, tx, ty, label, TXT_PRIMARY, rect);
        }
    }

    fn draw_sidebar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
        hover: Option<HitTarget>,
    ) {
        // 1. Quick Sources Card
        draw_card_shell(surf, font, layout.sources_card, "QUICK SOURCES");
        for (src, rect) in layout.src_tabs {
            let selected = engine.source == src;
            let hovered = hover == Some(HitTarget::SourceTab(src));
            let bg = if selected {
                BG_TAB_ACTIVE
            } else if hovered {
                BG_BTN_HOVER
            } else {
                BG_INSET
            };
            let border = if selected { ACCENT_CYAN } else { BORDER_SUBTLE };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);
            if selected {
                surf.fill_rect(
                    Rect::new(rect.left + 2, rect.top + 5, rect.left + 5, rect.bottom - 5),
                    ACCENT_CYAN,
                );
            }
            let badge = match src {
                crate::engine::SourceKind::DemoZip => "ZIP",
                crate::engine::SourceKind::DemoTar => "TAR",
                crate::engine::SourceKind::HomeFiles => "DIR",
                crate::engine::SourceKind::RepoFmp => "FMP",
            };
            let ty = rect.top + (rect.height() - 14) / 2;
            let clip = Rect::new(rect.left + 10, rect.top + 2, rect.right - 36, rect.bottom - 2);
            fonts::draw_text(
                surf,
                font,
                if selected { Weight::Bold } else { Weight::Regular },
                12,
                rect.left + 10,
                ty,
                src.label(),
                if selected { TXT_PRIMARY } else { TXT_SOFT },
                clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                rect.right - 34,
                ty,
                badge,
                if selected { ACCENT_CYAN } else { TXT_DIM },
                rect,
            );
        }

        // 2. Discovered Archives on Disk Card
        let disk_title = if engine.source == crate::engine::SourceKind::RepoFmp {
            "/HOME/REPO (.FMP)"
        } else {
            "/HOME ARCHIVES"
        };
        draw_card_shell(surf, font, layout.disk_card, disk_title);
        let list = engine.active_disk_list();
        if list.is_empty() {
            let empty_clip = Rect::new(
                layout.disk_card.left + 10,
                layout.disk_card.top + 32,
                layout.disk_card.right - 10,
                layout.disk_card.bottom - 8,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                empty_clip.left,
                empty_clip.top + 6,
                "No archives found on disk.",
                TXT_DIM,
                empty_clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                empty_clip.left,
                empty_clip.top + 24,
                "Use New ZIP or Create TAR.",
                TXT_DIM,
                empty_clip,
            );
        } else {
            for i in 0..VISIBLE_DISK_ROWS {
                let Some(item) = list.get(i) else { break };
                let r = layout.disk_rows[i];
                let selected = engine.selected_disk_idx == Some(i)
                    && engine.archive.source_path.as_deref() == Some(item.path.as_str());
                let hovered = hover == Some(HitTarget::DiskArchive(i));
                let bg = if selected {
                    BG_ROW_SEL
                } else if hovered {
                    BG_ROW_HOV
                } else {
                    BG_INSET
                };
                surf.fill_rounded_rect(r, 4, bg);
                if selected {
                    surf.draw_rounded_outline(r, 4, ACCENT_BLUE);
                }
                let ty = r.top + (r.height() - 14) / 2;
                let name_clip = Rect::new(r.left + 6, r.top + 2, r.right - 36, r.bottom - 2);
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Regular,
                    12,
                    r.left + 6,
                    ty,
                    &truncate_ascii(&item.name, 20),
                    if selected { TXT_PRIMARY } else { TXT_SOFT },
                    name_clip,
                );
                fonts::draw_text(
                    surf,
                    font,
                    Weight::Bold,
                    12,
                    r.right - 34,
                    ty,
                    item.format_tag,
                    ACCENT_CYAN,
                    r,
                );
            }
        }

        // 3. Archive Stats Card
        draw_card_shell(surf, font, layout.stats_card, "ARCHIVE STATS");
        let a = &engine.archive;
        let sx = layout.stats_summary_rect.left;
        let clip_s = layout.stats_summary_rect;
        let l1 = format!(
            "Entries: {} file(s), {} dir",
            a.file_count(),
            a.dir_count()
        );
        let l2 = format!("Raw: {}", format_bytes(a.total_raw_bytes()));
        let l3 = format!("Packed: {}", format_bytes(a.total_packed_bytes()));
        fonts::draw_text(surf, font, Weight::Bold, 12, sx, clip_s.top, &l1, TXT_PRIMARY, clip_s);
        fonts::draw_text(surf, font, Weight::Regular, 12, sx, clip_s.top + 17, &l2, TXT_SOFT, clip_s);
        fonts::draw_text(surf, font, Weight::Regular, 12, sx, clip_s.top + 33, &l3, TXT_MUTED, clip_s);

        // Compression Ratio Bar (pure integer math)
        let rr = layout.stats_ratio_rect;
        let saved = a.saved_ratio_pct();
        let ratio_txt = format!("Saved: {}% ({})", saved, a.format.tag());
        fonts::draw_text(surf, font, Weight::Bold, 12, rr.left, rr.top, &ratio_txt, ACCENT_CYAN, rr);
        let bar_bg = Rect::new(rr.left, rr.top + 18, rr.right, rr.top + 28);
        surf.fill_rounded_rect(bar_bg, 4, BG_INSET);
        surf.draw_rounded_outline(bar_bg, 4, BORDER_SUBTLE);
        if saved > 0 {
            let inner_w = (bar_bg.width() - 2).max(1);
            let fill_w = (((inner_w * (saved as i32)) / 100).max(6)).min(inner_w);
            let rad = (fill_w / 2).min(3);
            let bar_fg = Rect::new(
                bar_bg.left + 1,
                bar_bg.top + 1,
                bar_bg.left + 1 + fill_w,
                bar_bg.bottom - 1,
            );
            surf.fill_rounded_rect(bar_fg, rad, ACCENT_BLUE);
        }

        // Integrity Badge
        let ir = layout.stats_integrity_rect;
        let (ibg, iborder, itxt) = match engine.integrity {
            IntegrityState::Verified => (COL_SUCCESS_BG, COL_SUCCESS, COL_SUCCESS),
            IntegrityState::Warning => (COL_WARN_BG, COL_WARN, COL_WARN),
            IntegrityState::Failed => (COL_DANGER_BG, COL_DANGER, COL_DANGER),
        };
        surf.fill_rounded_rect(ir, 5, ibg);
        surf.draw_rounded_outline(ir, 5, iborder);
        let title_y = ir.top + 4;
        let val_y = ir.top + 20;
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            ir.left + 8,
            title_y,
            "INTEGRITY",
            TXT_MUTED,
            ir,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            ir.left + 8,
            val_y,
            &truncate_ascii(&engine.integrity_summary, 22),
            itxt,
            ir,
        );
    }

    fn draw_card_shell(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, rect: Rect, title: &str) {
        surf.fill_rounded_rect(rect, 6, BG_CARD);
        surf.draw_rounded_outline(rect, 6, BORDER_SUBTLE);
        let hdr = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.top + 22);
        surf.fill_rect(hdr, BG_CARD_HDR);
        surf.fill_rect(
            Rect::new(rect.left + 1, rect.top + 22, rect.right - 1, rect.top + 23),
            BORDER_SUBTLE,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            rect.left + 10,
            rect.top + 4,
            title,
            ACCENT_CYAN,
            hdr,
        );
    }

    fn draw_header_and_search(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
        hover: Option<HitTarget>,
    ) {
        // Active Archive Header Pill
        let tr = layout.archive_title_rect;
        surf.fill_rounded_rect(tr, 5, BG_CARD);
        surf.draw_rounded_outline(tr, 5, BORDER_SUBTLE);
        let tag_rect = Rect::new(tr.left + 6, tr.top + 5, tr.left + 54, tr.bottom - 5);
        let tag_col = match engine.archive.format {
            ArchiveFormat::Zip => BG_BTN_PRIMARY,
            ArchiveFormat::Tar => COL_WARN_BG,
            ArchiveFormat::Fmp => Color::rgb(68, 34, 118),
        };
        surf.fill_rounded_rect(tag_rect, 4, tag_col);
        let tag_s = engine.archive.format.tag();
        let tw = fonts::text_width(Weight::Bold, 12, tag_s);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            tag_rect.left + ((tag_rect.width() - tw) / 2).max(2),
            tag_rect.top + 3,
            tag_s,
            TXT_PRIMARY,
            tag_rect,
        );
        let name_clip = Rect::new(tr.left + 62, tr.top + 4, tr.right - 8, tr.bottom - 4);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            14,
            name_clip.left,
            tr.top + 7,
            &truncate_ascii(&engine.archive.name, 30),
            TXT_PRIMARY,
            name_clip,
        );

        // Filter/Search Textbox
        let sb = layout.search_box;
        surf.fill_rounded_rect(sb, 5, BG_INSET);
        let border = if engine.filter_focused {
            ACCENT_CYAN
        } else if !engine.filter.is_empty() {
            COL_WARN
        } else if hover == Some(HitTarget::SearchBox) {
            BORDER_BRIGHT
        } else {
            BORDER_SUBTLE
        };
        surf.draw_rounded_outline(sb, 5, border);
        let clip = Rect::new(sb.left + 8, sb.top + 2, sb.right - 26, sb.bottom - 2);
        let ty = sb.top + 8;
        if engine.filter.is_empty() && !engine.filter_focused {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                sb.left + 8,
                ty,
                "Filter entries by name or type (/)...",
                TXT_DIM,
                clip,
            );
        } else {
            let p1 = fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                sb.left + 8,
                ty,
                "Filter: ",
                ACCENT_CYAN,
                clip,
            );
            let p2 = fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                p1,
                ty,
                &engine.filter,
                TXT_PRIMARY,
                clip,
            );
            if engine.filter_focused {
                surf.fill_rect(
                    Rect::new(p2 + 2, sb.top + 6, p2 + 4, sb.bottom - 6),
                    ACCENT_CYAN,
                );
            }
        }
        if !engine.filter.is_empty() {
            let cb = layout.search_clear;
            let hov = hover == Some(HitTarget::SearchClear);
            surf.fill_rounded_rect(cb, 3, if hov { COL_DANGER_BG } else { BG_BTN });
            fonts::draw_text(surf, font, Weight::Bold, 12, cb.left + 6, cb.top + 3, "x", TXT_PRIMARY, cb);
        }
    }

    fn draw_table(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
        hover: Option<HitTarget>,
    ) {
        surf.fill_rounded_rect(layout.table_frame, 6, BG_CARD);
        surf.draw_rounded_outline(layout.table_frame, 6, BORDER_SUBTLE);

        // Header bar
        let hdr = layout.table_header;
        surf.fill_rect(
            Rect::new(hdr.left + 1, hdr.top + 1, hdr.right - 1, hdr.bottom),
            BG_CARD_HDR,
        );
        surf.fill_rect(
            Rect::new(hdr.left + 1, hdr.bottom - 1, hdr.right - 1, hdr.bottom),
            BORDER_SUBTLE,
        );

        let cols = [
            (222, "Name"),
            (454, "Type"),
            (506, "Size"),
            (572, "Packed"),
            (638, "Ratio"),
            (692, "CRC32 / Method"),
        ];
        for (cx, label) in cols {
            fonts::draw_text(surf, font, Weight::Bold, 12, cx, hdr.top + 5, label, ACCENT_CYAN, hdr);
        }

        if engine.filtered_indices.is_empty() {
            let empty_rect = Rect::new(
                layout.table_body.left + 16,
                layout.table_body.top + 24,
                layout.table_body.right - 16,
                layout.table_body.top + 60,
            );
            let msg = if engine.archive.entries.is_empty() {
                "No entries in current archive. Pick a source tab or click New ZIP."
            } else {
                "No entries match the current search filter."
            };
            fonts::draw_text(surf, font, Weight::Regular, 14, empty_rect.left, empty_rect.top, msg, TXT_MUTED, empty_rect);
            return;
        }

        for row_i in 0..VISIBLE_TABLE_ROWS {
            let filtered_pos = engine.scroll_row + row_i;
            let Some(&entry_idx) = engine.filtered_indices.get(filtered_pos) else {
                break;
            };
            let Some(entry) = engine.archive.entries.get(entry_idx) else {
                break;
            };
            let r = layout.table_rows[row_i];
            let selected = filtered_pos == engine.selected_row;
            let hovered = hover == Some(HitTarget::TableRow(row_i));
            let bg = if selected {
                BG_ROW_SEL
            } else if hovered {
                BG_ROW_HOV
            } else if row_i % 2 == 1 {
                BG_ROW_ALT
            } else {
                BG_CARD
            };
            surf.fill_rect(r, bg);
            if selected {
                surf.fill_rect(Rect::new(r.left, r.top, r.left + 3, r.bottom), ACCENT_CYAN);
            }

            let ty = r.top + 5;
            let name_clip = Rect::new(222, r.top + 1, 448, r.bottom - 1);
            let name_col = if !entry.path_safe {
                COL_DANGER
            } else if selected {
                TXT_PRIMARY
            } else {
                TXT_SOFT
            };
            let display_name = if entry.path_safe {
                truncate_ascii(&entry.name, 31)
            } else {
                format!("[!] {}", truncate_ascii(&entry.name, 26))
            };
            fonts::draw_text(
                surf,
                font,
                if selected { Weight::Bold } else { Weight::Regular },
                12,
                222,
                ty,
                &display_name,
                name_col,
                name_clip,
            );

            let typ = entry_type_label(&entry.name, entry.is_dir);
            let typ_col = match typ {
                "DIR" => COL_WARN,
                "ELF" => COL_VIOLET,
                "MD" | "TXT" => ACCENT_CYAN,
                _ => TXT_MUTED,
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                454,
                ty,
                typ,
                typ_col,
                Rect::new(452, r.top, 502, r.bottom),
            );

            let sz = format_bytes(entry.raw_size);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                506,
                ty,
                &sz,
                TXT_SOFT,
                Rect::new(504, r.top, 568, r.bottom),
            );

            let pk = format_bytes(entry.packed_size);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                572,
                ty,
                &pk,
                TXT_MUTED,
                Rect::new(570, r.top, 634, r.bottom),
            );

            let ratio_s = if entry.is_dir {
                String::from("DIR")
            } else {
                format!("{}%", calc_ratio_saved_pct(entry.raw_size, entry.packed_size))
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                638,
                ty,
                &ratio_s,
                TXT_SOFT,
                Rect::new(636, r.top, 688, r.bottom),
            );

            let check_s = if !entry.integrity_ok {
                String::from("BAD CHECKSUM")
            } else if engine.archive.format == ArchiveFormat::Fmp {
                format!("sha:{}", bytes_to_hex(&entry.sha256[..4]))
            } else {
                format!("{:08X} {}", entry.crc32, entry.method.short_label())
            };
            let check_col = if entry.integrity_ok { COL_SUCCESS } else { COL_DANGER };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                12,
                692,
                ty,
                &check_s,
                check_col,
                Rect::new(690, r.top, 808, r.bottom),
            );
        }

        // Scrollbar thumb when entries exceed visible window
        let total = engine.filtered_indices.len();
        if total > VISIBLE_TABLE_ROWS {
            let track = Rect::new(806, layout.table_body.top + 2, 810, layout.table_body.bottom - 2);
            surf.fill_rect(track, BG_INSET);
            let th = ((track.height() * VISIBLE_TABLE_ROWS as i32) / total as i32).max(16);
            let max_scroll = total - VISIBLE_TABLE_ROWS;
            let ty = track.top
                + ((track.height() - th) * engine.scroll_row.min(max_scroll) as i32)
                    / max_scroll.max(1) as i32;
            surf.fill_rounded_rect(Rect::new(track.left, ty, track.right, ty + th), 2, ACCENT_BLUE);
        }
    }

    fn draw_preview_panel(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
        hover: Option<HitTarget>,
    ) {
        surf.fill_rounded_rect(layout.preview_frame, 6, BG_CARD);
        surf.draw_rounded_outline(layout.preview_frame, 6, BORDER_SUBTLE);

        let ph = layout.preview_header;
        surf.fill_rect(
            Rect::new(ph.left + 1, ph.top + 1, ph.right - 1, ph.bottom),
            BG_CARD_HDR,
        );
        surf.fill_rect(
            Rect::new(ph.left + 1, ph.bottom - 1, ph.right - 1, ph.bottom),
            BORDER_SUBTLE,
        );

        let header_text = if engine.preview_tab == PreviewTab::Log {
            format!("ACTIVITY LOG ({} events)", engine.logs.len())
        } else if let Some(e) = engine.selected_entry() {
            format!("PREVIEW: {}", truncate_ascii(&e.name, 46))
        } else {
            String::from("PREVIEW")
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            layout.preview_title.left,
            layout.preview_title.top + 3,
            &header_text,
            ACCENT_CYAN,
            layout.preview_title,
        );

        // Mode tabs: Preview / Activity Log
        let p_active = engine.preview_tab == PreviewTab::Content;
        draw_mini_tab(
            surf,
            font,
            layout.tab_preview,
            "Preview",
            p_active,
            hover == Some(HitTarget::PreviewTabContent),
        );
        draw_mini_tab(
            surf,
            font,
            layout.tab_log,
            "Activity Log",
            !p_active,
            hover == Some(HitTarget::PreviewTabLog),
        );

        // Monospace preview/log content body
        let body = layout.preview_body;
        surf.fill_rect(body, BG_INSET);
        let lines = engine.preview_lines();
        let line_h = 17;
        let max_vis = ((body.height() - 6) / line_h).max(1) as usize;

        for (i, line) in lines
            .iter()
            .skip(engine.preview_scroll)
            .take(max_vis)
            .enumerate()
        {
            let y = body.top + 4 + (i as i32) * line_h;
            let col = if engine.preview_tab == PreviewTab::Content && engine.preview_scroll + i == 0
            {
                ACCENT_BLUE
            } else if line.starts_with("Warning:") || line.contains("BLOCKED") {
                COL_DANGER
            } else if line.starts_with("FMPK Manifest:") {
                COL_VIOLET
            } else {
                TXT_SOFT
            };
            surf.draw_text_8x16(
                font,
                body.left + 8,
                y,
                &truncate_ascii(line, 72),
                col,
                None,
                body,
            );
        }
    }

    fn draw_mini_tab(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
    ) {
        let bg = if active {
            BG_TAB_ACTIVE
        } else if hovered {
            BG_BTN_HOVER
        } else {
            BG_BTN
        };
        let border = if active { ACCENT_CYAN } else { BORDER_SUBTLE };
        surf.fill_rounded_rect(rect, 4, bg);
        surf.draw_rounded_outline(rect, 4, border);
        let tw = fonts::text_width(Weight::Bold, 12, label);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            rect.left + ((rect.width() - tw) / 2).max(3),
            rect.top + 3,
            label,
            if active { TXT_PRIMARY } else { TXT_MUTED },
            rect,
        );
    }

    fn draw_status_bar(
        surf: &mut SurfaceMut<'_>,
        font: &Font8x16<'_>,
        engine: &ArcBoxEngine,
        layout: &AppLayout,
    ) {
        let sb = layout.status_bar;
        surf.fill_rect(sb, BG_TOOLBAR);
        surf.fill_rect(Rect::new(sb.left, sb.top, sb.right, sb.top + 1), BORDER_SUBTLE);

        let dot_col = match engine.status_kind {
            StatusKind::Info => ACCENT_CYAN,
            StatusKind::Success => COL_SUCCESS,
            StatusKind::Warning => COL_WARN,
            StatusKind::Error => COL_DANGER,
        };
        surf.fill_rounded_rect(Rect::new(sb.left + 10, sb.top + 8, sb.left + 18, sb.top + 16), 4, dot_col);

        let hint = "Up/Dn: Nav  Enter: Preview  /: Filter  Alt+F4: Exit";
        let hw = fonts::text_width(Weight::Regular, 12, hint);
        let hx = (sb.right - hw - 10).max(sb.left + 180);
        let msg_clip = Rect::new(sb.left + 24, sb.top + 2, (hx - 12).max(sb.left + 40), sb.bottom - 2);
        let msg_txt = fit_text(Weight::Regular, 12, &engine.status, msg_clip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            msg_clip.left,
            sb.top + 5,
            &msg_txt,
            TXT_PRIMARY,
            msg_clip,
        );

        let hint_clip = Rect::new(hx - 2, sb.top + 2, sb.right - 6, sb.bottom - 2);
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            hx,
            sb.top + 5,
            hint,
            TXT_DIM,
            hint_clip,
        );
    }

    fn fit_text(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
        if max_w <= 0 || s.is_empty() {
            return String::new();
        }
        if fonts::text_width(weight, px, s) <= max_w {
            return String::from(s);
        }
        let ell = "...";
        let ell_w = fonts::text_width(weight, px, ell);
        if ell_w >= max_w {
            return String::new();
        }
        let mut out = String::new();
        for ch in s.chars() {
            out.push(ch);
            if fonts::text_width(weight, px, &out) + ell_w > max_w {
                out.pop();
                break;
            }
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push_str(ell);
        out
    }

    fn truncate_ascii(s: &str, max_chars: usize) -> String {
        let count = s.chars().count();
        if count <= max_chars {
            return String::from(s);
        }
        if max_chars <= 3 {
            return s.chars().take(max_chars).collect();
        }
        let mut out: String = s.chars().take(max_chars - 3).collect();
        out.push_str("...");
        out
    }
}
