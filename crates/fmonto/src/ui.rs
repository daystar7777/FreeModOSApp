//! Native FreeModOS `uitk` bare-metal UI renderer & event loop for `fmonto`.
//!
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `App` for 64 KiB
//! bare-metal stack safety, dark-glass ontology explorer aesthetic, full OS-native
//! `app-semantic` publishing & `OP_SEMANTIC_ACT` dispatch, and strict `fonts::text_width`
//! measurement so no text ever overlaps or clips.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use userlib::syscall as sys;
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::cli::DEFAULT_DB_PATH;
use crate::fmos_env::FmosEnv;
use crate::layout::{
    self, UiTarget, FILTER_TAB_COUNT, INSPECTOR_TAB_COUNT, LEFT_PANE_RECT, RIGHT_PANE_RECT,
    STATUS_RECT, VISIBLE_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{format_commit_short, now_ms, FilterTab, FmontoModel, InspectorTab};
use crate::semantic;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};

const COL_SKY: Color = Color::rgb(56, 189, 248);
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_EMERALD_BG: Color = Color::rgb(16, 56, 46);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_AMBER_BG: Color = Color::rgb(64, 48, 16);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_ROSE: Color = Color::rgb(251, 113, 133);
const COL_TEAL: Color = Color::rgb(45, 212, 191);

#[inline]
fn c(rgb: u32) -> Color {
    Color::from_xrgb_u32(rgb)
}

#[inline]
fn blend(a: Color, b: Color, num: i32, den: i32) -> Color {
    if den <= 0 {
        return a;
    }
    let t = num.clamp(0, den);
    let mix = |x: u8, y: u8| -> u8 {
        ((x as i32) + (((y as i32) - (x as i32)) * t) / den).clamp(0, 255) as u8
    };
    Color::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

fn fit_text_ellipsis(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::new();
    }
    let budget = max_w - ell_w;
    let mut out = String::new();
    for ch in text.chars() {
        out.push(ch);
        if fonts::text_width(weight, px, &out) > budget {
            out.pop();
            break;
        }
    }
    out.push_str(ell);
    out
}

fn ensure_appdata_dirs() {
    let _ = sys::mkdir(b"/home/.appdata");
    let _ = sys::mkdir(b"/home/.appdata/fmonto");
}

fn write_export_file(path: &str, data: &[u8]) -> Result<(), String> {
    ensure_appdata_dirs();
    let fd = sys::open(
        path.as_bytes(),
        abi::O_RDWR | abi::O_CREAT | abi::O_TRUNC,
    )
    .map_err(|e| format!("open failed: {e:?}"))?;
    let mut off = 0usize;
    while off < data.len() {
        match sys::write(fd, &data[off..]) {
            Ok(0) => {
                let _ = sys::close(fd);
                return Err(String::from("short write"));
            }
            Ok(n) => off += n,
            Err(e) => {
                let _ = sys::close(fd);
                return Err(format!("write failed: {e:?}"));
            }
        }
    }
    let _ = sys::close(fd);
    Ok(())
}

struct App {
    model: FmontoModel<FmosEnv>,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    fn new() -> Self {
        ensure_appdata_dirs();
        let korean = uitk::locale::load_prefs().ui_language.starts_with("ko");
        let env = FmosEnv::new(DEFAULT_DB_PATH.as_bytes());
        let model = FmontoModel::new(env, DEFAULT_DB_PATH, korean);
        Self {
            model,
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        if self.model.search_focused {
            let before = self.model.search.len();
            self.ime.flush(&mut self.model.search);
            if self.model.search.len() != before {
                self.model.refresh_rows();
            }
        } else {
            let mut sink = String::new();
            self.ime.flush(&mut sink);
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.model);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match layout::hit_ui(x, y, self.model.visible_slice().len()) {
            Some(UiTarget::SearchInput) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn draw_button(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        enabled: bool,
        active: bool,
        hovered: bool,
        accent_override: Option<Color>,
    ) {
        let accent = accent_override.unwrap_or_else(|| c(p.accent));
        let bg = if !enabled {
            c(p.inset)
        } else if active {
            blend(c(p.inset), accent, 1, 3)
        } else if hovered {
            blend(c(p.raised), accent, 1, 5)
        } else {
            c(p.raised)
        };
        let border = if active {
            accent
        } else if hovered && enabled {
            blend(c(p.line), accent, 2, 3)
        } else {
            c(p.line)
        };
        let fg = if !enabled {
            c(p.muted)
        } else if active {
            accent
        } else {
            c(p.text)
        };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);

        let weight = if active { Weight::Bold } else { Weight::Regular };
        let px: u16 = 11;
        let max_w = (rect.width() - 8).max(4);
        let safe = fit_text_ellipsis(weight, px, label, max_w);
        let tw = fonts::text_width(weight, px, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - 12) / 2).max(2);
        fonts::draw_text(surf, &self.font, weight, px, tx, ty, &safe, fg, rect);
    }

    fn draw_stat_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        text: &str,
        accent: Color,
    ) {
        let bg = blend(c(p.inset), accent, 1, 9);
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, blend(c(p.line), accent, 1, 2));
        let safe = fit_text_ellipsis(Weight::Bold, 11, text, (rect.width() - 10).max(4));
        let tw = fonts::text_width(Weight::Bold, 11, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - 12) / 2).max(2);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, tx, ty, &safe, accent, rect);
    }

    fn draw_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.model.korean;
        self.draw_button(
            surf,
            p,
            layout::btn_seed_demo(),
            if ko { "샘플 추가" } else { "Seed Demo" },
            true,
            false,
            self.hover == Some(UiTarget::SeedDemo),
            Some(COL_TEAL),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_remember(),
            if ko { "+ 결정 기록" } else { "+ Remember" },
            true,
            false,
            self.hover == Some(UiTarget::Remember),
            Some(COL_EMERALD),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_reach(),
            if ko { "도달 탐색" } else { "Reach" },
            self.model.selected_row().is_some(),
            self.model.inspector_tab == InspectorTab::Reach,
            self.hover == Some(UiTarget::Reach),
            Some(COL_VIOLET),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_verify(),
            if ko { "무결성" } else { "Verify" },
            true,
            self.model.last_verify_ok == Some(true),
            self.hover == Some(UiTarget::Verify),
            Some(COL_SKY),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_export(),
            if ko { "JSONL 저장" } else { "Export" },
            true,
            false,
            self.hover == Some(UiTarget::Export),
            Some(COL_AMBER),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_reopen(),
            if ko { "재오픈" } else { "Reopen" },
            true,
            false,
            self.hover == Some(UiTarget::Reopen),
            None,
        );

        let (commit_s, storage_s) = match self.model.stats() {
            Some(st) => (
                format!("v{}.0 · {}", st.format_version, format_commit_short(st.last_commit)),
                format!("{} blk · {} slb", st.image_blocks, st.cache_slabs_allocated),
            ),
            None => (String::from("closed"), String::from("0 blk")),
        };
        let facts_s = format!("{} raw · {} inf", self.model.raw_total, self.model.inferred_total);
        self.draw_stat_pill(surf, p, layout::stat_commit_rect(), &commit_s, COL_SKY);
        self.draw_stat_pill(surf, p, layout::stat_facts_rect(), &facts_s, COL_EMERALD);
        self.draw_stat_pill(surf, p, layout::stat_storage_rect(), &storage_s, COL_VIOLET);
    }

    fn draw_filter_and_search(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        for i in 0..FILTER_TAB_COUNT {
            let tab = FilterTab::from_index(i);
            let active = self.model.filter_tab == tab;
            let accent = match tab {
                FilterTab::All => COL_SKY,
                FilterTab::Asserted => COL_EMERALD,
                FilterTab::Inferred => COL_AMBER,
                FilterTab::AgentMemory => COL_VIOLET,
            };
            self.draw_button(
                surf,
                p,
                layout::filter_tab_rect(i),
                tab.label(self.model.korean),
                true,
                active,
                self.hover == Some(UiTarget::FilterTab(i)),
                Some(accent),
            );
        }

        // Search / quick-remember textbox
        let sr = layout::search_input_rect();
        let bg = if self.model.search_focused {
            blend(c(p.inset), COL_SKY, 1, 14)
        } else {
            c(p.inset)
        };
        let border = if self.model.search_focused {
            COL_SKY
        } else if self.hover == Some(UiTarget::SearchInput) {
            blend(c(p.line), COL_SKY, 1, 2)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(sr, 5, bg);
        surf.draw_rounded_outline(sr, 5, border);

        let inner = Rect::from_xywh(sr.left + 8, sr.top + 3, sr.width() - 16, sr.height() - 6);
        let placeholder = if self.model.korean {
            "검색어 또는 새 결정 내용 입력..."
        } else {
            "Search facts or type a new decision note..."
        };
        let (disp, fg) = if self.model.search.is_empty() && !self.model.search_focused {
            (fit_text_ellipsis(Weight::Regular, 11, placeholder, inner.width()), c(p.muted))
        } else {
            let with_cursor = if self.model.search_focused {
                format!("{}|", self.model.search)
            } else {
                self.model.search.clone()
            };
            (fit_text_ellipsis(Weight::Regular, 11, &with_cursor, inner.width()), c(p.text))
        };
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            inner.left,
            sr.top + 8,
            &disp,
            fg,
            inner,
        );

        self.draw_button(
            surf,
            p,
            layout::btn_match_mode(),
            self.model.match_mode_label(),
            true,
            false,
            self.hover == Some(UiTarget::MatchMode),
            Some(COL_TEAL),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_clear_search(),
            if self.model.korean { "지우기" } else { "Clear" },
            !self.model.search.is_empty(),
            false,
            self.hover == Some(UiTarget::ClearSearch),
            None,
        );
    }

    fn draw_left_pane(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(LEFT_PANE_RECT, 6, c(p.surface));
        surf.draw_rounded_outline(LEFT_PANE_RECT, 6, c(p.line));

        // Header strip
        let hdr = layout::left_header_rect();
        surf.fill_rect(
            Rect::from_xywh(hdr.left + 1, hdr.top + 1, hdr.width() - 2, hdr.height() - 1),
            c(p.raised),
        );
        surf.fill_rect(
            Rect::from_xywh(hdr.left + 1, hdr.bottom - 1, hdr.width() - 2, 1),
            c(p.line),
        );

        let muted = c(p.muted);
        let y_h = hdr.top + 7;
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, 24, y_h, "TYPE", muted, hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, 74, y_h, "SUBJECT", muted, hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, 212, y_h, "PREDICATE", muted, hdr);
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, 344, y_h, "OBJECT", muted, hdr);

        let can_prev = self.model.scroll > 0;
        let can_next = self.model.scroll + VISIBLE_ROWS < self.model.rows.len();
        self.draw_button(
            surf,
            p,
            layout::btn_prev_page(),
            "Prev",
            can_prev,
            false,
            self.hover == Some(UiTarget::PrevPage),
            None,
        );
        self.draw_button(
            surf,
            p,
            layout::btn_next_page(),
            "Next",
            can_next,
            false,
            self.hover == Some(UiTarget::NextPage),
            None,
        );

        let slice = self.model.visible_slice();
        if slice.is_empty() {
            let empty_msg = if self.model.korean {
                "표시할 사실이 없습니다 — '샘플 추가'를 눌러 시작하세요."
            } else {
                "No facts match filter — click 'Seed Demo' or clear search."
            };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                12,
                32,
                168,
                empty_msg,
                muted,
                LEFT_PANE_RECT,
            );
            return;
        }

        for (i, row) in slice.iter().enumerate() {
            let abs_idx = self.model.scroll + i;
            let r = layout::fact_row_rect(i);
            let selected = abs_idx == self.model.selected;
            let hovered = self.hover == Some(UiTarget::FactRow(i));

            let row_bg = if selected {
                blend(c(p.inset), COL_SKY, 1, 4)
            } else if hovered {
                blend(c(p.surface), c(p.raised), 2, 3)
            } else if i % 2 == 1 {
                blend(c(p.surface), c(p.inset), 1, 3)
            } else {
                c(p.surface)
            };
            surf.fill_rounded_rect(r, 4, row_bg);
            if selected {
                surf.fill_rect(Rect::from_xywh(r.left, r.top + 3, 3, r.height() - 6), COL_SKY);
                surf.draw_rounded_outline(r, 4, blend(c(p.line), COL_SKY, 2, 3));
            }

            // Origin badge pill
            let badge_r = Rect::from_xywh(r.left + 6, r.top + 5, 42, 19);
            let (b_bg, b_fg, b_txt) = if row.inferred {
                (COL_AMBER_BG, COL_AMBER, "INF")
            } else {
                (COL_EMERALD_BG, COL_EMERALD, "RAW")
            };
            surf.fill_rounded_rect(badge_r, 4, b_bg);
            let bw = fonts::text_width(Weight::Bold, 10, b_txt);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                badge_r.left + (badge_r.width() - bw) / 2,
                badge_r.top + 4,
                b_txt,
                b_fg,
                badge_r,
            );

            // Columns: Subject (74..206), Predicate (212..338), Object (344..572)
            let s_clip = Rect::from_xywh(74, r.top + 2, 132, r.height() - 4);
            let p_clip = Rect::from_xywh(212, r.top + 2, 126, r.height() - 4);
            let o_clip = Rect::from_xywh(344, r.top + 2, 228, r.height() - 4);

            let s_disp = fit_text_ellipsis(Weight::Bold, 11, &row.s_text, s_clip.width());
            let p_disp = fit_text_ellipsis(Weight::Regular, 11, &row.p_text, p_clip.width());
            let o_disp = fit_text_ellipsis(Weight::Regular, 11, &row.o_text, o_clip.width());

            let y_txt = r.top + 8;
            let o_col = if row.o_text.starts_with('"') {
                COL_AMBER
            } else {
                c(p.text)
            };
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, s_clip.left, y_txt, &s_disp, c(p.text), s_clip);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, p_clip.left, y_txt, &p_disp, COL_SKY, p_clip);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, o_clip.left, y_txt, &o_disp, o_col, o_clip);
        }
    }

    fn draw_right_pane(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(RIGHT_PANE_RECT, 6, c(p.surface));
        surf.draw_rounded_outline(RIGHT_PANE_RECT, 6, c(p.line));

        for i in 0..INSPECTOR_TAB_COUNT {
            let tab = InspectorTab::from_index(i);
            let accent = match tab {
                InspectorTab::Proof => COL_EMERALD,
                InspectorTab::Reach => COL_VIOLET,
                InspectorTab::Stats => COL_SKY,
            };
            self.draw_button(
                surf,
                p,
                layout::inspector_tab_rect(i),
                tab.label(self.model.korean),
                true,
                self.model.inspector_tab == tab,
                self.hover == Some(UiTarget::InspectorTab(i)),
                Some(accent),
            );
        }

        // Selected Fact Card
        let card = layout::selected_card_rect();
        surf.fill_rounded_rect(card, 5, c(p.inset));
        surf.draw_rounded_outline(card, 5, c(p.line));
        let card_inner = Rect::from_xywh(card.left + 8, card.top + 6, card.width() - 16, card.height() - 12);

        if let Some(row) = self.model.selected_row() {
            let origin_lbl = if row.inferred {
                "INFERRED FACT (Lazy Reasoner)"
            } else {
                "ASSERTED FACT (Stored in .FM0/.FM1)"
            };
            let origin_col = if row.inferred { COL_AMBER } else { COL_EMERALD };
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                card_inner.left,
                card_inner.top,
                &fit_text_ellipsis(Weight::Bold, 10, origin_lbl, card_inner.width()),
                origin_col,
                card_inner,
            );
            let l1 = format!("S: {}", row.s_text);
            let l2 = format!("P: {}", row.p_text);
            let l3 = format!("O: {}", row.o_text);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                card_inner.left,
                card_inner.top + 18,
                &fit_text_ellipsis(Weight::Bold, 11, &l1, card_inner.width()),
                c(p.text),
                card_inner,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                card_inner.left,
                card_inner.top + 36,
                &fit_text_ellipsis(Weight::Regular, 11, &l2, card_inner.width()),
                COL_SKY,
                card_inner,
            );
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                card_inner.left,
                card_inner.top + 54,
                &fit_text_ellipsis(Weight::Regular, 11, &l3, card_inner.width()),
                COL_AMBER,
                card_inner,
            );
        } else {
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                11,
                card_inner.left,
                card_inner.top + 28,
                "Select a fact row to inspect",
                c(p.muted),
                card_inner,
            );
        }

        // Inspector Body
        let body = layout::inspector_body_rect();
        surf.fill_rounded_rect(body, 5, c(p.inset));
        surf.draw_rounded_outline(body, 5, c(p.line));
        let b_inner = Rect::from_xywh(body.left + 8, body.top + 8, body.width() - 16, body.height() - 16);

        match self.model.inspector_tab {
            InspectorTab::Proof => {
                let hdr = if self.model.korean {
                    "추론 근거 트리 (Proof Derivation)"
                } else {
                    "Proof Derivation Tree"
                };
                fonts::draw_text(surf, &self.font, Weight::Bold, 11, b_inner.left, b_inner.top, hdr, COL_EMERALD, b_inner);
                for (idx, line) in self.model.proof_lines.iter().take(13).enumerate() {
                    let y = b_inner.top + 22 + (idx as i32) * 18;
                    let tr = line.trim_start();
                    let col = if tr.starts_with("[Transitive") {
                        COL_VIOLET
                    } else if tr.starts_with("[Inverse")
                        || tr.starts_with("[SubClass")
                        || tr.starts_with("[SubProp")
                        || tr.starts_with("=>")
                    {
                        COL_AMBER
                    } else if tr.starts_with("[Stored") {
                        COL_EMERALD
                    } else if tr.starts_with("->") {
                        COL_SKY
                    } else {
                        c(p.text)
                    };
                    let safe = fit_text_ellipsis(Weight::Regular, 11, line, b_inner.width());
                    fonts::draw_text(surf, &self.font, Weight::Regular, 11, b_inner.left, y, &safe, col, b_inner);
                }
                let footer_y = b_inner.bottom - 16;
                let rule_hint = "Rules: subClassOf · Transitive · Inverse · Acyclic";
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    b_inner.left,
                    footer_y,
                    &fit_text_ellipsis(Weight::Regular, 10, rule_hint, b_inner.width()),
                    c(p.muted),
                    b_inner,
                );
            }
            InspectorTab::Reach => {
                let dir_s = if self.model.reach_rev { "REV" } else { "FWD" };
                let hdr = format!("Reach({dir_s}) from {}", self.model.reach_subject);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    11,
                    b_inner.left,
                    b_inner.top,
                    &fit_text_ellipsis(Weight::Bold, 11, &hdr, b_inner.width()),
                    COL_VIOLET,
                    b_inner,
                );
                if self.model.reach_entries.is_empty() {
                    fonts::draw_text(
                        surf,
                        &self.font,
                        Weight::Regular,
                        11,
                        b_inner.left,
                        b_inner.top + 26,
                        "(no reachable nodes in this direction)",
                        c(p.muted),
                        b_inner,
                    );
                } else {
                    for (idx, r) in self.model.reach_entries.iter().take(13).enumerate() {
                        let y = b_inner.top + 24 + (idx as i32) * 19;
                        let line = format!("d={}  {}  via {}", r.depth, r.node, r.via);
                        let col = if r.depth == 1 { COL_SKY } else { COL_TEAL };
                        let safe = fit_text_ellipsis(Weight::Regular, 11, &line, b_inner.width());
                        fonts::draw_text(surf, &self.font, Weight::Regular, 11, b_inner.left, y, &safe, col, b_inner);
                    }
                }
            }
            InspectorTab::Stats => {
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    11,
                    b_inner.left,
                    b_inner.top,
                    "fmonto v1.0 Crash-Safe Engine",
                    COL_SKY,
                    b_inner,
                );
                let lines: [String; 11] = if let Some(st) = self.model.stats() {
                    [
                        format!("Format Version : v{}.0 (dual .FM0/.FM1)", st.format_version),
                        format!("Last Commit    : {}", format_commit_short(st.last_commit)),
                        format!("Image Blocks   : {} x 16 KiB", st.image_blocks),
                        format!("Cache Slabs    : {} x 256 KiB", st.cache_slabs_allocated),
                        format!("Cache Budget   : {} KiB", st.cache_budget_bytes / 1024),
                        format!("Reused Blocks  : {}", st.incremental_reused_blocks),
                        format!("Cipher / Key   : id={} key#{}", st.cipher_id, st.key_no),
                        format!("Facts Loaded   : {} raw, {} inferred", self.model.raw_total, self.model.inferred_total),
                        format!(
                            "CRC32C Verify  : {}",
                            match self.model.last_verify_ok {
                                Some(true) => format!("PASS ({} blk)", self.model.last_verified_blocks),
                                Some(false) => String::from("FAIL"),
                                None => String::from("Not run yet"),
                            }
                        ),
                        format!("Store Path     : {}", self.model.format_db_path()),
                        String::from("CLI: fmonto agent-remember / recall / explain"),
                    ]
                } else {
                    [
                        String::from("Store is currently closed"),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ]
                };
                for (idx, line) in lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let y = b_inner.top + 24 + (idx as i32) * 22;
                    let col = if idx == 10 { COL_AMBER } else { c(p.text) };
                    let safe = fit_text_ellipsis(Weight::Regular, 11, line, b_inner.width());
                    fonts::draw_text(surf, &self.font, Weight::Regular, 11, b_inner.left, y, &safe, col, b_inner);
                }
            }
        }

        // Bottom inspector action buttons
        let (pri_txt, sec_txt) = match self.model.inspector_tab {
            InspectorTab::Proof => (
                if self.model.korean { "주어 도달 탐색" } else { "Trace Reach" },
                if self.model.korean { "근거 새로고침" } else { "Refresh Proof" },
            ),
            InspectorTab::Reach => (
                if self.model.reach_rev { "Dir: REV -> FWD" } else { "Dir: FWD -> REV" },
                if self.model.korean { "추론 근거 보기" } else { "Show Proof" },
            ),
            InspectorTab::Stats => (
                if self.model.korean { "CRC32C 검증" } else { "Verify CRC32C" },
                if self.model.korean { "JSONL 내보내기" } else { "Export JSONL" },
            ),
        };
        self.draw_button(
            surf,
            p,
            layout::btn_insp_primary(),
            pri_txt,
            true,
            false,
            self.hover == Some(UiTarget::InspPrimary),
            Some(COL_SKY),
        );
        self.draw_button(
            surf,
            p,
            layout::btn_insp_secondary(),
            sec_txt,
            true,
            false,
            self.hover == Some(UiTarget::InspSecondary),
            Some(COL_VIOLET),
        );
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(STATUS_RECT, 5, c(p.raised));
        surf.draw_rounded_outline(STATUS_RECT, 5, c(p.line));

        let dot_col = if self.model.status_alert { COL_ROSE } else { COL_EMERALD };
        surf.fill_rounded_rect(
            Rect::from_xywh(STATUS_RECT.left + 8, STATUS_RECT.top + 10, 8, 8),
            4,
            dot_col,
        );

        let left_r = Rect::from_xywh(STATUS_RECT.left + 22, STATUS_RECT.top + 4, 550, 20);
        let right_r = Rect::from_xywh(STATUS_RECT.left + 580, STATUS_RECT.top + 4, 304, 20);
        let left_s = fit_text_ellipsis(Weight::Regular, 11, &self.model.status, left_r.width());
        let right_s = format!(
            "Rows {}/{} · {}",
            self.model.rows.len(),
            self.model.raw_total + self.model.inferred_total,
            self.model.format_db_path()
        );
        let right_fit = fit_text_ellipsis(Weight::Regular, 10, &right_s, right_r.width());
        let rw = fonts::text_width(Weight::Regular, 10, &right_fit);

        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            left_r.left,
            STATUS_RECT.top + 8,
            &left_s,
            if self.model.status_alert { COL_ROSE } else { c(p.text) },
            left_r,
        );
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            right_r.right - rw,
            STATUS_RECT.top + 9,
            &right_fit,
            c(p.muted),
            right_r,
        );
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        let title = if self.model.korean {
            "fmonto — 온톨로지 DB · 추론 근거 · AI 에이전트 메모리"
        } else {
            "fmonto — Ontology DB, Proof Explorer & AI Agent Memory"
        };
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(&mut surf, &self.font, title, win.active, true);
            self.draw_toolbar(&mut surf, p);
            self.draw_filter_and_search(&mut surf, p);
            self.draw_left_pane(&mut surf, p);
            self.draw_right_pane(&mut surf, p);
            self.draw_status_bar(&mut surf, p);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn handle_click(&mut self, target: UiTarget) {
        let ts = now_ms();
        if target != UiTarget::SearchInput {
            self.flush_ime();
            self.model.search_focused = false;
        }
        self.model.passphrase_focused = false;
        match target {
            UiTarget::SeedDemo => {
                self.model.seed_demo();
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_SEED_DEMO, "click", "Seed Demo", "ok");
            }
            UiTarget::Remember => {
                self.model.remember_new_decision();
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_REMEMBER, "click", "Remember", "ok");
            }
            UiTarget::Reach => {
                self.model.set_inspector_tab(InspectorTab::Reach);
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_REACH, "click", "Reach", "ok");
            }
            UiTarget::Verify => {
                self.model.verify_store();
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_VERIFY, "click", "Verify", "ok");
            }
            UiTarget::Export => {
                if let Err(e) = self.model.export_jsonl_with(write_export_file) {
                    self.model.status = format!("Export error: {e}");
                    self.model.status_alert = true;
                }
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_EXPORT, "click", "Export JSONL", "ok");
            }
            UiTarget::Reopen => {
                self.model.reopen_store();
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_REOPEN, "click", "Reopen", "ok");
            }
            UiTarget::FilterTab(i) => {
                let tab = FilterTab::from_index(i);
                self.model.set_filter_tab(tab);
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_FILTER_BASE + i as u32,
                    "tab",
                    tab.semantic_label(),
                    "select",
                );
            }
            UiTarget::SearchInput => {
                self.model.search_focused = true;
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_SEARCH_INPUT,
                    "focus",
                    "Search Input",
                    "focused",
                );
            }
            UiTarget::MatchMode => {
                self.model.cycle_match_mode();
                let lbl = self.model.match_mode_label();
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_MATCH_MODE,
                    "toggle",
                    "Match Mode",
                    lbl,
                );
            }
            UiTarget::ClearSearch => {
                self.model.clear_search();
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_CLEAR_SEARCH,
                    "click",
                    "Clear Search",
                    "cleared",
                );
            }
            UiTarget::PrevPage => {
                self.model.page_prev();
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_PREV_PAGE,
                    "scroll",
                    "Facts List",
                    "page_up",
                );
            }
            UiTarget::NextPage => {
                self.model.page_next();
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_NEXT_PAGE,
                    "scroll",
                    "Facts List",
                    "page_down",
                );
            }
            UiTarget::FactRow(i) => {
                let abs = self.model.scroll + i;
                self.model.select_row(abs);
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_ROW_BASE + i as u32,
                    "select",
                    "Fact Row",
                    &format!("#{}", abs + 1),
                );
            }
            UiTarget::InspectorTab(i) => {
                let tab = InspectorTab::from_index(i);
                self.model.inspector_scroll = 0;
                self.model.set_inspector_tab(tab);
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_INSP_TAB_BASE + i as u32,
                    "tab",
                    tab.semantic_label(),
                    "select",
                );
            }
            UiTarget::InspPrimary => {
                match self.model.inspector_tab {
                    InspectorTab::Proof => self.model.set_inspector_tab(InspectorTab::Reach),
                    InspectorTab::Reach => self.model.toggle_reach_dir(),
                    InspectorTab::Stats => self.model.verify_store(),
                }
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_INSP_PRIMARY,
                    "click",
                    "Inspector Primary",
                    "ok",
                );
            }
            UiTarget::InspSecondary => {
                match self.model.inspector_tab {
                    InspectorTab::Proof => self.model.explain_selected(),
                    InspectorTab::Reach => self.model.set_inspector_tab(InspectorTab::Proof),
                    InspectorTab::Stats => {
                        if let Err(e) = self.model.export_jsonl_with(write_export_file) {
                            self.model.status = format!("Export error: {e}");
                            self.model.status_alert = true;
                        }
                    }
                }
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_INSP_SECONDARY,
                    "click",
                    "Inspector Secondary",
                    "ok",
                );
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        match vk {
            VK_ESCAPE => {
                self.flush_ime();
                self.model.search_focused = false;
                self.model.passphrase_focused = false;
                self.model.clear_search();
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_CLEAR_SEARCH, "key", "Escape", "clear");
                true
            }
            VK_UP => {
                self.model.move_selection(-1);
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_FACTS_SCROLL, "key", "Up", "prev_row");
                true
            }
            VK_DOWN => {
                self.model.move_selection(1);
                self.model
                    .sem_log
                    .log_human(ts, semantic::NID_FACTS_SCROLL, "key", "Down", "next_row");
                true
            }
            VK_RETURN => {
                self.flush_ime();
                self.model.refresh_rows();
                self.model.sem_log.log_human(
                    ts,
                    semantic::NID_SEARCH_INPUT,
                    "key",
                    "Return",
                    "refresh",
                );
                true
            }
            VK_BACK => {
                self.model.search_focused = true;
                self.ime.sync(&mut self.model.search, input);
                let before = self.model.search.len();
                self.ime.backspace(&mut self.model.search);
                if self.model.search.len() != before {
                    self.model.refresh_rows();
                    self.model.sem_log.log_human(
                        ts,
                        semantic::NID_SEARCH_INPUT,
                        "edit",
                        "Search Input",
                        "backspace",
                    );
                    true
                } else {
                    false
                }
            }
            _ => {
                self.model.search_focused = true;
                self.ime.sync(&mut self.model.search, input);
                if let Some(true) = self.ime.key(&mut self.model.search, vk, mods, 128) {
                    self.model.refresh_rows();
                    self.model.sem_log.log_human(
                        ts,
                        semantic::NID_SEARCH_INPUT,
                        "edit",
                        "Search Input",
                        "typing",
                    );
                    true
                } else {
                    false
                }
            }
        }
    }

    fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
        self.model.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "fmonto",
            reason,
        );
        let _ = self.model.sem_log.flush_to_os(client, wid);
    }
}

pub fn run_gui() -> i32 {
    let Ok(mut client) =
        GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
    else {
        return 1;
    };
    let Ok(mut win) = client.create_window(
        WIN_X,
        WIN_Y,
        WIN_W as u32,
        WIN_H as u32,
        WS_VISIBLE,
        0,
        "fmonto",
    ) else {
        return 2;
    };

    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.model.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_win_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut publish_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => {
                    app.model.close_store();
                    return 0;
                }
                UiEvent::CloseRequest(_) => {
                    app.log_exit(&mut client, win.wid, "close_request");
                    app.model.close_store();
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::Activate { .. } | UiEvent::Focus { .. } | UiEvent::ThemeChanged(_) => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    publish_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.log_exit(&mut client, win.wid, "alt_f4");
                        app.model.close_store();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    app.flush_ime();
                    let ts_ms = now_ms();
                    let pre_tree = semantic::build_semantic_tree(&app.model);
                    let mut log = core::mem::replace(
                        &mut app.model.sem_log,
                        SemanticLogger::new("fmonto"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts_ms,
                        Some(&pre_tree),
                        |nid, action| {
                            semantic::handle_semantic_act(
                                &mut app.model,
                                write_export_file,
                                nid,
                                action,
                            )
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.model.sem_log, log);
                    semantic::merge_semantic_log(&mut app.model.sem_log, &domain_log);
                    let _ = app.model.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        publish_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                app.model.close_store();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            if let Some(target) =
                                layout::hit_ui(p.x, p.y, app.model.visible_slice().len())
                            {
                                app.handle_click(target);
                                redraw = true;
                                publish_sem = true;
                            } else {
                                app.flush_ime();
                                app.model.search_focused = false;
                                app.model.passphrase_focused = false;
                                redraw = true;
                                publish_sem = true;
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
                            let nh = layout::hit_ui(p.x, p.y, app.model.visible_slice().len());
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
                        if LEFT_PANE_RECT.contains_point(p.x, p.y) {
                            let ts = now_ms();
                            if p.wheel > 0 {
                                app.model.move_selection(-2);
                                app.model.sem_log.log_human(
                                    ts,
                                    semantic::NID_FACTS_SCROLL,
                                    "wheel",
                                    "Facts List",
                                    "up",
                                );
                                redraw = true;
                                publish_sem = true;
                            } else if p.wheel < 0 {
                                app.model.move_selection(2);
                                app.model.sem_log.log_human(
                                    ts,
                                    semantic::NID_FACTS_SCROLL,
                                    "wheel",
                                    "Facts List",
                                    "down",
                                );
                                redraw = true;
                                publish_sem = true;
                            }
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, publish_sem);
            last_win_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_win_pos {
            app.publish_semantic(&mut client, &win);
            last_win_pos = (win.x, win.y);
        }

        let _ = app.model.sem_log.flush_to_os(&mut client, win.wid);
        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            app.model.close_store();
            return 0;
        }
    }
}
