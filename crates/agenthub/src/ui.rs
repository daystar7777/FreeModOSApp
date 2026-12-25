//! High-contrast Cherry Studio / Jan-inspired dark-glass `uitk` renderer for AgentHub (`900x600`).
//!
//! CRITICAL SECURITY INVARIANT:
//! The BYOK API Key box ALWAYS renders only the fixed mask `"********"` (when non-empty)
//! and NEVER draws any plaintext characters from `ProviderProfile::api_key`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use gui_core::{Color, Font8x16, Rect, SurfaceMut, FONT_H};
use uitk::fonts::{self, Weight};
use uitk::widgets;

use crate::engine::{
    quick_prompt_text, truncate_ellipsis, AppTab, FocusField, Hit, HubState, Layout, BODY_BOT,
    BODY_TOP, WIN_W,
};
use crate::model::{
    AgentFilter, MsgRole, ProviderKind, SendMode, SystemPreset, KEY_MASK_DISPLAY,
};
use crate::protocol::build_redacted_wire_preview;

// Cherry Studio / Jan-inspired dark-glass palette
const BG_ROOT: Color = Color::rgb(13, 18, 30);
const BG_TOOLBAR: Color = Color::rgb(18, 26, 42);
const BG_SIDEBAR: Color = Color::rgb(16, 23, 37);
const BG_INSET: Color = Color::rgb(9, 14, 24);
const BG_CARD: Color = Color::rgb(23, 33, 52);
const BG_CARD_HOVER: Color = Color::rgb(31, 45, 70);
const BG_CARD_ACTIVE: Color = Color::rgb(26, 52, 90);
const BG_USER_MSG: Color = Color::rgb(27, 47, 82);
const BG_AI_MSG: Color = Color::rgb(20, 30, 48);

const BORDER_SUBTLE: Color = Color::rgb(42, 56, 82);
const BORDER_STRONG: Color = Color::rgb(70, 95, 136);
const ACCENT: Color = Color::rgb(56, 189, 248);
const ACCENT_BLUE: Color = Color::rgb(37, 99, 235);
const ACCENT_BLUE_HOVER: Color = Color::rgb(52, 118, 250);
const EMERALD: Color = Color::rgb(52, 211, 153);
const EMERALD_BG: Color = Color::rgb(15, 64, 52);
const VIOLET: Color = Color::rgb(167, 139, 250);
const AMBER: Color = Color::rgb(251, 191, 36);
const ROSE: Color = Color::rgb(251, 113, 133);

const TEXT_PRIMARY: Color = Color::rgb(241, 246, 252);
const TEXT_SECONDARY: Color = Color::rgb(188, 204, 226);
const TEXT_MUTED: Color = Color::rgb(134, 154, 184);
const TEXT_CODE: Color = Color::rgb(158, 230, 255);
const TEXT_WHITE: Color = Color::rgb(255, 255, 255);

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
}

pub fn paint(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active_win: bool,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    widgets::draw_window_frame(surf, font, "AgentHub — AI Workspace & Launcher", active_win, true);

    let body = Rect::new(1, BODY_TOP, WIN_W as i32 - 1, BODY_BOT);
    surf.fill_rect(body, BG_ROOT);

    draw_toolbar(surf, font, state, lay, ptr);

    match state.tab {
        AppTab::Chat => draw_chat_tab(surf, font, state, lay, ptr),
        AppTab::Rag => draw_rag_tab(surf, font, state, lay, ptr),
        AppTab::Agents => draw_agents_tab(surf, font, state, lay, ptr),
        AppTab::Providers => draw_providers_tab(surf, font, state, lay, ptr),
    }

    draw_status_bar(surf, font, state, lay);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(Rect::from_xywh(1, 28, WIN_W as i32 - 2, 38), BG_TOOLBAR);
    surf.fill_rect(Rect::from_xywh(1, 65, WIN_W as i32 - 2, 1), BORDER_SUBTLE);

    for (i, tab) in AppTab::ALL.iter().enumerate() {
        let active = state.tab == *tab;
        let hovered = ptr.hover == Some(Hit::Tab(*tab));
        let (bg, border, fg) = if active {
            (ACCENT_BLUE, ACCENT, TEXT_WHITE)
        } else if hovered {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY)
        };
        draw_pill(
            surf,
            font,
            lay.tabs[i],
            tab.label(),
            bg,
            border,
            fg,
            if active { Weight::Bold } else { Weight::Regular },
            12,
        );
    }

    let btns = [
        (lay.btn_save, Hit::SaveWorkspace, "Save", EMERALD_BG, EMERALD),
        (lay.btn_exp_md, Hit::ExportMd, "MD", BG_CARD, BORDER_STRONG),
        (lay.btn_exp_pdf, Hit::ExportPdf, "PDF", BG_CARD, BORDER_STRONG),
        (lay.btn_exp_json, Hit::ExportJson, "JSON", BG_CARD, BORDER_STRONG),
    ];
    for (r, hit, label, base_bg, base_border) in btns {
        let bg = if ptr.hover == Some(hit) {
            BG_CARD_HOVER
        } else {
            base_bg
        };
        draw_pill(surf, font, r, label, bg, base_border, TEXT_PRIMARY, Weight::Bold, 11);
    }
}

fn draw_chat_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.chat_sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::from_xywh(lay.chat_sidebar.right, BODY_TOP, 1, BODY_BOT - BODY_TOP),
        BORDER_SUBTLE,
    );

    draw_section_label(surf, font, 14, 72, "PROVIDERS (6)", ACCENT);
    for (i, kind) in ProviderKind::ALL.iter().enumerate() {
        let active = state.active_provider == *kind;
        let hovered = ptr.hover == Some(Hit::ChatProvider(i));
        let (bg, border, fg) = if active {
            (BG_CARD_ACTIVE, ACCENT, TEXT_WHITE)
        } else if hovered {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY)
        };
        draw_pill(
            surf,
            font,
            lay.chat_providers[i],
            kind.short_name(),
            bg,
            border,
            fg,
            if active { Weight::Bold } else { Weight::Regular },
            11,
        );
    }

    draw_section_label(surf, font, 14, 188, "MODEL", TEXT_MUTED);
    draw_btn_simple(surf, font, lay.btn_model_prev, "<", ptr.hover == Some(Hit::ModelPrev));
    surf.fill_rounded_rect(lay.model_box, 5, BG_INSET);
    surf.draw_rounded_outline(lay.model_box, 5, BORDER_SUBTLE);
    let mclip = Rect::new(lay.model_box.left + 6, lay.model_box.top, lay.model_box.right - 6, lay.model_box.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.model_box.left + 6,
        lay.model_box.top + 5,
        &truncate_ellipsis(&state.active_profile().model, 20),
        TEXT_CODE,
        mclip,
    );
    draw_btn_simple(surf, font, lay.btn_model_next, ">", ptr.hover == Some(Hit::ModelNext));

    // Temperature & Max Tokens steppers
    draw_kv_pill(
        surf,
        font,
        lay.lbl_temp,
        &format!("Temp: {}.{}", state.temp_tenths / 10, state.temp_tenths % 10),
    );
    draw_btn_simple(surf, font, lay.btn_temp_dec, "-", ptr.hover == Some(Hit::TempDec));
    draw_btn_simple(surf, font, lay.btn_temp_inc, "+", ptr.hover == Some(Hit::TempInc));

    draw_kv_pill(
        surf,
        font,
        lay.lbl_maxtok,
        &format!("MaxTok: {}", state.max_tokens),
    );
    draw_btn_simple(surf, font, lay.btn_maxtok_dec, "-", ptr.hover == Some(Hit::MaxTokDec));
    draw_btn_simple(surf, font, lay.btn_maxtok_inc, "+", ptr.hover == Some(Hit::MaxTokInc));

    draw_section_label(surf, font, 14, 308, "SYSTEM PRESET", VIOLET);
    for (i, preset) in SystemPreset::ALL.iter().enumerate() {
        let active = state.preset == *preset;
        let hovered = ptr.hover == Some(Hit::Preset(i));
        let (bg, border, fg) = if active {
            (BG_CARD_ACTIVE, VIOLET, TEXT_WHITE)
        } else if hovered {
            (BG_CARD_HOVER, BORDER_STRONG, TEXT_PRIMARY)
        } else {
            (BG_CARD, BORDER_SUBTLE, TEXT_SECONDARY)
        };
        draw_pill(
            surf,
            font,
            lay.chat_presets[i],
            preset.name(),
            bg,
            border,
            fg,
            if active { Weight::Bold } else { Weight::Regular },
            11,
        );
    }

    draw_checkbox(
        surf,
        font,
        lay.chk_attach_rag,
        "Attach Top-3 RAG Context",
        state.attach_rag,
        ptr.hover == Some(Hit::ToggleAttachRag),
    );

    let live_mode = state.send_mode == SendMode::LiveApi;
    draw_pill(
        surf,
        font,
        lay.btn_mode_toggle,
        &format!("Mode: {}", state.send_mode.label()),
        if live_mode { EMERALD_BG } else { BG_CARD },
        if live_mode { EMERALD } else { BORDER_STRONG },
        if live_mode { EMERALD } else { TEXT_PRIMARY },
        Weight::Bold,
        11,
    );

    draw_btn_simple(surf, font, lay.btn_new_chat, "New Chat", ptr.hover == Some(Hit::NewChat));
    draw_btn_simple(surf, font, lay.btn_clear_chat, "Clear", ptr.hover == Some(Hit::ClearChat));

    // Token estimator card
    surf.fill_rounded_rect(lay.token_card, 6, BG_INSET);
    surf.draw_rounded_outline(lay.token_card, 6, BORDER_SUBTLE);
    let tclip = Rect::new(lay.token_card.left + 8, lay.token_card.top + 4, lay.token_card.right - 8, lay.token_card.bottom - 4);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.token_card.left + 8,
        lay.token_card.top + 6,
        &format!("Est. Context: ~{} tok", state.estimated_tokens),
        ACCENT,
        tclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        lay.token_card.left + 8,
        lay.token_card.top + 26,
        &format!(
            "RAG: {} ({} hits)",
            if state.attach_rag { "Top-3 ON" } else { "OFF" },
            state.rag_hits.len()
        ),
        EMERALD,
        tclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        10,
        lay.token_card.left + 8,
        lay.token_card.top + 46,
        &truncate_px(Weight::Regular, 10, &state.last_live_summary, tclip.width()),
        TEXT_MUTED,
        tclip,
    );

    // Right Chat Header
    surf.fill_rounded_rect(lay.chat_header, 6, BG_CARD);
    surf.draw_rounded_outline(lay.chat_header, 6, BORDER_SUBTLE);
    let hclip = Rect::new(lay.chat_header.left + 8, lay.chat_header.top, lay.chat_header.right - 8, lay.chat_header.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        12,
        lay.chat_header.left + 10,
        lay.chat_header.top + 6,
        &format!(
            "{}  |  {}  |  {}  |  {} turns",
            state.active_provider.name(),
            truncate_ellipsis(&state.active_profile().model, 24),
            state.preset.name(),
            state.messages.len()
        ),
        TEXT_PRIMARY,
        hclip,
    );
    draw_btn_simple(surf, font, lay.btn_chat_up, "Up", ptr.hover == Some(Hit::ChatScrollUp));
    draw_btn_simple(surf, font, lay.btn_chat_down, "Down", ptr.hover == Some(Hit::ChatScrollDown));

    // Chat transcript viewport
    surf.fill_rounded_rect(lay.chat_viewport, 8, BG_INSET);
    surf.draw_rounded_outline(lay.chat_viewport, 8, BORDER_SUBTLE);
    draw_chat_messages(surf, font, state, lay.chat_viewport);

    // Quick prompt chips
    for i in 0..3 {
        let hovered = ptr.hover == Some(Hit::QuickPrompt(i));
        draw_pill(
            surf,
            font,
            lay.quick_chips[i],
            &truncate_ellipsis(quick_prompt_text(i), 27),
            if hovered { BG_CARD_HOVER } else { BG_CARD },
            if hovered { ACCENT } else { BORDER_SUBTLE },
            TEXT_SECONDARY,
            Weight::Regular,
            11,
        );
    }

    // Composer row
    draw_input_box(
        surf,
        font,
        lay.in_chat_prompt,
        &state.chat_input,
        "Type a bilingual ko/en prompt (Enter = Send)...",
        state.focus == FocusField::ChatInput,
    );
    draw_pill(
        surf,
        font,
        lay.btn_send_offline,
        "Offline RAG",
        if ptr.hover == Some(Hit::SendOffline) {
            BG_CARD_HOVER
        } else {
            EMERALD_BG
        },
        EMERALD,
        EMERALD,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.btn_send_live,
        "Send Live",
        if ptr.hover == Some(Hit::SendLive) {
            ACCENT_BLUE_HOVER
        } else {
            ACCENT_BLUE
        },
        ACCENT,
        TEXT_WHITE,
        Weight::Bold,
        12,
    );
}

fn draw_chat_messages(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    vp: Rect,
) {
    let clip = Rect::new(vp.left + 8, vp.top + 6, vp.right - 8, vp.bottom - 6);
    if state.messages.is_empty() {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            12,
            vp.left + 18,
            vp.top + 24,
            "No messages yet. Click a quick prompt or type below to start.",
            TEXT_MUTED,
            clip,
        );
        return;
    }

    let start = state.chat_scroll.min(state.messages.len().saturating_sub(1));
    // Show up to 3 messages starting from `start` (or tail window)
    let window_start = if state.messages.len() <= 3 {
        0
    } else if start + 3 > state.messages.len() {
        state.messages.len().saturating_sub(3)
    } else {
        start
    };

    let mut y = vp.top + 10;
    for msg in state.messages.iter().skip(window_start) {
        if y + 48 > vp.bottom - 6 {
            break;
        }
        let msg_text_w = (vp.width() - 40).max(120);
        let lines = wrap_display_lines(&msg.content, Weight::Regular, 12, msg_text_w, 4);
        let has_cites = !msg.citations.is_empty();
        let card_h = 26 + (lines.len() as i32) * 16 + if has_cites { 18 } else { 4 };
        let avail_h = (vp.bottom - 8 - y).max(40);
        let h = card_h.min(avail_h);
        let card = Rect::from_xywh(vp.left + 10, y, vp.width() - 20, h);
        let (bg, border, role_fg) = match msg.role {
            MsgRole::User => (BG_USER_MSG, ACCENT, ACCENT),
            MsgRole::Assistant => (BG_AI_MSG, BORDER_STRONG, EMERALD),
        };
        surf.fill_rounded_rect(card, 7, bg);
        surf.draw_rounded_outline(card, 7, border);

        let cclip = Rect::new(card.left + 10, card.top + 4, card.right - 10, card.bottom - 4);
        let hdr = format!(
            "[{}] {} · {} ({})",
            msg.role.badge(),
            msg.provider_tag,
            msg.model_tag,
            if msg.is_live { "Live" } else { "Offline RAG" }
        );
        fonts::draw_text(surf, font, Weight::Bold, 11, card.left + 10, card.top + 5, &hdr, role_fg, cclip);

        let mut ly = card.top + 23;
        for ln in &lines {
            if ly + 14 > card.bottom - 4 {
                break;
            }
            fonts::draw_text(surf, font, Weight::Regular, 12, card.left + 10, ly, ln, TEXT_PRIMARY, cclip);
            ly += 16;
        }
        if has_cites && ly + 14 <= card.bottom - 2 {
            let cites = format!("Sources: {}", msg.citations.join("  "));
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                card.left + 10,
                ly,
                &truncate_ellipsis(&cites, 82),
                AMBER,
                cclip,
            );
        }
        y += h + 8;
    }
}

fn draw_rag_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.rag_sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::from_xywh(lay.rag_sidebar.right, BODY_TOP, 1, BODY_BOT - BODY_TOP),
        BORDER_SUBTLE,
    );

    draw_pill(
        surf,
        font,
        lay.btn_rag_index,
        "Index /home",
        if ptr.hover == Some(Hit::RagIndexHome) { ACCENT_BLUE_HOVER } else { ACCENT_BLUE },
        ACCENT,
        TEXT_WHITE,
        Weight::Bold,
        12,
    );
    draw_btn_simple(surf, font, lay.btn_rag_reset, "Reset Docs", ptr.hover == Some(Hit::RagResetDocs));
    draw_checkbox(
        surf,
        font,
        lay.chk_rag_tab_attach,
        "Attach Top-3 RAG Context",
        state.attach_rag,
        ptr.hover == Some(Hit::ToggleAttachRag),
    );

    draw_section_label(
        surf,
        font,
        14,
        142,
        &format!("INDEXED DOCS ({})", state.rag_docs.len()),
        ACCENT,
    );

    let start = state.rag_doc_page * 6;
    for i in 0..6 {
        let idx = start + i;
        let r = lay.rag_doc_rows[i];
        if let Some(doc) = state.rag_docs.get(idx) {
            let selected = state.rag_selected_doc == idx;
            let hovered = ptr.hover == Some(Hit::RagDocRow(i));
            surf.fill_rounded_rect(
                r,
                6,
                if selected {
                    BG_CARD_ACTIVE
                } else if hovered {
                    BG_CARD_HOVER
                } else {
                    BG_CARD
                },
            );
            surf.draw_rounded_outline(r, 6, if selected { ACCENT } else { BORDER_SUBTLE });
            let clip = Rect::new(r.left + 8, r.top + 3, r.right - 8, r.bottom - 3);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                11,
                r.left + 8,
                r.top + 5,
                &truncate_ellipsis(&doc.title, 32),
                TEXT_PRIMARY,
                clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                r.left + 8,
                r.top + 25,
                &format!(
                    "{} ({} chunks)",
                    truncate_ellipsis(&doc.path, 24),
                    doc.chunk_count
                ),
                TEXT_MUTED,
                clip,
            );
        }
    }

    draw_btn_simple(surf, font, lay.btn_rag_doc_prev, "Prev Docs", ptr.hover == Some(Hit::RagDocPrev));
    draw_btn_simple(surf, font, lay.btn_rag_doc_next, "Next Docs", ptr.hover == Some(Hit::RagDocNext));

    surf.fill_rounded_rect(lay.rag_stats_card, 6, BG_INSET);
    surf.draw_rounded_outline(lay.rag_stats_card, 6, BORDER_SUBTLE);
    let sclip = Rect::new(lay.rag_stats_card.left + 8, lay.rag_stats_card.top, lay.rag_stats_card.right - 8, lay.rag_stats_card.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.rag_stats_card.left + 10,
        lay.rag_stats_card.top + 11,
        &format!(
            "BM25 Index: {} docs | {} chunks",
            state.rag_docs.len(),
            state.rag_chunks.len()
        ),
        EMERALD,
        sclip,
    );

    // Right Search Bar & Hits
    draw_input_box(
        surf,
        font,
        lay.in_rag_query,
        &state.rag_query,
        "Search local knowledge (ko + en BM25)...",
        state.focus == FocusField::RagQuery,
    );
    draw_pill(
        surf,
        font,
        lay.btn_rag_search,
        "Search",
        if ptr.hover == Some(Hit::RagSearch) { ACCENT_BLUE_HOVER } else { ACCENT_BLUE },
        ACCENT,
        TEXT_WHITE,
        Weight::Bold,
        12,
    );
    draw_btn_simple(surf, font, lay.btn_rag_clear, "Clear", ptr.hover == Some(Hit::RagClearQuery));

    for i in 0..3 {
        let r = lay.rag_hit_cards[i];
        if let Some(hit) = state.rag_hits.get(i) {
            let sel = state.rag_selected_hit == i;
            let hov = ptr.hover == Some(Hit::RagHitRow(i));
            surf.fill_rounded_rect(
                r,
                7,
                if sel {
                    BG_CARD_ACTIVE
                } else if hov {
                    BG_CARD_HOVER
                } else {
                    BG_CARD
                },
            );
            surf.draw_rounded_outline(r, 7, if sel { EMERALD } else { BORDER_SUBTLE });
            let clip = Rect::new(r.left + 10, r.top + 4, r.right - 10, r.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                r.left + 10,
                r.top + 6,
                &format!(
                    "#{}  [source:{}] #{} (BM25 {})",
                    i + 1,
                    hit.doc_path,
                    hit.chunk_id,
                    hit.score
                ),
                AMBER,
                clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                11,
                r.left + 10,
                r.top + 26,
                &truncate_ellipsis(&hit.doc_title, 66),
                TEXT_PRIMARY,
                clip,
            );
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                r.left + 10,
                r.top + 46,
                &truncate_ellipsis(&hit.snippet, 78),
                TEXT_SECONDARY,
                clip,
            );
        } else {
            surf.fill_rounded_rect(r, 7, BG_INSET);
            surf.draw_rounded_outline(r, 7, BORDER_SUBTLE);
            let clip = Rect::new(r.left + 10, r.top + 4, r.right - 10, r.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                r.left + 12,
                r.top + 26,
                &format!("Top-{} slot empty — enter query and click Search", i + 1),
                TEXT_MUTED,
                clip,
            );
        }
    }

    // Inspector panel
    surf.fill_rounded_rect(lay.rag_inspector, 7, BG_INSET);
    surf.draw_rounded_outline(lay.rag_inspector, 7, BORDER_STRONG);
    let iclip = Rect::new(
        lay.rag_inspector.left + 10,
        lay.rag_inspector.top + 6,
        lay.rag_inspector.right - 10,
        lay.rag_inspector.bottom - 6,
    );
    if let Some(doc) = state.rag_docs.get(state.rag_selected_doc) {
        let raw_hdr = format!("Inspecting: [source:{}] — {}", doc.path, doc.title);
        let fit_hdr = truncate_px(Weight::Bold, 12, &raw_hdr, iclip.width());
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            lay.rag_inspector.left + 10,
            lay.rag_inspector.top + 8,
            &fit_hdr,
            ACCENT,
            iclip,
        );
        let lines = wrap_display_lines(&doc.content, Weight::Regular, 11, iclip.width(), 7);
        let mut y = lay.rag_inspector.top + 30;
        for ln in lines {
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                11,
                lay.rag_inspector.left + 10,
                y,
                &ln,
                TEXT_SECONDARY,
                iclip,
            );
            y += 18;
        }
    }

    draw_pill(
        surf,
        font,
        lay.btn_rag_use_in_chat,
        "Send Query + RAG to Chat",
        if ptr.hover == Some(Hit::RagUseInChat) { BG_CARD_HOVER } else { EMERALD_BG },
        EMERALD,
        EMERALD,
        Weight::Bold,
        12,
    );
    surf.fill_rounded_rect(lay.rag_cite_badge, 6, BG_CARD);
    surf.draw_rounded_outline(lay.rag_cite_badge, 6, BORDER_SUBTLE);
    let bclip = Rect::new(lay.rag_cite_badge.left + 8, lay.rag_cite_badge.top, lay.rag_cite_badge.right - 8, lay.rag_cite_badge.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        lay.rag_cite_badge.left + 10,
        lay.rag_cite_badge.top + 7,
        "Citations format: [source:/home/docs/...] injected on send",
        TEXT_CODE,
        bclip,
    );
}

fn draw_agents_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    // Vertical split between Agents (left) and MCP Registry (right)
    surf.fill_rect(Rect::from_xywh(492, BODY_TOP, 1, BODY_BOT - BODY_TOP), BORDER_SUBTLE);

    for (i, f) in AgentFilter::ALL.iter().enumerate() {
        let active = state.agent_filter == *f;
        let hovered = ptr.hover == Some(Hit::AgentFilter(i));
        draw_pill(
            surf,
            font,
            lay.agent_filters[i],
            f.label(),
            if active {
                ACCENT_BLUE
            } else if hovered {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
            if active { ACCENT } else { BORDER_SUBTLE },
            if active { TEXT_WHITE } else { TEXT_SECONDARY },
            if active { Weight::Bold } else { Weight::Regular },
            11,
        );
    }
    draw_btn_simple(
        surf,
        font,
        lay.btn_agents_rescan,
        "Rescan",
        ptr.hover == Some(Hit::AgentsRescan),
    );

    let indices = state.filtered_agent_indices();
    let start = state.agent_page * 6;
    for i in 0..6 {
        let r = lay.agent_rows[i];
        if let Some(&ag_idx) = indices.get(start + i) {
            let ag = &state.agents[ag_idx];
            let sel = state.selected_agent_idx == ag_idx;
            let hov = ptr.hover == Some(Hit::AgentRow(i));
            surf.fill_rounded_rect(
                r,
                7,
                if sel {
                    BG_CARD_ACTIVE
                } else if hov {
                    BG_CARD_HOVER
                } else {
                    BG_CARD
                },
            );
            surf.draw_rounded_outline(r, 7, if sel { ACCENT } else { BORDER_SUBTLE });
            let clip = Rect::new(r.left + 10, r.top + 4, r.right - 10, r.bottom - 4);
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                12,
                r.left + 10,
                r.top + 6,
                &format!("{}  [{}]", ag.name, ag.kind.badge()),
                TEXT_PRIMARY,
                clip,
            );
            let badge_txt = if ag.installed { "INSTALLED" } else { "AVAILABLE" };
            let badge_fg = if ag.installed { EMERALD } else { AMBER };
            fonts::draw_text(
                surf,
                font,
                Weight::Bold,
                10,
                r.right - 88,
                r.top + 8,
                badge_txt,
                badge_fg,
                clip,
            );
            let sub = if ag.installed {
                format!("Path: {}", ag.resolved_path)
            } else {
                format!("{}  |  {}", ag.install_cmd(), ag.summary)
            };
            fonts::draw_text(
                surf,
                font,
                Weight::Regular,
                10,
                r.left + 10,
                r.top + 29,
                &truncate_ellipsis(&sub, 62),
                TEXT_MUTED,
                clip,
            );
        } else {
            surf.fill_rounded_rect(r, 7, BG_INSET);
            surf.draw_rounded_outline(r, 7, BORDER_SUBTLE);
        }
    }

    draw_btn_simple(surf, font, lay.btn_agent_prev, "Prev Page", ptr.hover == Some(Hit::AgentPagePrev));
    let total_pages = (indices.len() + 5) / 6;
    draw_kv_pill(
        surf,
        font,
        lay.agent_page_lbl,
        &format!("Page {}/{}", state.agent_page + 1, total_pages.max(1)),
    );
    draw_btn_simple(surf, font, lay.btn_agent_next, "Next Page", ptr.hover == Some(Hit::AgentPageNext));

    let launch_max_w = (lay.btn_agent_launch.width() - 12).max(40);
    let launch_lbl = state
        .selected_agent()
        .map(|a| {
            if a.installed {
                format!("Launch {}", a.name)
            } else {
                let full = format!("Open Terminal ({})", a.pkg_name);
                if fonts::text_width(Weight::Bold, 12, &full) <= launch_max_w {
                    full
                } else {
                    format!("Terminal: {}", a.pkg_name)
                }
            }
        })
        .unwrap_or_else(|| String::from("One-Click Launch"));
    let launch_fit = truncate_px(Weight::Bold, 12, &launch_lbl, launch_max_w);
    draw_pill(
        surf,
        font,
        lay.btn_agent_launch,
        &launch_fit,
        if ptr.hover == Some(Hit::AgentLaunch) { ACCENT_BLUE_HOVER } else { ACCENT_BLUE },
        ACCENT,
        TEXT_WHITE,
        Weight::Bold,
        12,
    );
    draw_pill(
        surf,
        font,
        lay.btn_agent_copy_cmd,
        "Copy pkg install Cmd",
        if ptr.hover == Some(Hit::AgentCopyCmd) { BG_CARD_HOVER } else { BG_CARD },
        BORDER_STRONG,
        TEXT_PRIMARY,
        Weight::Bold,
        12,
    );

    // Right Column: MCP Tool Registry
    draw_section_label(surf, font, lay.mcp_hdr.left, lay.mcp_hdr.top + 5, "MCP TOOL REGISTRY", VIOLET);
    draw_btn_simple(surf, font, lay.btn_mcp_probe, "Probe MCP", ptr.hover == Some(Hit::McpProbe));

    for (i, srv) in state.mcp_servers.iter().enumerate().take(5) {
        let r = lay.mcp_rows[i];
        let sel = state.selected_mcp_idx == i;
        let hov = ptr.hover == Some(Hit::McpRow(i));
        surf.fill_rounded_rect(
            r,
            6,
            if sel {
                BG_CARD_ACTIVE
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
        );
        surf.draw_rounded_outline(r, 6, if sel { VIOLET } else { BORDER_SUBTLE });
        let clip = Rect::new(r.left + 10, r.top + 3, r.right - 10, r.bottom - 3);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            r.left + 10,
            r.top + 5,
            &format!("{}  ({})", srv.name, srv.transport),
            TEXT_PRIMARY,
            clip,
        );
        let st_lbl = if srv.enabled {
            if srv.detected { "ACTIVE" } else { "ENABLED" }
        } else {
            "DISABLED"
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            10,
            r.right - 74,
            r.top + 6,
            st_lbl,
            if srv.enabled { EMERALD } else { TEXT_MUTED },
            clip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            r.left + 10,
            r.top + 23,
            &truncate_ellipsis(&srv.tools.join(", "), 48),
            TEXT_CODE,
            clip,
        );
    }

    // MCP Inspector
    surf.fill_rounded_rect(lay.mcp_inspector, 7, BG_INSET);
    surf.draw_rounded_outline(lay.mcp_inspector, 7, BORDER_STRONG);
    let mclip = Rect::new(
        lay.mcp_inspector.left + 10,
        lay.mcp_inspector.top + 6,
        lay.mcp_inspector.right - 10,
        lay.mcp_inspector.bottom - 6,
    );
    if let Some(srv) = state.mcp_servers.get(state.selected_mcp_idx) {
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 8,
            &format!("MCP Server: {}", srv.name),
            VIOLET,
            mclip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 30,
            &format!("Transport: {} | Detected: {}", srv.transport, srv.detected),
            TEXT_SECONDARY,
            mclip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 50,
            &format!("Endpoint: {}", truncate_ellipsis(srv.endpoint, 40)),
            TEXT_CODE,
            mclip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 72,
            &truncate_ellipsis(srv.description, 46),
            TEXT_MUTED,
            mclip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            11,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 98,
            "Registered Tools:",
            ACCENT,
            mclip,
        );
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            lay.mcp_inspector.left + 10,
            lay.mcp_inspector.top + 118,
            &truncate_ellipsis(&srv.tools.join("  |  "), 46),
            EMERALD,
            mclip,
        );

        draw_pill(
            surf,
            font,
            lay.btn_mcp_toggle,
            if srv.enabled { "Disable MCP Server" } else { "Enable MCP Server" },
            if ptr.hover == Some(Hit::McpToggle) { BG_CARD_HOVER } else { BG_CARD },
            if srv.enabled { AMBER } else { EMERALD },
            TEXT_PRIMARY,
            Weight::Bold,
            11,
        );
        draw_kv_pill(
            surf,
            font,
            lay.mcp_status_badge,
            &format!(
                "MCP: {}/{} active",
                state.mcp_servers.iter().filter(|s| s.enabled).count(),
                state.mcp_servers.len()
            ),
        );
    }
}

fn draw_providers_tab(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
    ptr: PointerUi,
) {
    surf.fill_rect(lay.prov_sidebar, BG_SIDEBAR);
    surf.fill_rect(
        Rect::from_xywh(lay.prov_sidebar.right, BODY_TOP, 1, BODY_BOT - BODY_TOP),
        BORDER_SUBTLE,
    );

    draw_section_label(surf, font, 14, 74, "AI PROVIDERS (6)", ACCENT);
    for (i, kind) in ProviderKind::ALL.iter().enumerate() {
        let r = lay.prov_cards[i];
        let p = &state.profiles[i];
        let sel = state.active_provider == *kind;
        let hov = ptr.hover == Some(Hit::ProvCard(i));
        surf.fill_rounded_rect(
            r,
            6,
            if sel {
                BG_CARD_ACTIVE
            } else if hov {
                BG_CARD_HOVER
            } else {
                BG_CARD
            },
        );
        surf.draw_rounded_outline(r, 6, if sel { ACCENT } else { BORDER_SUBTLE });
        let clip = Rect::new(r.left + 10, r.top + 4, r.right - 10, r.bottom - 4);
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            12,
            r.left + 10,
            r.top + 8,
            kind.name(),
            TEXT_PRIMARY,
            clip,
        );
        let key_badge = if p.has_key() {
            KEY_MASK_DISPLAY
        } else if !kind.requires_key() {
            "Local"
        } else {
            "No Key"
        };
        let key_fg = if p.has_key() || !kind.requires_key() {
            EMERALD
        } else {
            AMBER
        };
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            r.left + 10,
            r.top + 31,
            &format!("{}  [{}]", truncate_ellipsis(&p.model, 17), key_badge),
            key_fg,
            clip,
        );
    }

    // Policy card
    surf.fill_rounded_rect(lay.prov_policy_card, 6, EMERALD_BG);
    surf.draw_rounded_outline(lay.prov_policy_card, 6, EMERALD);
    let pclip = Rect::new(
        lay.prov_policy_card.left + 8,
        lay.prov_policy_card.top + 4,
        lay.prov_policy_card.right - 8,
        lay.prov_policy_card.bottom - 4,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.prov_policy_card.left + 8,
        lay.prov_policy_card.top + 8,
        "Zero-Leak BYOK Enforced",
        EMERALD,
        pclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        10,
        lay.prov_policy_card.left + 8,
        lay.prov_policy_card.top + 28,
        "Role::Password + ST_SECRET",
        TEXT_PRIMARY,
        pclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        10,
        lay.prov_policy_card.left + 8,
        lay.prov_policy_card.top + 46,
        "Never saved to JSON/MD/PDF",
        TEXT_SECONDARY,
        pclip,
    );

    // Right Config Form
    let prof = state.active_profile();
    draw_section_label(
        surf,
        font,
        274,
        74,
        &format!("ENDPOINT URL ({})", prof.kind.name()),
        TEXT_MUTED,
    );
    draw_input_box(
        surf,
        font,
        lay.in_prov_url,
        &prof.endpoint_url,
        "https://api.openai.com/v1/chat/completions",
        state.focus == FocusField::ProviderUrl,
    );

    draw_section_label(surf, font, 274, 132, "MODEL IDENTIFIER", TEXT_MUTED);
    draw_input_box(
        surf,
        font,
        lay.in_prov_model,
        &prof.model,
        "model-id",
        state.focus == FocusField::ProviderModel,
    );
    draw_btn_simple(
        surf,
        font,
        lay.btn_prov_model_cycle,
        "Cycle Model",
        ptr.hover == Some(Hit::ProvModelCycle),
    );

    draw_section_label(
        surf,
        font,
        274,
        188,
        &format!("API KEY — MASKED ({})", prof.kind.auth_header_label()),
        EMERALD,
    );
    // MANDATORY ZERO-LEAK MASKED RENDER: ONLY "********" — NEVER RAW KEY!
    draw_masked_key_box(
        surf,
        font,
        lay.in_prov_api_key,
        prof.has_key(),
        state.focus == FocusField::ProviderApiKey,
    );
    draw_pill(
        surf,
        font,
        lay.btn_clear_key,
        "Clear & Zeroize",
        if ptr.hover == Some(Hit::ClearApiKey) { BG_CARD_HOVER } else { BG_CARD },
        ROSE,
        ROSE,
        Weight::Bold,
        11,
    );

    draw_kv_pill(
        surf,
        font,
        lay.lbl_prov_timeout,
        &format!("Timeout: {}s", prof.timeout_sec),
    );
    draw_btn_simple(surf, font, lay.btn_timeout_dec, "-", ptr.hover == Some(Hit::TimeoutDec));
    draw_btn_simple(surf, font, lay.btn_timeout_inc, "+", ptr.hover == Some(Hit::TimeoutInc));
    draw_checkbox(
        surf,
        font,
        lay.chk_verify_tls,
        "Verify TLS Certificate",
        prof.verify_tls,
        ptr.hover == Some(Hit::ToggleVerifyTls),
    );

    draw_pill(
        surf,
        font,
        lay.btn_test_endpoint,
        "Test Endpoint (Live)",
        if ptr.hover == Some(Hit::TestEndpoint) { ACCENT_BLUE_HOVER } else { ACCENT_BLUE },
        ACCENT,
        TEXT_WHITE,
        Weight::Bold,
        11,
    );
    draw_btn_simple(
        surf,
        font,
        lay.btn_reset_provider,
        "Reset Defaults",
        ptr.hover == Some(Hit::ResetProvider),
    );
    draw_pill(
        surf,
        font,
        lay.btn_save_redacted,
        "Save Redacted Config",
        if ptr.hover == Some(Hit::SaveRedactedConfig) { BG_CARD_HOVER } else { EMERALD_BG },
        EMERALD,
        EMERALD,
        Weight::Bold,
        11,
    );

    // Security Shield Box
    surf.fill_rounded_rect(lay.sec_shield_box, 6, BG_CARD);
    surf.draw_rounded_outline(lay.sec_shield_box, 6, EMERALD);
    let shclip = Rect::new(
        lay.sec_shield_box.left + 10,
        lay.sec_shield_box.top + 4,
        lay.sec_shield_box.right - 10,
        lay.sec_shield_box.bottom - 4,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.sec_shield_box.left + 10,
        lay.sec_shield_box.top + 6,
        if prof.has_key() {
            "ZERO-LEAK SHIELD: Key stored in memory only (UI=******** | Semantic=ST_SECRET empty)"
        } else {
            "ZERO-LEAK SHIELD: Ready (Role::Password + ST_SECRET | Volatile zeroize on clear)"
        },
        EMERALD,
        shclip,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        10,
        lay.sec_shield_box.left + 10,
        lay.sec_shield_box.top + 24,
        "workspace.agent.json, chat.md, chat.pdf, and status text NEVER persist raw API keys.",
        TEXT_MUTED,
        shclip,
    );

    // Redacted HTTP/JSON Wire Preview
    surf.fill_rounded_rect(lay.wire_preview_box, 7, BG_INSET);
    surf.draw_rounded_outline(lay.wire_preview_box, 7, BORDER_STRONG);
    let wclip = Rect::new(
        lay.wire_preview_box.left + 10,
        lay.wire_preview_box.top + 6,
        lay.wire_preview_box.right - 10,
        lay.wire_preview_box.bottom - 6,
    );
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        lay.wire_preview_box.left + 10,
        lay.wire_preview_box.top + 8,
        "REDACTED HTTP/JSON REQUEST ENVELOPE PREVIEW",
        ACCENT,
        wclip,
    );
    let preview = build_redacted_wire_preview(prof, state.preset, state.temp_tenths, state.max_tokens);
    let mut y = lay.wire_preview_box.top + 28;
    for ln in preview.lines().take(9) {
        if y + 14 > lay.wire_preview_box.bottom - 4 {
            break;
        }
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            10,
            lay.wire_preview_box.left + 10,
            y,
            &truncate_ellipsis(ln, 78),
            TEXT_CODE,
            wclip,
        );
        y += 16;
    }
}

fn draw_status_bar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &HubState,
    lay: &Layout,
) {
    surf.fill_rect(Rect::from_xywh(1, BODY_BOT, WIN_W as i32 - 2, 27), BG_TOOLBAR);
    surf.fill_rect(Rect::from_xywh(1, BODY_BOT, WIN_W as i32 - 2, 1), BORDER_SUBTLE);
    let clip = Rect::new(lay.status_bar.left + 4, lay.status_bar.top, lay.status_bar.right - 170, lay.status_bar.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Regular,
        11,
        lay.status_bar.left + 6,
        lay.status_bar.top + 4,
        &truncate_ellipsis(&state.status, 88),
        if state.status_is_err { ROSE } else { TEXT_SECONDARY },
        clip,
    );
    let rclip = Rect::new(lay.status_bar.right - 166, lay.status_bar.top, lay.status_bar.right - 4, lay.status_bar.bottom);
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        10,
        lay.status_bar.right - 160,
        lay.status_bar.top + 5,
        "Zero-Leak BYOK | Alt+F4",
        EMERALD,
        rclip,
    );
}

fn draw_section_label(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    x: i32,
    y: i32,
    text: &str,
    color: Color,
) {
    let clip = Rect::from_xywh(x, y, 520, 18);
    fonts::draw_text(surf, font, Weight::Bold, 10, x, y, text, color, clip);
}

fn draw_pill(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    bg: Color,
    border: Color,
    fg: Color,
    weight: Weight,
    px: u16,
) {
    surf.fill_rounded_rect(r, 6, bg);
    surf.draw_rounded_outline(r, 6, border);
    let tw = fonts::text_width(weight, px, label);
    let tx = r.left + ((r.width() - tw) / 2).max(5);
    let ty = r.top + (r.height() - FONT_H) / 2;
    let clip = Rect::new(r.left + 4, r.top, r.right - 4, r.bottom);
    fonts::draw_text(surf, font, weight, px, tx, ty, label, fg, clip);
}

fn draw_btn_simple(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, r: Rect, label: &str, hover: bool) {
    draw_pill(
        surf,
        font,
        r,
        label,
        if hover { BG_CARD_HOVER } else { BG_CARD },
        if hover { BORDER_STRONG } else { BORDER_SUBTLE },
        TEXT_PRIMARY,
        Weight::Bold,
        11,
    );
}

fn draw_kv_pill(surf: &mut SurfaceMut<'_>, font: &Font8x16<'_>, r: Rect, label: &str) {
    surf.fill_rounded_rect(r, 5, BG_INSET);
    surf.draw_rounded_outline(r, 5, BORDER_SUBTLE);
    let clip = Rect::new(r.left + 8, r.top, r.right - 8, r.bottom);
    let ty = r.top + (r.height() - FONT_H) / 2;
    fonts::draw_text(surf, font, Weight::Regular, 11, r.left + 8, ty, label, TEXT_SECONDARY, clip);
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    label: &str,
    checked: bool,
    hover: bool,
) {
    surf.fill_rounded_rect(r, 5, if hover { BG_CARD_HOVER } else { BG_CARD });
    surf.draw_rounded_outline(r, 5, if checked { EMERALD } else { BORDER_SUBTLE });
    let box_r = Rect::from_xywh(r.left + 8, r.top + (r.height() - 14) / 2, 14, 14);
    surf.fill_rounded_rect(box_r, 3, if checked { EMERALD } else { BG_INSET });
    surf.draw_rounded_outline(box_r, 3, if checked { EMERALD } else { BORDER_STRONG });
    if checked {
        surf.fill_rect(Rect::from_xywh(box_r.left + 4, box_r.top + 4, 6, 6), BG_ROOT);
    }
    let clip = Rect::new(box_r.right + 8, r.top, r.right - 6, r.bottom);
    let ty = r.top + (r.height() - FONT_H) / 2;
    fonts::draw_text(
        surf,
        font,
        Weight::Bold,
        11,
        box_r.right + 8,
        ty,
        label,
        if checked { TEXT_PRIMARY } else { TEXT_SECONDARY },
        clip,
    );
}

fn draw_input_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
) {
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(r, 6, if focused { ACCENT } else { BORDER_SUBTLE });
    let clip = Rect::new(r.left + 8, r.top + 2, r.right - 8, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;
    if value.is_empty() {
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, ty, placeholder, TEXT_MUTED, clip);
    } else {
        let max_ch = ((r.width() - 20) / 7).max(8) as usize;
        let disp = if value.chars().count() > max_ch {
            let skip = value.chars().count() - max_ch;
            value.chars().skip(skip).collect::<String>()
        } else {
            String::from(value)
        };
        fonts::draw_text(surf, font, Weight::Regular, 12, r.left + 8, ty, &disp, TEXT_PRIMARY, clip);
        if focused {
            let tw = fonts::text_width(Weight::Regular, 12, &disp);
            let cx = (r.left + 9 + tw).min(r.right - 6);
            surf.fill_rect(Rect::from_xywh(cx, r.top + 6, 2, r.height() - 12), ACCENT);
        }
    }
}

/// Strictly masked password box — ALWAYS paints ONLY `"********"` when non-empty!
fn draw_masked_key_box(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    r: Rect,
    has_key: bool,
    focused: bool,
) {
    surf.fill_rounded_rect(r, 6, BG_INSET);
    surf.draw_rounded_outline(r, 6, if focused { EMERALD } else { BORDER_STRONG });
    let clip = Rect::new(r.left + 10, r.top + 2, r.right - 10, r.bottom - 2);
    let ty = r.top + (r.height() - FONT_H) / 2;
    if has_key {
        fonts::draw_text(
            surf,
            font,
            Weight::Bold,
            13,
            r.left + 10,
            ty,
            KEY_MASK_DISPLAY,
            EMERALD,
            clip,
        );
    } else {
        fonts::draw_text(
            surf,
            font,
            Weight::Regular,
            11,
            r.left + 10,
            ty,
            "Enter API key (masked as ********, never saved)...",
            TEXT_MUTED,
            clip,
        );
    }
    if focused {
        let cx = if has_key { r.left + 86 } else { r.left + 10 };
        surf.fill_rect(Rect::from_xywh(cx.min(r.right - 8), r.top + 6, 2, r.height() - 12), EMERALD);
    }
}

fn truncate_px(weight: Weight, px: u16, s: &str, max_w: i32) -> String {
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
    let mut end = 0usize;
    for (idx, ch) in s.char_indices() {
        let next = idx + ch.len_utf8();
        if fonts::text_width(weight, px, &s[..next]) + ell_w > max_w {
            break;
        }
        end = next;
    }
    let mut out = String::from(s[..end].trim_end());
    out.push_str(ell);
    out
}

/// Whitespace word-boundary line wrapper measured against actual rendered pixel width.
fn wrap_display_lines(
    text: &str,
    weight: Weight,
    px: u16,
    max_w: i32,
    max_lines: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    if max_lines == 0 || max_w <= 0 {
        out.push(String::new());
        return out;
    }
    let measure = |s: &str| fonts::text_width(weight, px, s);
    for raw_ln in text.lines() {
        if out.len() >= max_lines {
            break;
        }
        if raw_ln.trim().is_empty() {
            out.push(String::new());
            continue;
        }
        // Preserve leading indentation (e.g. bullet lists or code snippets) on first wrapped line.
        let indent_len = raw_ln.len() - raw_ln.trim_start_matches([' ', '\t']).len();
        let mut cur = String::from(&raw_ln[..indent_len]);
        let mut first_word = true;
        for word in raw_ln[indent_len..].split_whitespace() {
            if out.len() >= max_lines {
                break;
            }
            let sep = if first_word || cur.trim().is_empty() { "" } else { " " };
            first_word = false;
            let mut cand = cur.clone();
            cand.push_str(sep);
            cand.push_str(word);
            if measure(&cand) <= max_w {
                cur = cand;
            } else {
                if !cur.trim().is_empty() {
                    out.push(core::mem::take(&mut cur));
                    if out.len() >= max_lines {
                        return out;
                    }
                }
                if measure(word) <= max_w {
                    cur.push_str(word);
                } else {
                    // Single unbroken token exceeds box width: split cleanly at char boundaries.
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut c2 = chunk.clone();
                        c2.push(ch);
                        if !chunk.is_empty() && measure(&c2) > max_w {
                            out.push(chunk);
                            if out.len() >= max_lines {
                                return out;
                            }
                            chunk = String::new();
                        }
                        chunk.push(ch);
                    }
                    cur = chunk;
                }
            }
        }
        if !cur.is_empty() && out.len() < max_lines {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}
