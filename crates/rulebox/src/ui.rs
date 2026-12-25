//! Zero-float FreeModOS `uitk` renderer for RuleBox (`target_os = "none"`).
//!
//! Renders the Hazel-style automation toolbar, Smart Folder Rules sidebar with
//! enable checkboxes & priority ordering, Custom Rule Editor with condition/action/
//! conflict pill selectors, live `/home` safety guard banner, and Before -> After
//! Dry-Run Diff / Execution Log / Rollback Journal table in Dark Slate & Light Paper themes.

use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    coast::Icon,
    fonts::{self, Weight},
    widgets,
};

use crate::engine::{
    FocusField, HitTarget, Layout, RuleBoxState, RuleCrudBtn, ToolbarBtn, MAX_VIS_ROWS,
    MAX_VIS_RULES, WATCH_PRESETS,
};
use crate::model::{
    file_name, ConflictKind, ConflictPolicy, MatchMode, PlanStatus, RightTab, RuleAction,
    SourceMode, ThemeMode,
};

#[derive(Clone, Copy)]
struct Palette {
    bg: Color,
    toolbar_bg: Color,
    panel_bg: Color,
    panel_hdr_bg: Color,
    card_bg: Color,
    card_sel_bg: Color,
    border: Color,
    accent: Color,
    accent_text: Color,
    btn_bg: Color,
    btn_hover: Color,
    btn_primary: Color,
    btn_apply: Color,
    input_bg: Color,
    input_focus: Color,
    text: Color,
    muted: Color,
    row_alt: Color,
    row_sel: Color,
    ok_bg: Color,
    ok_fg: Color,
    warn_bg: Color,
    warn_fg: Color,
    err_bg: Color,
    err_fg: Color,
    info_bg: Color,
    info_fg: Color,
    status_bg: Color,
}

impl Palette {
    fn for_theme(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::DarkSlate => Self {
                bg: Color::rgb(13, 18, 29),
                toolbar_bg: Color::rgb(19, 26, 41),
                panel_bg: Color::rgb(21, 29, 46),
                panel_hdr_bg: Color::rgb(28, 39, 60),
                card_bg: Color::rgb(26, 36, 56),
                card_sel_bg: Color::rgb(31, 56, 98),
                border: Color::rgb(52, 68, 98),
                accent: Color::rgb(56, 189, 248),
                accent_text: Color::rgb(11, 18, 32),
                btn_bg: Color::rgb(33, 45, 68),
                btn_hover: Color::rgb(46, 62, 92),
                btn_primary: Color::rgb(37, 99, 235),
                btn_apply: Color::rgb(16, 150, 102),
                input_bg: Color::rgb(12, 17, 28),
                input_focus: Color::rgb(56, 189, 248),
                text: Color::rgb(236, 243, 252),
                muted: Color::rgb(144, 163, 192),
                row_alt: Color::rgb(25, 34, 52),
                row_sel: Color::rgb(34, 62, 106),
                ok_bg: Color::rgb(18, 62, 48),
                ok_fg: Color::rgb(74, 222, 128),
                warn_bg: Color::rgb(74, 54, 18),
                warn_fg: Color::rgb(251, 191, 36),
                err_bg: Color::rgb(78, 22, 36),
                err_fg: Color::rgb(251, 113, 133),
                info_bg: Color::rgb(24, 52, 92),
                info_fg: Color::rgb(125, 211, 252),
                status_bg: Color::rgb(15, 21, 34),
            },
            ThemeMode::LightPaper => Self {
                bg: Color::rgb(240, 244, 250),
                toolbar_bg: Color::rgb(248, 250, 253),
                panel_bg: Color::rgb(255, 255, 255),
                panel_hdr_bg: Color::rgb(236, 241, 249),
                card_bg: Color::rgb(248, 250, 253),
                card_sel_bg: Color::rgb(219, 234, 254),
                border: Color::rgb(203, 213, 225),
                accent: Color::rgb(37, 99, 235),
                accent_text: Color::rgb(255, 255, 255),
                btn_bg: Color::rgb(255, 255, 255),
                btn_hover: Color::rgb(226, 236, 252),
                btn_primary: Color::rgb(37, 99, 235),
                btn_apply: Color::rgb(16, 148, 98),
                input_bg: Color::rgb(255, 255, 255),
                input_focus: Color::rgb(37, 99, 235),
                text: Color::rgb(15, 23, 42),
                muted: Color::rgb(96, 114, 138),
                row_alt: Color::rgb(248, 250, 253),
                row_sel: Color::rgb(219, 234, 254),
                ok_bg: Color::rgb(220, 252, 231),
                ok_fg: Color::rgb(21, 128, 61),
                warn_bg: Color::rgb(254, 243, 199),
                warn_fg: Color::rgb(180, 83, 9),
                err_bg: Color::rgb(254, 226, 226),
                err_fg: Color::rgb(185, 28, 28),
                info_bg: Color::rgb(224, 242, 254),
                info_fg: Color::rgb(3, 105, 161),
                status_bg: Color::rgb(235, 240, 248),
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct PointerUi {
    pub hover: Option<HitTarget>,
    pub pressed: Option<HitTarget>,
}

fn draw_text_clip(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    weight: Weight,
    size: u16,
    x: i32,
    y: i32,
    text: &str,
    color: Color,
    clip: Rect,
) {
    fonts::draw_text(surf, font, weight, size, x, y, text, color, clip);
}

fn truncate_fit(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let count = text.chars().count();
    if count <= max_chars {
        return String::from(text);
    }
    let keep = max_chars.saturating_sub(2);
    for ch in text.chars().take(keep) {
        out.push(ch);
    }
    out.push_str("..");
    out
}

fn truncate_fit_px(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 0 || fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "..";
    let ell_w = fonts::text_width(weight, px, ell);
    if ell_w >= max_w {
        return String::from(ell);
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut cand = out.clone();
        cand.push(ch);
        if fonts::text_width(weight, px, &cand) + ell_w > max_w {
            break;
        }
        out = cand;
    }
    out.push_str(ell);
    out
}

fn draw_button(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    label: &str,
    bg: Color,
    fg: Color,
    border: Color,
    bold: bool,
) {
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, border);
    let w = if bold { Weight::Bold } else { Weight::Regular };
    let tw = fonts::text_width(w, 12, label);
    let tx = rect.left + ((rect.width() - tw) / 2).max(3);
    let ty = rect.top + ((rect.height() - 14) / 2).max(1);
    draw_text_clip(surf, font, w, 12, tx, ty, label, fg, rect);
}

fn draw_checkbox(
    surf: &mut SurfaceMut<'_>,
    rect: Rect,
    checked: bool,
    pal: &Palette,
) {
    let bg = if checked { pal.btn_apply } else { pal.input_bg };
    let bdr = if checked { pal.ok_fg } else { pal.border };
    surf.fill_rounded_rect(rect, 4, bg);
    surf.draw_rounded_outline(rect, 4, bdr);
    if checked {
        // Crisp 2px geometric checkmark polyline centered inside the checkbox
        let ink = Color::rgb(255, 255, 255);
        let cx = rect.left + rect.width() / 2;
        let cy = rect.top + rect.height() / 2;
        let x0 = cx - 6;
        let y0 = cy - 1;
        for i in 0..=4 {
            surf.fill_rect(Rect::from_xywh(x0 + i, y0 + i, 2, 2), ink);
        }
        let xm = cx - 2;
        let ym = cy + 3;
        for i in 0..=7 {
            surf.fill_rect(Rect::from_xywh(xm + i, ym - i, 2, 2), ink);
        }
    }
}

fn draw_input(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    rect: Rect,
    value: &str,
    placeholder: &str,
    focused: bool,
    pal: &Palette,
) {
    surf.fill_rounded_rect(rect, 4, pal.input_bg);
    surf.draw_rounded_outline(
        rect,
        4,
        if focused { pal.input_focus } else { pal.border },
    );
    let inner = Rect::new(rect.left + 5, rect.top + 2, rect.right - 5, rect.bottom - 2);
    let display = if value.is_empty() && !focused {
        placeholder
    } else {
        value
    };
    let fg = if value.is_empty() && !focused {
        pal.muted
    } else {
        pal.text
    };
    let shown = if focused {
        format!("{display}|")
    } else {
        String::from(display)
    };
    draw_text_clip(
        surf,
        font,
        Weight::Regular,
        12,
        inner.left,
        rect.top + 6,
        &shown,
        fg,
        inner,
    );
}

pub fn render(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    active: bool,
    state: &RuleBoxState,
    ptr: PointerUi,
) {
    let pal = Palette::for_theme(state.theme);
    widgets::draw_window_frame_with_icon(
        surf,
        font,
        "RuleBox — Automated Folder Rule Engine",
        active,
        true,
        Icon::Files,
    );
    let client = Rect::new(1, 32, 899, 599);
    surf.fill_rect(client, pal.bg);

    draw_toolbar(surf, font, state, ptr, &pal);
    draw_sidebar(surf, font, state, ptr, &pal);
    draw_editor(surf, font, state, ptr, &pal);
    draw_table(surf, font, state, ptr, &pal);
    draw_statusbar(surf, font, state, &pal);
}

fn draw_toolbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &RuleBoxState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let bar = Layout::toolbar_bar();
    surf.fill_rect(bar, pal.toolbar_bg);
    surf.fill_rect(Rect::from_xywh(bar.left, bar.bottom - 1, bar.width(), 1), pal.border);

    let items: &[(ToolbarBtn, String, bool, bool)] = &[
        (ToolbarBtn::DryRun, String::from("Dry-Run Scan"), true, false),
        (ToolbarBtn::Apply, String::from("Apply Rules"), false, true),
        (
            ToolbarBtn::UndoRun,
            format!("Undo ({})", state.rollback_journal.len()),
            false,
            false,
        ),
        (
            ToolbarBtn::ToggleSource,
            String::from(state.source_mode.label()),
            false,
            false,
        ),
        (
            ToolbarBtn::SaveRules,
            if state.dirty_rules {
                String::from("Save*")
            } else {
                String::from("Save")
            },
            false,
            false,
        ),
        (ToolbarBtn::LoadRules, String::from("Load"), false, false),
        (ToolbarBtn::ExportJson, String::from("JSON"), false, false),
        (ToolbarBtn::ExportMd, String::from("MD"), false, false),
        (ToolbarBtn::ExportCsv, String::from("CSV"), false, false),
        (
            ToolbarBtn::CycleFilter,
            String::from(state.filter_mode.label()),
            false,
            false,
        ),
        (ToolbarBtn::ResetPresets, String::from("Presets"), false, false),
        (
            ToolbarBtn::ToggleTheme,
            String::from(state.theme.label()),
            false,
            false,
        ),
    ];

    for (btn, label, is_primary, is_apply) in items {
        let r = Layout::toolbar_btn(*btn);
        let hovered = ptr.hover == Some(HitTarget::Toolbar(*btn));
        let disabled = *btn == ToolbarBtn::UndoRun && state.rollback_journal.is_empty();
        let (bg, fg, bdr) = if *is_primary {
            (
                pal.btn_primary,
                Color::rgb(255, 255, 255),
                pal.accent,
            )
        } else if *is_apply {
            (
                pal.btn_apply,
                Color::rgb(255, 255, 255),
                pal.ok_fg,
            )
        } else if *btn == ToolbarBtn::ToggleSource && state.source_mode == SourceMode::SandboxDemo {
            (pal.info_bg, pal.info_fg, pal.accent)
        } else if hovered && !disabled {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (
                pal.btn_bg,
                if disabled { pal.muted } else { pal.text },
                pal.border,
            )
        };
        draw_button(surf, font, r, label, bg, fg, bdr, *is_primary || *is_apply);
    }
}

fn draw_sidebar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &RuleBoxState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let panel = Layout::sidebar_panel();
    surf.fill_rounded_rect(panel, 6, pal.panel_bg);
    surf.draw_rounded_outline(panel, 6, pal.border);

    let hdr = Layout::sidebar_header();
    surf.fill_rounded_rect(hdr, 6, pal.panel_hdr_bg);
    let enabled_cnt = state.rules.iter().filter(|r| r.enabled).count();
    let hdr_txt = format!("Smart Rules ({enabled_cnt}/{})", state.rules.len());
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        13,
        hdr.left + 10,
        hdr.top + 6,
        &hdr_txt,
        pal.text,
        hdr,
    );

    let crud_specs: &[(RuleCrudBtn, &str, bool)] = &[
        (RuleCrudBtn::Add, "+Add", true),
        (RuleCrudBtn::Duplicate, "Dup", !state.rules.is_empty()),
        (RuleCrudBtn::MoveUp, "Up", state.selected_rule > 0),
        (
            RuleCrudBtn::MoveDown,
            "Dn",
            state.selected_rule + 1 < state.rules.len(),
        ),
        (RuleCrudBtn::Delete, "Del", state.rules.len() > 1),
        (RuleCrudBtn::EnableAll, "All On", true),
        (RuleCrudBtn::ScrollUp, "< Prev", state.rule_scroll > 0),
        (
            RuleCrudBtn::ScrollDown,
            "Next >",
            state.rule_scroll + MAX_VIS_RULES < state.rules.len(),
        ),
    ];

    for &(btn, lbl, enabled) in crud_specs {
        let r = Layout::rule_crud_btn(btn);
        let hovered = ptr.hover == Some(HitTarget::RuleCrud(btn));
        let bg = if hovered && enabled {
            pal.btn_hover
        } else {
            pal.btn_bg
        };
        let fg = if !enabled {
            pal.muted
        } else if btn == RuleCrudBtn::Delete {
            pal.err_fg
        } else {
            pal.text
        };
        draw_button(surf, font, r, lbl, bg, fg, pal.border, btn == RuleCrudBtn::Add);
    }

    let vis = state
        .rules
        .len()
        .saturating_sub(state.rule_scroll)
        .min(MAX_VIS_RULES);
    for slot in 0..vis {
        let idx = state.rule_scroll + slot;
        let r = &state.rules[idx];
        let card = Layout::rule_card_rect(slot);
        let selected = idx == state.selected_rule;
        let hovered = ptr.hover == Some(HitTarget::RuleSelect(idx));

        let bg = if selected {
            pal.card_sel_bg
        } else if hovered {
            pal.btn_hover
        } else {
            pal.card_bg
        };
        let bdr = if selected { pal.accent } else { pal.border };
        surf.fill_rounded_rect(card, 5, bg);
        surf.draw_rounded_outline(card, 5, bdr);

        let chk = Layout::rule_checkbox_rect(slot);
        draw_checkbox(surf, chk, r.enabled, pal);

        let info = Layout::rule_select_rect(slot);
        let title = truncate_fit(&format!("#{} {}", idx + 1, r.name), 25);
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            12,
            info.left + 4,
            info.top + 6,
            &title,
            if r.enabled { pal.text } else { pal.muted },
            info,
        );
        let sub = truncate_fit(
            &format!("{} {} -> {}", r.action.label(), r.match_pattern, r.dest_dir),
            30,
        );
        draw_text_clip(
            surf,
            font,
            Weight::Regular,
            11,
            info.left + 4,
            info.top + 26,
            &sub,
            pal.muted,
            info,
        );
    }
}

fn draw_editor(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &RuleBoxState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let panel = Layout::editor_panel();
    surf.fill_rounded_rect(panel, 6, pal.panel_bg);
    surf.draw_rounded_outline(panel, 6, pal.border);

    let hdr = Layout::editor_header();
    surf.fill_rounded_rect(hdr, 6, pal.panel_hdr_bg);
    let title = if let Some(r) = state.selected_rule_ref() {
        format!("Rule Editor — #{} {}", state.selected_rule + 1, r.name)
    } else {
        String::from("Rule Editor")
    };
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        13,
        hdr.left + 10,
        hdr.top + 6,
        &truncate_fit(&title, 56),
        pal.text,
        hdr,
    );

    // Editor Enabled checkbox
    let chk_r = Layout::editor_enabled_checkbox();
    let is_enabled = state.selected_rule_ref().map(|r| r.enabled).unwrap_or(false);
    draw_checkbox(
        surf,
        Rect::from_xywh(chk_r.left, chk_r.top, 20, 20),
        is_enabled,
        pal,
    );
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        12,
        chk_r.left + 26,
        chk_r.top + 3,
        if is_enabled { "Enabled" } else { "Paused" },
        if is_enabled { pal.ok_fg } else { pal.muted },
        chk_r,
    );

    let lbl_clip = panel;
    // Row 1: Name + Watch + Presets
    draw_text_clip(surf, font, Weight::Bold, 12, 294, 114, "Name", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::RuleName),
        state.field_value_text(FocusField::RuleName),
        "Rule name",
        state.focus == FocusField::RuleName,
        pal,
    );
    draw_text_clip(surf, font, Weight::Bold, 12, 552, 114, "Watch", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::WatchFolder),
        state.field_value_text(FocusField::WatchFolder),
        "/home",
        state.focus == FocusField::WatchFolder,
        pal,
    );
    let preset_labels = ["Home", "Dnld", "Inbx"];
    for (i, &lbl) in preset_labels.iter().enumerate() {
        let r = Layout::watch_preset_btn(i);
        let active = state
            .selected_rule_ref()
            .map(|rule| rule.watch_folder == WATCH_PRESETS[i])
            .unwrap_or(false);
        let hovered = ptr.hover == Some(HitTarget::WatchPreset(i));
        let (bg, fg, bdr) = if active {
            (pal.info_bg, pal.info_fg, pal.accent)
        } else if hovered {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (pal.btn_bg, pal.muted, pal.border)
        };
        draw_button(surf, font, r, lbl, bg, fg, bdr, active);
    }

    // Row 2: Match Mode pills + Match Pattern
    draw_text_clip(surf, font, Weight::Bold, 12, 294, 146, "Match", pal.muted, lbl_clip);
    let cur_mode = state
        .selected_rule_ref()
        .map(|r| r.match_mode)
        .unwrap_or(MatchMode::Extensions);
    for m in [
        MatchMode::Extensions,
        MatchMode::Prefix,
        MatchMode::Contains,
        MatchMode::Glob,
    ] {
        let r = Layout::match_mode_btn(m);
        let sel = cur_mode == m;
        let hov = ptr.hover == Some(HitTarget::MatchModeBtn(m));
        let (bg, fg, bdr) = if sel {
            (pal.accent, pal.accent_text, pal.accent)
        } else if hov {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (pal.btn_bg, pal.text, pal.border)
        };
        draw_button(surf, font, r, m.label(), bg, fg, bdr, sel);
    }
    draw_text_clip(surf, font, Weight::Bold, 12, 590, 146, "Pattern", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::MatchPattern),
        state.field_value_text(FocusField::MatchPattern),
        ".png,.jpg or *.log",
        state.focus == FocusField::MatchPattern,
        pal,
    );

    // Row 3: Min KiB, Max KiB, Action pills
    draw_text_clip(surf, font, Weight::Bold, 12, 294, 178, "Min KiB", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::MinSizeKib),
        state.field_value_text(FocusField::MinSizeKib),
        "0",
        state.focus == FocusField::MinSizeKib,
        pal,
    );
    draw_text_clip(surf, font, Weight::Bold, 12, 426, 178, "Max KiB", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::MaxSizeKib),
        state.field_value_text(FocusField::MaxSizeKib),
        "0",
        state.focus == FocusField::MaxSizeKib,
        pal,
    );
    draw_text_clip(surf, font, Weight::Bold, 12, 558, 178, "Action", pal.muted, lbl_clip);
    let cur_act = state
        .selected_rule_ref()
        .map(|r| r.action)
        .unwrap_or(RuleAction::Move);
    for a in [
        RuleAction::Move,
        RuleAction::Copy,
        RuleAction::RenamePattern,
        RuleAction::AuditOnly,
    ] {
        let r = Layout::action_mode_btn(a);
        let sel = cur_act == a;
        let hov = ptr.hover == Some(HitTarget::ActionModeBtn(a));
        let (bg, fg, bdr) = if sel {
            (pal.btn_primary, Color::rgb(255, 255, 255), pal.accent)
        } else if hov {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (pal.btn_bg, pal.text, pal.border)
        };
        draw_button(surf, font, r, a.label(), bg, fg, bdr, sel);
    }

    // Row 4: Destination Folder + Rename Pattern
    draw_text_clip(surf, font, Weight::Bold, 12, 294, 210, "Dest Dir", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::DestDir),
        state.field_value_text(FocusField::DestDir),
        "/home/Pictures",
        state.focus == FocusField::DestDir,
        pal,
    );
    draw_text_clip(surf, font, Weight::Bold, 12, 616, 210, "Rename", pal.muted, lbl_clip);
    draw_input(
        surf,
        font,
        Layout::editor_field_rect(FocusField::RenamePattern),
        state.field_value_text(FocusField::RenamePattern),
        "log_{stem}.{ext}",
        state.focus == FocusField::RenamePattern,
        pal,
    );

    // Row 5: Conflict Policy pills + token legend
    draw_text_clip(surf, font, Weight::Bold, 12, 294, 242, "Conflict", pal.muted, lbl_clip);
    let cur_conf = state
        .selected_rule_ref()
        .map(|r| r.conflict_policy)
        .unwrap_or(ConflictPolicy::NumberSuffix);
    for c in [
        ConflictPolicy::Skip,
        ConflictPolicy::NumberSuffix,
        ConflictPolicy::Overwrite,
    ] {
        let r = Layout::conflict_policy_btn(c);
        let sel = cur_conf == c;
        let hov = ptr.hover == Some(HitTarget::ConflictPolicyBtn(c));
        let (bg, fg, bdr) = if sel {
            (pal.warn_bg, pal.warn_fg, pal.warn_fg)
        } else if hov {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (pal.btn_bg, pal.text, pal.border)
        };
        draw_button(surf, font, r, c.label(), bg, fg, bdr, sel);
    }
    draw_text_clip(
        surf,
        font,
        Weight::Regular,
        11,
        648,
        243,
        "Tokens: {stem} {ext} {idx}",
        pal.muted,
        lbl_clip,
    );

    // Row 6: Live Rule Summary + Security Guard Badge
    let strip = Layout::editor_summary_strip();
    let (summary, safe_ok) = state.selected_rule_summary();
    surf.fill_rounded_rect(strip, 5, if safe_ok { pal.ok_bg } else { pal.err_bg });
    surf.draw_rounded_outline(strip, 5, if safe_ok { pal.ok_fg } else { pal.err_fg });

    let badge_rect = Rect::from_xywh(strip.left + 8, strip.top + 8, 86, 20);
    surf.fill_rounded_rect(
        badge_rect,
        4,
        if safe_ok { pal.btn_apply } else { pal.err_fg },
    );
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        11,
        badge_rect.left + 8,
        badge_rect.top + 4,
        if safe_ok { "SAFE /home" } else { "BLOCKED!" },
        Color::rgb(255, 255, 255),
        badge_rect,
    );
    let txt_rect = Rect::new(strip.left + 102, strip.top + 4, strip.right - 8, strip.bottom - 4);
    draw_text_clip(
        surf,
        font,
        Weight::Regular,
        12,
        txt_rect.left,
        strip.top + 11,
        &truncate_fit_px(Weight::Regular, 12, &summary, txt_rect.width()),
        if safe_ok { pal.ok_fg } else { pal.err_fg },
        txt_rect,
    );
}

fn draw_table(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &RuleBoxState,
    ptr: PointerUi,
    pal: &Palette,
) {
    let panel = Layout::table_panel();
    surf.fill_rounded_rect(panel, 6, pal.panel_bg);
    surf.draw_rounded_outline(panel, 6, pal.border);

    // Tabs
    let tabs = [
        (
            RightTab::DryRunDiff,
            format!("Dry-Run Diff ({})", state.dry_run_plan.len()),
        ),
        (
            RightTab::ExecutionLog,
            format!("Exec Log ({})", state.exec_log.len()),
        ),
        (
            RightTab::RollbackJournal,
            format!("Rollback ({})", state.rollback_journal.len()),
        ),
    ];
    for (tab, lbl) in tabs {
        let r = Layout::tab_btn(tab);
        let sel = state.right_tab == tab;
        let hov = ptr.hover == Some(HitTarget::TabBtn(tab));
        let (bg, fg, bdr) = if sel {
            (pal.btn_primary, Color::rgb(255, 255, 255), pal.accent)
        } else if hov {
            (pal.btn_hover, pal.text, pal.accent)
        } else {
            (pal.btn_bg, pal.muted, pal.border)
        };
        draw_button(surf, font, r, &lbl, bg, fg, bdr, sel);
    }

    // Active source indicator chip
    let chip = Rect::from_xywh(690, 322, 116, 24);
    surf.fill_rounded_rect(chip, 4, pal.info_bg);
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        11,
        chip.left + 8,
        chip.top + 6,
        if state.active_scan_is_sandbox {
            "Sandbox 10-File"
        } else {
            "Live /home FS"
        },
        pal.info_fg,
        chip,
    );

    // Table scroll buttons
    let can_up = state.table_scroll > 0;
    let can_dn = state.table_scroll + MAX_VIS_ROWS < state.active_table_len();
    draw_button(
        surf,
        font,
        Layout::table_scroll_up(),
        "Up",
        if ptr.hover == Some(HitTarget::TableScrollUp) && can_up {
            pal.btn_hover
        } else {
            pal.btn_bg
        },
        if can_up { pal.text } else { pal.muted },
        pal.border,
        false,
    );
    draw_button(
        surf,
        font,
        Layout::table_scroll_down(),
        "Dn",
        if ptr.hover == Some(HitTarget::TableScrollDown) && can_dn {
            pal.btn_hover
        } else {
            pal.btn_bg
        },
        if can_dn { pal.text } else { pal.muted },
        pal.border,
        false,
    );

    // Column Header
    let ch = Layout::table_col_header();
    surf.fill_rect(ch, pal.panel_hdr_bg);
    if state.right_tab == RightTab::RollbackJournal {
        draw_text_clip(surf, font, Weight::Bold, 11, ch.left + 8, ch.top + 4, "#", pal.muted, ch);
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 36,
            ch.top + 4,
            "Rule",
            pal.muted,
            ch,
        );
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 190,
            ch.top + 4,
            "Rollback Action",
            pal.muted,
            ch,
        );
    } else {
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 8,
            ch.top + 4,
            "Before (Source)",
            pal.muted,
            ch,
        );
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 178,
            ch.top + 4,
            "After (Target)",
            pal.muted,
            ch,
        );
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 392,
            ch.top + 4,
            "Rule",
            pal.muted,
            ch,
        );
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            ch.left + 516,
            ch.top + 4,
            "Badge",
            pal.muted,
            ch,
        );
    }

    // Table Rows
    if state.right_tab == RightTab::RollbackJournal {
        if state.rollback_journal.is_empty() {
            let empty_r = Layout::table_row_rect(1);
            draw_text_clip(
                surf,
                font,
                Weight::Regular,
                12,
                empty_r.left + 16,
                empty_r.top + 6,
                "No rollback entries yet — click Apply Rules to record undoable operations.",
                pal.muted,
                empty_r,
            );
            return;
        }
        let vis = state
            .rollback_journal
            .len()
            .saturating_sub(state.table_scroll)
            .min(MAX_VIS_ROWS);
        for slot in 0..vis {
            let idx = state.table_scroll + slot;
            let rb = &state.rollback_journal[idx];
            let r = Layout::table_row_rect(slot);
            let bg = if state.selected_row == Some(idx) {
                pal.row_sel
            } else if slot % 2 == 1 {
                pal.row_alt
            } else {
                pal.panel_bg
            };
            surf.fill_rounded_rect(r, 3, bg);
            draw_text_clip(
                surf,
                font,
                Weight::Bold,
                11,
                r.left + 8,
                r.top + 7,
                &format!("#{}", idx + 1),
                pal.accent,
                r,
            );
            draw_text_clip(
                surf,
                font,
                Weight::Regular,
                11,
                r.left + 36,
                r.top + 7,
                &truncate_fit(&rb.rule_name, 20),
                pal.text,
                r,
            );
            draw_text_clip(
                surf,
                font,
                Weight::Regular,
                11,
                r.left + 190,
                r.top + 7,
                &truncate_fit(&rb.summary, 52),
                pal.ok_fg,
                r,
            );
        }
        return;
    }

    let indices = state.filtered_plan_indices();
    let src = if state.right_tab == RightTab::DryRunDiff {
        &state.dry_run_plan
    } else {
        &state.exec_log
    };
    if indices.is_empty() {
        let empty_r = Layout::table_row_rect(1);
        let empty_msg = match state.right_tab {
            RightTab::ExecutionLog => {
                "No execution log entries yet — click Apply Rules to run active rules."
            }
            _ => "No matching entries — click Dry-Run Scan or adjust active rules/filter.",
        };
        draw_text_clip(
            surf,
            font,
            Weight::Regular,
            12,
            empty_r.left + 16,
            empty_r.top + 6,
            empty_msg,
            pal.muted,
            empty_r,
        );
        return;
    }

    let vis = indices
        .len()
        .saturating_sub(state.table_scroll)
        .min(MAX_VIS_ROWS);
    for slot in 0..vis {
        let list_idx = state.table_scroll + slot;
        let e = &src[indices[list_idx]];
        let r = Layout::table_row_rect(slot);
        let bg = if state.selected_row == Some(list_idx) {
            pal.row_sel
        } else if ptr.hover == Some(HitTarget::TableRow(list_idx)) {
            pal.btn_hover
        } else if slot % 2 == 1 {
            pal.row_alt
        } else {
            pal.panel_bg
        };
        surf.fill_rounded_rect(r, 3, bg);

        let before = truncate_fit(file_name(&e.source_path), 22);
        let after = truncate_fit(&e.target_path, 30);
        let rule_s = truncate_fit(&e.rule_name, 16);

        let c_before = Rect::from_xywh(r.left + 6, r.top, 168, r.height());
        let c_after = Rect::from_xywh(r.left + 176, r.top, 212, r.height());
        let c_rule = Rect::from_xywh(r.left + 390, r.top, 122, r.height());

        draw_text_clip(surf, font, Weight::Regular, 11, c_before.left, r.top + 7, &before, pal.text, c_before);
        draw_text_clip(
            surf,
            font,
            Weight::Regular,
            11,
            c_after.left,
            r.top + 7,
            &after,
            if e.status == PlanStatus::BlockedSecurity {
                pal.err_fg
            } else {
                pal.accent
            },
            c_after,
        );
        draw_text_clip(surf, font, Weight::Regular, 11, c_rule.left, r.top + 7, &rule_s, pal.muted, c_rule);

        let (b_bg, b_fg, b_txt) = match e.status {
            PlanStatus::BlockedSecurity => (pal.err_bg, pal.err_fg, "Blocked"),
            PlanStatus::Failed => (pal.err_bg, pal.err_fg, "Failed"),
            PlanStatus::SkippedConflict => (pal.warn_bg, pal.warn_fg, "Skip"),
            PlanStatus::AuditOnly => (pal.info_bg, pal.info_fg, "Audit"),
            PlanStatus::Applied => (pal.ok_bg, pal.ok_fg, "Applied"),
            PlanStatus::Planned => match e.conflict {
                ConflictKind::Numbered => (pal.warn_bg, pal.warn_fg, "Suffix"),
                ConflictKind::Overwritten => (pal.warn_bg, pal.warn_fg, "Overwr"),
                _ => (pal.ok_bg, pal.ok_fg, e.action.label()),
            },
        };
        let badge = Rect::from_xywh(r.left + 516, r.top + 3, 72, 20);
        surf.fill_rounded_rect(badge, 4, b_bg);
        let tw = fonts::text_width(Weight::Bold, 11, b_txt);
        draw_text_clip(
            surf,
            font,
            Weight::Bold,
            11,
            badge.left + ((badge.width() - tw) / 2).max(2),
            badge.top + 4,
            b_txt,
            b_fg,
            badge,
        );
    }
}

fn draw_statusbar(
    surf: &mut SurfaceMut<'_>,
    font: &Font8x16<'_>,
    state: &RuleBoxState,
    pal: &Palette,
) {
    let bar = Layout::status_bar();
    surf.fill_rect(bar, pal.status_bg);
    surf.fill_rect(Rect::from_xywh(bar.left, bar.top, bar.width(), 1), pal.border);

    let left = Layout::status_left_rect();
    let fg = if state.status_is_err {
        pal.err_fg
    } else {
        pal.text
    };
    draw_text_clip(
        surf,
        font,
        Weight::Regular,
        12,
        left.left,
        left.top + 3,
        &truncate_fit(&state.status_msg, 82),
        fg,
        left,
    );

    let right = Layout::status_right_rect();
    let rtxt = format!(
        "Guard: /home only | Undo: {} ops",
        state.rollback_journal.len()
    );
    draw_text_clip(
        surf,
        font,
        Weight::Bold,
        11,
        right.left + 8,
        right.top + 4,
        &rtxt,
        pal.ok_fg,
        right,
    );
}
