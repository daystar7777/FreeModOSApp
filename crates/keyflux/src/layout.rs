//! Pure-integer `960x620` 5-tab layout geometry & hit-testing for KeyFlux v1.0.0
//! (`#![deny(clippy::float_arithmetic)]`). Coordinates account for the 32px window titlebar.

#![deny(clippy::float_arithmetic)]

use gui_core::Rect;

pub const WIN_W: u32 = 960;
pub const WIN_H: u32 = 620;
pub const WIN_X: i32 = 32;
pub const WIN_Y: i32 = 28;

pub const VISIBLE_KEYS: usize = 8;
pub const VISIBLE_DETAIL_LINES: usize = 6;
pub const VISIBLE_CONSOLE_LINES: usize = 13;
pub const VISIBLE_PUBSUB_ROWS: usize = 5;
pub const VISIBLE_STREAM_ROWS: usize = 6;
pub const VISIBLE_CLIENTS: usize = 4;
pub const VISIBLE_MONITOR_ROWS: usize = 7;
pub const VISIBLE_INFO_ROWS: usize = 12;
pub const PRESET_COUNT: usize = 5;
pub const DB_PILL_COUNT: usize = 4;
pub const TYPE_FILTER_COUNT: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    KeyExplorer,
    RespConsole,
    PubSubStreams,
    Server6379,
    PersistStats,
}

impl ViewTab {
    pub const ALL: [Self; 5] = [
        Self::KeyExplorer,
        Self::RespConsole,
        Self::PubSubStreams,
        Self::Server6379,
        Self::PersistStats,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::KeyExplorer => "1. Keys",
            Self::RespConsole => "2. Console",
            Self::PubSubStreams => "3. PubSub/Strm",
            Self::Server6379 => "4. Server :6379",
            Self::PersistStats => "5. Persist",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::KeyExplorer => "keys",
            Self::RespConsole => "console",
            Self::PubSubStreams => "pubsub",
            Self::Server6379 => "server",
            Self::PersistStats => "persist",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("keys")
            || t.eq_ignore_ascii_case("key")
            || t.eq_ignore_ascii_case("explorer")
            || t == "1"
        {
            Some(Self::KeyExplorer)
        } else if t.eq_ignore_ascii_case("console")
            || t.eq_ignore_ascii_case("resp")
            || t.eq_ignore_ascii_case("cmd")
            || t == "2"
        {
            Some(Self::RespConsole)
        } else if t.eq_ignore_ascii_case("pubsub")
            || t.eq_ignore_ascii_case("pub")
            || t.eq_ignore_ascii_case("streams")
            || t.eq_ignore_ascii_case("stream")
            || t == "3"
        {
            Some(Self::PubSubStreams)
        } else if t.eq_ignore_ascii_case("server")
            || t.eq_ignore_ascii_case("srv")
            || t.eq_ignore_ascii_case("tcp")
            || t == "6379"
            || t == "4"
        {
            Some(Self::Server6379)
        } else if t.eq_ignore_ascii_case("persist")
            || t.eq_ignore_ascii_case("stats")
            || t.eq_ignore_ascii_case("info")
            || t == "5"
        {
            Some(Self::PersistStats)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    KeyList,
    CmdInput,
    FilterInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeFilter {
    All,
    Str,
    Hash,
    List,
    Set,
    ZSet,
    Stream,
    Hll,
}

impl TypeFilter {
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Str,
        Self::Hash,
        Self::List,
        Self::Set,
        Self::ZSet,
        Self::Stream,
        Self::Hll,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Str => "STR",
            Self::Hash => "HASH",
            Self::List => "LIST",
            Self::Set => "SET",
            Self::ZSet => "ZSET",
            Self::Stream => "STRM",
            Self::Hll => "HLL",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Str => "string",
            Self::Hash => "hash",
            Self::List => "list",
            Self::Set => "set",
            Self::ZSet => "zset",
            Self::Stream => "stream",
            Self::Hll => "hll",
        }
    }

    pub fn from_slug(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("all") {
            Some(Self::All)
        } else if t.eq_ignore_ascii_case("string") || t.eq_ignore_ascii_case("str") {
            Some(Self::Str)
        } else if t.eq_ignore_ascii_case("hash") {
            Some(Self::Hash)
        } else if t.eq_ignore_ascii_case("list") {
            Some(Self::List)
        } else if t.eq_ignore_ascii_case("set") {
            Some(Self::Set)
        } else if t.eq_ignore_ascii_case("zset") || t.eq_ignore_ascii_case("sortedset") {
            Some(Self::ZSet)
        } else if t.eq_ignore_ascii_case("stream") || t.eq_ignore_ascii_case("strm") {
            Some(Self::Stream)
        } else if t.eq_ignore_ascii_case("hll") || t.eq_ignore_ascii_case("hyperloglog") {
            Some(Self::Hll)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(ViewTab),
    // Toolbar
    BtnRunCmd,
    BtnAddKey,
    BtnSaveSnap,
    BtnRewriteAof,
    BtnToggleServer,
    BtnClear,
    // Sidebar
    DbPill(usize),
    TypeFilterPill(usize),
    PresetBtn(usize),
    // Tab 1: Key Explorer
    FilterBox,
    KeyRow(usize),
    BtnKeysUp,
    BtnKeysDown,
    BtnExpire60,
    BtnPersistKey,
    BtnDeleteKey,
    // Tab 2: RESP Console
    ConsoleInputBox,
    BtnConsoleUp,
    BtnConsoleDown,
    // Tab 3: Pub/Sub & Streams
    BtnPublishSample,
    BtnSubToggle,
    BtnStreamAdd,
    BtnStreamReadGroup,
    BtnStreamAck,
    // Tab 4: Server :6379
    BtnServerStartStop,
    BtnServerSelfTest,
    // Tab 5: Persist & Stats
    BtnPersistSave,
    BtnPersistRewrite,
    BtnReseedSample,
    BtnFlushDb,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_ctl_rect: Rect,
    pub mode_bar: Rect,
    pub tabs: [Rect; 5],
    pub engine_badge: Rect,

    pub toolbar: Rect,
    pub btn_run: Rect,
    pub btn_add_key: Rect,
    pub btn_save_snap: Rect,
    pub btn_rewrite_aof: Rect,
    pub btn_toggle_srv: Rect,
    pub btn_clear: Rect,
    pub exec_badge: Rect,

    // Left Sidebar
    pub side_db_card: Rect,
    pub db_pills: [Rect; DB_PILL_COUNT],
    pub side_type_card: Rect,
    pub type_pills: [Rect; TYPE_FILTER_COUNT],
    pub side_presets_card: Rect,
    pub preset_btns: [Rect; PRESET_COUNT],

    pub main_pane: Rect,

    // Tab 1: Key Explorer
    pub exp_filter_card: Rect,
    pub exp_filter_input: Rect,
    pub exp_list_card: Rect,
    pub exp_summary: Rect,
    pub exp_up: Rect,
    pub exp_down: Rect,
    pub exp_col_hdr: Rect,
    pub exp_rows: [Rect; VISIBLE_KEYS],
    pub exp_detail_card: Rect,
    pub btn_expire_60: Rect,
    pub btn_persist_key: Rect,
    pub btn_delete_key: Rect,

    // Tab 2: RESP Console
    pub con_editor_card: Rect,
    pub con_editor_box: Rect,
    pub con_out_card: Rect,
    pub con_up: Rect,
    pub con_down: Rect,
    pub con_out_rows: [Rect; VISIBLE_CONSOLE_LINES],

    // Tab 3: Pub/Sub & Streams
    pub ps_card: Rect,
    pub btn_ps_publish: Rect,
    pub btn_ps_sub_toggle: Rect,
    pub ps_rows: [Rect; VISIBLE_PUBSUB_ROWS],
    pub strm_card: Rect,
    pub btn_strm_add: Rect,
    pub btn_strm_read: Rect,
    pub btn_strm_ack: Rect,
    pub strm_rows: [Rect; VISIBLE_STREAM_ROWS],

    // Tab 4: Server :6379
    pub srv_ctrl_card: Rect,
    pub btn_srv_start_stop: Rect,
    pub btn_srv_selftest: Rect,
    pub srv_kpi_cards: [Rect; 4],
    pub srv_clients_card: Rect,
    pub srv_client_rows: [Rect; VISIBLE_CLIENTS],
    pub srv_monitor_card: Rect,
    pub srv_monitor_rows: [Rect; VISIBLE_MONITOR_ROWS],

    // Tab 5: Persist & Stats
    pub per_ctrl_card: Rect,
    pub btn_per_save: Rect,
    pub btn_per_rewrite: Rect,
    pub btn_per_reseed: Rect,
    pub btn_per_flush: Rect,
    pub per_info_card: Rect,
    pub per_info_rows: [Rect; VISIBLE_INFO_ROWS],

    pub status_bar: Rect,
}

impl Layout {
    pub fn compute(w: u32, h: u32) -> Self {
        let w = w as i32;
        let h = h as i32;

        // Reserved non-overlapping semantic v3 app_control rect inside window titlebar (y=4..28)
        let app_ctl_rect = Rect::from_xywh(8, 4, (w - 96).max(160), 24);

        // Top mode bar below 32px window titlebar (y=32..66)
        let mode_bar = Rect::from_xywh(1, 32, w - 2, 34);
        let tab_widths = [92, 102, 134, 138, 98];
        let mut tabs = [Rect::default(); 5];
        let mut tx = 10;
        for (i, tw) in tab_widths.iter().enumerate() {
            tabs[i] = Rect::from_xywh(tx, 37, *tw, 24);
            tx += *tw + 6;
        }
        let engine_badge = Rect::from_xywh(tx + 6, 37, (w - tx - 16).max(160), 24);

        // Toolbar (y=66..100)
        let toolbar = Rect::from_xywh(1, 66, w - 2, 34);
        let btn_run = Rect::from_xywh(10, 71, 86, 24);
        let btn_add_key = Rect::from_xywh(102, 71, 82, 24);
        let btn_save_snap = Rect::from_xywh(190, 71, 92, 24);
        let btn_rewrite_aof = Rect::from_xywh(288, 71, 106, 24);
        let btn_toggle_srv = Rect::from_xywh(400, 71, 110, 24);
        let btn_clear = Rect::from_xywh(516, 71, 68, 24);
        let exec_badge = Rect::from_xywh(592, 71, (w - 602).max(140), 24);

        let body_y = 104;
        let status_h = 26;
        let body_h = h - body_y - status_h - 6; // 484px

        // Left Sidebar (x=8..230, w=222)
        let side_x = 8;
        let side_w = 222;

        let side_db_card = Rect::from_xywh(side_x, body_y, side_w, 72);
        let mut db_pills = [Rect::default(); DB_PILL_COUNT];
        for i in 0..DB_PILL_COUNT {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            db_pills[i] = Rect::from_xywh(side_x + 8 + col * 105, body_y + 24 + row * 22, 100, 19);
        }

        let side_type_y = body_y + 78;
        let side_type_card = Rect::from_xywh(side_x, side_type_y, side_w, 118);
        let mut type_pills = [Rect::default(); TYPE_FILTER_COUNT];
        for i in 0..TYPE_FILTER_COUNT {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            type_pills[i] =
                Rect::from_xywh(side_x + 8 + col * 105, side_type_y + 24 + row * 22, 100, 19);
        }

        let side_pre_y = side_type_y + 124;
        let side_pre_h = (body_y + body_h - side_pre_y).max(180);
        let side_presets_card = Rect::from_xywh(side_x, side_pre_y, side_w, side_pre_h);
        let mut preset_btns = [Rect::default(); PRESET_COUNT];
        for i in 0..PRESET_COUNT {
            preset_btns[i] =
                Rect::from_xywh(side_x + 8, side_pre_y + 26 + (i as i32) * 32, side_w - 16, 27);
        }

        // Main Pane (x=238..950, w=712)
        let mx = side_x + side_w + 8;
        let mw = w - mx - 10;
        let main_pane = Rect::from_xywh(mx, body_y, mw, body_h);

        // ── Tab 1: Key Explorer ──────────────────────────────────────────────
        let exp_filter_card = Rect::from_xywh(mx, body_y, mw, 46);
        let exp_filter_input = Rect::from_xywh(mx + 88, body_y + 9, mw - 96, 28);

        let list_y = body_y + 52;
        let list_h = 246;
        let exp_list_card = Rect::from_xywh(mx, list_y, mw, list_h);
        let exp_summary = Rect::from_xywh(mx + 8, list_y + 6, mw - 140, 20);
        let exp_up = Rect::from_xywh(mx + mw - 114, list_y + 4, 50, 22);
        let exp_down = Rect::from_xywh(mx + mw - 58, list_y + 4, 50, 22);
        let exp_col_hdr = Rect::from_xywh(mx + 8, list_y + 28, mw - 16, 20);
        let mut exp_rows = [Rect::default(); VISIBLE_KEYS];
        for i in 0..VISIBLE_KEYS {
            exp_rows[i] = Rect::from_xywh(mx + 8, list_y + 50 + (i as i32) * 24, mw - 16, 22);
        }

        let det_y = list_y + list_h + 8;
        let det_h = (body_y + body_h - det_y).max(140);
        let exp_detail_card = Rect::from_xywh(mx, det_y, mw, det_h);
        let btn_expire_60 = Rect::from_xywh(mx + mw - 274, det_y + 6, 86, 22);
        let btn_persist_key = Rect::from_xywh(mx + mw - 182, det_y + 6, 84, 22);
        let btn_delete_key = Rect::from_xywh(mx + mw - 92, det_y + 6, 84, 22);

        // ── Tab 2: RESP Console ──────────────────────────────────────────────
        let con_editor_card = Rect::from_xywh(mx, body_y, mw, 128);
        let con_editor_box = Rect::from_xywh(mx + 8, body_y + 26, mw - 16, 94);
        let con_out_y = body_y + 134;
        let con_out_h = (body_y + body_h - con_out_y).max(200);
        let con_out_card = Rect::from_xywh(mx, con_out_y, mw, con_out_h);
        let con_up = Rect::from_xywh(mx + mw - 114, con_out_y + 5, 50, 22);
        let con_down = Rect::from_xywh(mx + mw - 58, con_out_y + 5, 50, 22);
        let mut con_out_rows = [Rect::default(); VISIBLE_CONSOLE_LINES];
        for i in 0..VISIBLE_CONSOLE_LINES {
            con_out_rows[i] =
                Rect::from_xywh(mx + 8, con_out_y + 32 + (i as i32) * 23, mw - 16, 21);
        }

        // ── Tab 3: Pub/Sub & Streams ─────────────────────────────────────────
        let ps_h = 200;
        let ps_card = Rect::from_xywh(mx, body_y, mw, ps_h);
        let btn_ps_publish = Rect::from_xywh(mx + mw - 272, body_y + 6, 132, 24);
        let btn_ps_sub_toggle = Rect::from_xywh(mx + mw - 134, body_y + 6, 126, 24);
        let mut ps_rows = [Rect::default(); VISIBLE_PUBSUB_ROWS];
        for i in 0..VISIBLE_PUBSUB_ROWS {
            ps_rows[i] = Rect::from_xywh(mx + 8, body_y + 58 + (i as i32) * 26, mw - 16, 24);
        }

        let strm_y = body_y + ps_h + 8;
        let strm_h = (body_y + body_h - strm_y).max(200);
        let strm_card = Rect::from_xywh(mx, strm_y, mw, strm_h);
        let btn_strm_add = Rect::from_xywh(mx + mw - 348, strm_y + 6, 108, 24);
        let btn_strm_read = Rect::from_xywh(mx + mw - 234, strm_y + 6, 122, 24);
        let btn_strm_ack = Rect::from_xywh(mx + mw - 106, strm_y + 6, 98, 24);
        let mut strm_rows = [Rect::default(); VISIBLE_STREAM_ROWS];
        for i in 0..VISIBLE_STREAM_ROWS {
            strm_rows[i] = Rect::from_xywh(mx + 8, strm_y + 60 + (i as i32) * 28, mw - 16, 26);
        }

        // ── Tab 4: Server :6379 ──────────────────────────────────────────────
        let srv_ctrl_card = Rect::from_xywh(mx, body_y, mw, 114);
        let btn_srv_start_stop = Rect::from_xywh(mx + mw - 318, body_y + 7, 148, 26);
        let btn_srv_selftest = Rect::from_xywh(mx + mw - 164, body_y + 7, 156, 26);
        let kpi_w = (mw - 40) / 4;
        let mut srv_kpi_cards = [Rect::default(); 4];
        for i in 0..4 {
            srv_kpi_cards[i] =
                Rect::from_xywh(mx + 8 + (i as i32) * (kpi_w + 8), body_y + 42, kpi_w, 64);
        }

        let cli_y = body_y + 122;
        let cli_h = 132;
        let srv_clients_card = Rect::from_xywh(mx, cli_y, mw, cli_h);
        let mut srv_client_rows = [Rect::default(); VISIBLE_CLIENTS];
        for i in 0..VISIBLE_CLIENTS {
            srv_client_rows[i] = Rect::from_xywh(mx + 8, cli_y + 28 + (i as i32) * 24, mw - 16, 22);
        }

        let mon_y = cli_y + cli_h + 8;
        let mon_h = (body_y + body_h - mon_y).max(160);
        let srv_monitor_card = Rect::from_xywh(mx, mon_y, mw, mon_h);
        let mut srv_monitor_rows = [Rect::default(); VISIBLE_MONITOR_ROWS];
        for i in 0..VISIBLE_MONITOR_ROWS {
            srv_monitor_rows[i] =
                Rect::from_xywh(mx + 8, mon_y + 28 + (i as i32) * 24, mw - 16, 22);
        }

        // ── Tab 5: Persist & Stats ───────────────────────────────────────────
        let per_ctrl_card = Rect::from_xywh(mx, body_y, mw, 90);
        let btn_per_save = Rect::from_xywh(mx + 10, body_y + 42, 160, 32);
        let btn_per_rewrite = Rect::from_xywh(mx + 178, body_y + 42, 168, 32);
        let btn_per_reseed = Rect::from_xywh(mx + 354, body_y + 42, 168, 32);
        let btn_per_flush = Rect::from_xywh(mx + 530, body_y + 42, 172, 32);

        let info_y = body_y + 98;
        let info_h = (body_y + body_h - info_y).max(240);
        let per_info_card = Rect::from_xywh(mx, info_y, mw, info_h);
        let mut per_info_rows = [Rect::default(); VISIBLE_INFO_ROWS];
        for i in 0..VISIBLE_INFO_ROWS {
            per_info_rows[i] = Rect::from_xywh(mx + 8, info_y + 30 + (i as i32) * 25, mw - 16, 23);
        }

        let status_bar = Rect::from_xywh(1, h - status_h - 1, w - 2, status_h);

        Self {
            app_ctl_rect,
            mode_bar,
            tabs,
            engine_badge,
            toolbar,
            btn_run,
            btn_add_key,
            btn_save_snap,
            btn_rewrite_aof,
            btn_toggle_srv,
            btn_clear,
            exec_badge,
            side_db_card,
            db_pills,
            side_type_card,
            type_pills,
            side_presets_card,
            preset_btns,
            main_pane,
            exp_filter_card,
            exp_filter_input,
            exp_list_card,
            exp_summary,
            exp_up,
            exp_down,
            exp_col_hdr,
            exp_rows,
            exp_detail_card,
            btn_expire_60,
            btn_persist_key,
            btn_delete_key,
            con_editor_card,
            con_editor_box,
            con_out_card,
            con_up,
            con_down,
            con_out_rows,
            ps_card,
            btn_ps_publish,
            btn_ps_sub_toggle,
            ps_rows,
            strm_card,
            btn_strm_add,
            btn_strm_read,
            btn_strm_ack,
            strm_rows,
            srv_ctrl_card,
            btn_srv_start_stop,
            btn_srv_selftest,
            srv_kpi_cards,
            srv_clients_card,
            srv_client_rows,
            srv_monitor_card,
            srv_monitor_rows,
            per_ctrl_card,
            btn_per_save,
            btn_per_rewrite,
            btn_per_reseed,
            btn_per_flush,
            per_info_card,
            per_info_rows,
            status_bar,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32, tab: ViewTab, visible_keys: usize) -> Option<Hit> {
        for (i, r) in self.tabs.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Tab(ViewTab::ALL[i]));
            }
        }
        if self.btn_run.contains_point(x, y) {
            return Some(Hit::BtnRunCmd);
        }
        if self.btn_add_key.contains_point(x, y) {
            return Some(Hit::BtnAddKey);
        }
        if self.btn_save_snap.contains_point(x, y) {
            return Some(Hit::BtnSaveSnap);
        }
        if self.btn_rewrite_aof.contains_point(x, y) {
            return Some(Hit::BtnRewriteAof);
        }
        if self.btn_toggle_srv.contains_point(x, y) {
            return Some(Hit::BtnToggleServer);
        }
        if self.btn_clear.contains_point(x, y) {
            return Some(Hit::BtnClear);
        }

        for (i, r) in self.db_pills.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::DbPill(i));
            }
        }
        for (i, r) in self.type_pills.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::TypeFilterPill(i));
            }
        }
        for (i, r) in self.preset_btns.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::PresetBtn(i));
            }
        }

        match tab {
            ViewTab::KeyExplorer => {
                if self.exp_filter_input.contains_point(x, y) {
                    return Some(Hit::FilterBox);
                }
                if self.exp_up.contains_point(x, y) {
                    return Some(Hit::BtnKeysUp);
                }
                if self.exp_down.contains_point(x, y) {
                    return Some(Hit::BtnKeysDown);
                }
                if self.btn_expire_60.contains_point(x, y) {
                    return Some(Hit::BtnExpire60);
                }
                if self.btn_persist_key.contains_point(x, y) {
                    return Some(Hit::BtnPersistKey);
                }
                if self.btn_delete_key.contains_point(x, y) {
                    return Some(Hit::BtnDeleteKey);
                }
                for (i, r) in self.exp_rows.iter().enumerate().take(visible_keys) {
                    if r.contains_point(x, y) {
                        return Some(Hit::KeyRow(i));
                    }
                }
            }
            ViewTab::RespConsole => {
                if self.con_editor_box.contains_point(x, y) {
                    return Some(Hit::ConsoleInputBox);
                }
                if self.con_up.contains_point(x, y) {
                    return Some(Hit::BtnConsoleUp);
                }
                if self.con_down.contains_point(x, y) {
                    return Some(Hit::BtnConsoleDown);
                }
            }
            ViewTab::PubSubStreams => {
                if self.btn_ps_publish.contains_point(x, y) {
                    return Some(Hit::BtnPublishSample);
                }
                if self.btn_ps_sub_toggle.contains_point(x, y) {
                    return Some(Hit::BtnSubToggle);
                }
                if self.btn_strm_add.contains_point(x, y) {
                    return Some(Hit::BtnStreamAdd);
                }
                if self.btn_strm_read.contains_point(x, y) {
                    return Some(Hit::BtnStreamReadGroup);
                }
                if self.btn_strm_ack.contains_point(x, y) {
                    return Some(Hit::BtnStreamAck);
                }
            }
            ViewTab::Server6379 => {
                if self.btn_srv_start_stop.contains_point(x, y) {
                    return Some(Hit::BtnServerStartStop);
                }
                if self.btn_srv_selftest.contains_point(x, y) {
                    return Some(Hit::BtnServerSelfTest);
                }
            }
            ViewTab::PersistStats => {
                if self.btn_per_save.contains_point(x, y) {
                    return Some(Hit::BtnPersistSave);
                }
                if self.btn_per_rewrite.contains_point(x, y) {
                    return Some(Hit::BtnPersistRewrite);
                }
                if self.btn_per_reseed.contains_point(x, y) {
                    return Some(Hit::BtnReseedSample);
                }
                if self.btn_per_flush.contains_point(x, y) {
                    return Some(Hit::BtnFlushDb);
                }
            }
        }
        None
    }
}
