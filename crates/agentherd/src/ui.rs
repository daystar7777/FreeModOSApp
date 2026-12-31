//! Museum-grade dark-glass Mission Control `uitk` bare-metal UI for `AgentHerd`.
//! Pure integer (`#![deny(clippy::float_arithmetic)]`), heap-boxed `Box<App>` for 64 KiB
//! stack safety, vector DAG connectors, Herdr glowing state badges, Orca syntax-tinted diff
//! review annotations, `fmonto` v1.0 visual checkpoint branch timeline, full keyboard
//! shortcuts (`1..5`, `Up/Down`, `Enter`, `Ctrl+S`, `Ctrl+U`, `Esc`), and full `app-semantic`.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use gui_core::{Color, Font8x16, Rect, SurfaceMut};
use uitk::{
    desktop_theme,
    fonts::{self, Weight},
    widgets, FieldIme, GuiClient, ShmWindow, UiEvent,
};
use winproto::{
    CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
    MOD_CTRL, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP, WS_VISIBLE,
};

use crate::fmos_env::FmosEnv;
use crate::layout::{
    self, UiTarget, DAG_CANVAS_RECT, DAG_RIGHT_RECT, LEFT_MAIN, RIGHT_MAIN, STATUS_RECT,
    VISIBLE_CPS, VISIBLE_DIFF_FILES, VISIBLE_DIFF_LINES, VISIBLE_LANES, VISIBLE_MSGS,
    VISIBLE_TASKS, WIN_H, WIN_W, WIN_X, WIN_Y,
};
use crate::model::{
    format_commit_short, DiffKind, LaneState, ModelProfile, TaskStatus, WorkspaceTab,
    DEFAULT_DB_PATH,
};
use crate::os_bridge::bare_metal::{ensure_parent_dirs, NativeOsBridge};
use crate::semantic;
use crate::store::{now_ms, HerdController, BUS_TOPICS};

// Mission Control dark-glass palette accents
const COL_SKY: Color = Color::rgb(56, 189, 248);
const COL_SKY_BG: Color = Color::rgb(17, 52, 76);
const COL_EMERALD: Color = Color::rgb(52, 211, 153);
const COL_EMERALD_BG: Color = Color::rgb(16, 56, 46);
const COL_AMBER: Color = Color::rgb(251, 191, 36);
const COL_AMBER_BG: Color = Color::rgb(64, 48, 16);
const COL_ROSE: Color = Color::rgb(251, 113, 133);
const COL_ROSE_BG: Color = Color::rgb(74, 24, 38);
const COL_VIOLET: Color = Color::rgb(167, 139, 250);
const COL_VIOLET_BG: Color = Color::rgb(46, 33, 82);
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

fn lane_state_colors(st: LaneState) -> (Color, Color) {
    match st {
        LaneState::Working => (COL_AMBER_BG, COL_AMBER),
        LaneState::Blocked => (COL_ROSE_BG, COL_ROSE),
        LaneState::Done => (COL_SKY_BG, COL_SKY),
        LaneState::Idle => (COL_EMERALD_BG, COL_EMERALD),
    }
}

fn task_status_colors(st: TaskStatus) -> (Color, Color) {
    match st {
        TaskStatus::Done => (COL_EMERALD_BG, COL_EMERALD),
        TaskStatus::Running => (COL_AMBER_BG, COL_AMBER),
        TaskStatus::Blocked | TaskStatus::Failed => (COL_ROSE_BG, COL_ROSE),
        TaskStatus::Ready => (COL_SKY_BG, COL_SKY),
        TaskStatus::Pending => (COL_VIOLET_BG, COL_VIOLET),
    }
}

fn profile_color(pr: ModelProfile) -> Color {
    match pr {
        ModelProfile::ClaudeOpus => COL_AMBER,
        ModelProfile::Gpt5Arch => COL_EMERALD,
        ModelProfile::CodexFast => COL_SKY,
        ModelProfile::GeminiUi => COL_VIOLET,
        ModelProfile::OllamaLocal => COL_TEAL,
    }
}

fn fit_text(weight: Weight, px: u16, text: &str, max_w: i32) -> String {
    if max_w <= 4 || text.is_empty() {
        return String::new();
    }
    if fonts::text_width(weight, px, text) <= max_w {
        return String::from(text);
    }
    let ell = "...";
    let ew = fonts::text_width(weight, px, ell);
    if ew >= max_w {
        return String::new();
    }
    let budget = max_w - ew;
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

struct App {
    ctrl: HerdController<FmosEnv>,
    bridge: NativeOsBridge,
    font: Font8x16<'static>,
    ime: FieldIme,
    hover: Option<UiTarget>,
    win_drag: Option<(i32, i32)>,
    semantic_hash: u64,
}

impl App {
    fn new() -> Self {
        ensure_parent_dirs(DEFAULT_DB_PATH);
        let ko = uitk::locale::load_prefs().ui_language.starts_with("ko");
        let env = FmosEnv::new(DEFAULT_DB_PATH.as_bytes());
        let ctrl = HerdController::new(env, DEFAULT_DB_PATH, ko);
        Self {
            ctrl,
            bridge: NativeOsBridge::new(),
            font: Font8x16::embedded(),
            ime: FieldIme::default(),
            hover: None,
            win_drag: None,
            semantic_hash: 0,
        }
    }

    fn flush_ime(&mut self) {
        if self.ctrl.input_focused {
            self.ime.flush(&mut self.ctrl.input_text);
        } else {
            let mut sink = String::new();
            self.ime.flush(&mut sink);
        }
    }

    fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
        let tree = semantic::build_semantic_tree(&self.ctrl);
        tree.commit_if_changed(client, win, &mut self.semantic_hash);
    }

    fn hit(&self, x: i32, y: i32) -> Option<UiTarget> {
        let d_lines = self
            .ctrl
            .swarm
            .diffs
            .get(self.ctrl.selected_diff_file)
            .map(|d| d.lines.len())
            .unwrap_or(0);
        layout::hit_ui(
            x,
            y,
            self.ctrl.active_tab,
            self.ctrl.swarm.lanes.len(),
            self.ctrl.swarm.tasks.len(),
            self.ctrl.swarm.bus_peers.len(),
            self.ctrl.swarm.diffs.len(),
            d_lines,
            self.ctrl.swarm.checkpoints.len(),
        )
    }

    fn cursor_for_pos(&self, x: i32, y: i32) -> u32 {
        match self.hit(x, y) {
            Some(UiTarget::InputBar) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn draw_btn(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        label: &str,
        active: bool,
        hovered: bool,
        accent: Color,
    ) {
        let bg = if active {
            blend(c(p.inset), accent, 1, 3)
        } else if hovered {
            blend(c(p.raised), accent, 1, 5)
        } else {
            c(p.raised)
        };
        let border = if active {
            accent
        } else if hovered {
            blend(c(p.line), accent, 2, 3)
        } else {
            c(p.line)
        };
        let fg = if active { accent } else { c(p.text) };
        surf.fill_rounded_rect(rect, 5, bg);
        surf.draw_rounded_outline(rect, 5, border);
        let weight = if active { Weight::Bold } else { Weight::Regular };
        let safe = fit_text(weight, 11, label, (rect.width() - 8).max(4));
        let tw = fonts::text_width(weight, 11, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(4);
        let ty = rect.top + ((rect.height() - 12) / 2).max(2);
        fonts::draw_text(surf, &self.font, weight, 11, tx, ty, &safe, fg, rect);
    }

    fn draw_pill(
        &self,
        surf: &mut SurfaceMut<'_>,
        rect: Rect,
        bg: Color,
        fg: Color,
        text: &str,
        px: u16,
    ) {
        surf.fill_rounded_rect(rect, 4, bg);
        let safe = fit_text(Weight::Bold, px, text, (rect.width() - 6).max(4));
        let tw = fonts::text_width(Weight::Bold, px, &safe);
        let tx = rect.left + ((rect.width() - tw) / 2).max(2);
        let ty = rect.top + ((rect.height() - (px as i32)) / 2).max(1);
        fonts::draw_text(surf, &self.font, Weight::Bold, px, tx, ty, &safe, fg, rect);
    }

    fn draw_header_and_toolbar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;

        // Row 1: 5 workspace tabs
        for (i, tab) in WorkspaceTab::ALL.iter().copied().enumerate() {
            let accent = match tab {
                WorkspaceTab::Cockpit => COL_SKY,
                WorkspaceTab::UltraWork => COL_VIOLET,
                WorkspaceTab::AgentBus => COL_TEAL,
                WorkspaceTab::DiffReview => COL_AMBER,
                WorkspaceTab::TimeMachine => COL_EMERALD,
            };
            self.draw_btn(
                surf,
                p,
                layout::nav_tab_rect(i),
                tab.label(ko),
                self.ctrl.active_tab == tab,
                self.hover == Some(UiTarget::NavTab(i)),
                accent,
            );
        }

        // Herdr Fleet pill (W / B / D / I)
        let fr = layout::stat_fleet_pill();
        let has_blocked = s.count_state(LaneState::Blocked) > 0;
        let f_acc = if has_blocked { COL_ROSE } else { COL_EMERALD };
        surf.fill_rounded_rect(fr, 5, blend(c(p.inset), f_acc, 1, 8));
        surf.draw_rounded_outline(fr, 5, blend(c(p.line), f_acc, 1, 2));
        let fleet_txt = format!(
            "W{} · H{} · D{} · I{}",
            s.count_state(LaneState::Working),
            s.count_state(LaneState::Blocked),
            s.count_state(LaneState::Done),
            s.count_state(LaneState::Idle),
        );
        let ftw = fonts::text_width(Weight::Bold, 11, &fleet_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            fr.left + ((fr.width() - ftw) / 2).max(4),
            fr.top + 8,
            &fleet_txt,
            f_acc,
            fr,
        );

        // Token budget pill with clear track + proportional progress bar
        let br = layout::stat_budget_pill();
        let pct = s.budget_pct() as i32;
        let b_acc = if pct >= 85 { COL_ROSE } else if pct >= 60 { COL_AMBER } else { COL_SKY };
        surf.fill_rounded_rect(br, 5, c(p.inset));
        surf.fill_rounded_rect(Rect::from_xywh(br.left + 4, br.bottom - 6, br.width() - 8, 3), 2, c(p.line));
        let fill_w = ((br.width() - 8) * pct / 100).max(0);
        if fill_w > 0 {
            surf.fill_rounded_rect(
                Rect::from_xywh(br.left + 4, br.bottom - 6, fill_w, 3),
                2,
                b_acc,
            );
        }
        surf.draw_rounded_outline(br, 5, blend(c(p.line), b_acc, 1, 2));
        let b_txt = format!("{}% · {}", pct, s.format_cost_usd());
        let btw = fonts::text_width(Weight::Bold, 10, &b_txt);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            10,
            br.left + ((br.width() - btw) / 2).max(4),
            br.top + 6,
            &b_txt,
            b_acc,
            br,
        );

        self.draw_btn(
            surf,
            p,
            layout::btn_quick_save(),
            if ko { "+ 체크포인트" } else { "+ Save CP" },
            false,
            self.hover == Some(UiTarget::QuickSave),
            COL_EMERALD,
        );

        // Row 2: Contextual 5 action buttons + Input bar + Submit
        let btn_labels: [&str; 5] = match (self.ctrl.active_tab, ko) {
            (WorkspaceTab::Cockpit, true) => ["+ 레인 추가", "HITL 승인", "완료 확인", "모델 변경", "레인 종료"],
            (WorkspaceTab::Cockpit, false) => ["+ Spawn Lane", "Approve HITL", "Ack Done", "Cycle Model", "Kill Lane"],
            (WorkspaceTab::UltraWork, true) => ["UltraWork ▶", "+ 태스크 추가", "HITL 승인", "모델 변경", "DAG 저장"],
            (WorkspaceTab::UltraWork, false) => ["UltraWork ▶", "+ Add Task", "Approve HITL", "Cycle Model", "Save DAG"],
            (WorkspaceTab::AgentBus, true) => ["버스 탐지", "수신함 확인", "토픽 전환", "호스트 .fmsave", "로그 저장"],
            (WorkspaceTab::AgentBus, false) => ["Probe Bus", "Poll Inbox", "Cycle Topic", "Host .fmsave", "Save Log"],
            (WorkspaceTab::DiffReview, true) => ["+ 라인 메모", "에이전트 전송", "패치 승인", "버스 탐지", "리뷰 저장"],
            (WorkspaceTab::DiffReview, false) => ["+ Line Note", "Send -> Agent", "Accept Patch", "Probe Bus", "Save Diff"],
            (WorkspaceTab::TimeMachine, true) => ["+ 체크포인트", "선택 복원", "브랜치 분기", "CRC32C 검증", "번들 저장"],
            (WorkspaceTab::TimeMachine, false) => ["+ Save CP", "Restore CP", "Fork Branch", "Verify CRC", "Export .herd"],
        };
        let btn_accents: [Color; 5] = match self.ctrl.active_tab {
            WorkspaceTab::Cockpit => [COL_EMERALD, COL_ROSE, COL_SKY, COL_VIOLET, COL_AMBER],
            WorkspaceTab::UltraWork => [COL_VIOLET, COL_SKY, COL_ROSE, COL_AMBER, COL_EMERALD],
            WorkspaceTab::AgentBus => [COL_TEAL, COL_SKY, COL_VIOLET, COL_AMBER, COL_EMERALD],
            WorkspaceTab::DiffReview => [COL_AMBER, COL_SKY, COL_EMERALD, COL_TEAL, COL_VIOLET],
            WorkspaceTab::TimeMachine => [COL_EMERALD, COL_SKY, COL_VIOLET, COL_TEAL, COL_AMBER],
        };
        for i in 0..5 {
            let emphasize = match (self.ctrl.active_tab, i) {
                (WorkspaceTab::Cockpit, 1) => has_blocked,
                (WorkspaceTab::UltraWork, 0) => true,
                (WorkspaceTab::AgentBus, 0) => !s.bus_online,
                (WorkspaceTab::DiffReview, 1) => true,
                (WorkspaceTab::TimeMachine, 0) => true,
                _ => false,
            };
            self.draw_btn(
                surf,
                p,
                layout::action_btn(i),
                btn_labels[i],
                emphasize,
                self.hover == Some(UiTarget::ActionBtn(i)),
                btn_accents[i],
            );
        }

        // Input box
        let ir = layout::input_bar_rect();
        let ibg = if self.ctrl.input_focused {
            blend(c(p.inset), COL_SKY, 1, 14)
        } else {
            c(p.inset)
        };
        let ibdr = if self.ctrl.input_focused {
            COL_SKY
        } else if self.hover == Some(UiTarget::InputBar) {
            blend(c(p.line), COL_SKY, 1, 2)
        } else {
            c(p.line)
        };
        surf.fill_rounded_rect(ir, 5, ibg);
        surf.draw_rounded_outline(ir, 5, ibdr);
        let placeholder = match (self.ctrl.active_tab, ko) {
            (WorkspaceTab::Cockpit, true) => "프롬프트 또는 !셸명령 입력...",
            (WorkspaceTab::Cockpit, false) => "Send prompt or !shell cmd to lane...",
            (WorkspaceTab::UltraWork, true) => "새 DAG 태스크 제목 입력...",
            (WorkspaceTab::UltraWork, false) => "New UltraWork DAG task title...",
            (WorkspaceTab::AgentBus, true) => "fmos-bus 메시지 본문 입력...",
            (WorkspaceTab::AgentBus, false) => "Compose fmos-bus message body...",
            (WorkspaceTab::DiffReview, true) => "선택 라인 리뷰 코멘트 입력...",
            (WorkspaceTab::DiffReview, false) => "Add Orca line review critique...",
            (WorkspaceTab::TimeMachine, true) => "체크포인트 / 분기 브랜치 이름...",
            (WorkspaceTab::TimeMachine, false) => "Checkpoint or fork branch name...",
        };
        let inner = Rect::from_xywh(ir.left + 8, ir.top + 3, ir.width() - 16, ir.height() - 6);
        let (disp, fg) = if self.ctrl.input_text.is_empty() && !self.ctrl.input_focused {
            (fit_text(Weight::Regular, 11, placeholder, inner.width()), c(p.muted))
        } else {
            let txt = if self.ctrl.input_focused {
                format!("{}|", self.ctrl.input_text)
            } else {
                self.ctrl.input_text.clone()
            };
            (fit_text(Weight::Regular, 11, &txt, inner.width()), c(p.text))
        };
        fonts::draw_text(surf, &self.font, Weight::Regular, 11, inner.left, ir.top + 8, &disp, fg, inner);

        let submit_lbl = match (self.ctrl.active_tab, ko) {
            (WorkspaceTab::Cockpit, true) => "전송",
            (WorkspaceTab::Cockpit, false) => "Send",
            (WorkspaceTab::UltraWork, true) => "추가",
            (WorkspaceTab::UltraWork, false) => "Add",
            (WorkspaceTab::AgentBus, true) => "발송",
            (WorkspaceTab::AgentBus, false) => "Emit",
            (WorkspaceTab::DiffReview, true) => "메모",
            (WorkspaceTab::DiffReview, false) => "Note",
            (WorkspaceTab::TimeMachine, true) => "저장",
            (WorkspaceTab::TimeMachine, false) => "Save",
        };
        self.draw_btn(
            surf,
            p,
            layout::btn_input_submit(),
            submit_lbl,
            true,
            self.hover == Some(UiTarget::InputSubmit),
            COL_SKY,
        );
    }

    fn draw_pane_frame(
        &self,
        surf: &mut SurfaceMut<'_>,
        p: &gui_core::appearance::Palette,
        rect: Rect,
        title: &str,
        right_badge: &str,
        accent: Color,
    ) {
        surf.fill_rounded_rect(rect, 6, c(p.surface));
        surf.draw_rounded_outline(rect, 6, c(p.line));
        surf.fill_rect(Rect::from_xywh(rect.left + 1, rect.top + 1, rect.width() - 2, 26), c(p.raised));
        surf.fill_rect(Rect::from_xywh(rect.left + 1, rect.top + 27, rect.width() - 2, 1), c(p.line));
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Bold,
            11,
            rect.left + 10,
            rect.top + 7,
            &fit_text(Weight::Bold, 11, title, rect.width() - 120),
            accent,
            rect,
        );
        if !right_badge.is_empty() {
            let safe = fit_text(Weight::Regular, 10, right_badge, 140);
            let rw = fonts::text_width(Weight::Regular, 10, &safe);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                rect.right - rw - 10,
                rect.top + 8,
                &safe,
                c(p.muted),
                rect,
            );
        }
    }

    fn draw_tab_cockpit(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;
        self.draw_pane_frame(
            surf,
            p,
            LEFT_MAIN,
            if ko { "멀티에이전트 워커 레인 (Herdr · Orca)" } else { "Multi-Agent Worker Lanes (Herdr · Orca)" },
            &format!("{} lanes", s.lanes.len()),
            COL_SKY,
        );
        self.draw_pane_frame(
            surf,
            p,
            RIGHT_MAIN,
            if ko { "선택 레인 터미널 & 모델 라우팅 (Zero-Secret)" } else { "Selected Lane Terminal & Zero-Secret Route" },
            &format!("branch: {}", s.active_branch),
            COL_EMERALD,
        );

        for (i, lane) in s.lanes.iter().take(VISIBLE_LANES).enumerate() {
            let r = layout::lane_card_rect(i);
            let sel = i == self.ctrl.selected_lane;
            let hov = self.hover == Some(UiTarget::LaneCard(i));
            let (st_bg, st_fg) = lane_state_colors(lane.state);
            let card_bg = if sel {
                blend(c(p.inset), st_fg, 1, 7)
            } else if hov {
                blend(c(p.surface), c(p.raised), 2, 3)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 5, card_bg);
            surf.draw_rounded_outline(r, 5, if sel { st_fg } else { c(p.line) });
            // Left semantic state glow bar
            surf.fill_rect(Rect::from_xywh(r.left, r.top + 4, 4, r.height() - 8), st_fg);

            // State badge pill
            self.draw_pill(surf, Rect::from_xywh(r.left + 10, r.top + 7, 44, 18), st_bg, st_fg, lane.state.tag(), 10);

            // Name & ID
            let head = format!("{}  ({})", lane.name, lane.id);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                r.left + 60,
                r.top + 9,
                &fit_text(Weight::Bold, 11, &head, 158),
                c(p.text),
                r,
            );

            // Model profile pill on top-right
            let p_col = profile_color(lane.profile);
            let pr_r = Rect::from_xywh(r.right - 96, r.top + 6, 88, 19);
            self.draw_pill(surf, pr_r, blend(c(p.surface), p_col, 1, 5), p_col, lane.profile.short_label(), 10);

            // Bottom row: worktree + task summary + token count
            let sub = format!("{} · {}", lane.worktree, lane.current_task);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Regular,
                10,
                r.left + 12,
                r.top + 31,
                &fit_text(Weight::Regular, 10, &sub, r.width() - 90),
                if lane.state == LaneState::Blocked { COL_ROSE } else { c(p.muted) },
                r,
            );
            let tok_s = format!("{}t", lane.total_tokens());
            let tw = fonts::text_width(Weight::Regular, 10, &tok_s);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.right - tw - 10, r.top + 31, &tok_s, c(p.muted), r);
        }

        // Fleet Intelligence Deck in lower-left dock when <= 5 lanes are present
        if s.lanes.len() <= 5 {
            let deck = Rect::from_xywh(22, 430, 396, 160);
            surf.fill_rounded_rect(deck, 5, c(p.inset));
            surf.draw_rounded_outline(deck, 5, c(p.line));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                deck.left + 10,
                deck.top + 9,
                if ko { "플릿 토큰 분포 & 가드레일 요약" } else { "FLEET TOKEN MIX & GUARDRAILS" },
                COL_SKY,
                deck,
            );
            let tot = s.total_tokens().max(1);
            let bar = Rect::from_xywh(deck.left + 10, deck.top + 28, deck.width() - 20, 10);
            surf.fill_rounded_rect(bar, 4, c(p.surface));
            let mut cur_x = bar.left;
            let profiles = [
                ModelProfile::ClaudeOpus,
                ModelProfile::Gpt5Arch,
                ModelProfile::CodexFast,
                ModelProfile::GeminiUi,
                ModelProfile::OllamaLocal,
            ];
            for pr in profiles {
                let p_tok: u64 = s.lanes.iter().filter(|l| l.profile == pr).map(|l| l.total_tokens()).sum();
                if p_tok == 0 {
                    continue;
                }
                let seg_w = (((bar.width() as u64) * p_tok) / tot).max(4) as i32;
                let clamped = seg_w.min((bar.right - cur_x).max(0));
                if clamped > 0 {
                    surf.fill_rect(Rect::from_xywh(cur_x, bar.top, clamped, bar.height()), profile_color(pr));
                    cur_x += clamped;
                }
            }
            // Compact legend row
            let leg_items = [
                ("Claude", COL_AMBER),
                ("GPT-5", COL_EMERALD),
                ("Codex", COL_SKY),
                ("Gemini", COL_VIOLET),
                ("Ollama", COL_TEAL),
            ];
            let mut lx = deck.left + 10;
            for (lbl, col) in leg_items {
                surf.fill_rounded_rect(Rect::from_xywh(lx, deck.top + 46, 7, 7), 3, col);
                fonts::draw_text(surf, &self.font, Weight::Regular, 9, lx + 11, deck.top + 45, lbl, c(p.muted), deck);
                lx += 74;
            }
            // Active HITL alert or All-Green guardrails strip
            let alert_r = Rect::from_xywh(deck.left + 10, deck.top + 64, deck.width() - 20, 44);
            if let Some(blk) = s.lanes.iter().find(|l| l.state == LaneState::Blocked) {
                surf.fill_rounded_rect(alert_r, 4, COL_ROSE_BG);
                surf.draw_rounded_outline(alert_r, 4, COL_ROSE);
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Bold,
                    10,
                    alert_r.left + 8,
                    alert_r.top + 6,
                    &format!("HITL ACTION NEEDED: {} ({})", blk.name, blk.id),
                    COL_ROSE,
                    alert_r,
                );
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    10,
                    alert_r.left + 8,
                    alert_r.top + 23,
                    &fit_text(Weight::Regular, 10, &blk.hitl_reason, alert_r.width() - 16),
                    c(p.text),
                    alert_r,
                );
            } else {
                surf.fill_rounded_rect(alert_r, 4, COL_EMERALD_BG);
                surf.draw_rounded_outline(alert_r, 4, COL_EMERALD);
                fonts::draw_text(surf, &self.font, Weight::Bold, 10, alert_r.left + 8, alert_r.top + 7, "ALL GUARDRAILS GREEN — 0 HITL BLOCKS", COL_EMERALD, alert_r);
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, alert_r.left + 8, alert_r.top + 23, "Zero-Secret Gateway + LoopGuard + fmonto CRC32C active", c(p.text), alert_r);
            }
            // Bottom telemetry line
            let foot1 = format!("DAG: {}/{} done · Cost: {} · Bus: {}", s.done_task_count(), s.tasks.len(), s.format_cost_usd(), if s.bus_online { "ONLINE" } else { "LOCAL" });
            let foot2 = format!("fmonto HEAD: {} [{}]", s.active_checkpoint, s.active_branch);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, deck.left + 10, deck.top + 116, &fit_text(Weight::Regular, 10, &foot1, deck.width() - 20), c(p.text), deck);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, deck.left + 10, deck.top + 136, &fit_text(Weight::Regular, 10, &foot2, deck.width() - 20), COL_VIOLET, deck);
        }

        // Right detail card
        let det = layout::lane_detail_card();
        surf.fill_rounded_rect(det, 5, c(p.inset));
        surf.draw_rounded_outline(det, 5, c(p.line));
        if let Some(l) = s.lanes.get(self.ctrl.selected_lane) {
            let (st_bg, st_fg) = lane_state_colors(l.state);
            self.draw_pill(surf, Rect::from_xywh(det.left + 10, det.top + 10, 54, 20), st_bg, st_fg, l.state.tag(), 10);
            let title = format!("{} · {} ({})", l.name, l.role.name(), l.id);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                12,
                det.left + 72,
                det.top + 12,
                &fit_text(Weight::Bold, 12, &title, 260),
                c(p.text),
                det,
            );
            let prof_s = format!("X-FMOS-Profile: {}", l.profile.profile_id());
            let pw = fonts::text_width(Weight::Bold, 10, &prof_s);
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                det.right - pw - 10,
                det.top + 14,
                &prof_s,
                profile_color(l.profile),
                det,
            );

            let line2 = format!("Worktree: {}   |   Turns: {}/{}   |   Tokens: {} in / {} out", l.worktree, l.turns, l.max_turns, l.tokens_in, l.tokens_out);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, det.left + 10, det.top + 38, &fit_text(Weight::Regular, 10, &line2, det.width() - 20), c(p.muted), det);

            let line3 = format!("Task: {}", l.current_task);
            fonts::draw_text(surf, &self.font, Weight::Regular, 11, det.left + 10, det.top + 58, &fit_text(Weight::Regular, 11, &line3, det.width() - 20), c(p.text), det);

            if !l.hitl_reason.is_empty() {
                let hr = Rect::from_xywh(det.left + 10, det.top + 80, det.width() - 20, 22);
                surf.fill_rounded_rect(hr, 4, COL_ROSE_BG);
                fonts::draw_text(surf, &self.font, Weight::Bold, 10, hr.left + 8, hr.top + 5, &fit_text(Weight::Bold, 10, &l.hitl_reason, hr.width() - 16), COL_ROSE, hr);
            } else {
                let ok_hint = "Zero-Secret Gateway: 0 API keys in guest · LoopGuard OK";
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, det.left + 10, det.top + 84, ok_hint, COL_EMERALD, det);
            }
        }

        // Terminal pane with sleek header bar & bottom live prompt line
        let tr = layout::lane_terminal_rect();
        surf.fill_rounded_rect(tr, 5, Color::rgb(11, 16, 26));
        surf.draw_rounded_outline(tr, 5, c(p.line));
        surf.fill_rect(Rect::from_xywh(tr.left + 1, tr.top + 1, tr.width() - 2, 24), Color::rgb(18, 25, 39));
        surf.fill_rect(Rect::from_xywh(tr.left + 1, tr.top + 25, tr.width() - 2, 1), c(p.line));
        // Subtle status dots
        surf.fill_rounded_rect(Rect::from_xywh(tr.left + 10, tr.top + 9, 7, 7), 3, COL_ROSE);
        surf.fill_rounded_rect(Rect::from_xywh(tr.left + 21, tr.top + 9, 7, 7), 3, COL_AMBER);
        surf.fill_rounded_rect(Rect::from_xywh(tr.left + 32, tr.top + 9, 7, 7), 3, COL_EMERALD);
        fonts::draw_text(surf, &self.font, Weight::Bold, 10, tr.left + 48, tr.top + 7, "LIVE TERMINAL CAPTURE (fmmux · fmos-bus · !sh)", COL_TEAL, tr);

        let cur_wt = s.lanes.get(self.ctrl.selected_lane).map(|l| l.worktree.as_str()).unwrap_or("wt/main");
        if let Some(l) = s.lanes.get(self.ctrl.selected_lane) {
            let start = l.terminal_lines.len().saturating_sub(12);
            for (idx, line) in l.terminal_lines[start..].iter().enumerate() {
                let y = tr.top + 32 + (idx as i32) * 18;
                let col = if line.contains("HITL") || line.contains("BLOCKED") || line.contains("ERR") {
                    COL_ROSE
                } else if line.contains("PASS") || line.contains("APPROVED") || line.contains("OK") {
                    COL_EMERALD
                } else if line.starts_with('$') {
                    COL_AMBER
                } else if line.starts_with('[') {
                    COL_SKY
                } else {
                    c(p.text)
                };
                fonts::draw_text(
                    surf,
                    &self.font,
                    Weight::Regular,
                    11,
                    tr.left + 10,
                    y,
                    &fit_text(Weight::Regular, 11, line, tr.width() - 20),
                    col,
                    tr,
                );
            }
        }
        // Bottom interactive prompt strip inside terminal
        surf.fill_rect(Rect::from_xywh(tr.left + 1, tr.bottom - 26, tr.width() - 2, 1), Color::rgb(30, 41, 59));
        let prompt_line = format!("agentherd@{cur_wt} $  (prefix ! to run /bin/sh.elf, e.g. !ls /home)");
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            10,
            tr.left + 10,
            tr.bottom - 18,
            &fit_text(Weight::Regular, 10, &prompt_line, tr.width() - 20),
            c(p.muted),
            tr,
        );

        let f_labels = if ko {
            ["HITL 승인", "UltraWork 실행 ▶", "fmos-bus 탐지"]
        } else {
            ["Approve HITL", "Run UltraWork ▶", "Probe fmos-bus"]
        };
        let f_cols = [COL_ROSE, COL_VIOLET, COL_TEAL];
        for i in 0..3 {
            self.draw_btn(surf, p, layout::lane_footer_btn(i), f_labels[i], false, self.hover == Some(UiTarget::LaneFooter(i)), f_cols[i]);
        }
    }

    fn draw_tab_ultrawork(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;
        self.draw_pane_frame(
            surf,
            p,
            DAG_CANVAS_RECT,
            if ko { "OmO UltraWork 병렬 DAG 그래프" } else { "OmO UltraWork Parallel DAG Topology" },
            &format!("{}/{} done", s.done_task_count(), s.tasks.len()),
            COL_VIOLET,
        );
        self.draw_pane_frame(
            surf,
            p,
            DAG_RIGHT_RECT,
            if ko { "태스크 게이트 · 멀티모델 라우팅" } else { "Task Gate & Multi-Model Router" },
            "Zero-Secret",
            COL_SKY,
        );

        // Draw orthogonal & horizontal dependency edges between visible DAG cards BEFORE cards
        for (ti, task) in s.tasks.iter().take(VISIBLE_TASKS).enumerate() {
            let dst = layout::dag_task_card_rect(ti);
            for dep_id in &task.depends_on {
                if let Some(src_i) = s.tasks.iter().take(VISIBLE_TASKS).position(|x| x.id == *dep_id) {
                    let src = layout::dag_task_card_rect(src_i);
                    let edge_col = if s.tasks[src_i].status == TaskStatus::Done {
                        COL_EMERALD
                    } else {
                        c(p.line)
                    };
                    if src.top == dst.top && src.right <= dst.left {
                        // Same-row horizontal arrow (e.g. T5 -> T6)
                        let cy = src.top + src.height() / 2;
                        surf.fill_rect(Rect::from_xywh(src.right, cy - 1, (dst.left - src.right).max(2), 2), edge_col);
                        surf.fill_rect(Rect::from_xywh(dst.left - 5, cy - 4, 2, 8), edge_col);
                        surf.fill_rect(Rect::from_xywh(dst.left - 3, cy - 2, 2, 4), edge_col);
                    } else if src.bottom <= dst.top {
                        let sx = src.left + src.width() / 2;
                        let sy = src.bottom;
                        let dx = dst.left + dst.width() / 2;
                        let dy = dst.top;
                        let mid_y = (sy + dy) / 2;
                        surf.fill_rect(Rect::from_xywh(sx - 1, sy, 2, (mid_y - sy).max(1)), edge_col);
                        let (lx, rx) = if sx < dx { (sx, dx) } else { (dx, sx) };
                        surf.fill_rect(Rect::from_xywh(lx, mid_y, (rx - lx).max(2), 2), edge_col);
                        surf.fill_rect(Rect::from_xywh(dx - 1, mid_y, 2, (dy - mid_y).max(1)), edge_col);
                        surf.fill_rect(Rect::from_xywh(dx - 4, dy - 4, 8, 2), edge_col);
                        surf.fill_rect(Rect::from_xywh(dx - 2, dy - 2, 4, 2), edge_col);
                    }
                }
            }
        }

        // Draw DAG task cards
        for (i, t) in s.tasks.iter().take(VISIBLE_TASKS).enumerate() {
            let r = layout::dag_task_card_rect(i);
            let sel = i == self.ctrl.selected_task;
            let hov = self.hover == Some(UiTarget::DagTaskCard(i));
            let (st_bg, st_fg) = task_status_colors(t.status);
            let bg = if sel {
                blend(c(p.inset), st_fg, 1, 6)
            } else if hov {
                blend(c(p.inset), c(p.raised), 1, 2)
            } else {
                c(p.inset)
            };
            surf.fill_rounded_rect(r, 6, bg);
            surf.draw_rounded_outline(r, 6, if sel { st_fg } else { c(p.line) });
            surf.fill_rect(Rect::from_xywh(r.left, r.top + 4, 4, r.height() - 8), st_fg);

            self.draw_pill(surf, Rect::from_xywh(r.left + 10, r.top + 8, 46, 18), st_bg, st_fg, t.status.tag(), 10);
            let hdr = format!("{} · Stage {}", t.id, t.stage);
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, r.left + 62, r.top + 10, &hdr, c(p.text), r);

            let lane_prof = s
                .lanes
                .iter()
                .find(|l| l.id == t.lane_id)
                .map(|l| (l.name.as_str(), l.profile))
                .unwrap_or(("lane", ModelProfile::CodexFast));
            let pr_col = profile_color(lane_prof.1);
            let pr_r = Rect::from_xywh(r.right - 92, r.top + 7, 84, 18);
            self.draw_pill(surf, pr_r, blend(c(p.surface), pr_col, 1, 5), pr_col, lane_prof.1.short_label(), 9);

            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                r.left + 12,
                r.top + 34,
                &fit_text(Weight::Bold, 11, &t.title, r.width() - 22),
                c(p.text),
                r,
            );
            let dep_s = if t.depends_on.is_empty() {
                format!("lane: {} ({}) · root", t.lane_id, lane_prof.0)
            } else {
                format!("lane: {} · after [{}]", t.lane_id, t.depends_on.join(","))
            };
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 12, r.top + 54, &fit_text(Weight::Regular, 10, &dep_s, r.width() - 22), c(p.muted), r);
            let gate_s = format!("Gate: {}", t.gate_cmd);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 12, r.top + 72, &fit_text(Weight::Regular, 10, &gate_s, r.width() - 22), COL_TEAL, r);
        }

        // Lower DAG Progress & Stage Gate Telemetry Deck when <= 6 tasks
        if s.tasks.len() <= 6 {
            let deck = Rect::from_xywh(26, 472, 566, 116);
            surf.fill_rounded_rect(deck, 6, c(p.inset));
            surf.draw_rounded_outline(deck, 6, c(p.line));
            let done_n = s.done_task_count();
            let tot_n = s.tasks.len().max(1);
            let pct = ((done_n * 100) / tot_n) as i32;
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                11,
                deck.left + 12,
                deck.top + 10,
                &format!("ULTRAWORK PIPELINE PROGRESS — {done_n}/{tot_n} ({pct}%)"),
                COL_VIOLET,
                deck,
            );
            let pbar = Rect::from_xywh(deck.left + 12, deck.top + 32, deck.width() - 24, 10);
            surf.fill_rounded_rect(pbar, 4, c(p.surface));
            let fw = (pbar.width() * pct / 100).max(0);
            if fw > 0 {
                surf.fill_rounded_rect(Rect::from_xywh(pbar.left, pbar.top, fw, pbar.height()), 4, COL_EMERALD);
            }
            for stg in 0..3u8 {
                let st_tot = s.tasks.iter().filter(|t| t.stage == stg).count();
                let st_done = s.tasks.iter().filter(|t| t.stage == stg && t.status == TaskStatus::Done).count();
                let sr = Rect::from_xywh(deck.left + 12 + (stg as i32) * 184, deck.top + 54, 174, 48);
                let acc = if st_tot > 0 && st_done == st_tot { COL_EMERALD } else if st_done > 0 { COL_AMBER } else { COL_SKY };
                surf.fill_rounded_rect(sr, 5, blend(c(p.surface), acc, 1, 9));
                surf.draw_rounded_outline(sr, 5, blend(c(p.line), acc, 1, 2));
                let sname = match stg { 0 => "Stage 0: Plan & ABI", 1 => "Stage 1: Parallel Dev", _ => "Stage 2: QA & Merge" };
                fonts::draw_text(surf, &self.font, Weight::Bold, 10, sr.left + 8, sr.top + 8, sname, acc, sr);
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, sr.left + 8, sr.top + 26, &format!("{st_done}/{st_tot} gates passed"), c(p.text), sr);
            }
        }

        // Right inspector panel
        let insp = layout::dag_inspector_panel();
        surf.fill_rounded_rect(insp, 5, c(p.inset));
        surf.draw_rounded_outline(insp, 5, c(p.line));
        let mut y = insp.top + 10;
        if let Some(t) = s.tasks.get(self.ctrl.selected_task) {
            fonts::draw_text(surf, &self.font, Weight::Bold, 12, insp.left + 10, y, &fit_text(Weight::Bold, 12, &format!("{} — {}", t.id, t.title), insp.width() - 20), COL_VIOLET, insp);
            y += 24;
            let info_lines = [
                format!("Status     : {}", t.status.name()),
                format!("Stage      : Stage {}", t.stage),
                format!("Owner Lane : {}", t.lane_id),
                format!("Depends On : {}", if t.depends_on.is_empty() { String::from("(root)") } else { t.depends_on.join(", ") }),
                format!("Gate Check : {}", t.gate_cmd),
                format!("Tokens Used: {}", t.tokens_used),
            ];
            for ln in &info_lines {
                fonts::draw_text(surf, &self.font, Weight::Regular, 11, insp.left + 10, y, &fit_text(Weight::Regular, 11, ln, insp.width() - 20), c(p.text), insp);
                y += 20;
            }
        }
        y += 10;
        surf.fill_rect(Rect::from_xywh(insp.left + 10, y, insp.width() - 20, 1), c(p.line));
        y += 10;
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, insp.left + 10, y, "OmO Multi-Model Routing Matrix", COL_SKY, insp);
        y += 22;
        for l in s.lanes.iter().take(6) {
            let ln = format!("{:<10} -> {}", l.name, l.profile.profile_id());
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, insp.left + 10, y, &fit_text(Weight::Regular, 10, &ln, insp.width() - 20), profile_color(l.profile), insp);
            y += 18;
        }
        y += 8;
        let lg = format!("LoopGuard: max {} strikes · Budget: {}/{}", crate::model::MAX_LOOP_STRIKES, s.total_tokens(), s.token_budget);
        fonts::draw_text(surf, &self.font, Weight::Regular, 10, insp.left + 10, y, &fit_text(Weight::Regular, 10, &lg, insp.width() - 20), COL_EMERALD, insp);

        let d_lbls = if ko { ["UltraWork 1스텝 ▶", "DAG 체크포인트"] } else { ["UltraWork Step ▶", "Save Checkpoint"] };
        self.draw_btn(surf, p, layout::dag_footer_btn(0), d_lbls[0], true, self.hover == Some(UiTarget::DagFooter(0)), COL_VIOLET);
        self.draw_btn(surf, p, layout::dag_footer_btn(1), d_lbls[1], false, self.hover == Some(UiTarget::DagFooter(1)), COL_EMERALD);
    }

    fn draw_tab_agentbus(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;
        self.draw_pane_frame(
            surf,
            p,
            LEFT_MAIN,
            if ko { "fmos-bus 연결 상태 & 피어 목록" } else { "fmos-bus Status & Peer Roster" },
            if s.bus_online { "ONLINE" } else { "LOCAL" },
            COL_TEAL,
        );
        self.draw_pane_frame(
            surf,
            p,
            RIGHT_MAIN,
            if ko { "실시간 에이전트 버스 메시지 스트림" } else { "Live Agent-to-Agent Bus Stream" },
            &format!("{} msgs", s.messages.len()),
            COL_SKY,
        );

        let bc = layout::bus_status_card();
        surf.fill_rounded_rect(bc, 5, c(p.inset));
        surf.draw_rounded_outline(bc, 5, if s.bus_online { COL_EMERALD } else { COL_TEAL });
        let mode_lbl = if s.bus_online { "FMOS-BUS LIVE CONNECTED" } else { "IN-GUEST SANDBOX BUS READY" };
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, bc.left + 10, bc.top + 10, mode_lbl, if s.bus_online { COL_EMERALD } else { COL_TEAL }, bc);
        let b_lines = [
            format!("Identity : {}", s.bus_identity),
            format!("Binary   : /bin/fmos-bus.elf (FD 10 inherit)"),
            format!("Topic    : {}", BUS_TOPICS[self.ctrl.bus_topic_idx % BUS_TOPICS.len()]),
            format!("CLI Ctrl : agentherd bus send <to> <topic> <body>"),
            format!("MCP Ctrl : fmos-bus ui-act --wid W --node N"),
        ];
        for (i, ln) in b_lines.iter().enumerate() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, bc.left + 10, bc.top + 32 + (i as i32) * 18, &fit_text(Weight::Regular, 10, ln, bc.width() - 20), c(p.text), bc);
        }

        let sel_p = self.ctrl.bus_target_idx % s.bus_peers.len().max(1);
        for (i, peer) in s.bus_peers.iter().take(8).enumerate() {
            let r = layout::bus_peer_btn(i);
            let sel = i == sel_p;
            let hov = self.hover == Some(UiTarget::BusPeer(i));
            let bg = if sel { blend(c(p.inset), COL_TEAL, 1, 5) } else if hov { c(p.raised) } else { c(p.inset) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, if sel { COL_TEAL } else { c(p.line) });
            let tag = if peer == "host" { "HOST" } else { "PEER" };
            let (tb, tf) = if peer == "host" { (COL_AMBER_BG, COL_AMBER) } else { (COL_SKY_BG, COL_SKY) };
            self.draw_pill(surf, Rect::from_xywh(r.left + 8, r.top + 8, 42, 18), tb, tf, tag, 9);
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, r.left + 58, r.top + 10, peer, c(p.text), r);
            if sel {
                fonts::draw_text(surf, &self.font, Weight::Bold, 10, r.right - 64, r.top + 11, "TARGET", COL_TEAL, r);
            }
        }
        // Lower-left AgentBus Protocol Quick Reference when <= 5 peers
        if s.bus_peers.len() <= 5 {
            let bp = Rect::from_xywh(22, 480, 396, 108);
            surf.fill_rounded_rect(bp, 5, c(p.inset));
            surf.draw_rounded_outline(bp, 5, c(p.line));
            fonts::draw_text(surf, &self.font, Weight::Bold, 10, bp.left + 10, bp.top + 8, "AGENTBUS WIRE CONTRACT (fmos-bus v2)", COL_TEAL, bp);
            let lines = [
                "task.delegate         -> assign DAG work to peer lane",
                "hitl.approve          -> unblock HITL-gated worker",
                "review.feedback       -> Orca diff notes -> owning lane",
                "harness.snapshot.save -> request host .fmsave VM freeze",
            ];
            for (i, ln) in lines.iter().enumerate() {
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, bp.left + 10, bp.top + 28 + (i as i32) * 19, &fit_text(Weight::Regular, 10, ln, bp.width() - 20), c(p.text), bp);
            }
        }

        let start = s.messages.len().saturating_sub(VISIBLE_MSGS);
        for (i, m) in s.messages[start..].iter().enumerate() {
            let r = layout::bus_msg_row(i);
            surf.fill_rounded_rect(r, 4, if i % 2 == 0 { c(p.inset) } else { blend(c(p.surface), c(p.inset), 1, 2) });
            let hdr = format!("#{} {} -> {} [{}]", m.seq, m.from, m.to, m.topic);
            let top_col = if m.topic.contains("hitl") { COL_ROSE } else if m.topic.contains("snapshot") { COL_AMBER } else if m.live_dispatched { COL_EMERALD } else { COL_SKY };
            fonts::draw_text(surf, &self.font, Weight::Bold, 10, r.left + 8, r.top + 4, &fit_text(Weight::Bold, 10, &hdr, r.width() - 72), top_col, r);
            let badge = if m.live_dispatched { "LIVE" } else { "LOCAL" };
            fonts::draw_text(surf, &self.font, Weight::Bold, 9, r.right - 44, r.top + 5, badge, if m.live_dispatched { COL_EMERALD } else { c(p.muted) }, r);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 8, r.top + 19, &fit_text(Weight::Regular, 10, &m.body, r.width() - 16), c(p.text), r);
        }

        let bf_lbls = if ko { ["fmos-bus 탐지", "토픽 전환", "호스트 .fmsave 요청"] } else { ["Probe fmos-bus", "Cycle Topic", "Request .fmsave"] };
        let bf_cols = [COL_TEAL, COL_VIOLET, COL_AMBER];
        for i in 0..3 {
            self.draw_btn(surf, p, layout::bus_footer_btn(i), bf_lbls[i], false, self.hover == Some(UiTarget::BusFooter(i)), bf_cols[i]);
        }
    }

    fn draw_tab_diff(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;
        self.draw_pane_frame(
            surf,
            p,
            LEFT_MAIN,
            if ko { "변경 파일 & 인라인 리뷰 메모 (Orca)" } else { "Workspace Patches & Inline Notes (Orca)" },
            &format!("{} files", s.diffs.len()),
            COL_AMBER,
        );
        let cur_path = s.diffs.get(self.ctrl.selected_diff_file).map(|d| d.path.as_str()).unwrap_or("");
        self.draw_pane_frame(
            surf,
            p,
            RIGHT_MAIN,
            &format!("Diff: {cur_path}"),
            if ko { "라인 클릭 → 메모 → 전송" } else { "Click line -> Annotate -> Send" },
            COL_SKY,
        );

        for (i, df) in s.diffs.iter().take(VISIBLE_DIFF_FILES).enumerate() {
            let r = layout::diff_file_rect(i);
            let sel = i == self.ctrl.selected_diff_file;
            let hov = self.hover == Some(UiTarget::DiffFile(i));
            let bg = if sel { blend(c(p.inset), COL_AMBER, 1, 6) } else if hov { c(p.raised) } else { c(p.inset) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, if sel { COL_AMBER } else { c(p.line) });
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, r.left + 10, r.top + 10, &fit_text(Weight::Bold, 11, &df.path, 250), c(p.text), r);
            let badge = if df.accepted { "ACCEPTED" } else { "REVIEW" };
            let (bb, bf) = if df.accepted { (COL_EMERALD_BG, COL_EMERALD) } else { (COL_AMBER_BG, COL_AMBER) };
            self.draw_pill(surf, Rect::from_xywh(r.right - 76, r.top + 8, 66, 18), bb, bf, badge, 9);
            let note_cnt = df.lines.iter().filter(|l| l.note.is_some()).count();
            let sub = format!("lane {} · +{} -{} · {} notes", df.lane_id, df.additions, df.deletions, note_cnt);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 10, r.top + 34, &sub, c(p.muted), r);
        }

        // Review Queue & Patch Metrics Deck between diff files and selected line card
        if s.diffs.len() <= 2 {
            let qd = Rect::from_xywh(22, 282, 396, 130);
            surf.fill_rounded_rect(qd, 5, c(p.inset));
            surf.draw_rounded_outline(qd, 5, c(p.line));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                qd.left + 10,
                qd.top + 9,
                if ko { "ORCA 코드 리뷰 요약 & 피드백 큐" } else { "ORCA REVIEW QUEUE & WORKSPACE SUMMARY" },
                COL_SKY,
                qd,
            );
            let tot_add: u32 = s.diffs.iter().map(|d| d.additions).sum();
            let tot_del: u32 = s.diffs.iter().map(|d| d.deletions).sum();
            let pending_n: usize = s.diffs.iter().flat_map(|d| d.lines.iter()).filter(|l| l.note.is_some() && !l.note_sent).count();
            let sent_n: usize = s.diffs.iter().flat_map(|d| d.lines.iter()).filter(|l| l.note_sent).count();
            let acc_n = s.diffs.iter().filter(|d| d.accepted).count();
            self.draw_pill(surf, Rect::from_xywh(qd.left + 10, qd.top + 30, 82, 22), COL_EMERALD_BG, COL_EMERALD, &format!("+{tot_add} add"), 10);
            self.draw_pill(surf, Rect::from_xywh(qd.left + 98, qd.top + 30, 82, 22), COL_ROSE_BG, COL_ROSE, &format!("-{tot_del} del"), 10);
            self.draw_pill(surf, Rect::from_xywh(qd.left + 186, qd.top + 30, 96, 22), COL_AMBER_BG, COL_AMBER, &format!("{pending_n} pending"), 10);
            self.draw_pill(surf, Rect::from_xywh(qd.left + 288, qd.top + 30, 96, 22), COL_SKY_BG, COL_SKY, &format!("{sent_n} sent"), 10);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, qd.left + 10, qd.top + 64, &format!("Accepted Patches : {acc_n}/{} files", s.diffs.len()), c(p.text), qd);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, qd.left + 10, qd.top + 84, "Feedback Channel : fmos-bus review.feedback -> owning lane", COL_TEAL, qd);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, qd.left + 10, qd.top + 104, "Flow: Click diff line -> type critique -> Send -> Agent wakes", c(p.muted), qd);
        }

        // Selected line review card on left bottom
        let sum = layout::diff_review_summary();
        surf.fill_rounded_rect(sum, 5, c(p.inset));
        surf.draw_rounded_outline(sum, 5, c(p.line));
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, sum.left + 10, sum.top + 10, if ko { "선택 라인 Orca 리뷰 카드" } else { "Selected Line Orca Review Card" }, COL_AMBER, sum);
        if let Some(df) = s.diffs.get(self.ctrl.selected_diff_file) {
            if let Some(dl) = df.lines.get(self.ctrl.selected_diff_line) {
                fonts::draw_text(surf, &self.font, Weight::Bold, 10, sum.left + 10, sum.top + 32, &format!("{}:L{} (owner: {})", df.path, dl.line_no, df.lane_id), COL_SKY, sum);
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, sum.left + 10, sum.top + 52, &fit_text(Weight::Regular, 10, &dl.text, sum.width() - 20), c(p.text), sum);
                let note_txt = dl.note.as_deref().unwrap_or("(No review note — type above and click + Line Note)");
                let ncol = if dl.note_sent { COL_EMERALD } else if dl.note.is_some() { COL_AMBER } else { c(p.muted) };
                fonts::draw_text(surf, &self.font, Weight::Bold, 11, sum.left + 10, sum.top + 80, &fit_text(Weight::Bold, 11, note_txt, sum.width() - 20), ncol, sum);
                let state_s = if dl.note_sent {
                    "Status: Sent to owning agent via fmos-bus"
                } else if dl.note.is_some() {
                    "Status: Queued — click 'Send -> Agent' to dispatch"
                } else {
                    "Tip: Annotate line -> Send -> Agent wakes lane"
                };
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, sum.left + 10, sum.top + 112, &fit_text(Weight::Regular, 10, state_s, sum.width() - 20), c(p.muted), sum);
            }
        }

        // Diff lines on right
        if let Some(df) = s.diffs.get(self.ctrl.selected_diff_file) {
            for (i, dl) in df.lines.iter().take(VISIBLE_DIFF_LINES).enumerate() {
                let r = layout::diff_line_rect(i);
                let sel = i == self.ctrl.selected_diff_line;
                let base_bg = match dl.kind {
                    DiffKind::Add => blend(c(p.inset), COL_EMERALD, 1, 7),
                    DiffKind::Del => blend(c(p.inset), COL_ROSE, 1, 7),
                    DiffKind::Hunk => blend(c(p.inset), COL_SKY, 1, 8),
                    DiffKind::Context => c(p.inset),
                };
                surf.fill_rounded_rect(r, 4, base_bg);
                if sel {
                    surf.draw_rounded_outline(r, 4, COL_AMBER);
                    surf.fill_rect(Rect::from_xywh(r.left, r.top + 2, 3, r.height() - 4), COL_AMBER);
                }
                let lno = format!("{:>3}", dl.line_no);
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 8, r.top + 10, &lno, c(p.muted), r);
                let fg = match dl.kind {
                    DiffKind::Add => COL_EMERALD,
                    DiffKind::Del => COL_ROSE,
                    DiffKind::Hunk => COL_SKY,
                    DiffKind::Context => c(p.text),
                };
                let max_code_w = if dl.note.is_some() { r.width() - 104 } else { r.width() - 46 };
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 36, r.top + 10, &fit_text(Weight::Regular, 10, &dl.text, max_code_w), fg, r);
                if dl.note.is_some() {
                    let (nb, nf, nt) = if dl.note_sent {
                        (COL_EMERALD_BG, COL_EMERALD, "SENT")
                    } else {
                        (COL_AMBER_BG, COL_AMBER, "NOTE")
                    };
                    self.draw_pill(surf, Rect::from_xywh(r.right - 52, r.top + 8, 44, 18), nb, nf, nt, 9);
                }
            }
        }

        let df_lbls = if ko { ["+ 라인 메모", "리뷰 -> 에이전트 전송", "패치 승인 토글"] } else { ["+ Add Line Note", "Send Review -> Agent", "Toggle Accept"] };
        let df_cols = [COL_AMBER, COL_SKY, COL_EMERALD];
        for i in 0..3 {
            self.draw_btn(surf, p, layout::diff_footer_btn(i), df_lbls[i], false, self.hover == Some(UiTarget::DiffFooter(i)), df_cols[i]);
        }
    }

    fn draw_tab_timemachine(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        let ko = self.ctrl.korean;
        let s = &self.ctrl.swarm;
        self.draw_pane_frame(
            surf,
            p,
            LEFT_MAIN,
            if ko { "fmonto v1.0 체크포인트 · 분기 타임라인" } else { "fmonto v1.0 Checkpoint & Fork Timeline" },
            &format!("{} saved", s.checkpoints.len()),
            COL_EMERALD,
        );
        self.draw_pane_frame(
            surf,
            p,
            RIGHT_MAIN,
            if ko { "2단계 저장·복원 (Tier-1 fmonto + Tier-2 .fmsave)" } else { "2-Tier Save/Restore (Tier-1 fmonto + Tier-2 .fmsave)" },
            &format!("branch: {}", s.active_branch),
            COL_VIOLET,
        );

        let start = s.checkpoints.len().saturating_sub(VISIBLE_CPS);
        for (i, cp) in s.checkpoints[start..].iter().enumerate() {
            let abs = start + i;
            let r = layout::cp_row_rect(i);
            let sel = abs == self.ctrl.selected_cp;
            let is_active = cp.id == s.active_checkpoint;
            let hov = self.hover == Some(UiTarget::CpRow(i));
            let acc = if is_active { COL_EMERALD } else if cp.branch != "main" { COL_VIOLET } else { COL_SKY };
            let bg = if sel { blend(c(p.inset), acc, 1, 6) } else if hov { c(p.raised) } else { c(p.inset) };
            surf.fill_rounded_rect(r, 5, bg);
            surf.draw_rounded_outline(r, 5, if sel { acc } else { c(p.line) });
            // Timeline node dot + vertical spine
            surf.fill_rounded_rect(Rect::from_xywh(r.left + 10, r.top + 18, 10, 10), 5, acc);
            if i + 1 < s.checkpoints[start..].len() {
                surf.fill_rect(Rect::from_xywh(r.left + 14, r.top + 28, 2, 26), c(p.line));
            }
            fonts::draw_text(surf, &self.font, Weight::Bold, 11, r.left + 28, r.top + 8, &fit_text(Weight::Bold, 11, &cp.name, 140), c(p.text), r);
            if is_active {
                self.draw_pill(surf, Rect::from_xywh(r.right - 146, r.top + 7, 48, 18), COL_EMERALD_BG, COL_EMERALD, "HEAD", 9);
            }
            self.draw_pill(surf, Rect::from_xywh(r.right - 92, r.top + 7, 84, 18), blend(c(p.surface), acc, 1, 5), acc, &cp.branch, 9);
            let sub = format!("DAG {}/{} · {} tok · {}", cp.done_tasks, cp.total_tasks, cp.total_tokens, cp.note);
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, r.left + 28, r.top + 29, &fit_text(Weight::Regular, 10, &sub, r.width() - 38), c(p.muted), r);
        }

        // Lower-left TimeMachine Vault Summary when <= 5 checkpoints
        if s.checkpoints.len() <= 5 {
            let vd = Rect::from_xywh(22, 430, 396, 158);
            surf.fill_rounded_rect(vd, 5, c(p.inset));
            surf.draw_rounded_outline(vd, 5, c(p.line));
            fonts::draw_text(
                surf,
                &self.font,
                Weight::Bold,
                10,
                vd.left + 10,
                vd.top + 9,
                if ko { "저장소 볼트 요약 (fmonto v1.0)" } else { "FMONTO VAULT & RECOVERY SUMMARY" },
                COL_EMERALD,
                vd,
            );
            let v_lines = [
                format!("Active HEAD   : {}", s.active_checkpoint),
                format!("Active Branch : {}  (total {} snapshots)", s.active_branch, s.checkpoints.len()),
                String::from("Persistence   : Dual .FM0/.FM1 + atomic log compaction"),
                String::from("CLI Restore   : agentherd checkpoint restore <name>"),
                String::from("CLI Fork      : agentherd checkpoint fork <branch>"),
                String::from("Portable File : agentherd export / import (.herd)"),
            ];
            for (i, ln) in v_lines.iter().enumerate() {
                let col = if i == 0 { COL_EMERALD } else if i == 1 { COL_VIOLET } else { c(p.text) };
                fonts::draw_text(surf, &self.font, Weight::Regular, 10, vd.left + 10, vd.top + 30 + (i as i32) * 20, &fit_text(Weight::Regular, 10, ln, vd.width() - 20), col, vd);
            }
        }

        // Right Tier-1 detail card
        let det = layout::tm_detail_card();
        surf.fill_rounded_rect(det, 5, c(p.inset));
        surf.draw_rounded_outline(det, 5, COL_EMERALD);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, det.left + 12, det.top + 10, "TIER 1 — Embedded fmonto v1.0 Crash-Safe Store (.FM0/.FM1)", COL_EMERALD, det);
        let st_info = match self.ctrl.stats() {
            Some(st) => format!("v{}.0 · {} · {} blk · {} slabs", st.format_version, format_commit_short(st.last_commit), st.image_blocks, st.cache_slabs_allocated),
            None => String::from("Store closed"),
        };
        let crc_s = match self.ctrl.last_verify_ok {
            Some(true) => format!("CRC32C PASS ({} blocks verified)", self.ctrl.last_verified_blocks),
            Some(false) => String::from("CRC32C FAIL"),
            None => String::from("CRC32C Ready (click Verify CRC)"),
        };
        let cp_lines = if let Some(cp) = s.checkpoints.get(self.ctrl.selected_cp) {
            [
                format!("Checkpoint ID : {}", cp.id),
                format!("Name / Branch : {}  [branch={}]", cp.name, cp.branch),
                format!("Parent Lineage: {} (herd:forkedFrom)", if cp.parent_id.is_empty() { "(root)" } else { &cp.parent_id }),
                format!("Swarm State   : {} lanes · DAG {}/{} · {} tok", cp.lane_count, cp.done_tasks, cp.total_tasks, cp.total_tokens),
                format!("Engine Health : {st_info}"),
                format!("Integrity     : {crc_s}"),
                format!("Store Path    : {}", self.ctrl.db_path),
                format!("Bundle File   : /home/.appdata/agentherd/swarm_bundle.herd"),
            ]
        } else {
            [
                String::from("No checkpoints yet"),
                String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(),
            ]
        };
        for (i, ln) in cp_lines.iter().enumerate() {
            if ln.is_empty() {
                continue;
            }
            let col = if i == 5 && self.ctrl.last_verify_ok == Some(true) { COL_EMERALD } else if i == 2 { COL_VIOLET } else { c(p.text) };
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, det.left + 12, det.top + 34 + (i as i32) * 23, &fit_text(Weight::Regular, 10, ln, det.width() - 24), col, det);
        }

        // Right Tier-2 .fmsave host bridge card
        let t2 = layout::tm_tier2_card();
        surf.fill_rounded_rect(t2, 5, c(p.inset));
        surf.draw_rounded_outline(t2, 5, COL_VIOLET);
        fonts::draw_text(surf, &self.font, Weight::Bold, 11, t2.left + 12, t2.top + 10, "TIER 2 — Host Player .fmsave CoW VM Freeze Bridge", COL_VIOLET, t2);
        let fmsave_ref = s
            .checkpoints
            .get(self.ctrl.selected_cp)
            .map(|c| if c.tier2_fmsave_ref.is_empty() { "(not linked yet)" } else { c.tier2_fmsave_ref.as_str() })
            .unwrap_or("(none)");
        let t2_lines = [
            format!("Linked Snapshot : {fmsave_ref}"),
            String::from("Wire Protocol   : fmos-bus send host harness.snapshot.save"),
            String::from("Host Recovery   : sandbox_list_saves / resume_path (.fmsave)"),
            String::from("CLI One-Liner   : agentherd host-snapshot pre-release"),
            String::from("Zero-Secret Safe: PrewarmPool strips secrets before CoW clone"),
        ];
        for (i, ln) in t2_lines.iter().enumerate() {
            fonts::draw_text(surf, &self.font, Weight::Regular, 10, t2.left + 12, t2.top + 34 + (i as i32) * 21, &fit_text(Weight::Regular, 10, ln, t2.width() - 24), if i == 0 { COL_AMBER } else { c(p.text) }, t2);
        }

        let tm_lbls = if ko { ["선택 체크포인트 복원", "새 브랜치 분기", "번들 가져오기 (.herd)"] } else { ["Restore Checkpoint", "Fork New Branch", "Import Bundle (.herd)"] };
        let tm_cols = [COL_SKY, COL_VIOLET, COL_AMBER];
        for i in 0..3 {
            self.draw_btn(surf, p, layout::tm_footer_btn(i), tm_lbls[i], false, self.hover == Some(UiTarget::TmFooter(i)), tm_cols[i]);
        }
    }

    fn draw_status_bar(&self, surf: &mut SurfaceMut<'_>, p: &gui_core::appearance::Palette) {
        surf.fill_rounded_rect(STATUS_RECT, 5, c(p.raised));
        surf.draw_rounded_outline(STATUS_RECT, 5, c(p.line));
        let dot = if self.ctrl.status_alert { COL_ROSE } else { COL_EMERALD };
        surf.fill_rounded_rect(Rect::from_xywh(STATUS_RECT.left + 8, STATUS_RECT.top + 9, 8, 8), 4, dot);

        let lr = Rect::from_xywh(STATUS_RECT.left + 22, STATUS_RECT.top + 3, 560, 20);
        let rr = Rect::from_xywh(STATUS_RECT.left + 588, STATUS_RECT.top + 3, 334, 20);
        fonts::draw_text(
            surf,
            &self.font,
            Weight::Regular,
            11,
            lr.left,
            STATUS_RECT.top + 7,
            &fit_text(Weight::Regular, 11, &self.ctrl.status, lr.width()),
            if self.ctrl.status_alert { COL_ROSE } else { c(p.text) },
            lr,
        );
        let r_txt = format!(
            "Keys 1-5 · Ctrl+S Save · Ctrl+U Step · {}",
            self.ctrl.swarm.active_checkpoint
        );
        let rs = fit_text(Weight::Regular, 10, &r_txt, rr.width());
        let rw = fonts::text_width(Weight::Regular, 10, &rs);
        fonts::draw_text(surf, &self.font, Weight::Regular, 10, rr.right - rw, STATUS_RECT.top + 8, &rs, c(p.muted), rr);
    }

    fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, publish_sem: bool) {
        let theme = desktop_theme();
        let p = theme.palette();
        let title = if self.ctrl.korean {
            "AgentHerd — 멀티에이전트 하네스 콕핏 (OmO · Orca · Herdr · fmos-bus)"
        } else {
            "AgentHerd — Multi-Agent Harness Cockpit (OmO · Orca · Herdr · fmos-bus)"
        };
        {
            let mut surf = client.surface_mut(win);
            widgets::draw_window_frame(&mut surf, &self.font, title, win.active, true);
            self.draw_header_and_toolbar(&mut surf, p);
            match self.ctrl.active_tab {
                WorkspaceTab::Cockpit => self.draw_tab_cockpit(&mut surf, p),
                WorkspaceTab::UltraWork => self.draw_tab_ultrawork(&mut surf, p),
                WorkspaceTab::AgentBus => self.draw_tab_agentbus(&mut surf, p),
                WorkspaceTab::DiffReview => self.draw_tab_diff(&mut surf, p),
                WorkspaceTab::TimeMachine => self.draw_tab_timemachine(&mut surf, p),
            }
            self.draw_status_bar(&mut surf, p);
        }
        let _ = client.commit_full(win);
        if publish_sem {
            self.publish_semantic(client, win);
        }
    }

    fn handle_click(&mut self, target: UiTarget) {
        if target != UiTarget::InputBar {
            self.flush_ime();
            self.ctrl.input_focused = false;
        }
        let ts = now_ms();
        match target {
            UiTarget::NavTab(i) => {
                self.ctrl.active_tab = WorkspaceTab::from_index(i);
                self.ctrl.status = format!("View: {}", self.ctrl.active_tab.label(self.ctrl.korean));
                self.ctrl.status_alert = false;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_NAV_TAB_BASE + i as u32,
                    "tab",
                    semantic::tab_slug(self.ctrl.active_tab),
                    "click",
                );
            }
            UiTarget::QuickSave => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_QUICK_SAVE, "invoke", "quick_save", "click");
                let nm = if self.ctrl.input_text.trim().is_empty() {
                    String::from("quick-save")
                } else {
                    self.ctrl.input_text.clone()
                };
                let _ = self.ctrl.save_checkpoint(&nm, "Quick toolbar checkpoint");
            }
            UiTarget::ActionBtn(i) => {
                let (labels, _, _) = semantic::action_labels_for_tab(self.ctrl.active_tab);
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_ACTION_BASE + i as u32,
                    "invoke",
                    labels.get(i).copied().unwrap_or("action"),
                    "click",
                );
                semantic::run_action_button(&mut self.ctrl, &mut self.bridge, i);
            }
            UiTarget::InputBar => {
                self.ctrl.input_focused = true;
                self.ctrl.sem_log.log_human(ts, semantic::NID_INPUT_BAR, "focus", "input_bar", "click");
            }
            UiTarget::InputSubmit => {
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_INPUT_SUBMIT,
                    "invoke",
                    semantic::tab_slug(self.ctrl.active_tab),
                    "submit",
                );
                semantic::submit_input_for_tab(&mut self.ctrl, &mut self.bridge);
            }
            UiTarget::LaneCard(i) => {
                self.ctrl.selected_lane = i;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_LANE_BASE + i as u32,
                    "select",
                    "lane",
                    &format!("idx={i}"),
                );
            }
            UiTarget::LaneFooter(0) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_LANE_FOOTER_BASE, "invoke", "lane.approve", "click");
                self.ctrl.approve_selected_hitl(&mut self.bridge);
            }
            UiTarget::LaneFooter(1) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_LANE_FOOTER_BASE + 1, "invoke", "dag.step", "click");
                self.ctrl.run_ultrawork_step();
            }
            UiTarget::LaneFooter(_) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_LANE_FOOTER_BASE + 2, "invoke", "bus.probe", "click");
                self.ctrl.probe_fmos_bus(&mut self.bridge);
            }
            UiTarget::DagTaskCard(i) => {
                self.ctrl.selected_task = i;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_TASK_BASE + i as u32,
                    "select",
                    "dag.task",
                    &format!("idx={i}"),
                );
            }
            UiTarget::DagFooter(0) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_DAG_FOOTER_BASE, "invoke", "dag.step", "click");
                self.ctrl.run_ultrawork_step();
            }
            UiTarget::DagFooter(_) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_DAG_FOOTER_BASE + 1, "invoke", "tm.save", "click");
                let _ = self.ctrl.save_checkpoint("dag-snap", "UltraWork checkpoint");
            }
            UiTarget::BusPeer(i) => {
                self.ctrl.bus_target_idx = i;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_BUS_PEER_BASE + i as u32,
                    "select",
                    "bus.peer",
                    &format!("idx={i}"),
                );
            }
            UiTarget::BusFooter(0) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_BUS_FOOTER_BASE, "invoke", "bus.probe", "click");
                self.ctrl.probe_fmos_bus(&mut self.bridge);
            }
            UiTarget::BusFooter(1) => {
                self.ctrl.bus_topic_idx = (self.ctrl.bus_topic_idx + 1) % BUS_TOPICS.len();
                let topic = BUS_TOPICS[self.ctrl.bus_topic_idx];
                self.ctrl.status = format!("Bus topic -> {topic}");
                self.ctrl.sem_log.log_human(ts, semantic::NID_BUS_FOOTER_BASE + 1, "invoke", "bus.topic", topic);
            }
            UiTarget::BusFooter(_) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_BUS_FOOTER_BASE + 2, "invoke", "bus.export_host", "click");
                self.ctrl.request_host_fmsave(&mut self.bridge, None);
            }
            UiTarget::DiffFile(i) => {
                self.ctrl.selected_diff_file = i;
                self.ctrl.selected_diff_line = 0;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_DIFF_FILE_BASE + i as u32,
                    "select",
                    "diff.file",
                    &format!("idx={i}"),
                );
            }
            UiTarget::DiffLine(i) => {
                self.ctrl.selected_diff_line = i;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_DIFF_LINE_BASE + i as u32,
                    "select",
                    "diff.line",
                    &format!("idx={i}"),
                );
            }
            UiTarget::DiffFooter(0) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_DIFF_FOOTER_BASE, "invoke", "diff.annotate", "click");
                self.ctrl.annotate_selected_diff_line(None);
            }
            UiTarget::DiffFooter(1) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_DIFF_FOOTER_BASE + 1, "invoke", "diff.send_review", "click");
                self.ctrl.send_review_notes_to_agent(&mut self.bridge);
            }
            UiTarget::DiffFooter(_) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_DIFF_FOOTER_BASE + 2, "toggle", "diff.accept", "click");
                self.ctrl.accept_selected_diff();
            }
            UiTarget::CpRow(i) => {
                let start = self.ctrl.swarm.checkpoints.len().saturating_sub(VISIBLE_CPS);
                self.ctrl.selected_cp = start + i;
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_CP_BASE + i as u32,
                    "select",
                    "tm.cp",
                    &format!("idx={}", self.ctrl.selected_cp),
                );
            }
            UiTarget::TmFooter(0) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_TM_FOOTER_BASE, "invoke", "tm.restore", "click");
                self.ctrl.restore_selected_checkpoint();
            }
            UiTarget::TmFooter(1) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_TM_FOOTER_BASE + 1, "invoke", "tm.fork", "click");
                let br = if self.ctrl.input_text.trim().is_empty() { None } else { Some(self.ctrl.input_text.clone()) };
                let _ = self.ctrl.fork_from_selected(br.as_deref());
                self.ctrl.input_text.clear();
            }
            UiTarget::TmFooter(_) => {
                self.ctrl.sem_log.log_human(ts, semantic::NID_TM_FOOTER_BASE + 2, "invoke", "tm.import", "click");
                let _ = self.ctrl.import_bundle(&self.bridge, None);
            }
        }
    }

    fn handle_key(&mut self, vk: u16, mods: u32, input: u32) -> bool {
        let ts = now_ms();
        if (mods & MOD_CTRL) != 0 {
            if let Some(ch) = uitk::vk_to_ascii(vk, 0) {
                match ch.to_ascii_lowercase() {
                    b's' => {
                        self.flush_ime();
                        self.ctrl.sem_log.log_human(ts, semantic::NID_QUICK_SAVE, "shortcut", "ctrl+s", "save");
                        let _ = self.ctrl.save_checkpoint("ctrl-s", "Shortcut Ctrl+S checkpoint");
                        return true;
                    }
                    b'u' => {
                        self.flush_ime();
                        self.ctrl.sem_log.log_human(ts, semantic::NID_DAG_FOOTER_BASE, "shortcut", "ctrl+u", "dag.step");
                        self.ctrl.run_ultrawork_step();
                        return true;
                    }
                    b'r' => {
                        self.flush_ime();
                        self.ctrl.sem_log.log_human(ts, semantic::NID_TM_FOOTER_BASE, "shortcut", "ctrl+r", "tm.restore");
                        self.ctrl.restore_selected_checkpoint();
                        return true;
                    }
                    _ => {}
                }
            }
        }
        if !self.ctrl.input_focused {
            if let Some(ch) = uitk::vk_to_ascii(vk, 0) {
                if (b'1'..=b'5').contains(&ch) {
                    let idx = (ch - b'1') as usize;
                    self.ctrl.active_tab = WorkspaceTab::from_index(idx);
                    self.ctrl.sem_log.log_human(
                        ts,
                        semantic::NID_NAV_TAB_BASE + idx as u32,
                        "tab",
                        semantic::tab_slug(self.ctrl.active_tab),
                        "key",
                    );
                    return true;
                }
            }
        }
        match vk {
            VK_ESCAPE => {
                self.flush_ime();
                self.ctrl.input_focused = false;
                self.ctrl.input_text.clear();
                true
            }
            VK_RETURN => {
                self.flush_ime();
                self.ctrl.sem_log.log_human(
                    ts,
                    semantic::NID_INPUT_SUBMIT,
                    "submit",
                    semantic::tab_slug(self.ctrl.active_tab),
                    "key",
                );
                semantic::submit_input_for_tab(&mut self.ctrl, &mut self.bridge);
                true
            }
            VK_UP => {
                self.move_list(-1);
                true
            }
            VK_DOWN => {
                self.move_list(1);
                true
            }
            VK_BACK => {
                self.ctrl.input_focused = true;
                self.ime.sync(&mut self.ctrl.input_text, input);
                self.ime.backspace(&mut self.ctrl.input_text);
                true
            }
            _ => {
                self.ctrl.input_focused = true;
                self.ime.sync(&mut self.ctrl.input_text, input);
                matches!(self.ime.key(&mut self.ctrl.input_text, vk, mods, 160), Some(true))
            }
        }
    }

    fn move_list(&mut self, delta: i32) {
        self.ctrl.scroll_active_list(delta);
        self.ctrl.sem_log.log_human(
            now_ms(),
            0,
            "scroll",
            semantic::tab_slug(self.ctrl.active_tab),
            if delta < 0 { "up" } else { "down" },
        );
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
        "AgentHerd",
    ) else {
        return 2;
    };

    let mut app = Box::new(App::new());
    app.draw(&mut client, &mut win, true);
    let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
    let mut last_pos = (win.x, win.y);

    loop {
        let mut redraw = false;
        let mut pub_sem = false;

        for ev in client.drain_events() {
            client.apply_event_to_window(&mut win, &ev);
            if client.handle_caption_minimize(&win, &ev, false) {
                continue;
            }
            match ev {
                UiEvent::Disconnected => {
                    app.ctrl.close_store();
                    return 0;
                }
                UiEvent::CloseRequest(_) => {
                    app.ctrl.sem_log.record(
                        now_ms(),
                        0,
                        0,
                        app_semantic::LogKind::Lifecycle,
                        app_semantic::LogLevel::Info,
                        app_semantic::LogActor::Human,
                        false,
                        true,
                        "app.close",
                        "agentherd",
                        "close_request",
                    );
                    let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
                    app.ctrl.close_store();
                    let _ = client.destroy_window(win.wid);
                    return 0;
                }
                UiEvent::Activate { .. } | UiEvent::Focus { .. } | UiEvent::ThemeChanged(_) => {
                    if !win.focused {
                        app.win_drag = None;
                    }
                    redraw = true;
                    pub_sem = true;
                }
                UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                    if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                        app.ctrl.sem_log.record(
                            now_ms(),
                            0,
                            0,
                            app_semantic::LogKind::Lifecycle,
                            app_semantic::LogLevel::Info,
                            app_semantic::LogActor::Human,
                            false,
                            true,
                            "app.close",
                            "agentherd",
                            "alt_f4",
                        );
                        let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
                        app.ctrl.close_store();
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    if app.handle_key(k.vk, k.modifiers, k.input) {
                        redraw = true;
                        pub_sem = true;
                    }
                }
                UiEvent::SemanticAct(act) => {
                    app.flush_ime();
                    let ts_ms = now_ms();
                    let tree = semantic::build_semantic_tree(&app.ctrl);
                    let mut log = core::mem::replace(
                        &mut app.ctrl.sem_log,
                        app_semantic::SemanticLogger::new("agentherd"),
                    );
                    let mutated = app_semantic::dispatch_semantic_act_logged(
                        act,
                        &win,
                        &mut client,
                        &mut log,
                        ts_ms,
                        Some(&tree),
                        |nid, action| {
                            let a = &mut *app;
                            semantic::handle_semantic_act(&mut a.ctrl, &mut a.bridge, nid, action)
                        },
                    );
                    let domain_log = core::mem::replace(&mut app.ctrl.sem_log, log);
                    semantic::merge_semantic_log(&mut app.ctrl.sem_log, &domain_log);
                    let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
                    if mutated {
                        redraw = true;
                        pub_sem = true;
                    }
                }
                UiEvent::Pointer(p) => match p.kind {
                    POINTER_KIND_DOWN => {
                        if (p.buttons & MK_LBUTTON) != 0 {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.ctrl.sem_log.record(
                                    now_ms(),
                                    0,
                                    0,
                                    app_semantic::LogKind::Lifecycle,
                                    app_semantic::LogLevel::Info,
                                    app_semantic::LogActor::Human,
                                    false,
                                    true,
                                    "app.close",
                                    "agentherd",
                                    "close_btn",
                                );
                                let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
                                app.ctrl.close_store();
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.win_drag = Some((p.x, p.y));
                                continue;
                            }
                            if let Some(t) = app.hit(p.x, p.y) {
                                app.handle_click(t);
                                redraw = true;
                                pub_sem = true;
                            } else {
                                app.flush_ime();
                                app.ctrl.input_focused = false;
                                redraw = true;
                                pub_sem = true;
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
                            let nh = app.hit(p.x, p.y);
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
                        if p.wheel > 0 {
                            app.move_list(-1);
                            redraw = true;
                            pub_sem = true;
                        } else if p.wheel < 0 {
                            app.move_list(1);
                            redraw = true;
                            pub_sem = true;
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }

        if redraw {
            app.draw(&mut client, &mut win, pub_sem);
            let _ = app.ctrl.sem_log.flush_to_os(&mut client, win.wid);
            last_pos = (win.x, win.y);
        } else if (win.x, win.y) != last_pos {
            app.publish_semantic(&mut client, &win);
            last_pos = (win.x, win.y);
        }

        client.maybe_send_idle_ack(win.pending_commit);
        if client.is_disconnected() || client.wait_forever().is_err() {
            app.ctrl.close_store();
            return 0;
        }
    }
}
