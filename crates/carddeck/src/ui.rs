//! Crisp native `uitk` renderer for CardDeck FSRS (zero floating-point arithmetic).

use alloc::format;
use alloc::string::{String, ToString};
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::{desktop_theme, fonts, widgets};

use crate::engine::{
    format_count, format_days, format_tenths, fsrs, truncate_to_width, wrap_lines, AppState,
    CardState, FocusField, Rating,
};
use crate::layout::*;

#[derive(Debug, Clone, Copy, Default)]
pub struct PointerState {
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

struct Colors {
    dark: bool,
    bg: Color,
    sidebar: Color,
    card: Color,
    card_elev: Color,
    inset: Color,
    line: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    on_selection: Color,
    violet: Color,
    sky: Color,
    emerald: Color,
    amber: Color,
    rose: Color,
}

impl Colors {
    fn current() -> Self {
        let theme = desktop_theme();
        let p = theme.palette();
        let bg = Color::from_xrgb_u32(p.surface);
        let dark = (bg.r as u32 + bg.g as u32 + bg.b as u32) < 384;
        Self {
            dark,
            bg,
            sidebar: Color::from_xrgb_u32(p.bar),
            card: Color::from_xrgb_u32(p.raised),
            card_elev: if dark {
                Color::rgb(
                    Color::from_xrgb_u32(p.raised).r.saturating_add(10),
                    Color::from_xrgb_u32(p.raised).g.saturating_add(12),
                    Color::from_xrgb_u32(p.raised).b.saturating_add(16),
                )
            } else {
                Color::rgb(255, 255, 255)
            },
            inset: Color::from_xrgb_u32(p.inset),
            line: Color::from_xrgb_u32(p.line),
            text: Color::from_xrgb_u32(p.text),
            muted: Color::from_xrgb_u32(p.muted),
            accent: Color::from_xrgb_u32(p.accent),
            selection: Color::from_xrgb_u32(p.selection),
            on_selection: Color::from_xrgb_u32(p.on_selection),
            violet: if dark { Color::rgb(167, 139, 250) } else { Color::rgb(109, 40, 217) },
            sky: if dark { Color::rgb(56, 189, 248) } else { Color::rgb(2, 132, 199) },
            emerald: if dark { Color::rgb(52, 211, 153) } else { Color::rgb(5, 150, 105) },
            amber: if dark { Color::rgb(251, 191, 36) } else { Color::rgb(180, 83, 9) },
            rose: if dark { Color::rgb(251, 113, 133) } else { Color::rgb(190, 18, 60) },
        }
    }

    fn deck_accent(&self, idx: u8) -> Color {
        match idx % 5 {
            0 => self.violet,
            1 => self.sky,
            2 => self.emerald,
            3 => self.amber,
            _ => self.rose,
        }
    }

    fn state_color(&self, s: CardState) -> Color {
        match s {
            CardState::New => self.sky,
            CardState::Learning => self.amber,
            CardState::Review => self.emerald,
            CardState::Relearning => self.rose,
        }
    }

    fn rating_color(&self, r: Rating) -> Color {
        match r {
            Rating::Again => self.rose,
            Rating::Hard => self.amber,
            Rating::Good => self.emerald,
            Rating::Easy => self.sky,
        }
    }

    fn tint_bg(&self, accent: Color, strong: bool) -> Color {
        let base = if self.dark { self.inset } else { self.card };
        let w: u32 = if strong { 68 } else { 36 };
        let inv = 255 - w;
        Color::rgb(
            ((accent.r as u32 * w + base.r as u32 * inv) / 255) as u8,
            ((accent.g as u32 * w + base.g as u32 * inv) / 255) as u8,
            ((accent.b as u32 * w + base.b as u32 * inv) / 255) as u8,
        )
    }
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &AppState,
    ptr: PointerState,
) {
    let appearance = desktop_theme();
    let c = Colors::current();

    widgets::draw_window_frame_themed(
        surf,
        font,
        "CardDeck FSRS — Spaced Repetition",
        active,
        true,
        appearance,
    );

    draw_topbar(surf, font, &c, state, ptr);
    draw_sidebar(surf, font, &c, state, ptr);

    // Main content backdrop + divider
    let main_bg = Rect::new(CONTENT_LEFT, TOPBAR_BOT, CONTENT_RIGHT, STATUS_TOP);
    surf.fill_rect(main_bg, c.bg);
    surf.fill_rect(Rect::new(SIDEBAR_RIGHT, TOPBAR_BOT, CONTENT_LEFT, STATUS_TOP), c.line);

    match state.tab {
        Tab::Study => draw_study_view(surf, font, &c, state, ptr),
        Tab::Browse => draw_browse_view(surf, font, &c, state, ptr),
        Tab::Stats => draw_stats_view(surf, font, &c, state, ptr),
        Tab::Csv => draw_csv_view(surf, font, &c, state, ptr),
    }

    draw_statusbar(surf, font, &c, state);

    // Crisp outer border
    let bounds = surf.bounds();
    surf.draw_rect_outline(bounds, if active { c.accent } else { c.line }, 1);
}

fn draw_topbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    let bar = Rect::new(1, TOPBAR_TOP, WIN_W as i32 - 1, TOPBAR_BOT);
    surf.fill_rect(bar, c.sidebar);
    surf.fill_rect(Rect::new(1, TOPBAR_BOT - 1, WIN_W as i32 - 1, TOPBAR_BOT), c.line);

    // Brand mark: stacked flashcard glyph + label
    let badge_bg = c.tint_bg(c.violet, true);
    surf.fill_rounded_rect(Rect::from_xywh(17, 43, 18, 18), 4, c.violet);
    surf.fill_rounded_rect(Rect::from_xywh(13, 40, 18, 18), 4, badge_bg);
    surf.draw_rounded_outline(Rect::from_xywh(13, 40, 18, 18), 4, c.violet);
    surf.fill_rect(Rect::from_xywh(17, 46, 10, 2), c.violet);
    surf.fill_rect(Rect::from_xywh(17, 50, 7, 2), c.text);
    let brand_end = fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        14,
        40,
        44,
        "CardDeck",
        c.text,
        Rect::new(38, 36, 146, 68),
    );
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        brand_end + 4,
        44,
        "SRS",
        c.violet,
        Rect::new(brand_end + 2, 36, 146, 68),
    );

    // Navigation pill tabs
    for tab in Tab::ALL {
        let r = tab_rect(tab);
        let selected = state.tab == tab;
        let hovered = ptr.hover == Some(Hit::Tab(tab));
        let fill = if selected {
            c.selection
        } else if hovered {
            c.card_elev
        } else {
            c.card
        };
        let border = if selected { c.accent } else { c.line };
        let ink = if selected { c.on_selection } else { c.text };
        surf.fill_rounded_rect(r, 6, fill);
        surf.draw_rounded_outline(r, 6, border);
        let lbl = tab.label();
        let weight = if selected { fonts::Weight::Bold } else { fonts::Weight::Regular };
        let w = fonts::text_width(weight, 14, lbl);
        fonts::draw_text(
            surf,
            font,
            weight,
            14,
            r.left + (r.width() - w) / 2,
            r.top + (r.height() - FONT_H) / 2,
            lbl,
            ink,
            r,
        );
    }

    // Day / Due info pill
    let pill = day_pill_rect();
    surf.fill_rounded_rect(pill, 6, c.inset);
    surf.draw_rounded_outline(pill, 6, c.line);
    let total_due = state.total_due_all_decks();
    let pill_text = format!("Day {} · {} due", state.current_day, total_due);
    let pw = fonts::text_width(fonts::Weight::Regular, 12, &pill_text);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        pill.left + (pill.width() - pw) / 2,
        pill.top + (pill.height() - FONT_H) / 2,
        &pill_text,
        if total_due > 0 { c.accent } else { c.emerald },
        pill,
    );

    // Undo button
    let undo_r = undo_btn_rect();
    let has_undo = !state.undo_stack.is_empty();
    draw_pill_btn(
        surf,
        font,
        c,
        undo_r,
        "Undo",
        false,
        ptr.hover == Some(Hit::Undo) && has_undo,
        ptr.pressed == Some(Hit::Undo) && has_undo,
        if has_undo { c.text } else { c.muted },
    );

    // + Card button
    let add_r = quick_add_btn_rect();
    draw_pill_btn(
        surf,
        font,
        c,
        add_r,
        "+ Card",
        true,
        ptr.hover == Some(Hit::QuickAddCard),
        ptr.pressed == Some(Hit::QuickAddCard),
        c.on_selection,
    );
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    let side = Rect::new(SIDEBAR_LEFT, TOPBAR_BOT, SIDEBAR_RIGHT, STATUS_TOP);
    surf.fill_rect(side, c.sidebar);

    // Header
    let max_vis = if state.adding_deck { 4 } else { 5 };
    let decks_hdr = if state.decks.len() > max_vis {
        format!("DECKS ({})", state.decks.len())
    } else {
        String::from("DECKS")
    };
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        14,
        82,
        &decks_hdr,
        c.muted,
        Rect::new(10, 76, 144, 102),
    );
    let new_btn = new_deck_btn_rect();
    draw_pill_btn(
        surf,
        font,
        c,
        new_btn,
        if state.adding_deck { "Close" } else { "+ Deck" },
        false,
        ptr.hover == Some(Hit::NewDeckToggle),
        ptr.pressed == Some(Hit::NewDeckToggle),
        c.accent,
    );

    if state.adding_deck {
        draw_input_box(
            surf,
            font,
            c,
            new_deck_input_rect(),
            &state.new_deck_buf,
            "Deck name...",
            state.focus == FocusField::NewDeckName,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            new_deck_confirm_rect(),
            "Add",
            true,
            ptr.hover == Some(Hit::NewDeckConfirm),
            ptr.pressed == Some(Hit::NewDeckConfirm),
            c.on_selection,
        );
    }

    // Deck rows
    let area = deck_list_area(state.adding_deck);
    for vis in 0..max_vis {
        let idx = state.deck_scroll + vis;
        let Some(deck) = state.decks.get(idx) else {
            break;
        };
        let r = deck_row_rect(vis, state.adding_deck);
        if r.bottom > area.bottom + 2 {
            break;
        }
        let selected = idx == state.selected_deck;
        let hovered = ptr.hover == Some(Hit::DeckRow(idx));
        let accent = c.deck_accent(deck.accent_idx);
        let counts = deck.counts(state.current_day);

        let fill = if selected {
            c.tint_bg(accent, true)
        } else if hovered {
            c.card_elev
        } else {
            c.card
        };
        surf.fill_rounded_rect(r, 8, fill);
        surf.draw_rounded_outline(r, 8, if selected { accent } else { c.line });

        // Left colored indicator stripe
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 4, r.top + 8, 4, r.height() - 16), 2, accent);

        // Deck title
        let name_clip = Rect::new(r.left + 14, r.top + 5, r.right - 46, r.top + 25);
        let name_str = truncate_to_width(&deck.name, name_clip.width(), |s| {
            fonts::text_width(fonts::Weight::Bold, 14, s)
        });
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            14,
            name_clip.left,
            r.top + 6,
            &name_str,
            c.text,
            name_clip,
        );

        // Right due count badge
        let badge_r = Rect::from_xywh(r.right - 40, r.top + 7, 32, 18);
        let badge_col = if counts.due_total > 0 { accent } else { c.emerald };
        surf.fill_rounded_rect(badge_r, 5, c.tint_bg(badge_col, true));
        surf.draw_rounded_outline(badge_r, 5, badge_col);
        let due_txt = if counts.due_total > 0 {
            format!("{}", counts.due_total)
        } else {
            String::from("OK")
        };
        let dw = fonts::text_width(fonts::Weight::Bold, 12, &due_txt);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            badge_r.left + (badge_r.width() - dw) / 2,
            badge_r.top + 1,
            &due_txt,
            badge_col,
            badge_r,
        );

        // Subline: N new · R rev · T tot
        let sub_clip = Rect::new(r.left + 14, r.top + 24, r.right - 8, r.bottom - 8);
        let sub = truncate_to_width(
            &format!(
                "{} new · {} rev · {} tot",
                counts.new_due,
                counts.review_due + counts.learn_due,
                counts.total
            ),
            sub_clip.width(),
            |s| fonts::text_width(fonts::Weight::Regular, 12, s),
        );
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            12,
            r.left + 14,
            r.top + 25,
            &sub,
            c.muted,
            sub_clip,
        );

        // Mini mastery progress bar at bottom of row
        let bar_bg = Rect::from_xywh(r.left + 14, r.bottom - 7, r.width() - 22, 3);
        surf.fill_rounded_rect(bar_bg, 1, c.inset);
        if counts.total > 0 {
            let done = counts.total.saturating_sub(counts.due_total);
            let fill_w = (bar_bg.width() * done as i32) / (counts.total as i32);
            if fill_w > 0 {
                surf.fill_rounded_rect(
                    Rect::from_xywh(bar_bg.left, bar_bg.top, fill_w.max(3), bar_bg.height()),
                    1,
                    accent,
                );
            }
        }
    }

    // Subtle scroll indicator when more decks exist than fit vertically
    if state.decks.len() > max_vis {
        let track = Rect::new(212, area.top + 2, 215, area.bottom - 2);
        surf.fill_rounded_rect(track, 1, c.inset);
        let max_scroll = state.decks.len() - max_vis;
        let thumb_h = ((track.height() * max_vis as i32) / state.decks.len() as i32).max(20);
        let travel = (track.height() - thumb_h).max(0);
        let thumb_y = track.top + (travel * state.deck_scroll as i32) / (max_scroll.max(1) as i32);
        surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h), 1, c.accent);
    }

    // Bottom Deck FSRS Telemetry Card
    let sum_r = deck_summary_rect();
    surf.fill_rounded_rect(sum_r, 8, c.inset);
    surf.draw_rounded_outline(sum_r, 8, c.line);

    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        sum_r.left + 10,
        sum_r.top + 8,
        "DECK FSRS METRICS",
        c.muted,
        sum_r,
    );

    if let Some(deck) = state.active_deck() {
        let counts = deck.counts(state.current_day);
        let s_txt = format!("{}.{}d", counts.avg_stability_x10 / 10, counts.avg_stability_x10 % 10);
        let d_txt = format!("{}.{}", counts.avg_difficulty_x10 / 10, counts.avg_difficulty_x10 % 10);
        let r_txt = if counts.avg_retention_pct > 0 {
            format!("{}%", counts.avg_retention_pct)
        } else {
            format!("{}%*", state.desired_retention_pct)
        };

        draw_kv_row(surf, font, c, sum_r.left + 10, sum_r.right - 10, sum_r.top + 28, "Avg Stability (S)", &s_txt, c.emerald);
        draw_kv_row(surf, font, c, sum_r.left + 10, sum_r.right - 10, sum_r.top + 48, "Avg Difficulty (D)", &d_txt, c.amber);
        draw_kv_row(surf, font, c, sum_r.left + 10, sum_r.right - 10, sum_r.top + 68, "Est. Recall (R)", &r_txt, c.sky);
        draw_kv_row(
            surf,
            font,
            c,
            sum_r.left + 10,
            sum_r.right - 10,
            sum_r.top + 88,
            "Reviewed Today",
            &format_count(state.reviewed_today as usize, "card", "cards"),
            c.violet,
        );
    }
}

fn draw_study_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    let Some(deck) = state.active_deck() else {
        return;
    };
    let counts = deck.counts(state.current_day);
    let accent = c.deck_accent(deck.accent_idx);

    // Header row: Deck Name + Queue chips
    let title_clip = Rect::new(235, 82, 540, 110);
    let deck_title = truncate_to_width(&deck.name, title_clip.width(), |s| {
        fonts::text_width(fonts::Weight::Bold, 16, s)
    });
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        16,
        235,
        87,
        &deck_title,
        c.text,
        title_clip,
    );

    // Queue counters on right
    draw_mini_chip(surf, font, c, Rect::from_xywh(555, 85, 76, 22), &format!("New {}", counts.new_due), c.sky);
    draw_mini_chip(surf, font, c, Rect::from_xywh(637, 85, 80, 22), &format!("Lrn {}", counts.learn_due), c.amber);
    draw_mini_chip(surf, font, c, Rect::from_xywh(723, 85, 80, 22), &format!("Rev {}", counts.review_due), c.emerald);

    // Session Progress Bar
    let prog_r = Rect::new(235, 115, 803, 122);
    surf.fill_rounded_rect(prog_r, 3, c.inset);
    if counts.total > 0 {
        let done = counts.total.saturating_sub(counts.due_total);
        let fill_w = (prog_r.width() * done as i32) / (counts.total as i32);
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(prog_r.left, prog_r.top, fill_w.max(6), prog_r.height()),
                3,
                accent,
            );
        }
    }

    let card_r = study_card_rect();
    surf.draw_drop_shadow(card_r, 10, 8, Rect::new(CONTENT_LEFT, TOPBAR_BOT, CONTENT_RIGHT, STATUS_TOP));

    if let Some(card) = state.current_study_card() {
        let st_col = c.state_color(card.state);
        surf.fill_rounded_rect(card_r, 10, c.card);
        let border_col = if ptr.hover == Some(Hit::CardSurface) { c.accent } else { c.line };
        surf.draw_rounded_outline(card_r, 10, border_col);

        // Top accent stripe inside card
        surf.fill_rounded_rect(
            Rect::from_xywh(card_r.left + 12, card_r.top + 1, card_r.width() - 24, 4),
            2,
            st_col,
        );

        // Card header: State pill + reps + FSRS parameters
        draw_mini_chip(
            surf,
            font,
            c,
            Rect::from_xywh(card_r.left + 18, card_r.top + 16, 74, 22),
            card.state.label(),
            st_col,
        );
        let meta_left = format!(
            "Card #{}  ·  {} reps  ·  {} lapses",
            card.id, card.reps, card.lapses
        );
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            12,
            card_r.left + 102,
            card_r.top + 19,
            &meta_left,
            c.muted,
            Rect::new(card_r.left + 100, card_r.top + 14, card_r.left + 330, card_r.top + 42),
        );

        let fsrs_badge = if card.state == CardState::New {
            format!("FSRS Target R: {}%", state.desired_retention_pct)
        } else {
            let r_pct = card.current_retrievability_pct(state.current_day).unwrap_or(90);
            format!(
                "S: {}d   D: {}   R: {}%",
                format_tenths(card.stability),
                format_tenths(card.difficulty),
                r_pct
            )
        };
        let fw = fonts::text_width(fonts::Weight::Bold, 12, &fsrs_badge);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            card_r.right - 18 - fw,
            card_r.top + 19,
            &fsrs_badge,
            c.accent,
            card_r,
        );

        // Separator beneath card metadata
        surf.fill_rect(
            Rect::new(card_r.left + 18, card_r.top + 46, card_r.right - 18, card_r.top + 47),
            c.line,
        );

        let inner_x = card_r.left + 24;
        let inner_w = card_r.width() - 48;

        if !state.showing_answer {
            // Front-only centered layout
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                inner_x,
                card_r.top + 62,
                "QUESTION",
                c.muted,
                card_r,
            );
            let q_lines = wrap_lines(&card.front, inner_w, 4, |s| {
                fonts::text_width(fonts::Weight::Bold, 20, s)
            });
            let block_h = (q_lines.len() as i32) * 28;
            let mut y = card_r.top + 92 + ((120 - block_h).max(0) / 2);
            for line in &q_lines {
                let lw = fonts::text_width(fonts::Weight::Bold, 20, line);
                let lx = card_r.left + (card_r.width() - lw) / 2;
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    20,
                    lx.max(inner_x),
                    y,
                    line,
                    c.text,
                    Rect::new(inner_x, y - 4, card_r.right - 24, y + 26),
                );
                y += 28;
            }

            // Hint box or click prompt at bottom of card
            if state.showing_hint && !card.hint.is_empty() {
                let hint_r = Rect::new(inner_x, card_r.bottom - 52, card_r.right - 24, card_r.bottom - 18);
                surf.fill_rounded_rect(hint_r, 6, c.tint_bg(c.amber, false));
                surf.draw_rounded_outline(hint_r, 6, c.amber);
                let h_txt = truncate_to_width(&card.hint, hint_r.width() - 20, |s| {
                    fonts::text_width(fonts::Weight::Regular, 14, s)
                });
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    14,
                    hint_r.left + 10,
                    hint_r.top + (hint_r.height() - FONT_H) / 2,
                    &h_txt,
                    c.amber,
                    hint_r,
                );
            } else {
                let prompt = "Click card or press Space to reveal answer";
                let pw = fonts::text_width(fonts::Weight::Regular, 12, prompt);
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    card_r.left + (card_r.width() - pw) / 2,
                    card_r.bottom - 30,
                    prompt,
                    c.muted,
                    card_r,
                );
            }

            // Unflipped action dock: Hint | Show Answer | Skip
            let has_hint = !card.hint.is_empty();
            draw_pill_btn(
                surf,
                font,
                c,
                study_hint_btn_rect(),
                if state.showing_hint && has_hint {
                    "Hide Hint"
                } else {
                    "Hint [H]"
                },
                false,
                has_hint && ptr.hover == Some(Hit::ToggleHint),
                has_hint && ptr.pressed == Some(Hit::ToggleHint),
                if has_hint { c.amber } else { c.muted },
            );

            let show_r = study_show_answer_rect();
            let show_hover = ptr.hover == Some(Hit::ShowAnswer);
            let show_press = ptr.pressed == Some(Hit::ShowAnswer);
            let show_fill = if show_press {
                c.accent
            } else if show_hover {
                c.accent
            } else {
                c.selection
            };
            surf.fill_rounded_rect(show_r, 8, show_fill);
            surf.draw_rounded_outline(show_r, 8, c.accent);
            let lbl = "Show Answer [Space]";
            let lw = fonts::text_width(fonts::Weight::Bold, 16, lbl);
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                16,
                show_r.left + (show_r.width() - lw) / 2,
                show_r.top + (show_r.height() - FONT_H) / 2,
                lbl,
                c.on_selection,
                show_r,
            );

            draw_pill_btn(
                surf,
                font,
                c,
                study_skip_btn_rect(),
                "Skip [S]",
                false,
                ptr.hover == Some(Hit::SkipCard),
                ptr.pressed == Some(Hit::SkipCard),
                c.muted,
            );
        } else {
            // Flipped layout: compact Question on top + full Answer panel below
            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                inner_x,
                card_r.top + 56,
                "QUESTION",
                c.muted,
                card_r,
            );
            let q_lines = wrap_lines(&card.front, inner_w, 2, |s| {
                fonts::text_width(fonts::Weight::Bold, 16, s)
            });
            let mut y = card_r.top + 76;
            for line in &q_lines {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    16,
                    inner_x,
                    y,
                    line,
                    c.text,
                    Rect::new(inner_x, y - 2, card_r.right - 24, y + 22),
                );
                y += 22;
            }

            // Answer inset box
            let ans_top = (y + 10).max(card_r.top + 126);
            let ans_r = Rect::new(inner_x - 4, ans_top, card_r.right - 20, card_r.bottom - 16);
            surf.fill_rounded_rect(ans_r, 8, c.inset);
            surf.draw_rounded_outline(ans_r, 8, c.accent);

            fonts::draw_text(
                surf,
                font,
                fonts::Weight::Bold,
                12,
                ans_r.left + 12,
                ans_r.top + 8,
                "ANSWER",
                c.emerald,
                ans_r,
            );
            let a_lines = wrap_lines(&card.back, ans_r.width() - 24, 4, |s| {
                fonts::text_width(fonts::Weight::Regular, 14, s)
            });
            let mut ay = ans_r.top + 28;
            for line in &a_lines {
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    14,
                    ans_r.left + 12,
                    ay,
                    line,
                    c.text,
                    ans_r,
                );
                ay += 21;
            }
            if !card.hint.is_empty() && ay + 22 <= ans_r.bottom {
                let note = truncate_to_width(&card.hint, ans_r.width() - 24, |s| {
                    fonts::text_width(fonts::Weight::Regular, 12, s)
                });
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Regular,
                    12,
                    ans_r.left + 12,
                    ans_r.bottom - 22,
                    &note,
                    c.muted,
                    ans_r,
                );
            }

            // 4 FSRS rating buttons with live interval previews!
            if let Some(previews) = state.current_previews() {
                for (i, prev) in previews.iter().enumerate() {
                    let rating = prev.rating;
                    let r = study_rate_btn_rect((i + 1) as u8);
                    let col = c.rating_color(rating);
                    let hovered = ptr.hover == Some(Hit::Rate((i + 1) as u8));
                    let pressed = ptr.pressed == Some(Hit::Rate((i + 1) as u8));

                    surf.fill_rounded_rect(r, 8, c.tint_bg(col, hovered || pressed));
                    surf.draw_rounded_outline(r, 8, col);
                    // Top highlight bar
                    surf.fill_rounded_rect(Rect::from_xywh(r.left + 8, r.top + 1, r.width() - 16, 3), 1, col);

                    let title = format!("[{}] {}", rating.key_hint(), rating.label());
                    let tw = fonts::text_width(fonts::Weight::Bold, 14, &title);
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Bold,
                        14,
                        r.left + (r.width() - tw) / 2,
                        r.top + 10,
                        &title,
                        c.text,
                        r,
                    );

                    let ivl_raw = format!("{} · S={}d", prev.format_interval(), format_tenths(prev.next_stability));
                    let ivl = truncate_to_width(&ivl_raw, r.width() - 10, |s| {
                        fonts::text_width(fonts::Weight::Bold, 12, s)
                    });
                    let iw = fonts::text_width(fonts::Weight::Bold, 12, &ivl);
                    fonts::draw_text(
                        surf,
                        font,
                        fonts::Weight::Bold,
                        12,
                        r.left + (r.width() - iw) / 2,
                        r.top + 34,
                        &ivl,
                        col,
                        r,
                    );
                }
            }
        }
    } else {
        // Deck Completed State!
        surf.fill_rounded_rect(card_r, 10, c.card);
        surf.draw_rounded_outline(card_r, 10, c.emerald);
        surf.fill_rounded_rect(
            Rect::from_xywh(card_r.left + 12, card_r.top + 1, card_r.width() - 24, 4),
            2,
            c.emerald,
        );

        let heading = "Deck Complete for Today!";
        let hw = fonts::text_width(fonts::Weight::Bold, 20, heading);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            20,
            card_r.left + (card_r.width() - hw) / 2,
            card_r.top + 78,
            heading,
            c.emerald,
            card_r,
        );

        let sub1 = format!(
            "Reviewed {} today · {}% retention · Study Day {}",
            format_count(state.reviewed_today as usize, "card", "cards"),
            state.overall_retention_rate_pct(),
            state.current_day
        );
        let sw1 = fonts::text_width(fonts::Weight::Regular, 14, &sub1);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            14,
            card_r.left + (card_r.width() - sw1) / 2,
            card_r.top + 120,
            &sub1,
            c.text,
            card_r,
        );

        let sub2 = "Advance +1 Day to simulate upcoming FSRS due reviews, or Cram all cards now.";
        let sw2 = fonts::text_width(fonts::Weight::Regular, 12, sub2);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            12,
            card_r.left + (card_r.width() - sw2) / 2,
            card_r.top + 154,
            sub2,
            c.muted,
            card_r,
        );

        draw_pill_btn(
            surf,
            font,
            c,
            study_done_advance_rect(),
            "Advance +1 Day",
            true,
            ptr.hover == Some(Hit::AdvanceDay),
            ptr.pressed == Some(Hit::AdvanceDay),
            c.on_selection,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            study_done_cram_rect(),
            "Cram / Review Ahead",
            false,
            ptr.hover == Some(Hit::CramDeck),
            ptr.pressed == Some(Hit::CramDeck),
            c.accent,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            study_done_reset_rect(),
            "Reset Deck",
            false,
            ptr.hover == Some(Hit::ResetDeck),
            ptr.pressed == Some(Hit::ResetDeck),
            c.rose,
        );
    }

    // Keyboard shortcuts legend
    let legend = "Space: Flip  ·  1-4: Again / Hard / Good / Easy  ·  H: Hint  ·  Ctrl+Z: Undo  ·  Tab: Switch View";
    let lw = fonts::text_width(fonts::Weight::Regular, 12, legend);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        235 + ((568 - lw) / 2).max(0),
        506,
        legend,
        c.muted,
        Rect::new(235, 502, 803, 526),
    );
}

fn draw_browse_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    let filtered = state.filtered_card_indices();
    let has_sel = filtered.get(state.browse_selected).is_some();

    // Toolbar
    draw_input_box(
        surf,
        font,
        c,
        browse_search_rect(),
        &state.search_query,
        "Search cards (Ctrl+F)...",
        state.focus == FocusField::BrowseSearch,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        browse_add_btn_rect(),
        "+ Add Card",
        true,
        ptr.hover == Some(Hit::BrowseAddBtn),
        ptr.pressed == Some(Hit::BrowseAddBtn),
        c.on_selection,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        browse_edit_btn_rect(),
        "Edit",
        false,
        has_sel && ptr.hover == Some(Hit::BrowseEditBtn),
        has_sel && ptr.pressed == Some(Hit::BrowseEditBtn),
        if has_sel { c.text } else { c.muted },
    );
    draw_pill_btn(
        surf,
        font,
        c,
        browse_reset_btn_rect(),
        "Reset",
        false,
        has_sel && ptr.hover == Some(Hit::BrowseResetBtn),
        has_sel && ptr.pressed == Some(Hit::BrowseResetBtn),
        if has_sel { c.amber } else { c.muted },
    );
    draw_pill_btn(
        surf,
        font,
        c,
        browse_delete_btn_rect(),
        "Delete",
        false,
        has_sel && ptr.hover == Some(Hit::BrowseDeleteBtn),
        has_sel && ptr.pressed == Some(Hit::BrowseDeleteBtn),
        if has_sel { c.rose } else { c.muted },
    );

    // Table header
    let hdr = browse_table_header_rect();
    surf.fill_rounded_rect(hdr, 5, c.inset);
    let total_cards = state.active_deck().map(|d| d.cards.len()).unwrap_or(0);
    let q_hdr = if state.search_query.trim().is_empty() {
        format!("FRONT / QUESTION ({})", filtered.len())
    } else {
        format!("FRONT / QUESTION ({}/{})", filtered.len(), total_cards)
    };
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 245, hdr.top + 4, &q_hdr, c.muted, hdr);
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 575, hdr.top + 4, "STATE", c.muted, hdr);
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 642, hdr.top + 4, "STAB", c.muted, hdr);
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 698, hdr.top + 4, "DIFF", c.muted, hdr);
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, 750, hdr.top + 4, "DUE", c.muted, hdr);

    let Some(deck) = state.active_deck() else {
        return;
    };

    for vis in 0..BROWSE_VISIBLE_ROWS {
        let row_pos = state.browse_scroll + vis;
        let r = browse_row_rect(vis);
        if let Some(&card_idx) = filtered.get(row_pos) {
            if let Some(card) = deck.cards.get(card_idx) {
                let selected = row_pos == state.browse_selected;
                let hovered = ptr.hover == Some(Hit::BrowseRow(row_pos));
                let bg = if selected {
                    c.tint_bg(c.accent, true)
                } else if hovered {
                    c.card_elev
                } else if vis % 2 == 0 {
                    c.card
                } else {
                    c.bg
                };
                surf.fill_rounded_rect(r, 5, bg);
                if selected {
                    surf.draw_rounded_outline(r, 5, c.accent);
                }

                let weight = if selected {
                    fonts::Weight::Bold
                } else {
                    fonts::Weight::Regular
                };
                // 12px clean right gutter before STATE column at x=575
                let front_clip = Rect::new(245, r.top, 563, r.bottom);
                let q = truncate_to_width(&card.front, front_clip.width(), |s| {
                    fonts::text_width(weight, 14, s)
                });
                fonts::draw_text(
                    surf,
                    font,
                    weight,
                    14,
                    245,
                    r.top + 6,
                    &q,
                    c.text,
                    front_clip,
                );

                let st_col = c.state_color(card.state);
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    12,
                    575,
                    r.top + 6,
                    card.state.short_label(),
                    st_col,
                    r,
                );

                let s_txt = if card.stability > 0.05 {
                    format!("{}d", format_tenths(card.stability))
                } else {
                    String::from("--")
                };
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 642, r.top + 6, &s_txt, c.text, r);

                let d_txt = format_tenths(card.difficulty);
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, 698, r.top + 6, &d_txt, c.muted, r);

                let due_txt = if card.is_due(state.current_day) {
                    String::from("Now")
                } else {
                    format!("+{}", format_days(card.due_day.saturating_sub(state.current_day)))
                };
                fonts::draw_text(
                    surf,
                    font,
                    fonts::Weight::Bold,
                    12,
                    750,
                    r.top + 6,
                    &due_txt,
                    if card.is_due(state.current_day) { c.sky } else { c.muted },
                    r,
                );
            }
        }
    }

    if filtered.is_empty() {
        let msg = if state.search_query.trim().is_empty() {
            "No cards in this deck yet. Click '+ Add Card' or use CSV Import."
        } else {
            "No cards match your filter. Press Esc to clear search."
        };
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            14,
            250,
            180,
            msg,
            c.muted,
            Rect::new(235, 146, 803, 350),
        );
    } else if filtered.len() > BROWSE_VISIBLE_ROWS {
        // Subtle browse list scrollbar indicator
        let track = Rect::new(806, 148, 810, 352);
        surf.fill_rounded_rect(track, 2, c.inset);
        let max_scroll = filtered.len() - BROWSE_VISIBLE_ROWS;
        let thumb_h = ((track.height() * BROWSE_VISIBLE_ROWS as i32) / filtered.len() as i32).max(20);
        let travel = (track.height() - thumb_h).max(0);
        let thumb_y = track.top + (travel * state.browse_scroll as i32) / (max_scroll.max(1) as i32);
        surf.fill_rounded_rect(Rect::from_xywh(track.left, thumb_y, track.width(), thumb_h), 2, c.accent);
    }

    // Bottom detail or inline editor panel
    let det = browse_detail_rect();
    surf.fill_rounded_rect(det, 8, c.card);
    surf.draw_rounded_outline(det, 8, if state.editor.active { c.accent } else { c.line });

    if state.editor.active {
        let label = if state.editor.editing_card_id.is_some() {
            "Edit:"
        } else {
            "New:"
        };
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, det.left + 12, 382, "Front", c.text, det);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, det.left + 12, 418, "Back", c.text, det);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, det.left + 12, 454, "Hint", c.muted, det);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, det.left + 12, 491, label, c.accent, det);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            12,
            det.left + 58,
            491,
            "Tab: next field · Enter: save · Esc: cancel",
            c.muted,
            det,
        );

        draw_input_box(
            surf,
            font,
            c,
            editor_front_rect(),
            &state.editor.front,
            "Question or prompt...",
            state.focus == FocusField::EditorFront,
        );
        draw_input_box(
            surf,
            font,
            c,
            editor_back_rect(),
            &state.editor.back,
            "Answer or explanation...",
            state.focus == FocusField::EditorBack,
        );
        draw_input_box(
            surf,
            font,
            c,
            editor_hint_rect(),
            &state.editor.hint,
            "Optional hint or #tags...",
            state.focus == FocusField::EditorHint,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            editor_save_rect(),
            "Save Card",
            true,
            ptr.hover == Some(Hit::EditorSave),
            ptr.pressed == Some(Hit::EditorSave),
            c.on_selection,
        );
        draw_pill_btn(
            surf,
            font,
            c,
            editor_cancel_rect(),
            "Cancel",
            false,
            ptr.hover == Some(Hit::EditorCancel),
            ptr.pressed == Some(Hit::EditorCancel),
            c.muted,
        );
    } else if let Some(&card_idx) = filtered.get(state.browse_selected) {
        if let Some(card) = deck.cards.get(card_idx) {
            fonts::draw_text(surf, font, fonts::Weight::Bold, 12, det.left + 14, det.top + 10, "SELECTED CARD INSPECTOR", c.accent, det);
            let meta = format!(
                "Reps: {} · Lapses: {} · S: {}d · D: {} · Due Day: {}",
                card.reps,
                card.lapses,
                format_tenths(card.stability),
                format_tenths(card.difficulty),
                card.due_day
            );
            let mw = fonts::text_width(fonts::Weight::Regular, 12, &meta);
            fonts::draw_text(surf, font, fonts::Weight::Regular, 12, det.right - 14 - mw, det.top + 10, &meta, c.muted, det);

            let q_txt = truncate_to_width(&format!("Q: {}", card.front), det.width() - 28, |s| {
                fonts::text_width(fonts::Weight::Bold, 14, s)
            });
            fonts::draw_text(surf, font, fonts::Weight::Bold, 14, det.left + 14, det.top + 34, &q_txt, c.text, det);

            let a_lines = wrap_lines(&format!("A: {}", card.back), det.width() - 28, 3, |s| {
                fonts::text_width(fonts::Weight::Regular, 14, s)
            });
            let mut ay = det.top + 60;
            for line in &a_lines {
                fonts::draw_text(surf, font, fonts::Weight::Regular, 14, det.left + 14, ay, line, c.muted, det);
                ay += 20;
            }
            if !card.hint.is_empty() {
                let h = truncate_to_width(&card.hint, det.width() - 28, |s| {
                    fonts::text_width(fonts::Weight::Regular, 12, s)
                });
                fonts::draw_text(surf, font, fonts::Weight::Regular, 12, det.left + 14, det.bottom - 24, &h, c.amber, det);
            }
        }
    } else {
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            det.left + 14,
            det.top + 12,
            "SELECTED CARD INSPECTOR",
            c.muted,
            det,
        );
        let hint_msg = if state.search_query.trim().is_empty() {
            "Select a card above, or press N / click '+ Add Card' to create one."
        } else {
            "No matching cards — press Esc to clear search filter or Ctrl+F to refine."
        };
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            14,
            det.left + 14,
            det.top + 48,
            hint_msg,
            c.muted,
            det,
        );
    }
}

fn draw_stats_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    // Row 1: 4 KPI tiles
    let kpis = [
        ("REVIEWED TODAY", format!("{}", state.reviewed_today), format!("{}d streak", state.streak_days), c.violet),
        ("RETENTION RATE", format!("{}%", state.overall_retention_rate_pct()), format!("Target {}%", state.desired_retention_pct), c.emerald),
        ("MATURE CARDS", format!("{}/{}", state.total_mature_all_decks(), state.total_cards_all_decks()), "Stability >= 21d".to_string(), c.sky),
        ("STUDY DAY", format!("Day {}", state.current_day), format!("{} due now", state.total_due_all_decks()), c.amber),
    ];
    for (i, (label, val, sub, col)) in kpis.iter().enumerate() {
        let r = stats_kpi_rect(i);
        surf.fill_rounded_rect(r, 8, c.card);
        surf.draw_rounded_outline(r, 8, c.line);
        surf.fill_rounded_rect(Rect::from_xywh(r.left + 10, r.top + 1, r.width() - 20, 3), 1, *col);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 12, r.left + 10, r.top + 8, label, c.muted, r);
        fonts::draw_text(surf, font, fonts::Weight::Bold, 20, r.left + 10, r.top + 26, val, *col, r);
        fonts::draw_text(surf, font, fonts::Weight::Regular, 12, r.left + 10, r.top + 48, sub, c.muted, r);
    }

    // Row 2: Desired Retention selector + Advance +1 Day button
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        14,
        235,
        164,
        "FSRS Desired Retention:",
        c.text,
        Rect::new(235, 156, 420, 188),
    );
    for pct in [85u8, 90, 95] {
        let r = stats_retention_btn_rect(pct);
        let active = state.desired_retention_pct == pct;
        draw_pill_btn(
            surf,
            font,
            c,
            r,
            &format!("{}%", pct),
            active,
            ptr.hover == Some(Hit::RetentionOption(pct)),
            ptr.pressed == Some(Hit::RetentionOption(pct)),
            if active { c.on_selection } else { c.text },
        );
    }
    draw_pill_btn(
        surf,
        font,
        c,
        stats_advance_day_rect(),
        "Advance +1 Day",
        true,
        ptr.hover == Some(Hit::AdvanceDay),
        ptr.pressed == Some(Hit::AdvanceDay),
        c.on_selection,
    );

    // Row 3 Left: FSRS Forgetting Curve Chart
    let curve_card = stats_curve_card_rect();
    surf.fill_rounded_rect(curve_card, 8, c.card);
    surf.draw_rounded_outline(curve_card, 8, c.line);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        14,
        curve_card.left + 12,
        curve_card.top + 10,
        "FSRS Forgetting Curve R(t)",
        c.text,
        curve_card,
    );

    let plot = Rect::new(curve_card.left + 38, curve_card.top + 38, curve_card.right - 14, curve_card.bottom - 36);
    surf.fill_rounded_rect(plot, 4, c.inset);

    // Horizontal grid lines: 100%, 75%, 50%, 25%
    for pct in [25i32, 50, 75, 100] {
        let gy = plot.bottom - ((plot.height() * pct) / 100);
        surf.fill_rect(Rect::new(plot.left, gy, plot.right, gy + 1), c.line);
        let lbl = format!("{}", pct);
        fonts::draw_text(surf, font, fonts::Weight::Regular, 12, curve_card.left + 6, gy - 8, &lbl, c.muted, curve_card);
    }

    // Target retention dashed horizontal guide
    let target_y = plot.bottom - ((plot.height() * state.desired_retention_pct as i32) / 100);
    let mut dx = plot.left;
    while dx < plot.right {
        surf.fill_rect(Rect::new(dx, target_y, (dx + 5).min(plot.right), target_y + 1), c.rose);
        dx += 9;
    }

    // Plot 3 stability curves: S=3d (amber), S=10d (sky), S=30d (emerald) over 30 days
    let curves: [(f64, Color, &str); 3] = [
        (3.0, c.amber, "S=3d"),
        (10.0, c.sky, "S=10d"),
        (30.0, c.emerald, "S=30d"),
    ];
    let samples = 31usize;
    for &(stab, col, _) in &curves {
        let pts = fsrs::retention_curve_permille(stab, 30, samples);
        let mut prev_pt: Option<(i32, i32)> = None;
        for (i, &pm) in pts.iter().enumerate() {
            let px = plot.left + (plot.width() * i as i32) / (samples as i32 - 1);
            let py = plot.bottom - (plot.height() * pm as i32) / 1000;
            if let Some((ox, oy)) = prev_pt {
                draw_thick_line(surf, ox, oy, px, py, col, plot);
            }
            prev_pt = Some((px, py));
        }
    }

    // Legend under curve plot
    let mut lx = curve_card.left + 14;
    for &(_, col, name) in &curves {
        surf.fill_rounded_rect(Rect::from_xywh(lx, curve_card.bottom - 20, 10, 6), 2, col);
        fonts::draw_text(surf, font, fonts::Weight::Regular, 12, lx + 14, curve_card.bottom - 25, name, c.muted, curve_card);
        lx += 70;
    }
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        curve_card.right - 64,
        curve_card.bottom - 25,
        "0..30d",
        c.muted,
        curve_card,
    );

    // Row 3 Right: 7-Day Due Forecast Bar Chart
    let fc_card = stats_forecast_card_rect();
    surf.fill_rounded_rect(fc_card, 8, c.card);
    surf.draw_rounded_outline(fc_card, 8, c.line);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        14,
        fc_card.left + 12,
        fc_card.top + 10,
        "7-Day Due Forecast",
        c.text,
        fc_card,
    );

    let bins = state.forecast_7_days();
    let max_bin = bins.iter().copied().max().unwrap_or(1).max(1);
    let chart = Rect::new(fc_card.left + 16, fc_card.top + 42, fc_card.right - 16, fc_card.bottom - 34);
    surf.fill_rounded_rect(chart, 4, c.inset);

    let col_w = chart.width() / 7;
    for (i, &count) in bins.iter().enumerate() {
        let bx = chart.left + (i as i32) * col_w + 6;
        let bw = (col_w - 12).max(12);
        let bh = if count > 0 {
            (((chart.height() - 24) * count as i32) / max_bin as i32).max(6)
        } else {
            2
        };
        let by = chart.bottom - 4 - bh;
        let col = if i == 0 { c.violet } else { c.sky };
        surf.fill_rounded_rect(Rect::from_xywh(bx, by, bw, bh), 4, col);

        let val_s = format!("{}", count);
        let vw = fonts::text_width(fonts::Weight::Bold, 12, &val_s);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Bold,
            12,
            bx + (bw - vw) / 2,
            (by - 16).max(chart.top + 2),
            &val_s,
            c.text,
            chart,
        );

        let dlbl = if i == 0 { String::from("Now") } else { format!("+{}", i) };
        let dw = fonts::text_width(fonts::Weight::Regular, 12, &dlbl);
        fonts::draw_text(
            surf,
            font,
            fonts::Weight::Regular,
            12,
            bx + (bw - dw) / 2,
            fc_card.bottom - 24,
            &dlbl,
            c.muted,
            fc_card,
        );
    }

    // Row 4: Stacked Card Maturity Bar + Rating History
    let mat_card = stats_maturity_card_rect();
    surf.fill_rounded_rect(mat_card, 8, c.card);
    surf.draw_rounded_outline(mat_card, 8, c.line);

    let (n_cnt, l_cnt, y_cnt, m_cnt) = state.maturity_breakdown();
    let total = (n_cnt + l_cnt + y_cnt + m_cnt).max(1);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        mat_card.left + 14,
        mat_card.top + 10,
        "CARD MATURITY DISTRIBUTION",
        c.muted,
        mat_card,
    );
    let mat_summary = format!("New {}  ·  Learn {}  ·  Young {}  ·  Mature {}", n_cnt, l_cnt, y_cnt, m_cnt);
    let msw = fonts::text_width(fonts::Weight::Regular, 12, &mat_summary);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        mat_card.right - 14 - msw,
        mat_card.top + 10,
        &mat_summary,
        c.text,
        mat_card,
    );

    let bar_r = Rect::new(mat_card.left + 14, mat_card.top + 32, mat_card.right - 14, mat_card.top + 48);
    surf.fill_rounded_rect(bar_r, 6, c.inset);
    let segments = [(n_cnt, c.sky), (l_cnt, c.amber), (y_cnt, c.violet), (m_cnt, c.emerald)];
    let mut sx = bar_r.left;
    for (idx, &(cnt, col)) in segments.iter().enumerate() {
        if cnt == 0 {
            continue;
        }
        let w = if idx == segments.len() - 1 {
            (bar_r.right - sx).max(0)
        } else {
            (bar_r.width() * cnt as i32) / total as i32
        };
        if w > 0 {
            surf.fill_rect(Rect::from_xywh(sx, bar_r.top + 1, w, bar_r.height() - 2), col);
            sx += w;
        }
    }

    // Rating history chips
    let rate_chips = [
        (format!("Again: {}", state.ratings_count[0]), c.rose),
        (format!("Hard: {}", state.ratings_count[1]), c.amber),
        (format!("Good: {}", state.ratings_count[2]), c.emerald),
        (format!("Easy: {}", state.ratings_count[3]), c.sky),
    ];
    for (i, (txt, col)) in rate_chips.iter().enumerate() {
        let cr = Rect::from_xywh(mat_card.left + 14 + (i as i32) * 138, mat_card.top + 60, 128, 24);
        draw_mini_chip(surf, font, c, cr, txt, *col);
    }
}

fn draw_csv_view(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
    ptr: PointerState,
) {
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        14,
        235,
        90,
        "CSV Path:",
        c.text,
        Rect::new(235, 82, 308, 114),
    );
    draw_input_box(
        surf,
        font,
        c,
        csv_path_rect(),
        &state.csv_path,
        "/home/.appdata/carddeck/export.csv",
        state.focus == FocusField::CsvPath,
    );

    draw_pill_btn(
        surf,
        font,
        c,
        csv_export_btn_rect(),
        "Export Deck CSV",
        true,
        ptr.hover == Some(Hit::CsvExportFile),
        ptr.pressed == Some(Hit::CsvExportFile),
        c.on_selection,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        csv_import_btn_rect(),
        "Import CSV File",
        false,
        ptr.hover == Some(Hit::CsvImportFile),
        ptr.pressed == Some(Hit::CsvImportFile),
        c.sky,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        csv_demo_btn_rect(),
        "Load Demo CSV",
        false,
        ptr.hover == Some(Hit::CsvLoadDemo),
        ptr.pressed == Some(Hit::CsvLoadDemo),
        c.emerald,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        csv_save_btn_rect(),
        "Save Progress",
        false,
        ptr.hover == Some(Hit::CsvSaveState),
        ptr.pressed == Some(Hit::CsvSaveState),
        c.violet,
    );

    draw_pill_btn(
        surf,
        font,
        c,
        csv_copy_btn_rect(),
        "Copy Deck CSV",
        false,
        ptr.hover == Some(Hit::CsvCopyClip),
        ptr.pressed == Some(Hit::CsvCopyClip),
        c.text,
    );
    draw_pill_btn(
        surf,
        font,
        c,
        csv_paste_btn_rect(),
        "Paste CSV to Deck",
        false,
        ptr.hover == Some(Hit::CsvPasteClip),
        ptr.pressed == Some(Hit::CsvPasteClip),
        c.amber,
    );
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        588,
        166,
        "RFC-4180 · 2/3/9 columns",
        c.muted,
        Rect::new(584, 160, 803, 190),
    );

    // Live CSV preview box
    let prev = csv_preview_rect();
    surf.fill_rounded_rect(prev, 8, c.inset);
    surf.draw_rounded_outline(prev, 8, c.line);

    let deck_name = state.active_deck().map(|d| d.name.as_str()).unwrap_or("Deck");
    let preview_title = truncate_to_width(
        &format!("LIVE CSV PREVIEW — {} (persistent dir: /home/.appdata/carddeck/)", deck_name),
        prev.width() - 24,
        |s| fonts::text_width(fonts::Weight::Bold, 12, s),
    );
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        prev.left + 12,
        prev.top + 8,
        &preview_title,
        c.accent,
        prev,
    );
    surf.fill_rect(Rect::new(prev.left + 10, prev.top + 28, prev.right - 10, prev.top + 29), c.line);

    let csv_text = state.export_active_deck_csv();
    let mut y = prev.top + 36;
    let inner = Rect::new(prev.left + 12, prev.top + 32, prev.right - 12, prev.bottom - 10);
    for (i, line) in csv_text.lines().enumerate() {
        if y + 18 > inner.bottom {
            break;
        }
        let col = if i == 0 { c.emerald } else { c.text };
        let clipped = truncate_to_width(line, inner.width(), |s| {
            fonts::text_width(fonts::Weight::Regular, 12, s)
        });
        fonts::draw_text(surf, font, fonts::Weight::Regular, 12, inner.left, y, &clipped, col, inner);
        y += 19;
    }
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    state: &AppState,
) {
    let bar = Rect::new(1, STATUS_TOP, WIN_W as i32 - 1, STATUS_BOT);
    surf.fill_rect(bar, c.sidebar);
    surf.fill_rect(Rect::new(1, STATUS_TOP, WIN_W as i32 - 1, STATUS_TOP + 1), c.line);

    let right_txt = format!(
        "FSRS-5  ·  R={}%  ·  {} cards",
        state.desired_retention_pct,
        state.total_cards_all_decks()
    );
    let rw = fonts::text_width(fonts::Weight::Bold, 12, &right_txt);
    let left_clip = Rect::new(12, STATUS_TOP + 2, ((WIN_W as i32) - 24 - rw).max(200), STATUS_BOT);
    let msg = truncate_to_width(&state.status_msg, left_clip.width(), |s| {
        fonts::text_width(fonts::Weight::Regular, 12, s)
    });
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Regular,
        12,
        12,
        STATUS_TOP + 5,
        &msg,
        c.muted,
        left_clip,
    );
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        (WIN_W as i32) - 14 - rw,
        STATUS_TOP + 5,
        &right_txt,
        c.accent,
        bar,
    );
}

// --- Helper Drawing Primitives (pure integer) ---

fn draw_pill_btn(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    label: &str,
    primary: bool,
    hovered: bool,
    pressed: bool,
    ink: Color,
) {
    let fill = if primary {
        if pressed || hovered { c.accent } else { c.selection }
    } else if pressed {
        c.inset
    } else if hovered {
        c.card_elev
    } else {
        c.card
    };
    let border = if primary || hovered { c.accent } else { c.line };
    surf.fill_rounded_rect(rect, 6, fill);
    surf.draw_rounded_outline(rect, 6, border);
    let weight = if primary { fonts::Weight::Bold } else { fonts::Weight::Regular };
    let w = fonts::text_width(weight, 14, label);
    fonts::draw_text(
        surf,
        font,
        weight,
        14,
        rect.left + ((rect.width() - w) / 2).max(2),
        rect.top + (rect.height() - FONT_H) / 2,
        label,
        ink,
        rect,
    );
}

fn draw_mini_chip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    label: &str,
    accent: Color,
) {
    surf.fill_rounded_rect(rect, 6, c.tint_bg(accent, false));
    surf.draw_rounded_outline(rect, 6, accent);
    let w = fonts::text_width(fonts::Weight::Bold, 12, label);
    fonts::draw_text(
        surf,
        font,
        fonts::Weight::Bold,
        12,
        rect.left + ((rect.width() - w) / 2).max(2),
        rect.top + (rect.height() - FONT_H) / 2,
        label,
        accent,
        rect,
    );
}

fn draw_kv_row(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    left: i32,
    right: i32,
    y: i32,
    key: &str,
    val: &str,
    val_col: Color,
) {
    let clip = Rect::new(left, y - 2, right, y + 18);
    fonts::draw_text(surf, font, fonts::Weight::Regular, 12, left, y, key, c.muted, clip);
    let vw = fonts::text_width(fonts::Weight::Bold, 12, val);
    fonts::draw_text(surf, font, fonts::Weight::Bold, 12, right - vw, y, val, val_col, clip);
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    c: &Colors,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
) {
    surf.fill_rounded_rect(rect, 6, if focused { c.tint_bg(c.accent, false) } else { c.inset });
    surf.draw_rounded_outline(rect, 6, if focused { c.accent } else { c.line });
    if focused {
        let inner_ring = Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1);
        surf.draw_rounded_outline(inner_ring, 5, c.accent);
    }
    let inner = Rect::new(rect.left + 8, rect.top + 2, rect.right - 8, rect.bottom - 2);
    let ty = rect.top + (rect.height() - FONT_H) / 2;
    if text.is_empty() && !focused {
        let ph = truncate_to_width(placeholder, inner.width(), |s| {
            fonts::text_width(fonts::Weight::Regular, 14, s)
        });
        fonts::draw_text(surf, font, fonts::Weight::Regular, 14, inner.left, ty, &ph, c.muted, inner);
    } else {
        // Tail-truncate if input exceeds width so user always sees the caret end
        let mut display = text;
        let max_w = inner.width() - 8;
        while !display.is_empty() && fonts::text_width(fonts::Weight::Regular, 14, display) > max_w {
            let mut it = display.chars();
            let _ = it.next();
            display = it.as_str();
        }
        let end_x = fonts::draw_text(surf, font, fonts::Weight::Regular, 14, inner.left, ty, display, c.text, inner);
        if focused {
            let caret_x = end_x.min(inner.right - 2);
            surf.fill_rect(Rect::from_xywh(caret_x + 1, rect.top + 5, 2, rect.height() - 10), c.accent);
        }
    }
}

/// Pure integer Bresenham line renderer (2px thick) clipped to `clip`.
fn draw_thick_line(
    surf: &mut SurfaceMut<'_>,
    mut x0: i32,
    mut y0: i32,
    x1: i32,
    y1: i32,
    col: Color,
    clip: Rect,
) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        if clip.contains_point(x0, y0) {
            surf.put_rgb(x0, y0, col);
        }
        if clip.contains_point(x0, y0 + 1) {
            surf.put_rgb(x0, y0 + 1, col);
        }
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}
