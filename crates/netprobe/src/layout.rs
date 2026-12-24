//! Deterministic window layout geometry and hit-testing shared by UI painting and host tests.

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 556;
pub const TITLEBAR_H: i32 = 32;

// Top navigation / action bar
pub const TOPBAR_RECT: Rect = Rect::new(1, TITLEBAR_H, 819, 74);
pub const BADGE_RECT: Rect = Rect::new(512, 41, 578, 65);
pub const BTN_NIC_INFO: Rect = Rect::from_xywh(584, 39, 84, 28);
pub const BTN_COPY: Rect = Rect::from_xywh(674, 39, 62, 28);
pub const BTN_SAVE: Rect = Rect::from_xywh(742, 39, 66, 28);

// Left sidebar (Targets watchlist + session telemetry)
pub const SIDEBAR_RECT: Rect = Rect::new(10, 80, 202, 522);
pub const SIDEBAR_LIST_Y: i32 = 110;
pub const SIDEBAR_ROW_H: i32 = 38;
pub const SIDEBAR_ROW_GAP: i32 = 2;
pub const SIDEBAR_VISIBLE_ROWS: usize = 7;
pub const BTN_ADD_TARGET: Rect = Rect::from_xywh(18, 396, 84, 26);
pub const BTN_DEL_TARGET: Rect = Rect::from_xywh(108, 396, 86, 26);
pub const TELEMETRY_CARD_RECT: Rect = Rect::new(18, 430, 194, 514);

// Right main workspace
pub const WORKSPACE_RECT: Rect = Rect::new(210, 80, 810, 522);

// Bottom status bar
pub const STATUSBAR_RECT: Rect = Rect::new(1, 526, 819, 555);

// --- Tab 0: Latency Probe ---
pub const PROBE_PROTO_BTN: Rect = Rect::from_xywh(220, 88, 66, 30);
pub const PROBE_TARGET_INPUT: Rect = Rect::from_xywh(292, 88, 324, 30);
pub const PROBE_RUN_BTN: Rect = Rect::from_xywh(622, 88, 102, 30);
pub const PROBE_CLEAR_BTN: Rect = Rect::from_xywh(730, 88, 70, 30);

pub const KPI_Y: i32 = 126;
pub const KPI_H: i32 = 56;
pub const KPI_W: i32 = 139;
pub const KPI_GAP: i32 = 8;

pub const CHART_CARD_RECT: Rect = Rect::new(220, 190, 800, 346);
pub const CHART_PLOT_RECT: Rect = Rect::new(266, 218, 788, 322);
pub const CHART_MAX_BARS: usize = 16;

pub const PROBE_TABLE_RECT: Rect = Rect::new(220, 354, 800, 514);
pub const PROBE_TABLE_BODY_Y: i32 = 380;
pub const PROBE_TABLE_ROW_H: i32 = 22;
pub const PROBE_TABLE_VISIBLE_ROWS: usize = 6;

// --- Tab 1: Port Scanner ---
pub const SCAN_HOST_INPUT: Rect = Rect::from_xywh(220, 88, 192, 30);
pub const SCAN_PORTS_INPUT: Rect = Rect::from_xywh(418, 88, 266, 30);
pub const SCAN_RUN_BTN: Rect = Rect::from_xywh(690, 88, 110, 30);

pub const SCAN_SUMMARY_RECT: Rect = Rect::new(220, 156, 800, 196);
pub const SCAN_TABLE_RECT: Rect = Rect::new(220, 204, 800, 460);
pub const SCAN_TABLE_BODY_Y: i32 = 230;
pub const SCAN_TABLE_ROW_H: i32 = 22;
pub const SCAN_TABLE_VISIBLE_ROWS: usize = 10;
pub const SCAN_FOOTER_RECT: Rect = Rect::new(220, 466, 800, 514);
pub const SCAN_PROBE_PORT_BTN: Rect = Rect::from_xywh(680, 476, 110, 28);

// --- Tab 2: CIDR Calculator ---
pub const CIDR_INPUT_RECT: Rect = Rect::from_xywh(220, 88, 226, 30);
pub const CIDR_PREFIX_DEC: Rect = Rect::from_xywh(452, 88, 30, 30);
pub const CIDR_PREFIX_INC: Rect = Rect::from_xywh(486, 88, 30, 30);
pub const CIDR_PREV_NET: Rect = Rect::from_xywh(524, 88, 82, 30);
pub const CIDR_NEXT_NET: Rect = Rect::from_xywh(612, 88, 82, 30);
pub const CIDR_USE_TARGET: Rect = Rect::from_xywh(700, 88, 100, 30);

pub const CIDR_BITS_CARD: Rect = Rect::new(220, 158, 800, 224);
pub const CIDR_LEFT_CARD: Rect = Rect::new(220, 232, 506, 366);
pub const CIDR_RIGHT_CARD: Rect = Rect::new(514, 232, 800, 366);
pub const CIDR_SPLIT_CARD: Rect = Rect::new(220, 374, 800, 514);
pub const CIDR_SPLIT_ROW_Y: i32 = 410;
pub const CIDR_SPLIT_ROW_H: i32 = 24;
pub const CIDR_SPLIT_VISIBLE_ROWS: usize = 4;

// --- Tab 3: Port Reference ---
pub const REF_SEARCH_INPUT: Rect = Rect::from_xywh(220, 88, 228, 30);
pub const REF_TABLE_RECT: Rect = Rect::new(220, 126, 800, 426);
pub const REF_TABLE_BODY_Y: i32 = 152;
pub const REF_TABLE_ROW_H: i32 = 22;
pub const REF_TABLE_VISIBLE_ROWS: usize = 12;
pub const REF_INSPECTOR_RECT: Rect = Rect::new(220, 434, 800, 514);
pub const REF_ADD_TO_SCAN_BTN: Rect = Rect::from_xywh(666, 460, 124, 30);

pub fn tab_rect(idx: usize) -> Rect {
    const X: [i32; 4] = [12, 136, 264, 388];
    const W: [i32; 4] = [118, 122, 118, 118];
    if idx < 4 {
        Rect::from_xywh(X[idx], 39, W[idx], 28)
    } else {
        Rect::EMPTY
    }
}

pub fn sidebar_row_rect(vis_idx: usize) -> Rect {
    let y = SIDEBAR_LIST_Y + (vis_idx as i32) * (SIDEBAR_ROW_H + SIDEBAR_ROW_GAP);
    Rect::from_xywh(18, y, 176, SIDEBAR_ROW_H)
}

pub fn kpi_card_rect(idx: usize) -> Rect {
    let x = 220 + (idx as i32) * (KPI_W + KPI_GAP);
    Rect::from_xywh(x, KPI_Y, KPI_W, KPI_H)
}

pub fn probe_row_rect(vis_idx: usize) -> Rect {
    let y = PROBE_TABLE_BODY_Y + (vis_idx as i32) * PROBE_TABLE_ROW_H;
    Rect::new(224, y, 796, y + PROBE_TABLE_ROW_H)
}

pub fn chart_bar_slot(bar_idx: usize, count: usize) -> Rect {
    if count == 0 || bar_idx >= count {
        return Rect::EMPTY;
    }
    let slots = count.max(8).min(CHART_MAX_BARS) as i32;
    let total_w = CHART_PLOT_RECT.width();
    let slot_w = (total_w / slots).max(12);
    let start_x = CHART_PLOT_RECT.left + (total_w - slot_w * (count as i32)) / 2;
    let x = start_x + (bar_idx as i32) * slot_w;
    Rect::new(x, CHART_PLOT_RECT.top, x + slot_w, CHART_PLOT_RECT.bottom)
}

pub fn scan_profile_rect(idx: usize) -> Rect {
    const X: [i32; 4] = [276, 338, 400, 462];
    const W: [i32; 4] = [56, 56, 56, 62];
    if idx < 4 {
        Rect::from_xywh(X[idx], 124, W[idx], 24)
    } else {
        Rect::EMPTY
    }
}

pub fn scan_filter_rect(idx: usize) -> Rect {
    const X: [i32; 3] = [612, 660, 724];
    const W: [i32; 3] = [44, 60, 76];
    if idx < 3 {
        Rect::from_xywh(X[idx], 124, W[idx], 24)
    } else {
        Rect::EMPTY
    }
}

pub fn scan_row_rect(vis_idx: usize) -> Rect {
    let y = SCAN_TABLE_BODY_Y + (vis_idx as i32) * SCAN_TABLE_ROW_H;
    Rect::new(224, y, 796, y + SCAN_TABLE_ROW_H)
}

pub fn cidr_quick_prefix_rect(idx: usize) -> Rect {
    if idx < 7 {
        Rect::from_xywh(220 + (idx as i32) * 44, 124, 40, 24)
    } else {
        Rect::EMPTY
    }
}

pub fn cidr_preset_rect(idx: usize) -> Rect {
    const X: [i32; 4] = [544, 608, 672, 736];
    const W: [i32; 4] = [58, 58, 58, 64];
    if idx < 4 {
        Rect::from_xywh(X[idx], 124, W[idx], 24)
    } else {
        Rect::EMPTY
    }
}

pub fn cidr_split_btn_rect(idx: usize) -> Rect {
    const X: [i32; 3] = [644, 696, 748];
    if idx < 3 {
        Rect::from_xywh(X[idx], 380, 46, 24)
    } else {
        Rect::EMPTY
    }
}

pub fn cidr_split_row_rect(vis_idx: usize) -> Rect {
    let y = CIDR_SPLIT_ROW_Y + (vis_idx as i32) * CIDR_SPLIT_ROW_H;
    Rect::new(226, y, 794, y + CIDR_SPLIT_ROW_H)
}

pub fn ref_category_rect(idx: usize) -> Rect {
    const X: [i32; 6] = [456, 500, 552, 620, 674, 728];
    const W: [i32; 6] = [40, 48, 64, 50, 50, 72];
    if idx < 6 {
        Rect::from_xywh(X[idx], 90, W[idx], 26)
    } else {
        Rect::EMPTY
    }
}

pub fn ref_row_rect(vis_idx: usize) -> Rect {
    let y = REF_TABLE_BODY_Y + (vis_idx as i32) * REF_TABLE_ROW_H;
    Rect::new(224, y, 796, y + REF_TABLE_ROW_H)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Tab(usize),
    NicInfo,
    CopyReport,
    SaveState,
    SidebarTarget(usize),
    AddTarget,
    DeleteTarget,

    // Tab 0: Latency
    ProbeCycleProto,
    ProbeTargetInput,
    ProbeRunLive,
    ProbeClear,
    ChartSample(usize),
    ProbeRow(usize),

    // Tab 1: Port Scanner
    ScanHostInput,
    ScanPortsInput,
    ScanRunLive,
    ScanProfile(usize),
    ScanFilter(usize),
    ScanRow(usize),
    ScanProbeSelected,

    // Tab 2: CIDR Calculator
    CidrInput,
    CidrPrefixDec,
    CidrPrefixInc,
    CidrPrevNet,
    CidrNextNet,
    CidrUseTarget,
    CidrQuickPrefix(usize),
    CidrPreset(usize),
    CidrSplitWays(usize),
    CidrSplitRow(usize),

    // Tab 3: Port Reference
    RefSearchInput,
    RefCategory(usize),
    RefRow(usize),
    RefAddToScanner,
}

#[allow(clippy::too_many_arguments)]
pub fn hit_test(
    x: i32,
    y: i32,
    active_tab: usize,
    sidebar_vis: usize,
    chart_bars: usize,
    probe_rows_vis: usize,
    scan_rows_vis: usize,
    cidr_split_vis: usize,
    ref_rows_vis: usize,
) -> Option<HitTarget> {
    for i in 0..4 {
        if tab_rect(i).contains_point(x, y) {
            return Some(HitTarget::Tab(i));
        }
    }
    if BTN_NIC_INFO.contains_point(x, y) {
        return Some(HitTarget::NicInfo);
    }
    if BTN_COPY.contains_point(x, y) {
        return Some(HitTarget::CopyReport);
    }
    if BTN_SAVE.contains_point(x, y) {
        return Some(HitTarget::SaveState);
    }

    for i in 0..sidebar_vis.min(SIDEBAR_VISIBLE_ROWS) {
        if sidebar_row_rect(i).contains_point(x, y) {
            return Some(HitTarget::SidebarTarget(i));
        }
    }
    if BTN_ADD_TARGET.contains_point(x, y) {
        return Some(HitTarget::AddTarget);
    }
    if BTN_DEL_TARGET.contains_point(x, y) {
        return Some(HitTarget::DeleteTarget);
    }

    match active_tab {
        0 => {
            if PROBE_PROTO_BTN.contains_point(x, y) {
                return Some(HitTarget::ProbeCycleProto);
            }
            if PROBE_TARGET_INPUT.contains_point(x, y) {
                return Some(HitTarget::ProbeTargetInput);
            }
            if PROBE_RUN_BTN.contains_point(x, y) {
                return Some(HitTarget::ProbeRunLive);
            }
            if PROBE_CLEAR_BTN.contains_point(x, y) {
                return Some(HitTarget::ProbeClear);
            }
            let shown_bars = chart_bars.min(CHART_MAX_BARS);
            for i in 0..shown_bars {
                if chart_bar_slot(i, shown_bars).contains_point(x, y) {
                    return Some(HitTarget::ChartSample(i));
                }
            }
            for i in 0..probe_rows_vis.min(PROBE_TABLE_VISIBLE_ROWS) {
                if probe_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::ProbeRow(i));
                }
            }
        }
        1 => {
            if SCAN_HOST_INPUT.contains_point(x, y) {
                return Some(HitTarget::ScanHostInput);
            }
            if SCAN_PORTS_INPUT.contains_point(x, y) {
                return Some(HitTarget::ScanPortsInput);
            }
            if SCAN_RUN_BTN.contains_point(x, y) {
                return Some(HitTarget::ScanRunLive);
            }
            for i in 0..4 {
                if scan_profile_rect(i).contains_point(x, y) {
                    return Some(HitTarget::ScanProfile(i));
                }
            }
            for i in 0..3 {
                if scan_filter_rect(i).contains_point(x, y) {
                    return Some(HitTarget::ScanFilter(i));
                }
            }
            for i in 0..scan_rows_vis.min(SCAN_TABLE_VISIBLE_ROWS) {
                if scan_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::ScanRow(i));
                }
            }
            if SCAN_PROBE_PORT_BTN.contains_point(x, y) {
                return Some(HitTarget::ScanProbeSelected);
            }
        }
        2 => {
            if CIDR_INPUT_RECT.contains_point(x, y) {
                return Some(HitTarget::CidrInput);
            }
            if CIDR_PREFIX_DEC.contains_point(x, y) {
                return Some(HitTarget::CidrPrefixDec);
            }
            if CIDR_PREFIX_INC.contains_point(x, y) {
                return Some(HitTarget::CidrPrefixInc);
            }
            if CIDR_PREV_NET.contains_point(x, y) {
                return Some(HitTarget::CidrPrevNet);
            }
            if CIDR_NEXT_NET.contains_point(x, y) {
                return Some(HitTarget::CidrNextNet);
            }
            if CIDR_USE_TARGET.contains_point(x, y) {
                return Some(HitTarget::CidrUseTarget);
            }
            for i in 0..7 {
                if cidr_quick_prefix_rect(i).contains_point(x, y) {
                    return Some(HitTarget::CidrQuickPrefix(i));
                }
            }
            for i in 0..4 {
                if cidr_preset_rect(i).contains_point(x, y) {
                    return Some(HitTarget::CidrPreset(i));
                }
            }
            for i in 0..3 {
                if cidr_split_btn_rect(i).contains_point(x, y) {
                    return Some(HitTarget::CidrSplitWays(i));
                }
            }
            for i in 0..cidr_split_vis.min(CIDR_SPLIT_VISIBLE_ROWS) {
                if cidr_split_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::CidrSplitRow(i));
                }
            }
        }
        3 => {
            if REF_SEARCH_INPUT.contains_point(x, y) {
                return Some(HitTarget::RefSearchInput);
            }
            for i in 0..6 {
                if ref_category_rect(i).contains_point(x, y) {
                    return Some(HitTarget::RefCategory(i));
                }
            }
            for i in 0..ref_rows_vis.min(REF_TABLE_VISIBLE_ROWS) {
                if ref_row_rect(i).contains_point(x, y) {
                    return Some(HitTarget::RefRow(i));
                }
            }
            if REF_ADD_TO_SCAN_BTN.contains_point(x, y) {
                return Some(HitTarget::RefAddToScanner);
            }
        }
        _ => {}
    }

    None
}
