//! Deterministic geometry and hit-testing for API Client (shared between host tests and UI).

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 840;
pub const HEIGHT: u32 = 560;
pub const TITLEBAR_H: i32 = 32;
pub const APP_CTL_RECT: Rect = Rect::from_xywh(1, 0, (WIDTH as i32) - 2, TITLEBAR_H);

pub const SIDEBAR_W: i32 = 218;
pub const STATUSBAR_H: i32 = 26;
pub const CONTENT_BOTTOM: i32 = (HEIGHT as i32) - STATUSBAR_H; // 534

// Sidebar layout (x: 1..218, y: 32..534)
pub const SIDEBAR_RECT: Rect = Rect::new(1, TITLEBAR_H, SIDEBAR_W, CONTENT_BOTTOM);
pub const SIDEBAR_HDR_RECT: Rect = Rect::new(10, 38, 144, 62);
pub const NEW_BTN_RECT: Rect = Rect::from_xywh(148, 39, 62, 22);

pub const FILTER_ALL_RECT: Rect = Rect::from_xywh(8, 70, 66, 22);
pub const FILTER_SAVED_RECT: Rect = Rect::from_xywh(78, 70, 60, 22);
pub const FILTER_HIST_RECT: Rect = Rect::from_xywh(142, 70, 68, 22);

pub const SIDEBAR_LIST_RECT: Rect = Rect::new(6, 98, SIDEBAR_W - 6, 488);
pub const SIDEBAR_ROW_H: i32 = 46;
pub const SIDEBAR_VISIBLE_ROWS: usize = 8;

pub const SIDEBAR_DUP_RECT: Rect = Rect::from_xywh(8, 498, 64, 26);
pub const SIDEBAR_DEL_RECT: Rect = Rect::from_xywh(76, 498, 64, 26);
pub const SIDEBAR_SAVE_RECT: Rect = Rect::from_xywh(144, 498, 66, 26);

// Main right workbench (x: 219..839, y: 32..534)
pub const MAIN_RECT: Rect = Rect::new(SIDEBAR_W + 1, TITLEBAR_H, (WIDTH as i32) - 1, CONTENT_BOTTOM);

// Top Request URL bar (y: 32..78)
pub const METHOD_BTN_RECT: Rect = Rect::from_xywh(228, 41, 76, 28);
pub const URL_INPUT_RECT: Rect = Rect::from_xywh(310, 41, 420, 28);
pub const SEND_BTN_RECT: Rect = Rect::from_xywh(736, 41, 92, 28);

// Request tabs strip (y: 80..108)
pub const REQ_TAB_RECTS: [Rect; 5] = [
    Rect::from_xywh(228, 82, 86, 24), // Params
    Rect::from_xywh(318, 82, 96, 24), // Headers
    Rect::from_xywh(418, 82, 62, 24), // Body
    Rect::from_xywh(484, 82, 60, 24), // Auth
    Rect::from_xywh(548, 82, 60, 24), // cURL
];
pub const ENV_BTN_RECT: Rect = Rect::from_xywh(714, 82, 114, 24);

// Request content panel (y: 110..270)
pub const REQ_PANEL_RECT: Rect = Rect::new(228, 110, 828, 270);
pub const REQ_TOOLBAR_RECT: Rect = Rect::new(229, 111, 827, 136);
pub const REQ_INNER_RECT: Rect = Rect::new(229, 137, 827, 269);

// Request toolbar buttons (context-dependent by active request tab)
pub const KV_ADD_BTN_RECT: Rect = Rect::from_xywh(742, 114, 80, 20);
pub const BODY_BADGE_RECT: Rect = Rect::from_xywh(316, 114, 96, 20);
pub const BODY_FMT_BTN_RECT: Rect = Rect::from_xywh(618, 114, 68, 20);
pub const BODY_MIN_BTN_RECT: Rect = Rect::from_xywh(690, 114, 64, 20);
pub const BODY_CLR_BTN_RECT: Rect = Rect::from_xywh(758, 114, 64, 20);
pub const CURL_COPY_BTN_RECT: Rect = Rect::from_xywh(726, 114, 96, 20);

// KV table layout inside REQ_INNER_RECT (Params / Headers)
pub const KV_ROW_H: i32 = 24;
pub const KV_VISIBLE_ROWS: usize = 5;
pub const KV_TOGGLE_X0: i32 = 236;
pub const KV_TOGGLE_W: i32 = 22;
pub const KV_KEY_X0: i32 = 264;
pub const KV_KEY_W: i32 = 186;
pub const KV_VAL_X0: i32 = 456;
pub const KV_VAL_W: i32 = 330;
pub const KV_DEL_X0: i32 = 792;
pub const KV_DEL_W: i32 = 26;

// Auth tab controls inside REQ_INNER_RECT
pub const AUTH_TYPE_RECTS: [Rect; 4] = [
    Rect::from_xywh(240, 146, 86, 24),  // None
    Rect::from_xywh(332, 146, 106, 24), // Bearer
    Rect::from_xywh(444, 146, 98, 24),  // Basic
    Rect::from_xywh(548, 146, 102, 24), // API Key
];
pub const AUTH_FIELD1_RECT: Rect = Rect::from_xywh(340, 182, 472, 26);
pub const AUTH_FIELD2_RECT: Rect = Rect::from_xywh(340, 216, 472, 26);
pub const AUTH_INFO_RECT: Rect = Rect::from_xywh(240, 190, 560, 24);
pub const AUTH_PREVIEW_RECT: Rect = Rect::from_xywh(240, 220, 560, 24);

// Response header strip (y: 276..306)
pub const RESP_STATUS_RECT: Rect = Rect::from_xywh(228, 279, 106, 24);
pub const RESP_TIME_RECT: Rect = Rect::from_xywh(340, 279, 64, 24);
pub const RESP_SIZE_RECT: Rect = Rect::from_xywh(410, 279, 64, 24);
pub const RESP_PROTO_RECT: Rect = Rect::from_xywh(480, 279, 62, 24);

pub const RESP_TAB_RECTS: [Rect; 4] = [
    Rect::from_xywh(554, 279, 58, 24), // Pretty
    Rect::from_xywh(616, 279, 44, 24), // Raw
    Rect::from_xywh(664, 279, 62, 24), // Headers
    Rect::from_xywh(730, 279, 46, 24), // Wire
];
pub const RESP_COPY_BTN_RECT: Rect = Rect::from_xywh(780, 279, 48, 24);

// Response body inspector (y: 309..528)
pub const RESP_PANEL_RECT: Rect = Rect::new(228, 309, 828, 528);
pub const RESP_DOC_RECT: Rect = Rect::new(228, 309, 804, 528);
pub const RESP_LINE_H: i32 = 18;
pub const RESP_VISIBLE_LINES: usize = 11;
pub const RESP_SCROLL_UP_RECT: Rect = Rect::from_xywh(808, 313, 16, 16);
pub const RESP_SCROLL_DN_RECT: Rect = Rect::from_xywh(808, 508, 16, 16);

// Status bar (y: 534..559)
pub const STATUSBAR_RECT: Rect = Rect::new(1, CONTENT_BOTTOM, (WIDTH as i32) - 1, (HEIGHT as i32) - 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    NewRequest,
    FilterTab(usize),
    SidebarItem(usize),
    DuplicateRequest,
    DeleteRequest,
    SaveCollection,
    CycleMethod,
    UrlInput,
    SendRequest,
    ReqTab(usize),
    CycleEnv,
    KvAdd,
    KvToggle(usize),
    KvKey(usize),
    KvValue(usize),
    KvDelete(usize),
    BodyFormat,
    BodyMinify,
    BodyClear,
    BodyEditor,
    AuthType(usize),
    AuthField1,
    AuthField2,
    CopyCurl,
    RespTab(usize),
    CopyResponse,
    RespScrollUp,
    RespScrollDown,
    RespBody,
}

pub fn sidebar_row_rect(visible_idx: usize) -> Rect {
    let y = SIDEBAR_LIST_RECT.top + (visible_idx as i32) * SIDEBAR_ROW_H;
    Rect::from_xywh(SIDEBAR_LIST_RECT.left, y, SIDEBAR_LIST_RECT.width(), SIDEBAR_ROW_H - 4)
}

pub fn kv_row_top(visible_idx: usize) -> i32 {
    REQ_INNER_RECT.top + 4 + (visible_idx as i32) * KV_ROW_H
}

pub fn hit_test(
    x: i32,
    y: i32,
    req_tab_idx: usize,
    sidebar_visible_count: usize,
    kv_visible_count: usize,
) -> Option<HitTarget> {
    if NEW_BTN_RECT.contains_point(x, y) {
        return Some(HitTarget::NewRequest);
    }
    if FILTER_ALL_RECT.contains_point(x, y) {
        return Some(HitTarget::FilterTab(0));
    }
    if FILTER_SAVED_RECT.contains_point(x, y) {
        return Some(HitTarget::FilterTab(1));
    }
    if FILTER_HIST_RECT.contains_point(x, y) {
        return Some(HitTarget::FilterTab(2));
    }
    if SIDEBAR_DUP_RECT.contains_point(x, y) {
        return Some(HitTarget::DuplicateRequest);
    }
    if SIDEBAR_DEL_RECT.contains_point(x, y) {
        return Some(HitTarget::DeleteRequest);
    }
    if SIDEBAR_SAVE_RECT.contains_point(x, y) {
        return Some(HitTarget::SaveCollection);
    }
    if SIDEBAR_LIST_RECT.contains_point(x, y) {
        let count = sidebar_visible_count.min(SIDEBAR_VISIBLE_ROWS);
        for i in 0..count {
            if sidebar_row_rect(i).contains_point(x, y) {
                return Some(HitTarget::SidebarItem(i));
            }
        }
    }

    if METHOD_BTN_RECT.contains_point(x, y) {
        return Some(HitTarget::CycleMethod);
    }
    if URL_INPUT_RECT.contains_point(x, y) {
        return Some(HitTarget::UrlInput);
    }
    if SEND_BTN_RECT.contains_point(x, y) {
        return Some(HitTarget::SendRequest);
    }
    for (i, r) in REQ_TAB_RECTS.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(HitTarget::ReqTab(i));
        }
    }
    if ENV_BTN_RECT.contains_point(x, y) {
        return Some(HitTarget::CycleEnv);
    }

    // Active Request Tab content hit-testing
    match req_tab_idx {
        0 | 1 => {
            // Params or Headers KV table
            if KV_ADD_BTN_RECT.contains_point(x, y) {
                return Some(HitTarget::KvAdd);
            }
            let count = kv_visible_count.min(KV_VISIBLE_ROWS);
            for i in 0..count {
                let top = kv_row_top(i);
                let row_h = KV_ROW_H - 2;
                if y >= top && y < top + row_h {
                    if Rect::from_xywh(KV_TOGGLE_X0, top, KV_TOGGLE_W, row_h).contains_point(x, y) {
                        return Some(HitTarget::KvToggle(i));
                    }
                    if Rect::from_xywh(KV_KEY_X0, top, KV_KEY_W, row_h).contains_point(x, y) {
                        return Some(HitTarget::KvKey(i));
                    }
                    if Rect::from_xywh(KV_VAL_X0, top, KV_VAL_W, row_h).contains_point(x, y) {
                        return Some(HitTarget::KvValue(i));
                    }
                    if Rect::from_xywh(KV_DEL_X0, top, KV_DEL_W, row_h).contains_point(x, y) {
                        return Some(HitTarget::KvDelete(i));
                    }
                }
            }
        }
        2 => {
            // Body
            if BODY_FMT_BTN_RECT.contains_point(x, y) {
                return Some(HitTarget::BodyFormat);
            }
            if BODY_MIN_BTN_RECT.contains_point(x, y) {
                return Some(HitTarget::BodyMinify);
            }
            if BODY_CLR_BTN_RECT.contains_point(x, y) {
                return Some(HitTarget::BodyClear);
            }
            if REQ_INNER_RECT.contains_point(x, y) {
                return Some(HitTarget::BodyEditor);
            }
        }
        3 => {
            // Auth
            for (i, r) in AUTH_TYPE_RECTS.iter().enumerate() {
                if r.contains_point(x, y) {
                    return Some(HitTarget::AuthType(i));
                }
            }
            if AUTH_FIELD1_RECT.contains_point(x, y) {
                return Some(HitTarget::AuthField1);
            }
            if AUTH_FIELD2_RECT.contains_point(x, y) {
                return Some(HitTarget::AuthField2);
            }
        }
        4 => {
            // cURL
            if CURL_COPY_BTN_RECT.contains_point(x, y) {
                return Some(HitTarget::CopyCurl);
            }
        }
        _ => {}
    }

    for (i, r) in RESP_TAB_RECTS.iter().enumerate() {
        if r.contains_point(x, y) {
            return Some(HitTarget::RespTab(i));
        }
    }
    if RESP_COPY_BTN_RECT.contains_point(x, y) {
        return Some(HitTarget::CopyResponse);
    }
    if RESP_SCROLL_UP_RECT.contains_point(x, y) {
        return Some(HitTarget::RespScrollUp);
    }
    if RESP_SCROLL_DN_RECT.contains_point(x, y) {
        return Some(HitTarget::RespScrollDown);
    }
    if RESP_PANEL_RECT.contains_point(x, y) {
        return Some(HitTarget::RespBody);
    }
    None
}
