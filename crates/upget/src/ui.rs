//! Dark-glass `uitk` Studio GUI for UpGet (`900x600` at `(60, 44)`, zero-float, heap-boxed).

#![cfg(target_os = "none")]
#![deny(clippy::float_arithmetic)]

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    clipboard, desktop_theme,
    fonts::{self, Weight},
    vk_to_ascii, widgets, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_HOME, VK_END, VK_RETURN, VK_SPACE, VK_UP, WS_VISIBLE,
};

use crate::catalog::{
    category_count, find_recipe, Category, CompatTier, PackageKind, RunnerKind, TierFilter, RECIPES,
};
use crate::engine::{
    format_bytes_human, parse_default_recipe_slot, read_embedded_default_slot, FocusField,
    UpgetState, DOWNLOADS_DIR, UPSTREAM_ROOT, VISIBLE_LIST_ROWS,
};
use crate::layout::{self, HitTarget, WIN_H, WIN_W, WIN_X, WIN_Y};
use crate::ops::{
    self, install_recipe_on_disk, launch_recipe_on_disk, read_local_recipe_json_id,
    remove_recipe_on_disk, scan_installed_state, verify_recipe_on_disk,
};
use crate::semantic::{self, SemanticEffect, RUNTIME_IDS};

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

const COL_EMERALD_BG: Color = Color::rgb(16, 62, 48);
const COL_EMERALD_FG: Color = Color::rgb(74, 222, 128);
const COL_SKY_BG: Color = Color::rgb(16, 52, 82);
const COL_SKY_FG: Color = Color::rgb(56, 189, 248);
const COL_AMBER_BG: Color = Color::rgb(74, 48, 16);
const COL_AMBER_FG: Color = Color::rgb(251, 191, 36);
const COL_ROSE_BG: Color = Color::rgb(82, 24, 38);
const COL_ROSE_FG: Color = Color::rgb(251, 113, 133);
const COL_PRIMARY_BTN: Color = Color::rgb(37, 99, 235);
const COL_PRIMARY_BTN_HOVER: Color = Color::rgb(59, 130, 246);
const COL_GREEN_BTN: Color = Color::rgb(22, 130, 74);
const COL_GREEN_BTN_HOVER: Color = Color::rgb(34, 160, 92);

struct GuiApp {
    state: UpgetState,
    font: Font8x16<'static>,
    hover: Option<HitTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl GuiApp {
    fn new(cli_preselect: Option<String>) -> Self {
        let slot = read_embedded_default_slot();
        let slot_id = parse_default_recipe_slot(&slot);
        let default_id = cli_preselect
            .or_else(|| slot_id.filter(|s| s != "upget"))
            .or_else(read_local_recipe_json_id);

        let mut state = UpgetState::new(default_id.as_deref());
        scan_installed_state(&mut state);
        if state.installed_count() > 0 {
            let n = state.installed_count();
            state.push_log(format!("[scan] Found {n}/23 upstream apps installed in {UPSTREAM_ROOT}"));
        }

        Self {
            state,
            font: Font8x16::embedded(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn window_title(&self) -> String {
        if self.state.launched_default_id != "upget" {
            format!(
                "UpGet - {} (Official Upstream Installer)",
                self.state.selected_recipe().title
            )
        } else {
            String::from("UpGet - Official Upstream App Installer & Runtime Manager")
        }
    }

    fn sync_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.state);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let mut surf = client.surface_mut(win);
        let appearance = desktop_theme();
        let p = appearance.palette();

        let title = self.window_title();
        widgets::draw_window_frame_themed(
            &mut surf,
            &self.font,
            &title,
            win.active,
            true,
            appearance,
        );

        // Background canvas
        surf.fill_rect(
            Rect::from_xywh(1, 32, WIN_W - 2, WIN_H - 33),
            c(p.inset),
        );

        self.draw_header_bar(&mut surf, p);
        self.draw_left_pane(&mut surf, p);
        self.draw_right_pane(&mut surf, p);
        self.draw_status_bar(&mut surf, p);

        drop(surf);
        let _ = client.commit_full(win);
        if publish_sem {
            self.sync_semantic(client, win);
        }
    }

    fn draw_button(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        label: &str,
        bg: Color,
        border: Color,
        fg: Color,
    ) {
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let tw = fonts::text_width(Weight::Bold, 12, label);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - 14) / 2).max(2);
        fonts::draw_text(surf, &self.font, Weight::Bold, 12, tx, ty, label, fg, rect);
    }

    fn draw_header_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(layout::HEADER_BAR, c(p.bar));
        surf.fill_rect(
            Rect::from_xywh(0, layout::HEADER_BAR.bottom - 1, WIN_W, 1),
            c(p.line),
        );

        for (i, &cat) in Category::ALL_TABS.iter().enumerate() {
            let rect = layout::CAT_PILLS[i];
            let active = self.state.category == cat;
            let hovered = self.hover == Some(HitTarget::CategoryTab(i));
            let bg = if active {
                COL_PRIMARY_BTN
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if active { COL_SKY_FG } else { c(p.line) };
            let fg = if active { Color::rgb(255, 255, 255) } else { c(p.text) };
            let txt = format!("{} {}", cat.label(), category_count(cat));
            self.draw_button(surf, rect, &txt, bg, border, fg);
        }

        // Quick runtime status pills
        let rt_short = ["Node", "Python", "Mesa"];
        for i in 0..3 {
            let rect = layout::RUNTIME_JUMP_PILLS[i];
            let inst = self.state.is_installed_id(RUNTIME_IDS[i]);
            let hovered = self.hover == Some(HitTarget::RuntimeJump(i));
            let bg = if inst {
                COL_EMERALD_BG
            } else if hovered {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let fg = if inst { COL_EMERALD_FG } else { c(p.muted) };
            let border = if inst { COL_EMERALD_FG } else { c(p.line) };
            let lbl = if inst {
                format!("* {}", rt_short[i])
            } else {
                String::from(rt_short[i])
            };
            self.draw_button(surf, rect, &lbl, bg, border, fg);
        }

        let ref_bg = if self.hover == Some(HitTarget::Refresh) {
            c(p.raised)
        } else {
            c(p.surface)
        };
        self.draw_button(surf, layout::BTN_REFRESH, "Refresh", ref_bg, c(p.line), c(p.text));

        let clr_bg = if self.hover == Some(HitTarget::ClearLog) {
            c(p.raised)
        } else {
            c(p.surface)
        };
        self.draw_button(surf, layout::BTN_CLEAR_LOG, "Clear Log", clr_bg, c(p.line), c(p.text));
    }

    fn draw_left_pane(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(layout::LEFT_PANE, 6, c(p.bar));
        surf.draw_rounded_outline(layout::LEFT_PANE, 6, c(p.line));

        // Search box
        let search_focused = self.state.focus == FocusField::Search;
        surf.fill_rounded_rect(layout::SEARCH_INPUT, 4, c(p.surface));
        surf.draw_rounded_outline(
            layout::SEARCH_INPUT,
            4,
            if search_focused { COL_SKY_FG } else { c(p.line) },
        );
        let search_txt = if self.state.search.is_empty() {
            "Search 23 upstream apps..."
        } else {
            self.state.search.as_str()
        };
        let search_col = if self.state.search.is_empty() {
            c(p.muted)
        } else {
            c(p.text)
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            layout::SEARCH_INPUT.left + 8,
            layout::SEARCH_INPUT.top + 6,
            search_txt,
            search_col,
            layout::SEARCH_INPUT,
        );

        let clr_bg = if self.hover == Some(HitTarget::ClearSearch) {
            c(p.raised)
        } else {
            c(p.surface)
        };
        self.draw_button(surf, layout::BTN_CLEAR_SEARCH, "Clear", clr_bg, c(p.line), c(p.muted));

        // Tier filter pills
        let tier_short = ["All", "Verified", "Ready", "Exp"];
        for (i, &tf) in TierFilter::ALL_FILTERS.iter().enumerate() {
            let rect = layout::TIER_PILLS[i];
            let active = self.state.tier_filter == tf;
            let bg = if active {
                COL_SKY_BG
            } else if self.hover == Some(HitTarget::TierFilter(i)) {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let fg = if active { COL_SKY_FG } else { c(p.muted) };
            let border = if active { COL_SKY_FG } else { c(p.line) };
            self.draw_button(surf, rect, tier_short[i], bg, border, fg);
        }

        // Recipe rows
        let vis = self.state.filtered_indices();
        let start = self.state.list_scroll.min(vis.len());
        let end = (start + VISIBLE_LIST_ROWS).min(vis.len());
        for (row, &idx) in vis[start..end].iter().enumerate() {
            let rect = layout::list_row_rect(row);
            let r = &RECIPES[idx];
            let sel = idx == self.state.selected_idx;
            let hov = self.hover == Some(HitTarget::ListRow(row));
            let inst = self.state.is_installed_idx(idx);

            let bg = if sel {
                Color::rgb(28, 44, 72)
            } else if hov {
                c(p.raised)
            } else {
                c(p.surface)
            };
            let border = if sel { COL_SKY_FG } else { c(p.line) };
            surf.fill_rounded_rect(rect, 5, bg);
            surf.draw_rounded_outline(rect, 5, border);

            // Title
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                rect.left + 8,
                rect.top + 4,
                r.title,
                c(p.text),
                Rect::from_xywh(rect.left + 6, rect.top + 2, 218, 18),
            );
            // Subtitle: Publisher + version
            let sub = format!("{} | v{}", r.publisher, r.version);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                rect.left + 8,
                rect.top + 22,
                &sub,
                c(p.muted),
                Rect::from_xywh(rect.left + 6, rect.top + 20, 218, 18),
            );

            // Tier badge
            let (t_bg, t_fg) = tier_colors(r.tier);
            let badge_r = Rect::from_xywh(rect.right - 72, rect.top + 4, 66, 15);
            surf.fill_rounded_rect(badge_r, 3, t_bg);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                badge_r.left + 6,
                badge_r.top + 1,
                r.tier.short_badge(),
                t_fg,
                badge_r,
            );

            // Installed pill
            if inst {
                let inst_r = Rect::from_xywh(rect.right - 72, rect.top + 21, 66, 15);
                surf.fill_rounded_rect(inst_r, 3, COL_EMERALD_BG);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    inst_r.left + 5,
                    inst_r.top + 1,
                    "Installed",
                    COL_EMERALD_FG,
                    inst_r,
                );
            }
        }

        if vis.is_empty() {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                layout::LIST_AREA.left + 12,
                layout::LIST_AREA.top + 20,
                "No recipes match your filter.",
                c(p.muted),
                layout::LIST_AREA,
            );
        }

        // Pagination footer
        self.draw_button(surf, layout::BTN_LIST_FIRST, "<<", c(p.surface), c(p.line), c(p.text));
        self.draw_button(surf, layout::BTN_LIST_PREV, "Prev", c(p.surface), c(p.line), c(p.text));
        self.draw_button(surf, layout::BTN_LIST_NEXT, "Next", c(p.surface), c(p.line), c(p.text));
        self.draw_button(surf, layout::BTN_LIST_LAST, ">>", c(p.surface), c(p.line), c(p.text));

        let total_pages = (vis.len() + VISIBLE_LIST_ROWS - 1) / VISIBLE_LIST_ROWS.max(1);
        let cur_page = if vis.is_empty() {
            0
        } else {
            (self.state.list_scroll / VISIBLE_LIST_ROWS) + 1
        };
        let pg_txt = format!("{cur_page}/{}", total_pages.max(1));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            12,
            layout::LIST_PAGE_LABEL.left + 26,
            layout::LIST_PAGE_LABEL.top + 5,
            &pg_txt,
            c(p.muted),
            layout::LIST_PAGE_LABEL,
        );
    }

    fn draw_right_pane(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let r = self.state.selected_recipe();
        let installed = self.state.is_installed_idx(self.state.selected_idx);

        // 1. Header & Zero-Rehosting Notice Card
        surf.fill_rounded_rect(layout::DETAIL_HEADER_CARD, 6, c(p.bar));
        surf.draw_rounded_outline(layout::DETAIL_HEADER_CARD, 6, c(p.line));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            15,
            364,
            82,
            r.title,
            c(p.text),
            Rect::from_xywh(364, 80, 396, 22),
        );

        self.draw_button(
            surf,
            layout::BTN_RECIPE_PREV,
            "< Prev",
            if self.hover == Some(HitTarget::RecipePrev) { c(p.raised) } else { c(p.surface) },
            c(p.line),
            c(p.text),
        );
        self.draw_button(
            surf,
            layout::BTN_RECIPE_NEXT,
            "Next >",
            if self.hover == Some(HitTarget::RecipeNext) { c(p.raised) } else { c(p.surface) },
            c(p.line),
            c(p.text),
        );

        let meta_line = format!(
            "{}  |  License: {}  |  v{}  |  ~{} MiB  |  {}",
            r.publisher,
            r.license,
            r.version,
            r.size_hint_mb,
            r.pkg_kind.label()
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            364,
            106,
            &meta_line,
            c(p.muted),
            Rect::from_xywh(364, 104, 514, 18),
        );

        // Tier + Installed + Non-affiliation banner
        let (t_bg, t_fg) = tier_colors(r.tier);
        let tier_box = Rect::from_xywh(364, 128, 162, 22);
        surf.fill_rounded_rect(tier_box, 4, t_bg);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, 372, 132, r.tier.label(), t_fg, tier_box);

        let st_box = Rect::from_xywh(532, 128, 112, 22);
        if installed {
            surf.fill_rounded_rect(st_box, 4, COL_EMERALD_BG);
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, 542, 132, "Installed", COL_EMERALD_FG, st_box);
        } else {
            surf.fill_rounded_rect(st_box, 4, c(p.surface));
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, 540, 132, "Not Installed", c(p.muted), st_box);
        }

        let notice_box = Rect::from_xywh(650, 128, 230, 22);
        surf.fill_rounded_rect(notice_box, 4, c(p.surface));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            656,
            133,
            "Direct vendor HTTPS (no rehosting)",
            COL_SKY_FG,
            notice_box,
        );

        // 2. Official Source & Dependencies Card
        surf.fill_rounded_rect(layout::DETAIL_SOURCE_CARD, 6, c(p.bar));
        surf.draw_rounded_outline(layout::DETAIL_SOURCE_CARD, 6, c(p.line));

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            364,
            170,
            &format!("Official URL: {}", r.url),
            COL_SKY_FG,
            Rect::from_xywh(364, 168, 514, 18),
        );

        let integrity_line = if r.sha256.is_empty() {
            format!("Integrity: Rolling official HTTPS (TLS + file magic) | Entry: {}", r.entry)
        } else {
            format!(
                "SHA-256: {}... | Entry: {} ({})",
                &r.sha256[..16.min(r.sha256.len())],
                r.entry,
                r.runner.label()
            )
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            364,
            188,
            &integrity_line,
            c(p.text),
            Rect::from_xywh(364, 186, 514, 18),
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            364,
            206,
            r.notes,
            c(p.muted),
            Rect::from_xywh(364, 204, 514, 16),
        );

        // Dependencies line + one-click Install Dependency button
        let missing_dep = self.state.missing_dependency();
        let dep_txt = if r.deps.is_empty() {
            String::from("Dependencies: None (standalone)")
        } else if let Some(dep) = missing_dep {
            format!("Dependencies: Missing {dep} (required)")
        } else {
            format!("Dependencies: {} [OK]", r.deps.join(", "))
        };
        let dep_col = if missing_dep.is_some() {
            COL_AMBER_FG
        } else {
            COL_EMERALD_FG
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            364,
            229,
            &dep_txt,
            dep_col,
            Rect::from_xywh(364, 226, 338, 20),
        );

        let dep_btn_txt = match missing_dep {
            Some(dep) => format!("Install {dep}"),
            None => String::from("Deps Ready"),
        };
        let dep_bg = if missing_dep.is_some() {
            if self.hover == Some(HitTarget::InstallDep) {
                COL_PRIMARY_BTN_HOVER
            } else {
                COL_PRIMARY_BTN
            }
        } else {
            c(p.surface)
        };
        let dep_fg = if missing_dep.is_some() {
            Color::rgb(255, 255, 255)
        } else {
            c(p.muted)
        };
        self.draw_button(surf, layout::BTN_INSTALL_DEP, &dep_btn_txt, dep_bg, c(p.line), dep_fg);

        // Local path input row
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            364,
            260,
            "Local:",
            c(p.muted),
            Rect::from_xywh(364, 254, 48, 26),
        );
        let lp_focused = self.state.focus == FocusField::LocalPath;
        surf.fill_rounded_rect(layout::LOCAL_PATH_INPUT, 4, c(p.surface));
        surf.draw_rounded_outline(
            layout::LOCAL_PATH_INPUT,
            4,
            if lp_focused { COL_SKY_FG } else { c(p.line) },
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            layout::LOCAL_PATH_INPUT.left + 8,
            layout::LOCAL_PATH_INPUT.top + 6,
            &self.state.local_path,
            c(p.text),
            layout::LOCAL_PATH_INPUT,
        );
        self.draw_button(
            surf,
            layout::BTN_RESET_LOCAL_HINT,
            "Default Path",
            if self.hover == Some(HitTarget::ResetLocalHint) { c(p.raised) } else { c(p.surface) },
            c(p.line),
            c(p.text),
        );

        // 3. Consent & Action Controls Card
        surf.fill_rounded_rect(layout::DETAIL_ACTION_CARD, 6, c(p.bar));
        surf.draw_rounded_outline(layout::DETAIL_ACTION_CARD, 6, c(p.line));

        let consent = self.state.consent_checked();
        let chk_bg = if consent {
            COL_EMERALD_BG
        } else if self.hover == Some(HitTarget::ConsentCheckbox) {
            c(p.raised)
        } else {
            c(p.surface)
        };
        surf.fill_rounded_rect(layout::CHK_CONSENT, 4, chk_bg);
        surf.draw_rounded_outline(
            layout::CHK_CONSENT,
            4,
            if consent { COL_EMERALD_FG } else { c(p.line) },
        );
        let box_r = Rect::from_xywh(layout::CHK_CONSENT.left + 8, layout::CHK_CONSENT.top + 5, 16, 16);
        surf.fill_rounded_rect(box_r, 3, if consent { COL_EMERALD_FG } else { c(p.bar) });
        surf.draw_rounded_outline(box_r, 3, if consent { COL_EMERALD_FG } else { c(p.muted) });
        if consent {
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, box_r.left + 3, box_r.top + 1, "x", Color::rgb(10, 20, 14), box_r);
        }
        let consent_txt = format!(
            "I agree to download directly from {} ({})",
            r.publisher, r.license
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            layout::CHK_CONSENT.left + 32,
            layout::CHK_CONSENT.top + 6,
            &consent_txt,
            if consent { COL_EMERALD_FG } else { c(p.text) },
            layout::CHK_CONSENT,
        );

        // Primary actions
        let off_enabled = !self.state.busy && (r.pkg_kind == PackageKind::LocalOrPortal || consent);
        let off_label = if r.pkg_kind == PackageKind::LocalOrPortal {
            "Show Official Vendor Portal Guide"
        } else {
            "Download & Install from Official Source"
        };
        let off_bg = if off_enabled {
            if self.hover == Some(HitTarget::InstallOfficial) {
                COL_PRIMARY_BTN_HOVER
            } else {
                COL_PRIMARY_BTN
            }
        } else {
            c(p.surface)
        };
        self.draw_button(
            surf,
            layout::BTN_INSTALL_OFFICIAL,
            off_label,
            off_bg,
            if off_enabled { COL_SKY_FG } else { c(p.line) },
            if off_enabled { Color::rgb(255, 255, 255) } else { c(p.muted) },
        );

        let loc_enabled = !self.state.busy && consent;
        let loc_bg = if loc_enabled {
            if self.hover == Some(HitTarget::InstallLocal) {
                c(p.raised)
            } else {
                COL_SKY_BG
            }
        } else {
            c(p.surface)
        };
        self.draw_button(
            surf,
            layout::BTN_INSTALL_LOCAL,
            "Install from /home/Downloads",
            loc_bg,
            if loc_enabled { COL_SKY_FG } else { c(p.line) },
            if loc_enabled { COL_SKY_FG } else { c(p.muted) },
        );

        // Secondary actions
        let launch_enabled = !self.state.busy && installed;
        let launch_label = match r.runner {
            RunnerKind::Peldr => "Launch via Peldr",
            RunnerKind::MsiExec => "Run MSI / Launch",
            RunnerKind::Node => "Launch (Node)",
            RunnerKind::Python => "Launch (Python)",
            RunnerKind::RuntimeLib => "Inspect DLLs",
        };
        let launch_bg = if launch_enabled {
            if self.hover == Some(HitTarget::Launch) {
                COL_GREEN_BTN_HOVER
            } else {
                COL_GREEN_BTN
            }
        } else {
            c(p.surface)
        };
        self.draw_button(
            surf,
            layout::BTN_LAUNCH,
            launch_label,
            launch_bg,
            if launch_enabled { COL_EMERALD_FG } else { c(p.line) },
            if launch_enabled { Color::rgb(255, 255, 255) } else { c(p.muted) },
        );

        self.draw_button(
            surf,
            layout::BTN_VERIFY,
            "Verify",
            if self.hover == Some(HitTarget::Verify) { c(p.raised) } else { c(p.surface) },
            c(p.line),
            c(p.text),
        );

        let rem_bg = if launch_enabled {
            if self.hover == Some(HitTarget::Remove) { COL_ROSE_BG } else { c(p.surface) }
        } else {
            c(p.surface)
        };
        self.draw_button(
            surf,
            layout::BTN_REMOVE,
            "Remove",
            rem_bg,
            if launch_enabled { COL_ROSE_FG } else { c(p.line) },
            if launch_enabled { COL_ROSE_FG } else { c(p.muted) },
        );

        self.draw_button(
            surf,
            layout::BTN_COPY_URL,
            "Copy Official URL",
            if self.hover == Some(HitTarget::CopyUrl) { c(p.raised) } else { c(p.surface) },
            c(p.line),
            c(p.text),
        );

        // 4. Progress & Activity Log Card
        surf.fill_rounded_rect(layout::DETAIL_LOG_CARD, 6, c(p.bar));
        surf.draw_rounded_outline(layout::DETAIL_LOG_CARD, 6, c(p.line));

        let prog_hdr = format!(
            "Progress: {}% — {}",
            self.state.progress_pct, self.state.progress_label
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            364,
            411,
            &prog_hdr,
            c(p.text),
            Rect::from_xywh(364, 409, 514, 18),
        );

        // Progress bar track + fill
        surf.fill_rounded_rect(layout::PROGRESS_BAR_RECT, 4, c(p.surface));
        surf.draw_rounded_outline(layout::PROGRESS_BAR_RECT, 4, c(p.line));
        let fill_w =
            ((layout::PROGRESS_BAR_RECT.width() - 2) * (self.state.progress_pct as i32)) / 100;
        if fill_w > 0 {
            let fill_r = Rect::from_xywh(
                layout::PROGRESS_BAR_RECT.left + 1,
                layout::PROGRESS_BAR_RECT.top + 1,
                fill_w,
                layout::PROGRESS_BAR_RECT.height() - 2,
            );
            let bar_col = if self.state.progress_pct >= 100 {
                COL_EMERALD_FG
            } else {
                COL_SKY_FG
            };
            surf.fill_rounded_rect(fill_r, 3, bar_col);
        }

        // Activity Log Well (last 7 lines)
        surf.fill_rounded_rect(layout::LOG_VIEW_RECT, 4, Color::rgb(11, 16, 26));
        surf.draw_rounded_outline(layout::LOG_VIEW_RECT, 4, c(p.line));
        let max_lines = 7usize;
        let skip = self.state.logs.len().saturating_sub(max_lines);
        for (i, line) in self.state.logs[skip..].iter().enumerate() {
            let ly = layout::LOG_VIEW_RECT.top + 4 + (i as i32) * 14;
            let col = if line.starts_with("[err]") {
                COL_ROSE_FG
            } else if line.starts_with("[ok]") {
                COL_EMERALD_FG
            } else if line.starts_with("[policy]") {
                COL_SKY_FG
            } else {
                c(p.muted)
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                layout::LOG_VIEW_RECT.left + 6,
                ly,
                line,
                col,
                layout::LOG_VIEW_RECT,
            );
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rect(layout::STATUS_BAR, c(p.bar));
        surf.fill_rect(
            Rect::from_xywh(0, layout::STATUS_BAR.top, WIN_W, 1),
            c(p.line),
        );
        let status = format!(
            "UpGet ({}/23 installed)  |  {}  |  Up/Dn: Select  Space: Consent  Enter: Install  Alt+F4: Quit",
            self.state.installed_count(),
            self.state.status_line
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            10,
            layout::STATUS_BAR.top + 7,
            &status,
            c(p.text),
            layout::STATUS_BAR,
        );
    }

    fn run_install(
        &mut self,
        id: &str,
        local_override: Option<&str>,
        client: &mut GuiClient,
        win: &mut ShmWindow,
    ) {
        let Some(recipe) = find_recipe(id) else {
            self.state.status_line = format!("Unknown recipe: {id}");
            return;
        };
        let Some(idx) = ops::index_of_recipe(id) else {
            return;
        };

        self.state.busy = true;
        self.state.progress_pct = 1;
        self.state.progress_label = format!("Starting {}...", recipe.title);
        self.state.push_log(format!(
            "[install] {} from {}",
            recipe.id,
            local_override.unwrap_or(recipe.url)
        ));
        self.draw(client, win, false);

        let res = install_recipe_on_disk(recipe, local_override, true, |upd| {
            self.state.progress_pct = upd.pct;
            self.state.progress_label = String::from(upd.label);
            self.draw(client, win, false);
        });

        self.state.busy = false;
        match res {
            Ok(rec) => {
                self.state.progress_pct = 100;
                self.state.progress_label = format!(
                    "Installed {} files ({})",
                    rec.files,
                    format_bytes_human(rec.bytes)
                );
                self.state.status_line = format!(
                    "Installed {} v{} ({} files, {})",
                    recipe.title,
                    rec.version,
                    rec.files,
                    format_bytes_human(rec.bytes)
                );
                self.state.push_log(format!(
                    "[ok] Installed {} -> {}/{} (SHA {}...)",
                    rec.id,
                    UPSTREAM_ROOT,
                    rec.id,
                    &rec.sha256[..16.min(rec.sha256.len())]
                ));
                self.state.mark_installed(idx, rec);
            }
            Err(e) => {
                self.state.progress_pct = 0;
                self.state.progress_label = String::from("Install failed");
                self.state.status_line = format!("Install failed: {e}");
                self.state.push_log(format!("[err] {e}"));
            }
        }
    }

    fn apply_effect(&mut self, eff: SemanticEffect, client: &mut GuiClient, win: &mut ShmWindow) {
        match eff {
            SemanticEffect::None => {}
            SemanticEffect::RefreshInstalled => {
                scan_installed_state(&mut self.state);
                let n = self.state.installed_count();
                self.state.status_line = format!("Scanned {UPSTREAM_ROOT}: {n}/23 installed");
                self.state.push_log(format!("[scan] Refreshed installed apps ({n}/23)"));
            }
            SemanticEffect::InstallOfficial { id } => {
                self.run_install(&id, None, client, win);
            }
            SemanticEffect::InstallLocal { id, path } => {
                self.run_install(&id, Some(&path), client, win);
            }
            SemanticEffect::InstallDependency { dep_id } => {
                self.run_install(&dep_id, None, client, win);
            }
            SemanticEffect::Launch { id } => {
                if let Some(recipe) = find_recipe(&id) {
                    match launch_recipe_on_disk(recipe, &Vec::new(), false) {
                        Ok((msg, _)) => {
                            self.state.status_line = msg.clone();
                            self.state.push_log(format!("[ok] {msg}"));
                        }
                        Err(e) => {
                            self.state.status_line = format!("Launch failed: {e}");
                            self.state.push_log(format!("[err] {e}"));
                        }
                    }
                }
            }
            SemanticEffect::Verify { id } => {
                if let Some(recipe) = find_recipe(&id) {
                    match verify_recipe_on_disk(recipe) {
                        Ok(msg) => {
                            self.state.status_line = msg.clone();
                            self.state.push_log(format!("[ok] Verify {msg}"));
                        }
                        Err(e) => {
                            self.state.status_line = format!("Verify failed: {e}");
                            self.state.push_log(format!("[err] Verify: {e}"));
                        }
                    }
                }
            }
            SemanticEffect::Remove { id } => {
                if let Some(recipe) = find_recipe(&id) {
                    match remove_recipe_on_disk(recipe) {
                        Ok(n) => {
                            if let Some(idx) = ops::index_of_recipe(&id) {
                                self.state.mark_removed(idx);
                            }
                            self.state.status_line = format!("Removed {id} ({n} entries deleted)");
                            self.state.push_log(format!("[ok] Removed {UPSTREAM_ROOT}/{id} ({n} entries)"));
                        }
                        Err(e) => {
                            self.state.status_line = format!("Remove failed: {e}");
                            self.state.push_log(format!("[err] Remove: {e}"));
                        }
                    }
                }
            }
            SemanticEffect::CopyUrl { url } => {
                let _ = clipboard::fs_set(clipboard::CF_UTF8, url.as_bytes());
                self.state.status_line = format!("Copied official URL to clipboard ({} B)", url.len());
                self.state.push_log(format!("[clip] Copied {url}"));
            }
        }
    }

    fn handle_click(&mut self, target: HitTarget, client: &mut GuiClient, win: &mut ShmWindow) {
        if !matches!(target, HitTarget::SearchInput | HitTarget::LocalPathInput) {
            self.state.focus = FocusField::None;
        }
        match target {
            HitTarget::CategoryTab(i) => self.state.set_category(Category::ALL_TABS[i]),
            HitTarget::RuntimeJump(i) => {
                self.state.select_by_id(RUNTIME_IDS[i]);
            }
            HitTarget::Refresh => self.apply_effect(SemanticEffect::RefreshInstalled, client, win),
            HitTarget::ClearLog => self.state.clear_logs(),
            HitTarget::SearchInput => {
                self.state.focus = FocusField::Search;
            }
            HitTarget::ClearSearch => self.state.set_search(""),
            HitTarget::TierFilter(i) => self.state.set_tier_filter(TierFilter::ALL_FILTERS[i]),
            HitTarget::ListRow(row) => {
                let vis = self.state.filtered_indices();
                if let Some(&idx) = vis.get(self.state.list_scroll + row) {
                    self.state.select_by_index(idx);
                }
            }
            HitTarget::ListFirst => self.state.list_scroll = 0,
            HitTarget::ListPrev => self.state.scroll_list(-(VISIBLE_LIST_ROWS as isize)),
            HitTarget::ListNext => self.state.scroll_list(VISIBLE_LIST_ROWS as isize),
            HitTarget::ListLast => {
                let len = self.state.filtered_indices().len();
                self.state.list_scroll = len.saturating_sub(VISIBLE_LIST_ROWS);
            }
            HitTarget::RecipePrev => self.state.step_selection(-1),
            HitTarget::RecipeNext => self.state.step_selection(1),
            HitTarget::InstallDep => {
                if let Some(dep) = self.state.missing_dependency() {
                    self.apply_effect(
                        SemanticEffect::InstallDependency {
                            dep_id: String::from(dep),
                        },
                        client,
                        win,
                    );
                }
            }
            HitTarget::LocalPathInput => {
                self.state.focus = FocusField::LocalPath;
            }
            HitTarget::ResetLocalHint => {
                let r = self.state.selected_recipe();
                self.state.local_path = format!("{DOWNLOADS_DIR}/{}", r.local_hint);
                self.state.status_line = format!("Local path reset to {}", self.state.local_path);
            }
            HitTarget::ConsentCheckbox => self.state.toggle_consent(),
            HitTarget::InstallOfficial => {
                let r = self.state.selected_recipe();
                if r.pkg_kind == PackageKind::LocalOrPortal {
                    self.state.status_line = format!(
                        "Download {} from {} into {DOWNLOADS_DIR}, then click Install Local",
                        r.local_hint, r.url
                    );
                    self.state.push_log(format!(
                        "[portal] {} -> {} (free native MIT alternative: bonestudio)",
                        r.title, r.url
                    ));
                } else if !self.state.consent_checked() {
                    self.state.status_line = String::from(
                        "Please check the License Consent box first.",
                    );
                } else {
                    let id = String::from(r.id);
                    self.apply_effect(SemanticEffect::InstallOfficial { id }, client, win);
                }
            }
            HitTarget::InstallLocal => {
                if !self.state.consent_checked() {
                    self.state.status_line = String::from("Please check the License Consent box first.");
                } else {
                    let id = String::from(self.state.selected_recipe().id);
                    let path = self.state.local_path.clone();
                    self.apply_effect(SemanticEffect::InstallLocal { id, path }, client, win);
                }
            }
            HitTarget::Launch => {
                let id = String::from(self.state.selected_recipe().id);
                self.apply_effect(SemanticEffect::Launch { id }, client, win);
            }
            HitTarget::Verify => {
                let id = String::from(self.state.selected_recipe().id);
                self.apply_effect(SemanticEffect::Verify { id }, client, win);
            }
            HitTarget::Remove => {
                let id = String::from(self.state.selected_recipe().id);
                self.apply_effect(SemanticEffect::Remove { id }, client, win);
            }
            HitTarget::CopyUrl => {
                let url = String::from(self.state.selected_recipe().url);
                self.apply_effect(SemanticEffect::CopyUrl { url }, client, win);
            }
        }
    }

    fn handle_key(
        &mut self,
        vk: u16,
        mods: u32,
        input: u32,
        client: &mut GuiClient,
        win: &mut ShmWindow,
    ) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;

        if self.state.focus != FocusField::None && !ctrl {
            match vk {
                VK_ESCAPE => {
                    self.state.focus = FocusField::None;
                    return true;
                }
                VK_RETURN => {
                    self.state.focus = FocusField::None;
                    return true;
                }
                VK_BACK => {
                    match self.state.focus {
                        FocusField::Search => {
                            let mut s = self.state.search.clone();
                            s.pop();
                            self.state.set_search(&s);
                        }
                        FocusField::LocalPath => {
                            self.state.local_path.pop();
                        }
                        FocusField::None => {}
                    }
                    return true;
                }
                _ => {
                    let ch = uitk::key_char(vk, mods, input).or_else(|| {
                        vk_to_ascii(vk, mods).and_then(|b| {
                            if (0x20..=0x7E).contains(&b) {
                                Some(b as char)
                            } else {
                                None
                            }
                        })
                    });
                    if let Some(ch) = ch {
                        match self.state.focus {
                            FocusField::Search if self.state.search.len() < 48 => {
                                let mut s = self.state.search.clone();
                                s.push(ch);
                                self.state.set_search(&s);
                                return true;
                            }
                            FocusField::LocalPath if self.state.local_path.len() < 120 => {
                                self.state.local_path.push(ch);
                                return true;
                            }
                            _ => {}
                        }
                    }
                    return false;
                }
            }
        }

        if ctrl {
            if let Some(b) = vk_to_ascii(vk, 0) {
                match b.to_ascii_lowercase() {
                    b'f' => {
                        self.state.focus = FocusField::Search;
                        return true;
                    }
                    b'r' => {
                        self.apply_effect(SemanticEffect::RefreshInstalled, client, win);
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
        }

        match vk {
            VK_UP => {
                self.state.step_selection(-1);
                true
            }
            VK_DOWN => {
                self.state.step_selection(1);
                true
            }
            VK_HOME => {
                self.state.list_scroll = 0;
                if let Some(&first) = self.state.filtered_indices().first() {
                    self.state.select_by_index(first);
                }
                true
            }
            VK_END => {
                let vis = self.state.filtered_indices();
                if let Some(&last) = vis.last() {
                    self.state.select_by_index(last);
                }
                true
            }
            VK_SPACE => {
                self.state.toggle_consent();
                true
            }
            VK_RETURN => {
                self.handle_click(HitTarget::InstallOfficial, client, win);
                true
            }
            _ => {
                if let Some(b) = vk_to_ascii(vk, 0) {
                    match b.to_ascii_lowercase() {
                        b'l' => {
                            self.handle_click(HitTarget::Launch, client, win);
                            return true;
                        }
                        b'v' => {
                            self.handle_click(HitTarget::Verify, client, win);
                            return true;
                        }
                        _ => {}
                    }
                }
                false
            }
        }
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        let vis = self.state.filtered_indices();
        let rows = vis.len().saturating_sub(self.state.list_scroll);
        match layout::hit_test(x, y, rows) {
            Some(HitTarget::SearchInput | HitTarget::LocalPathInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }
}

fn tier_colors(tier: CompatTier) -> (Color, Color) {
    match tier {
        CompatTier::Verified => (COL_EMERALD_BG, COL_EMERALD_FG),
        CompatTier::RuntimeReady => (COL_SKY_BG, COL_SKY_FG),
        CompatTier::Experimental => (COL_AMBER_BG, COL_AMBER_FG),
    }
}

pub fn run_gui(cli_preselect: Option<String>) -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };

    let mut app = Box::new(GuiApp::new(cli_preselect));
    let title = app.window_title();

    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        &title,
    ) else {
        return 2;
    };

    app.draw(&mut client, &mut win, true);
    let mut last_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut sync_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => return 0,
                UiEvent::CloseRequest(_) => {
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    sync_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input, &mut client, &mut win) {
                        redraw = true;
                        sync_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    let mut pending_effect = SemanticEffect::None;
                    let mutated = app_semantic::dispatch_semantic_act(
                        act,
                        &win,
                        &mut client,
                        |nid, action| {
                            let (outcome, eff) =
                                semantic::handle_semantic_act(&mut app.state, nid, action);
                            pending_effect = eff;
                            outcome
                        },
                    );
                    if mutated {
                        if pending_effect != SemanticEffect::None {
                            app.apply_effect(pending_effect, &mut client, &mut win);
                        }
                        redraw = true;
                        sync_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if p.buttons & MK_LBUTTON != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            let vis = app.state.filtered_indices();
                            let rows = vis.len().saturating_sub(app.state.list_scroll);
                            if let Some(target) = layout::hit_test(p.x, p.y, rows) {
                                app.handle_click(target, &mut client, &mut win);
                                redraw = true;
                                sync_sem = true;
                            } else {
                                app.state.focus = FocusField::None;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_MOVE => {
                        if let Some((dx, dy)) = app.win_drag {
                            let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                            if (nx, ny) != (win.x, win.y) {
                                let _ = client.move_window(&mut win, nx, ny);
                            }
                        } else {
                            let vis = app.state.filtered_indices();
                            let rows = vis.len().saturating_sub(app.state.list_scroll);
                            let nh = layout::hit_test(p.x, p.y, rows);
                            if nh != app.hover {
                                app.hover = nh;
                                redraw = true;
                            }
                        }
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_UP => {
                        app.win_drag = None;
                        let _ = client.set_cursor(app.cursor_for_pos(p.x, p.y));
                    }
                    POINTER_KIND_WHEEL => {
                        if layout::LEFT_PANE.contains_point(p.x, p.y) {
                            let step = if p.wheel > 0 { -2 } else { 2 };
                            app.state.scroll_list(step);
                            redraw = true;
                            sync_sem = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, sync_sem);
            last_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_pos {
            app.sync_semantic(&mut client, &win);
            last_pos = (win.x, win.y);
        }

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() {
            return 0;
        }
        if client.wait_forever().is_err() {
            return 0;
        }
    }
}
