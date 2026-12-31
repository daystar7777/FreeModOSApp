//! Dark-Glass MAME64-Inspired 3-Pane Desktop & Live Emulator Renderer (`target_os = "none"`).

#![cfg(target_os = "none")]

use alloc::format;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{widgets, ShmWindow};

use crate::cores::VideoFilter;
use crate::crc::{format_crc32, SystemKind};
use crate::engine::{AuditStatus, RetroModEngine, ScreenMode, SidebarFilter, ViewMode, WIN_H, WIN_W};
use crate::input::{vk_name, ActionId, InputPreset};

const BG_BASE: Color = Color::rgb(13, 17, 26);
const BG_TOP: Color = Color::rgb(20, 26, 39);
const BG_SIDE: Color = Color::rgb(16, 21, 33);
const BG_PANEL: Color = Color::rgb(21, 28, 43);
const BG_ROW_ALT: Color = Color::rgb(18, 24, 37);
const BG_SEL: Color = Color::rgb(31, 58, 104);
const BG_BTN: Color = Color::rgb(31, 43, 66);
const BG_ACCENT: Color = Color::rgb(37, 99, 235);
const BORDER: Color = Color::rgb(42, 56, 82);
const TEXT_HI: Color = Color::rgb(241, 246, 255);
const TEXT_SUB: Color = Color::rgb(148, 168, 198);
const EMERALD: Color = Color::rgb(52, 211, 153);
const AMBER: Color = Color::rgb(251, 191, 36);
const ROSE: Color = Color::rgb(251, 113, 133);
const CYAN: Color = Color::rgb(56, 189, 248);

#[inline]
fn xywh(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::from_xywh(x, y, w, h)
}

fn draw_box(surf: &mut SurfaceMut<'_>, r: Rect, fill: Color, border: Color) {
    surf.fill_rect(r, fill);
    surf.draw_rect_outline(r, border, 1);
}

fn draw_text(surf: &mut SurfaceMut<'_>, font: &Font8x16, x: i32, y: i32, s: &str, col: Color) {
    surf.draw_text_8x16(font, x, y, s, col, None, xywh(0, 0, WIN_W as i32, WIN_H as i32));
}

fn draw_btn(surf: &mut SurfaceMut<'_>, font: &Font8x16, r: Rect, label: &str, active: bool) {
    let bg = if active { BG_ACCENT } else { BG_BTN };
    draw_box(surf, r, bg, if active { CYAN } else { BORDER });
    draw_text(surf, font, r.left + 8, r.top + (r.height() - 16) / 2, label, TEXT_HI);
}

pub fn render_app(surf: &mut SurfaceMut<'_>, font: &Font8x16, win: &ShmWindow, eng: &RetroModEngine) {
    let w = WIN_W as i32;
    let h = WIN_H as i32;
    surf.fill_rect(xywh(0, 0, w, h), BG_BASE);
    widgets::draw_window_frame(
        surf,
        font,
        "RetroMod v0.3 — 6-System Emulator (CHIP-8/GB/NES/SMS/GBA/SNES)",
        win.active,
        true,
    );

    // Top MAME64 Toolbar (y = 32..70)
    draw_box(surf, xywh(4, 32, w - 8, 38), BG_TOP, BORDER);
    let search_box = xywh(14, 38, 250, 26);
    draw_box(surf, search_box, Color::rgb(10, 14, 22), if eng.search_focused { CYAN } else { BORDER });
    let search_txt = if eng.search.is_empty() { "Search ROM / History (Ctrl+F)" } else { &eng.search };
    draw_text(surf, font, 22, 43, search_txt, if eng.search.is_empty() { TEXT_SUB } else { TEXT_HI });

    draw_btn(surf, font, xywh(274, 38, 86, 26), "F5 Audit", false);
    draw_btn(surf, font, xywh(368, 38, 92, 26), "Keymap", eng.screen == ScreenMode::KeymapModal);
    draw_btn(surf, font, xywh(468, 38, 72, 26), "DIP Sw", eng.screen == ScreenMode::DipModal);
    draw_btn(surf, font, xywh(548, 38, 96, 26), "Share Pack", false);
    draw_btn(surf, font, xywh(652, 38, 84, 26), if eng.view_mode == ViewMode::List { "List" } else { "Grid" }, false);
    draw_btn(surf, font, xywh(744, 38, 104, 26), &format!("Coin +1({})", eng.input.credits), eng.input.coin_hud_frames > 0);
    draw_btn(surf, font, xywh(856, 38, 92, 26), if eng.active.is_some() { "Playing" } else { "Library" }, eng.screen == ScreenMode::Playing);

    match eng.screen {
        ScreenMode::Playing => render_playing(surf, font, eng),
        ScreenMode::KeymapModal => render_keymap_modal(surf, font, eng),
        ScreenMode::DipModal => render_dip_modal(surf, font, eng),
        ScreenMode::Library => render_library_3pane(surf, font, eng),
    }

    // Bottom status bar
    draw_box(surf, xywh(4, h - 28, w - 8, 24), BG_TOP, BORDER);
    draw_text(surf, font, 12, h - 24, &eng.status_msg, TEXT_SUB);
}

fn render_library_3pane(surf: &mut SurfaceMut<'_>, font: &Font8x16, eng: &RetroModEngine) {
    let h = WIN_H as i32;
    let body_h = h - 104;

    // Pane 1: Left MAME64 Filter Tree (x = 4..194)
    draw_box(surf, xywh(4, 74, 190, body_h), BG_SIDE, BORDER);
    let side_items: &[(SidebarFilter, &str)] = &[
        (SidebarFilter::AllAvailable, "Available"),
        (SidebarFilter::Favorites, "Favorites"),
        (SidebarFilter::BuiltIn, "Built-in MIT"),
        (SidebarFilter::AuditIssues, "Audit Issues"),
        (SidebarFilter::System(SystemKind::Chip8), "  CHIP-8"),
        (SidebarFilter::System(SystemKind::GameBoy), "  GB / GBC"),
        (SidebarFilter::System(SystemKind::Nes), "  NES"),
        (SidebarFilter::System(SystemKind::SmsGg), "  SMS / GG"),
        (SidebarFilter::System(SystemKind::Gba), "  GBA"),
        (SidebarFilter::System(SystemKind::Snes), "  SNES"),
        (SidebarFilter::HistoryAll, "Run History"),
        (SidebarFilter::HistoryFailures, "Failures"),
        (SidebarFilter::Stats, "Play Stats"),
    ];
    for (i, &(flt, lbl)) in side_items.iter().enumerate() {
        let r = xywh(10, 82 + (i as i32) * 28, 178, 24);
        let sel = eng.filter == flt;
        if sel {
            draw_box(surf, r, BG_SEL, CYAN);
        }
        let col = if flt == SidebarFilter::HistoryFailures && eng.history.failure_count() > 0 {
            ROSE
        } else if sel {
            TEXT_HI
        } else {
            TEXT_SUB
        };
        let suffix = match flt {
            SidebarFilter::HistoryFailures => format!("{} ({})", lbl, eng.history.failure_count()),
            SidebarFilter::HistoryAll => format!("{} ({})", lbl, eng.history.records.len()),
            _ => alloc::string::String::from(lbl),
        };
        draw_text(surf, font, r.left + 8, r.top + 5, &suffix, col);
    }

    // Pane 2: Center List / Grid / History (x = 198..654)
    draw_box(surf, xywh(198, 74, 456, body_h), BG_PANEL, BORDER);
    if eng.filter == SidebarFilter::Stats {
        draw_text(surf, font, 210, 84, "PLAY STATISTICS (PER CRC32)", CYAN);
        for (i, st) in eng.history.stats.iter().skip(eng.history_scroll).take(14).enumerate() {
            let y = 110 + (i as i32) * 28;
            let row_bg = if i % 2 == 0 { BG_ROW_ALT } else { BG_PANEL };
            surf.fill_rect(xywh(204, y, 444, 24), row_bg);
            let line = format!(
                "{:<18} runs:{} fail:{} {}s {}c",
                &st.rom_title[..st.rom_title.len().min(18)],
                st.total_runs,
                st.fail_runs,
                st.total_play_sec,
                st.total_coins
            );
            draw_text(surf, font, 210, y + 4, &line, TEXT_HI);
        }
    } else if eng.is_history_view() {
        let hdr = if eng.filter == SidebarFilter::HistoryFailures {
            "FAILURE HISTORY & DIAGNOSTICS"
        } else {
            "EXECUTION HISTORY (ALL SESSIONS)"
        };
        draw_text(surf, font, 210, 84, hdr, if eng.filter == SidebarFilter::HistoryFailures { ROSE } else { CYAN });
        let rows = eng.visible_history_indices();
        if rows.is_empty() {
            draw_text(surf, font, 210, 120, "No records yet. Launch a ROM to record sessions.", TEXT_SUB);
        }
        for (i, &ri) in rows.iter().skip(eng.history_scroll).take(14).enumerate() {
            let rec = &eng.history.records[ri];
            let abs_row = eng.history_scroll + i;
            let y = 108 + (i as i32) * 28;
            let r = xywh(204, y, 444, 25);
            let bg = if abs_row == eng.selected_history_row { BG_SEL } else if i % 2 == 0 { BG_ROW_ALT } else { BG_PANEL };
            surf.fill_rect(r, bg);
            let badge_col = if rec.status.is_failure() { ROSE } else { EMERALD };
            draw_text(surf, font, 210, y + 4, rec.status.label_short(), badge_col);
            let line = format!(
                "#{} {} [{}] {}s",
                rec.run_id,
                &rec.rom_title[..rec.rom_title.len().min(20)],
                rec.system,
                rec.duration_sec
            );
            draw_text(surf, font, 266, y + 4, &line, TEXT_HI);
        }
    } else if eng.view_mode == ViewMode::Grid {
        draw_text(surf, font, 210, 84, "GAME LIBRARY (GRID VIEW)", CYAN);
        let vis = eng.visible_rom_indices();
        for (i, &rom_idx) in vis.iter().skip(eng.list_scroll).take(8).enumerate() {
            let rom = &eng.roms[rom_idx];
            let abs_row = eng.list_scroll + i;
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let card = xywh(208 + col * 222, 110 + row * 98, 212, 88);
            let sel = abs_row == eng.selected_visible;
            draw_box(surf, card, if sel { BG_SEL } else { BG_ROW_ALT }, if sel { CYAN } else { BORDER });
            draw_text(surf, font, card.left + 10, card.top + 10, rom.system.short_label(), CYAN);
            draw_text(surf, font, card.left + 10, card.top + 32, &rom.title[..rom.title.len().min(22)], TEXT_HI);
            draw_text(surf, font, card.left + 10, card.top + 58, &format!("[{}] {}", rom.audit.symbol(), format_crc32(rom.crc32)), EMERALD);
        }
    } else {
        draw_text(surf, font, 210, 84, "ST   TITLE                     SYS      CRC32", TEXT_SUB);
        let vis = eng.visible_rom_indices();
        for (i, &rom_idx) in vis.iter().skip(eng.list_scroll).take(14).enumerate() {
            let rom = &eng.roms[rom_idx];
            let abs_row = eng.list_scroll + i;
            let y = 108 + (i as i32) * 28;
            let r = xywh(204, y, 444, 25);
            let bg = if abs_row == eng.selected_visible { BG_SEL } else if i % 2 == 0 { BG_ROW_ALT } else { BG_PANEL };
            surf.fill_rect(r, bg);
            let st_col = match rom.audit {
                AuditStatus::Available => EMERALD,
                AuditStatus::Warning => AMBER,
                AuditStatus::MissingOrBroken => ROSE,
            };
            draw_text(surf, font, 210, y + 4, rom.audit.symbol(), st_col);
            let fav = if rom.favorite { "*" } else { " " };
            let title_s = &rom.title[..rom.title.len().min(22)];
            draw_text(surf, font, 248, y + 4, &format!("{fav}{title_s}"), TEXT_HI);
            draw_text(surf, font, 446, y + 4, rom.system.short_label(), CYAN);
            draw_text(surf, font, 526, y + 4, &format_crc32(rom.crc32), TEXT_SUB);
        }
    }

    // Pane 3: Right Inspector / Preview / Diagnostics (x = 658..956)
    draw_box(surf, xywh(658, 74, 298, body_h), BG_SIDE, BORDER);
    if eng.is_history_view() {
        let rows = eng.visible_history_indices();
        if let Some(&ri) = rows.get(eng.selected_history_row) {
            let rec = &eng.history.records[ri];
            draw_text(surf, font, 670, 86, &rec.rom_title, TEXT_HI);
            draw_text(surf, font, 670, 110, &format!("Run #{}  Status: {}", rec.run_id, rec.status.code()), if rec.status.is_failure() { ROSE } else { EMERALD });
            draw_text(surf, font, 670, 132, &format!("System: {}  CRC: {}", rec.system, format_crc32(rec.crc32)), TEXT_SUB);
            draw_text(surf, font, 670, 154, &format!("Core: {}", rec.core), TEXT_SUB);
            draw_text(surf, font, 670, 176, &format!("Dur: {}s | Coins: {} | Audio: {}", rec.duration_sec, rec.coins_inserted, if rec.audio_ok { "ON" } else { "MUTE" }), TEXT_SUB);
            if rec.status.is_failure() {
                draw_box(surf, xywh(668, 206, 278, 120), Color::rgb(42, 18, 24), ROSE);
                draw_text(surf, font, 676, 214, &format!("ERR: {}", rec.error_code), ROSE);
                draw_text(surf, font, 676, 238, &rec.error_detail[..rec.error_detail.len().min(32)], TEXT_HI);
                draw_text(surf, font, 676, 266, "Recovery Hint:", AMBER);
                draw_text(surf, font, 676, 288, &rec.recovery_hint[..rec.recovery_hint.len().min(32)], TEXT_SUB);
            }
        }
    } else if let Some(rom) = eng.selected_rom() {
        draw_box(surf, xywh(668, 84, 278, 140), Color::rgb(10, 14, 22), BORDER);
        draw_text(surf, font, 682, 108, rom.system.short_label(), CYAN);
        draw_text(surf, font, 682, 136, &rom.title[..rom.title.len().min(30)], TEXT_HI);
        draw_text(surf, font, 682, 166, &format!("CRC32: {}  ({} B)", format_crc32(rom.crc32), rom.size_bytes), TEXT_SUB);
        draw_text(surf, font, 682, 192, &rom.license[..rom.license.len().min(30)], EMERALD);

        draw_btn(surf, font, xywh(668, 234, 278, 32), "Play Now (Enter)", true);
        draw_btn(surf, font, xywh(668, 274, 134, 28), "Auto-Resume", false);
        draw_btn(surf, font, xywh(812, 274, 134, 28), if rom.favorite { "Unfavorite" } else { "Favorite" }, false);

        draw_text(surf, font, 668, 318, "Audit Status:", TEXT_SUB);
        draw_text(surf, font, 668, 338, &rom.audit_note[..rom.audit_note.len().min(34)], EMERALD);
        if let Some(st) = eng.history.stats_for_crc(rom.crc32) {
            draw_text(surf, font, 668, 370, &format!("Runs: {} OK / {} Fail", st.ok_runs, st.fail_runs), TEXT_HI);
            draw_text(surf, font, 668, 392, &format!("Play: {}s | Coins: {}", st.total_play_sec, st.total_coins), AMBER);
        } else {
            draw_text(surf, font, 668, 370, "Runs: 0 (Never launched)", TEXT_SUB);
        }
        draw_text(surf, font, 668, 430, "Controls: Arrows/Z/X | 5=Coin | 1=Start", TEXT_SUB);
        draw_text(surf, font, 668, 452, "In-Game: Esc Menu | Bksp Rewind | Tab FF", TEXT_SUB);
    }
}

fn render_playing(surf: &mut SurfaceMut<'_>, font: &Font8x16, eng: &RetroModEngine) {
    let Some(ref sess) = eng.active else {
        return;
    };
    let vp = xywh(20, 80, (WIN_W as i32) - 40, (WIN_H as i32) - 116);
    draw_box(surf, vp, Color::rgb(6, 9, 14), BORDER);

    let sw = sess.fb_w.max(1) as i32;
    let sh = sess.fb_h.max(1) as i32;
    let scale = ((vp.width() / sw).min(vp.height() / sh)).max(1);
    let dw = sw * scale;
    let dh = sh * scale;
    let ox = vp.left + (vp.width() - dw) / 2;
    let oy = vp.top + (vp.height() - dh) / 2;

    for y in 0..sh {
        for x in 0..sw {
            let rgb = sess.fb_rgbx[(y * sw + x) as usize];
            let r = ((rgb >> 16) & 0xFF) as u8;
            let g = ((rgb >> 8) & 0xFF) as u8;
            let b = (rgb & 0xFF) as u8;
            if eng.video_filter == VideoFilter::CrtScanline && scale >= 2 {
                surf.fill_rect(xywh(ox + x * scale, oy + y * scale, scale, scale - 1), Color::rgb(r, g, b));
                surf.fill_rect(xywh(ox + x * scale, oy + y * scale + scale - 1, scale, 1), Color::rgb(r / 2, g / 2, b / 2));
            } else if eng.video_filter == VideoFilter::LcdGrid && scale >= 3 {
                surf.fill_rect(xywh(ox + x * scale, oy + y * scale, scale - 1, scale - 1), Color::rgb(r, g, b));
            } else {
                surf.fill_rect(xywh(ox + x * scale, oy + y * scale, scale, scale), Color::rgb(r, g, b));
            }
        }
    }

    if eng.input.coin_hud_frames > 0 {
        draw_box(surf, xywh(ox + 10, oy + 10, 210, 28), Color::rgb(35, 28, 8), AMBER);
        draw_text(surf, font, ox + 18, oy + 16, &format!("COIN +1  CREDITS: {:02}", eng.input.credits), AMBER);
    }

    if sess.quick_overlay {
        let ov = xywh(260, 150, 440, 300);
        draw_box(surf, ov, Color::rgb(16, 22, 36), CYAN);
        draw_text(surf, font, 280, 166, &format!("PAUSED — {}", sess.rom_title), TEXT_HI);
        draw_text(surf, font, 280, 194, &format!("Filter: {} (F11) | Slot: {} | Credits: {}", eng.video_filter.label(), eng.active_slot, eng.input.credits), TEXT_SUB);
        draw_btn(surf, font, xywh(280, 224, 190, 30), "Resume (Esc)", true);
        draw_btn(surf, font, xywh(490, 224, 190, 30), "Insert Coin (5)", false);
        draw_btn(surf, font, xywh(280, 264, 190, 30), "Save State (F5)", false);
        draw_btn(surf, font, xywh(490, 264, 190, 30), "Load State (F7)", false);
        draw_btn(surf, font, xywh(280, 304, 190, 30), "Undo State (Ctrl+Z)", false);
        draw_btn(surf, font, xywh(490, 304, 190, 30), "Keymap / Pad", false);
        draw_btn(surf, font, xywh(280, 344, 400, 30), "Stop & Return to Library (Auto-Save)", false);
    }
}

fn render_keymap_modal(surf: &mut SurfaceMut<'_>, font: &Font8x16, eng: &RetroModEngine) {
    let r = xywh(36, 82, 888, 496);
    draw_box(surf, r, BG_PANEL, CYAN);
    let crc = eng.selected_crc();
    let prof = eng.input.active_profile(crc);
    let scope = if eng.per_game_keymap { format!("PER-GAME ({})", format_crc32(crc)) } else { alloc::string::String::from("GLOBAL DEFAULT") };
    draw_text(surf, font, 52, 96, &format!("BUTTON MAPPING & GAMEPAD MONITOR — [{}]", scope), TEXT_HI);

    for (i, &preset) in InputPreset::ALL.iter().enumerate() {
        draw_btn(surf, font, xywh(52 + (i as i32) * 168, 124, 160, 26), preset.name(), prof.preset == preset);
    }

    for (i, &act) in ActionId::ALL.iter().enumerate() {
        let col = (i / 9) as i32;
        let row = (i % 9) as i32;
        let x = 52 + col * 432;
        let y = 164 + row * 34;
        let b = prof.bindings[act as usize];
        let cap = eng.input.capturing_action == Some(act);
        let row_r = xywh(x, y, 418, 28);
        draw_box(surf, row_r, if cap { Color::rgb(64, 44, 12) } else if i == eng.selected_action_row { BG_SEL } else { BG_ROW_ALT }, if cap { AMBER } else { BORDER });
        draw_text(surf, font, x + 8, y + 6, act.label(), TEXT_HI);
        let ktxt = if cap {
            alloc::string::String::from("PRESS KEY/PAD...")
        } else {
            format!("{}/{} [{}]", vk_name(b.primary_vk), vk_name(b.secondary_vk), b.turbo.label())
        };
        draw_text(surf, font, x + 210, y + 6, &ktxt, if cap { AMBER } else { CYAN });
    }

    let conflicts = prof.find_conflicts();
    if !conflicts.is_empty() {
        draw_text(surf, font, 52, 480, &format!("WARNING: {} key binding conflict(s) detected!", conflicts.len()), AMBER);
    } else {
        draw_text(surf, font, 52, 480, "Input Monitor: Press any keyboard or host gamepad button to test live.", EMERALD);
    }
    let active_mask = prof.evaluate(&eng.input.held_vks, 0);
    draw_text(
        surf,
        font,
        52,
        506,
        &format!(
            "Live Active Mask: 0x{:05X} | Credits: {} | Enter: Bind | T: Turbo | G: Toggle Global/Per-Game | Esc: Back",
            active_mask, eng.input.credits
        ),
        TEXT_SUB,
    );
}

fn render_dip_modal(surf: &mut SurfaceMut<'_>, font: &Font8x16, eng: &RetroModEngine) {
    let r = xywh(180, 120, 600, 360);
    draw_box(surf, r, BG_PANEL, AMBER);
    let crc = eng.selected_crc();
    let dip = eng.input.dip_for(crc);
    draw_text(surf, font, 200, 138, &format!("ARCADE DIP SWITCHES (CRC {})", format_crc32(crc)), AMBER);
    draw_text(surf, font, 200, 180, &format!("[1] Difficulty:       {}", dip.difficulty_label()), TEXT_HI);
    draw_text(surf, font, 200, 212, &format!("[2] Lives:            {}", dip.lives), TEXT_HI);
    draw_text(surf, font, 200, 244, &format!("[3] Coins / Credit:   {}", dip.coins_per_credit), TEXT_HI);
    draw_text(surf, font, 200, 276, &format!("[4] Free Play:        {}", if dip.free_play { "ON" } else { "OFF" }), TEXT_HI);
    draw_text(surf, font, 200, 308, &format!("[5] Demo Sound:       {}", if dip.demo_sound { "ON" } else { "OFF" }), TEXT_HI);
    draw_text(surf, font, 200, 368, "Press 1..5 to toggle DIP switches, Esc to close.", TEXT_SUB);
}
