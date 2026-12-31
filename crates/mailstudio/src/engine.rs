//! Pure `no_std + alloc` unified Mail, Calendar & Contacts PIM state engine,
//! deterministic pixel layout, pointer hit-testing, keyboard editing, and
//! `FsBackend` persistence + `/home` RFC import/export for MailStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::FsBackend;

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

/// Optional IMAP/SMTP bridge & account profile.
/// Credentials are kept strictly in-memory and NEVER emitted in SemanticTree, status bar,
/// plaintext store files, or SemanticLogger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSettings {
    pub display_name: String,
    pub email: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub username: String,
    pub use_tls: bool,
    password: String,
}

impl AccountSettings {
    pub fn default_local() -> Self {
        Self {
            display_name: String::from("Alex Kim"),
            email: String::from("alex@freemodos.org"),
            imap_host: String::from("imap.freemodos.org"),
            imap_port: 993,
            smtp_host: String::from("smtp.freemodos.org"),
            smtp_port: 587,
            username: String::from("alex@freemodos.org"),
            use_tls: true,
            password: String::new(),
        }
    }

    pub fn has_password(&self) -> bool {
        !self.password.is_empty()
    }

    pub fn set_password(&mut self, secret: &str) {
        self.password = String::from(secret);
    }

    pub fn clear_password(&mut self) {
        self.password.clear();
    }

    pub fn redacted_summary(&self) -> String {
        format!(
            "{} | imap={}:{} smtp={}:{} tls={} auth={}",
            self.username,
            self.imap_host,
            self.imap_port,
            self.smtp_host,
            self.smtp_port,
            if self.use_tls { "on" } else { "off" },
            if self.has_password() { "configured" } else { "unset" }
        )
    }
}

use crate::formats::{
    parse_eml, parse_ics, parse_mbox, parse_vcf, write_eml, write_ics, write_mbox, write_vcf,
};
use crate::model::{
    build_month_grid, clamp_char_boundary, display_sender_name, extract_email_addr, format_ymd,
    make_short_date, next_char_boundary, next_month, normalize_hhmm, parse_ymd, prev_char_boundary,
    prev_month, starter_contacts, starter_events, starter_messages, CalendarEvent, Contact,
    ContactGroup, MailFolder, MailMessage, MonthCell, DEFAULT_ACCOUNT, DEFAULT_DAY, DEFAULT_MONTH,
    DEFAULT_YEAR,
};

// ===========================================================================
// Window & Layout Constants (900 x 600 at (62, 48), strictly integer math)
// ===========================================================================

pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;
pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;

pub const TOP1_TOP: i32 = 32;
pub const TOP1_H: i32 = 36;
pub const TOP2_TOP: i32 = 68;
pub const TOP2_H: i32 = 32;
pub const BODY_TOP: i32 = 100;
pub const STATUS_H: i32 = 26;
pub const STATUS_TOP: i32 = WIN_H as i32 - STATUS_H; // 574
pub const BODY_H: i32 = STATUS_TOP - BODY_TOP; // 474

pub const SIDEBAR_W: i32 = 171;
pub const LIST_LEFT: i32 = 1 + SIDEBAR_W; // 172
pub const LIST_W: i32 = 290;
pub const DETAIL_LEFT: i32 = LIST_LEFT + LIST_W; // 462
pub const DETAIL_W: i32 = WIN_W as i32 - 1 - DETAIL_LEFT; // 437

pub const CAL_GRID_RIGHT: i32 = 562;
pub const AGENDA_LEFT: i32 = CAL_GRID_RIGHT;
pub const AGENDA_W: i32 = WIN_W as i32 - 1 - AGENDA_LEFT; // 337

pub const VISIBLE_MAIL_ROWS: usize = 7;
pub const VISIBLE_CONTACT_ROWS: usize = 7;
pub const VISIBLE_AGENDA_ROWS: usize = 4;

pub const MAX_IO_BYTES: usize = 1024 * 1024;
pub const STORE_DIR: &str = "/home/.appdata/mailstudio";
pub const STORE_MBOX: &str = "/home/.appdata/mailstudio/mailbox.mbox";
pub const STORE_ICS: &str = "/home/.appdata/mailstudio/calendar.ics";
pub const STORE_VCF: &str = "/home/.appdata/mailstudio/contacts.vcf";

pub const EXPORT_EML_PATH: &str = "/home/message.eml";
pub const EXPORT_MBOX_PATH: &str = "/home/mailbox.mbox";
pub const EXPORT_ICS_PATH: &str = "/home/calendar.ics";
pub const EXPORT_VCF_PATH: &str = "/home/contacts.vcf";

// ===========================================================================
// Mode, Theme, Focus & HitTarget Enums
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Mail,
    Calendar,
    Contacts,
}

impl AppMode {
    pub const ALL: [Self; 3] = [Self::Mail, Self::Calendar, Self::Contacts];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mail => "Mail",
            Self::Calendar => "Calendar",
            Self::Contacts => "Contacts",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioTheme {
    Light,
    Dark,
}

impl StudioTheme {
    pub fn toggle(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopIoBtn {
    ExportEml,
    ExportMbox,
    ExportIcs,
    ExportVcf,
    ImportHome,
    SaveStore,
    QuickMail,
    QuickEvent,
    QuickContact,
}

impl TopIoBtn {
    pub const ALL: [Self; 9] = [
        Self::ExportEml,
        Self::ExportMbox,
        Self::ExportIcs,
        Self::ExportVcf,
        Self::ImportHome,
        Self::SaveStore,
        Self::QuickMail,
        Self::QuickEvent,
        Self::QuickContact,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailReaderBtn {
    Reply,
    Forward,
    Star,
    ToggleRead,
    Archive,
    Delete,
    SaveEmlOrEdit,
}

impl MailReaderBtn {
    pub const ALL: [Self; 7] = [
        Self::Reply,
        Self::Forward,
        Self::Star,
        Self::ToggleRead,
        Self::Archive,
        Self::Delete,
        Self::SaveEmlOrEdit,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    ComposeTo,
    ComposeSubject,
    ComposeBody,
    QuickReply,
    EventTitle,
    EventDate,
    EventStart,
    EventEnd,
    EventLocation,
    EventNotes,
    ContactName,
    ContactEmail,
    ContactPhone,
    ContactOrg,
    ContactRole,
    ContactNotes,
}

impl FocusField {
    pub fn is_text_input(self) -> bool {
        self != Self::None
    }

    pub fn is_multiline(self) -> bool {
        matches!(
            self,
            Self::ComposeBody | Self::QuickReply | Self::EventNotes | Self::ContactNotes
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    ModeTab(AppMode),
    SearchInput,
    ClearSearch,
    ThemeBtn,
    TopIo(TopIoBtn),
    // Mail mode
    MailComposeBtn,
    MailFolder(MailFolder),
    MailFilterAll,
    MailFilterUnread,
    MailListUp,
    MailListDown,
    MailRow(usize),
    MailReaderAction(MailReaderBtn),
    MailReaderScrollUp,
    MailReaderScrollDown,
    MailReaderBody,
    QuickReplyInput,
    QuickReplySend,
    QuickReplyDraft,
    QuickReplyPopout,
    MailMarkAllRead,
    ComposeSend,
    ComposeSaveDraft,
    ComposeSignature,
    ComposeCancel,
    ComposeToInput,
    ComposeSubjectInput,
    ComposeBodyInput,
    // Calendar mode
    CalPrevMonth,
    CalToday,
    CalNextMonth,
    CalNewEvent,
    CalExportIcs,
    CalDayCell(usize),
    AgendaRow(usize),
    EventFormNew,
    EventFormSave,
    EventFormDelete,
    EventTitleInput,
    EventDateInput,
    EventStartInput,
    EventEndInput,
    EventLocationInput,
    EventNotesInput,
    // Contacts mode
    ContactNewBtn,
    ContactGroupFilter(ContactGroup),
    ContactListUp,
    ContactListDown,
    ContactRow(usize),
    ContactEmailBtn,
    ContactSaveBtn,
    ContactDeleteBtn,
    ContactExportVcfBtn,
    ContactScheduleBtn,
    ContactGroupCycleBtn,
    ContactNameInput,
    ContactEmailInput,
    ContactPhoneInput,
    ContactOrgInput,
    ContactRoleInput,
    ContactNotesInput,
}

// ===========================================================================
// Single Source of Truth Layout Geometry
// ===========================================================================

pub struct Layout;

impl Layout {
    pub fn app_control_rect() -> Rect {
        Rect::from_xywh(8, 4, WIN_W as i32 - 88, 24)
    }

    pub fn account_password_rect() -> Rect {
        Rect::from_xywh(10, BODY_TOP + 434, SIDEBAR_W - 18, 24)
    }

    pub fn agenda_scroll_header_rect() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 8, BODY_TOP + 6, AGENDA_W - 16, 24)
    }

    pub fn top1_bar() -> Rect {
        Rect::from_xywh(1, TOP1_TOP, WIN_W as i32 - 2, TOP1_H)
    }

    pub fn top2_bar() -> Rect {
        Rect::from_xywh(1, TOP2_TOP, WIN_W as i32 - 2, TOP2_H)
    }

    pub fn mode_tab(mode: AppMode) -> Rect {
        let (x, w) = match mode {
            AppMode::Mail => (10, 74),
            AppMode::Calendar => (88, 88),
            AppMode::Contacts => (180, 88),
        };
        Rect::from_xywh(x, TOP1_TOP + 5, w, 26)
    }

    pub fn search_input() -> Rect {
        Rect::from_xywh(278, TOP1_TOP + 5, 356, 26)
    }

    pub fn clear_search_btn() -> Rect {
        Rect::from_xywh(638, TOP1_TOP + 5, 26, 26)
    }

    pub fn summary_pill() -> Rect {
        Rect::from_xywh(670, TOP1_TOP + 5, 144, 26)
    }

    pub fn theme_btn() -> Rect {
        Rect::from_xywh(820, TOP1_TOP + 5, 70, 26)
    }

    pub fn top_io_btn(btn: TopIoBtn) -> Rect {
        let (x, w) = match btn {
            TopIoBtn::ExportEml => (10, 80),
            TopIoBtn::ExportMbox => (94, 88),
            TopIoBtn::ExportIcs => (186, 80),
            TopIoBtn::ExportVcf => (270, 80),
            TopIoBtn::ImportHome => (360, 96),
            TopIoBtn::SaveStore => (460, 82),
            TopIoBtn::QuickMail => (554, 66),
            TopIoBtn::QuickEvent => (624, 72),
            TopIoBtn::QuickContact => (700, 84),
        };
        Rect::from_xywh(x, TOP2_TOP + 4, w, 24)
    }

    pub fn rfc_badge_rect() -> Rect {
        Rect::from_xywh(790, TOP2_TOP + 4, 100, 24)
    }

    // Shared 3-column rects (Mail & Contacts)
    pub fn sidebar_rect() -> Rect {
        Rect::from_xywh(1, BODY_TOP, SIDEBAR_W, BODY_H)
    }

    pub fn list_pane_rect() -> Rect {
        Rect::from_xywh(LIST_LEFT, BODY_TOP, LIST_W, BODY_H)
    }

    pub fn detail_pane_rect() -> Rect {
        Rect::from_xywh(DETAIL_LEFT, BODY_TOP, DETAIL_W, BODY_H)
    }

    pub fn sidebar_primary_btn() -> Rect {
        Rect::from_xywh(10, BODY_TOP + 10, SIDEBAR_W - 18, 30)
    }

    pub fn mail_folder_rect(idx: usize) -> Rect {
        Rect::from_xywh(10, BODY_TOP + 48 + idx as i32 * 32, SIDEBAR_W - 18, 28)
    }

    pub fn mail_filter_all_btn() -> Rect {
        Rect::from_xywh(10, BODY_TOP + 264, 73, 24)
    }

    pub fn mail_filter_unread_btn() -> Rect {
        Rect::from_xywh(89, BODY_TOP + 264, 73, 24)
    }

    pub fn sidebar_info_card() -> Rect {
        Rect::from_xywh(10, BODY_TOP + 300, SIDEBAR_W - 18, 162)
    }

    pub fn list_header_rect() -> Rect {
        Rect::from_xywh(LIST_LEFT, BODY_TOP, LIST_W, 30)
    }

    pub fn list_up_btn() -> Rect {
        Rect::from_xywh(LIST_LEFT + LIST_W - 60, BODY_TOP + 4, 26, 22)
    }

    pub fn list_down_btn() -> Rect {
        Rect::from_xywh(LIST_LEFT + LIST_W - 30, BODY_TOP + 4, 26, 22)
    }

    pub fn list_row_rect(slot: usize) -> Rect {
        Rect::from_xywh(
            LIST_LEFT + 6,
            BODY_TOP + 34 + slot as i32 * 62,
            LIST_W - 12,
            58,
        )
    }

    // Mail Reader Pane
    pub fn detail_action_bar() -> Rect {
        Rect::from_xywh(DETAIL_LEFT, BODY_TOP, DETAIL_W, 36)
    }

    pub fn mail_reader_btn(btn: MailReaderBtn) -> Rect {
        let (x, w) = match btn {
            MailReaderBtn::Reply => (470, 52),
            MailReaderBtn::Forward => (526, 44),
            MailReaderBtn::Star => (574, 48),
            MailReaderBtn::ToggleRead => (626, 62),
            MailReaderBtn::Archive => (692, 62),
            MailReaderBtn::Delete => (758, 58),
            MailReaderBtn::SaveEmlOrEdit => (820, 70),
        };
        Rect::from_xywh(x, BODY_TOP + 6, w, 24)
    }

    pub fn mail_header_card() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 40, DETAIL_W - 16, 74)
    }

    pub fn mail_body_rect() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 118, DETAIL_W - 16, 248)
    }

    pub fn mail_reader_up_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + DETAIL_W - 64, BODY_TOP + 122, 24, 20)
    }

    pub fn mail_reader_down_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + DETAIL_W - 36, BODY_TOP + 122, 24, 20)
    }

    pub fn quick_reply_input() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 390, DETAIL_W - 16, 42)
    }

    pub fn quick_reply_send_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 438, 96, 26)
    }

    pub fn quick_reply_draft_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 110, BODY_TOP + 438, 92, 26)
    }

    pub fn quick_reply_popout_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 208, BODY_TOP + 438, 114, 26)
    }

    pub fn mail_mark_all_read_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 328, BODY_TOP + 438, 101, 26)
    }

    // Mail Composer Pane
    pub fn compose_send_btn() -> Rect {
        Rect::from_xywh(470, BODY_TOP + 6, 86, 24)
    }

    pub fn compose_draft_btn() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 6, 86, 24)
    }

    pub fn compose_sig_btn() -> Rect {
        Rect::from_xywh(654, BODY_TOP + 6, 82, 24)
    }

    pub fn compose_cancel_btn() -> Rect {
        Rect::from_xywh(742, BODY_TOP + 6, 66, 24)
    }

    pub fn compose_to_input() -> Rect {
        Rect::from_xywh(522, BODY_TOP + 44, 368, 26)
    }

    pub fn compose_subject_input() -> Rect {
        Rect::from_xywh(522, BODY_TOP + 78, 368, 26)
    }

    pub fn compose_body_input() -> Rect {
        Rect::from_xywh(470, BODY_TOP + 124, 420, 310)
    }

    // Calendar Mode
    pub fn cal_grid_pane() -> Rect {
        Rect::from_xywh(1, BODY_TOP, CAL_GRID_RIGHT - 1, BODY_H)
    }

    pub fn cal_agenda_pane() -> Rect {
        Rect::from_xywh(AGENDA_LEFT, BODY_TOP, AGENDA_W, BODY_H)
    }

    pub fn cal_prev_btn() -> Rect {
        Rect::from_xywh(10, BODY_TOP + 7, 62, 24)
    }

    pub fn cal_today_btn() -> Rect {
        Rect::from_xywh(76, BODY_TOP + 7, 56, 24)
    }

    pub fn cal_next_btn() -> Rect {
        Rect::from_xywh(136, BODY_TOP + 7, 62, 24)
    }

    pub fn cal_month_title_rect() -> Rect {
        Rect::from_xywh(204, BODY_TOP + 7, 192, 24)
    }

    pub fn cal_new_event_btn() -> Rect {
        Rect::from_xywh(402, BODY_TOP + 7, 88, 24)
    }

    pub fn cal_export_ics_btn() -> Rect {
        Rect::from_xywh(494, BODY_TOP + 7, 60, 24)
    }

    pub fn cal_weekday_rect(col: usize) -> Rect {
        Rect::from_xywh(8 + col as i32 * 78, BODY_TOP + 38, 75, 22)
    }

    pub fn cal_day_cell(idx: usize) -> Rect {
        let row = (idx / 7) as i32;
        let col = (idx % 7) as i32;
        Rect::from_xywh(8 + col * 78, BODY_TOP + 62 + row * 67, 75, 63)
    }

    pub fn agenda_row_rect(slot: usize) -> Rect {
        Rect::from_xywh(
            AGENDA_LEFT + 8,
            BODY_TOP + 34 + slot as i32 * 38,
            AGENDA_W - 16,
            34,
        )
    }

    pub fn ev_form_new_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 178, BODY_TOP + 194, 46, 22)
    }

    pub fn ev_form_save_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 228, BODY_TOP + 194, 48, 22)
    }

    pub fn ev_form_del_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 280, BODY_TOP + 194, 48, 22)
    }

    pub fn ev_title_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 66, BODY_TOP + 222, AGENDA_W - 74, 24)
    }

    pub fn ev_date_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 66, BODY_TOP + 252, AGENDA_W - 74, 24)
    }

    pub fn ev_start_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 66, BODY_TOP + 282, 104, 24)
    }

    pub fn ev_end_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 216, BODY_TOP + 282, 112, 24)
    }

    pub fn ev_location_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 66, BODY_TOP + 312, AGENDA_W - 74, 24)
    }

    pub fn ev_notes_input() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 8, BODY_TOP + 356, AGENDA_W - 16, 74)
    }

    pub fn ev_bottom_save_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 8, BODY_TOP + 438, 102, 26)
    }

    pub fn ev_bottom_del_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 116, BODY_TOP + 438, 102, 26)
    }

    pub fn ev_bottom_ics_btn() -> Rect {
        Rect::from_xywh(AGENDA_LEFT + 224, BODY_TOP + 438, 104, 26)
    }

    // Contacts Mode
    pub fn contact_group_rect(idx: usize) -> Rect {
        Rect::from_xywh(10, BODY_TOP + 48 + idx as i32 * 32, SIDEBAR_W - 18, 28)
    }

    pub fn contact_email_btn() -> Rect {
        Rect::from_xywh(470, BODY_TOP + 6, 122, 24)
    }

    pub fn contact_save_btn() -> Rect {
        Rect::from_xywh(598, BODY_TOP + 6, 98, 24)
    }

    pub fn contact_del_btn() -> Rect {
        Rect::from_xywh(702, BODY_TOP + 6, 66, 24)
    }

    pub fn contact_vcf_btn() -> Rect {
        Rect::from_xywh(774, BODY_TOP + 6, 116, 24)
    }

    pub fn contact_banner_rect() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 42, DETAIL_W - 16, 62)
    }

    pub fn contact_name_input() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 114, 328, 26)
    }

    pub fn contact_email_input() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 148, 328, 26)
    }

    pub fn contact_phone_input() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 182, 328, 26)
    }

    pub fn contact_org_input() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 216, 328, 26)
    }

    pub fn contact_role_input() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 250, 328, 26)
    }

    pub fn contact_group_cycle_btn() -> Rect {
        Rect::from_xywh(562, BODY_TOP + 284, 150, 26)
    }

    pub fn contact_notes_input() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 332, DETAIL_W - 16, 98)
    }

    pub fn contact_bottom_email_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 8, BODY_TOP + 438, 148, 26)
    }

    pub fn contact_bottom_meeting_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 162, BODY_TOP + 438, 148, 26)
    }

    pub fn contact_bottom_save_btn() -> Rect {
        Rect::from_xywh(DETAIL_LEFT + 316, BODY_TOP + 438, 113, 26)
    }

    // Status Bar
    pub fn statusbar_rect() -> Rect {
        Rect::from_xywh(1, STATUS_TOP, WIN_W as i32 - 2, STATUS_H)
    }

    pub fn status_left_rect() -> Rect {
        Rect::from_xywh(10, STATUS_TOP + 4, 490, 18)
    }

    pub fn status_right_rect() -> Rect {
        Rect::from_xywh(506, STATUS_TOP + 4, 384, 18)
    }
}

// ===========================================================================
// MailStudioState — Core Application Engine
// ===========================================================================

pub struct MailStudioState {
    pub mode: AppMode,
    pub theme: StudioTheme,
    pub focus: FocusField,
    pub cursor_pos: usize,
    pub search_query: String,

    // Mail
    pub messages: Vec<MailMessage>,
    pub next_msg_id: u32,
    pub folder: MailFolder,
    pub unread_only: bool,
    pub selected_msg_id: Option<u32>,
    pub mail_list_scroll: usize,
    pub reader_scroll: usize,
    pub mail_composing: bool,
    pub compose_editing_draft_id: Option<u32>,
    pub compose_in_reply_to: String,
    pub compose_thread_id: String,
    pub compose_to: String,
    pub compose_subject: String,
    pub compose_body: String,
    pub quick_reply: String,

    // Calendar
    pub events: Vec<CalendarEvent>,
    pub next_event_id: u32,
    pub cal_year: i32,
    pub cal_month: u32,
    pub selected_date: String,
    pub selected_event_id: Option<u32>,
    pub agenda_scroll: usize,
    pub ev_title: String,
    pub ev_date: String,
    pub ev_start: String,
    pub ev_end: String,
    pub ev_location: String,
    pub ev_notes: String,

    // Contacts
    pub contacts: Vec<Contact>,
    pub next_contact_id: u32,
    pub contact_group_filter: ContactGroup,
    pub selected_contact_id: Option<u32>,
    pub contact_list_scroll: usize,
    pub ct_name: String,
    pub ct_email: String,
    pub ct_phone: String,
    pub ct_org: String,
    pub ct_role: String,
    pub ct_group: ContactGroup,
    pub ct_notes: String,

    // Account / Bridge Settings (credentials strictly redacted)
    pub account: AccountSettings,

    // Status & Bounded Semantic Log v1
    pub dirty: bool,
    pub status_msg: String,
    pub status_is_err: bool,
    pub sem_log: SemanticLogger,
}

impl MailStudioState {
    pub fn new() -> Self {
        let messages = starter_messages();
        let events = starter_events();
        let contacts = starter_contacts();

        let next_msg_id = messages.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let next_event_id = events.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let next_contact_id = contacts.iter().map(|c| c.id).max().unwrap_or(0) + 1;

        let mut st = Self {
            mode: AppMode::Mail,
            theme: StudioTheme::Light,
            focus: FocusField::None,
            cursor_pos: 0,
            search_query: String::new(),

            messages,
            next_msg_id,
            folder: MailFolder::Inbox,
            unread_only: false,
            selected_msg_id: Some(1),
            mail_list_scroll: 0,
            reader_scroll: 0,
            mail_composing: false,
            compose_editing_draft_id: None,
            compose_in_reply_to: String::new(),
            compose_thread_id: String::new(),
            compose_to: String::new(),
            compose_subject: String::new(),
            compose_body: String::new(),
            quick_reply: String::new(),

            events,
            next_event_id,
            cal_year: DEFAULT_YEAR,
            cal_month: DEFAULT_MONTH,
            selected_date: format_ymd(DEFAULT_YEAR, DEFAULT_MONTH, DEFAULT_DAY),
            selected_event_id: Some(1),
            agenda_scroll: 0,
            ev_title: String::new(),
            ev_date: format_ymd(DEFAULT_YEAR, DEFAULT_MONTH, DEFAULT_DAY),
            ev_start: String::from("10:00"),
            ev_end: String::from("11:00"),
            ev_location: String::new(),
            ev_notes: String::new(),

            contacts,
            next_contact_id,
            contact_group_filter: ContactGroup::All,
            selected_contact_id: Some(1),
            contact_list_scroll: 0,
            ct_name: String::new(),
            ct_email: String::new(),
            ct_phone: String::new(),
            ct_org: String::new(),
            ct_role: String::new(),
            ct_group: ContactGroup::Team,
            ct_notes: String::new(),

            account: AccountSettings::default_local(),

            dirty: false,
            status_msg: String::from("Ready · RFC 5322 / 5545 / 6350 local PIM workspace"),
            status_is_err: false,
            sem_log: SemanticLogger::new("mailstudio"),
        };
        st.sync_event_form_from_selection();
        st.sync_contact_form_from_selection();
        st.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "mailstudio",
            &format!(
                "mail={} events={} contacts={}",
                st.messages.len(),
                st.events.len(),
                st.contacts.len()
            ),
        );
        st
    }

    pub fn set_account_password(&mut self, actor: LogActor, node_id: u32, secret: &str) {
        if secret.is_empty() {
            self.account.clear_password();
            self.set_status("IMAP/SMTP credential cleared ([REDACTED])", false);
            self.sem_log.log_secret(
                now_ms(),
                actor,
                node_id,
                "account.clear_secret",
                "Account App Password",
            );
        } else {
            self.account.set_password(secret);
            self.set_status("IMAP/SMTP credential updated ([REDACTED])", false);
            self.sem_log.log_secret(
                now_ms(),
                actor,
                node_id,
                "account.set_secret",
                "Account App Password",
            );
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    pub fn toggle_theme(&mut self) {
        self.theme = self.theme.toggle();
        self.set_status(format!("Switched to {} theme", self.theme.label()), false);
    }

    pub fn switch_mode(&mut self, mode: AppMode) {
        self.mode = mode;
        self.focus = FocusField::None;
        if mode == AppMode::Calendar {
            self.sync_event_form_from_selection();
        } else if mode == AppMode::Contacts {
            self.sync_contact_form_from_selection();
        }
        self.set_status(format!("Switched to {} mode", mode.label()), false);
    }

    // -----------------------------------------------------------------------
    // Text Field Focus & Editing Helpers
    // -----------------------------------------------------------------------

    pub fn focus_field(&mut self, field: FocusField) {
        self.focus = field;
        let len = self.focused_str().map(|s| s.len()).unwrap_or(0);
        self.cursor_pos = len;
    }

    pub fn focused_str(&self) -> Option<&str> {
        match self.focus {
            FocusField::None => None,
            FocusField::Search => Some(&self.search_query),
            FocusField::ComposeTo => Some(&self.compose_to),
            FocusField::ComposeSubject => Some(&self.compose_subject),
            FocusField::ComposeBody => Some(&self.compose_body),
            FocusField::QuickReply => Some(&self.quick_reply),
            FocusField::EventTitle => Some(&self.ev_title),
            FocusField::EventDate => Some(&self.ev_date),
            FocusField::EventStart => Some(&self.ev_start),
            FocusField::EventEnd => Some(&self.ev_end),
            FocusField::EventLocation => Some(&self.ev_location),
            FocusField::EventNotes => Some(&self.ev_notes),
            FocusField::ContactName => Some(&self.ct_name),
            FocusField::ContactEmail => Some(&self.ct_email),
            FocusField::ContactPhone => Some(&self.ct_phone),
            FocusField::ContactOrg => Some(&self.ct_org),
            FocusField::ContactRole => Some(&self.ct_role),
            FocusField::ContactNotes => Some(&self.ct_notes),
        }
    }

    fn focused_str_mut(&mut self) -> Option<&mut String> {
        match self.focus {
            FocusField::None => None,
            FocusField::Search => Some(&mut self.search_query),
            FocusField::ComposeTo => Some(&mut self.compose_to),
            FocusField::ComposeSubject => Some(&mut self.compose_subject),
            FocusField::ComposeBody => Some(&mut self.compose_body),
            FocusField::QuickReply => Some(&mut self.quick_reply),
            FocusField::EventTitle => Some(&mut self.ev_title),
            FocusField::EventDate => Some(&mut self.ev_date),
            FocusField::EventStart => Some(&mut self.ev_start),
            FocusField::EventEnd => Some(&mut self.ev_end),
            FocusField::EventLocation => Some(&mut self.ev_location),
            FocusField::EventNotes => Some(&mut self.ev_notes),
            FocusField::ContactName => Some(&mut self.ct_name),
            FocusField::ContactEmail => Some(&mut self.ct_email),
            FocusField::ContactPhone => Some(&mut self.ct_phone),
            FocusField::ContactOrg => Some(&mut self.ct_org),
            FocusField::ContactRole => Some(&mut self.ct_role),
            FocusField::ContactNotes => Some(&mut self.ct_notes),
        }
    }

    pub fn set_field_value(&mut self, field: FocusField, value: &str) {
        self.focus = field;
        let max_len = if field.is_multiline() { 4096 } else { 160 };
        let clean: String = if field.is_multiline() {
            value.chars().take(max_len).collect()
        } else {
            value
                .chars()
                .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
                .take(max_len)
                .collect()
        };
        if let Some(target) = self.focused_str_mut() {
            *target = clean;
            self.cursor_pos = target.len();
        }
        if field == FocusField::Search {
            self.mail_list_scroll = 0;
            self.contact_list_scroll = 0;
            self.ensure_valid_mail_selection();
            self.ensure_valid_contact_selection();
        }
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if !self.focus.is_text_input() {
            return false;
        }
        if ch == '\n' && !self.focus.is_multiline() {
            return false;
        }
        let is_search = self.focus == FocusField::Search;
        let max_len = if self.focus.is_multiline() { 4096 } else { 160 };
        let pos = self.cursor_pos;
        if let Some(s) = self.focused_str_mut() {
            if s.len() + ch.len_utf8() > max_len {
                return false;
            }
            let cpos = clamp_char_boundary(s, pos);
            s.insert(cpos, ch);
            self.cursor_pos = cpos + ch.len_utf8();
        }
        if is_search {
            self.mail_list_scroll = 0;
            self.contact_list_scroll = 0;
            self.ensure_valid_mail_selection();
            self.ensure_valid_contact_selection();
        }
        true
    }

    pub fn insert_str(&mut self, text: &str) -> bool {
        if !self.focus.is_text_input() {
            return false;
        }
        let mut any = false;
        for ch in text.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' && !self.focus.is_multiline() {
                any |= self.insert_char(' ');
            } else {
                any |= self.insert_char(ch);
            }
        }
        any
    }

    pub fn backspace(&mut self) -> bool {
        if !self.focus.is_text_input() {
            return false;
        }
        let is_search = self.focus == FocusField::Search;
        let pos = self.cursor_pos;
        let mut changed = false;
        if let Some(s) = self.focused_str_mut() {
            let end = clamp_char_boundary(s, pos);
            if end > 0 {
                let start = prev_char_boundary(s, end);
                s.drain(start..end);
                self.cursor_pos = start;
                changed = true;
            }
        }
        if changed && is_search {
            self.mail_list_scroll = 0;
            self.contact_list_scroll = 0;
            self.ensure_valid_mail_selection();
            self.ensure_valid_contact_selection();
        }
        changed
    }

    pub fn delete_forward(&mut self) -> bool {
        if !self.focus.is_text_input() {
            return false;
        }
        let is_search = self.focus == FocusField::Search;
        let pos = self.cursor_pos;
        let mut changed = false;
        if let Some(s) = self.focused_str_mut() {
            let start = clamp_char_boundary(s, pos);
            if start < s.len() {
                let end = next_char_boundary(s, start);
                s.drain(start..end);
                self.cursor_pos = start;
                changed = true;
            }
        }
        if changed && is_search {
            self.ensure_valid_mail_selection();
            self.ensure_valid_contact_selection();
        }
        changed
    }

    pub fn move_cursor_left(&mut self) {
        if let Some(s) = self.focused_str() {
            self.cursor_pos = prev_char_boundary(s, self.cursor_pos);
        }
    }

    pub fn move_cursor_right(&mut self) {
        if let Some(s) = self.focused_str() {
            self.cursor_pos = next_char_boundary(s, self.cursor_pos);
        }
    }

    pub fn move_cursor_home(&mut self) {
        self.cursor_pos = 0;
    }

    pub fn move_cursor_end(&mut self) {
        if let Some(s) = self.focused_str() {
            self.cursor_pos = s.len();
        }
    }

    pub fn cycle_focus_tab(&mut self, reverse: bool) {
        let chain: &[FocusField] = match self.mode {
            AppMode::Mail if self.mail_composing => &[
                FocusField::ComposeTo,
                FocusField::ComposeSubject,
                FocusField::ComposeBody,
            ],
            AppMode::Mail => &[FocusField::Search, FocusField::QuickReply],
            AppMode::Calendar => &[
                FocusField::EventTitle,
                FocusField::EventDate,
                FocusField::EventStart,
                FocusField::EventEnd,
                FocusField::EventLocation,
                FocusField::EventNotes,
            ],
            AppMode::Contacts => &[
                FocusField::ContactName,
                FocusField::ContactEmail,
                FocusField::ContactPhone,
                FocusField::ContactOrg,
                FocusField::ContactRole,
                FocusField::ContactNotes,
            ],
        };
        let next = match chain.iter().position(|&f| f == self.focus) {
            Some(i) => {
                if reverse {
                    chain[(i + chain.len() - 1) % chain.len()]
                } else {
                    chain[(i + 1) % chain.len()]
                }
            }
            None => chain[0],
        };
        self.focus_field(next);
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.mail_list_scroll = 0;
        self.contact_list_scroll = 0;
        self.ensure_valid_mail_selection();
        self.ensure_valid_contact_selection();
        self.set_status("Search cleared", false);
    }

    // -----------------------------------------------------------------------
    // Mail Queries & Actions
    // -----------------------------------------------------------------------

    pub fn folder_count(&self, folder: MailFolder) -> usize {
        self.messages.iter().filter(|m| m.matches_folder(folder)).count()
    }

    pub fn folder_unread_count(&self, folder: MailFolder) -> usize {
        self.messages
            .iter()
            .filter(|m| m.matches_folder(folder) && m.unread)
            .count()
    }

    pub fn total_unread_count(&self) -> usize {
        self.messages
            .iter()
            .filter(|m| m.folder != MailFolder::Trash && m.unread)
            .count()
    }

    pub fn filtered_mail_indices(&self) -> Vec<usize> {
        self.messages
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                m.matches_folder(self.folder)
                    && (!self.unread_only || m.unread)
                    && m.matches_query(&self.search_query)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn selected_mail(&self) -> Option<&MailMessage> {
        let id = self.selected_msg_id?;
        self.messages.iter().find(|m| m.id == id)
    }

    pub fn thread_messages_for_selected(&self) -> Vec<&MailMessage> {
        let Some(sel) = self.selected_mail() else {
            return Vec::new();
        };
        if sel.thread_id.is_empty() {
            return alloc::vec![sel];
        }
        let mut out: Vec<&MailMessage> = self
            .messages
            .iter()
            .filter(|m| m.thread_id == sel.thread_id && m.folder != MailFolder::Trash)
            .collect();
        if out.is_empty() {
            out.push(sel);
        }
        out
    }

    pub fn ensure_valid_mail_selection(&mut self) {
        let idxs = self.filtered_mail_indices();
        let still_visible = self
            .selected_msg_id
            .map(|id| idxs.iter().any(|&i| self.messages[i].id == id))
            .unwrap_or(false);
        if !still_visible {
            self.selected_msg_id = idxs.first().map(|&i| self.messages[i].id);
            self.reader_scroll = 0;
        }
        let max_scroll = idxs.len().saturating_sub(VISIBLE_MAIL_ROWS);
        if self.mail_list_scroll > max_scroll {
            self.mail_list_scroll = max_scroll;
        }
    }

    pub fn select_folder(&mut self, folder: MailFolder) {
        self.mode = AppMode::Mail;
        self.folder = folder;
        self.mail_list_scroll = 0;
        self.mail_composing = false;
        self.ensure_valid_mail_selection();
        let cnt = self.filtered_mail_indices().len();
        self.set_status(format!("Folder: {} ({cnt} message(s))", folder.label()), false);
    }

    pub fn select_mail_slot(&mut self, slot: usize) -> bool {
        let idxs = self.filtered_mail_indices();
        let Some(&msg_idx) = idxs.get(self.mail_list_scroll + slot) else {
            return false;
        };
        let msg_id = self.messages[msg_idx].id;
        let is_draft = self.messages[msg_idx].folder == MailFolder::Drafts;
        if self.messages[msg_idx].unread {
            self.messages[msg_idx].unread = false;
            self.dirty = true;
        }
        self.selected_msg_id = Some(msg_id);
        self.reader_scroll = 0;
        self.mail_composing = false;
        let subj = self.messages[msg_idx].subject.clone();
        if is_draft {
            self.set_status(format!("Draft selected: {subj} (click Edit to resume)"), false);
        } else {
            self.set_status(format!("Reading: {subj}"), false);
        }
        true
    }

    pub fn move_mail_selection(&mut self, delta: i32) {
        let idxs = self.filtered_mail_indices();
        if idxs.is_empty() {
            return;
        }
        let cur_pos = self
            .selected_msg_id
            .and_then(|id| idxs.iter().position(|&i| self.messages[i].id == id))
            .unwrap_or(0);
        let next_pos = (cur_pos as i32 + delta).clamp(0, idxs.len() as i32 - 1) as usize;
        if next_pos < self.mail_list_scroll {
            self.mail_list_scroll = next_pos;
        } else if next_pos >= self.mail_list_scroll + VISIBLE_MAIL_ROWS {
            self.mail_list_scroll = next_pos + 1 - VISIBLE_MAIL_ROWS;
        }
        let slot = next_pos - self.mail_list_scroll;
        self.select_mail_slot(slot);
    }

    pub fn start_compose_new(&mut self) {
        self.mode = AppMode::Mail;
        self.mail_composing = true;
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to.clear();
        self.compose_thread_id.clear();
        self.compose_to.clear();
        self.compose_subject.clear();
        self.compose_body.clear();
        self.focus_field(FocusField::ComposeTo);
        self.set_status("Composing new email message", false);
    }

    pub fn start_compose_to(&mut self, to: &str, subject: &str, body: &str) {
        self.mode = AppMode::Mail;
        self.mail_composing = true;
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to.clear();
        self.compose_thread_id.clear();
        self.compose_to = String::from(to);
        self.compose_subject = String::from(subject);
        self.compose_body = String::from(body);
        self.focus_field(if subject.is_empty() {
            FocusField::ComposeSubject
        } else {
            FocusField::ComposeBody
        });
        self.set_status(format!("Composing email to {to}"), false);
    }

    pub fn start_reply(&mut self) -> bool {
        let Some(sel) = self.selected_mail().cloned() else {
            self.set_status("Select a message to reply to", true);
            return false;
        };
        let reply_to = if sel.folder == MailFolder::Sent {
            sel.to.clone()
        } else {
            sel.from.clone()
        };
        let subj = if sel.subject.starts_with("Re:") || sel.subject.starts_with("RE:") {
            sel.subject.clone()
        } else {
            format!("Re: {}", sel.subject)
        };
        let mut quoted = String::new();
        quoted.push_str("\n\nOn ");
        quoted.push_str(&sel.date);
        quoted.push_str(", ");
        quoted.push_str(display_sender_name(&sel.from));
        quoted.push_str(" wrote:\n");
        for line in sel.body.lines().take(6) {
            quoted.push_str("> ");
            quoted.push_str(line);
            quoted.push('\n');
        }

        self.mode = AppMode::Mail;
        self.mail_composing = true;
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to = sel.message_id;
        self.compose_thread_id = sel.thread_id;
        self.compose_to = reply_to;
        self.compose_subject = subj;
        self.compose_body = quoted;
        self.focus = FocusField::ComposeBody;
        self.cursor_pos = 0;
        self.set_status("Replying to thread", false);
        true
    }

    pub fn start_forward(&mut self) -> bool {
        let Some(sel) = self.selected_mail().cloned() else {
            self.set_status("Select a message to forward", true);
            return false;
        };
        let subj = if sel.subject.starts_with("Fwd:") {
            sel.subject.clone()
        } else {
            format!("Fwd: {}", sel.subject)
        };
        let body = format!(
            "\n\n---------- Forwarded message ----------\nFrom: {}\nDate: {}\nSubject: {}\n\n{}",
            sel.from, sel.date, sel.subject, sel.body
        );
        self.mode = AppMode::Mail;
        self.mail_composing = true;
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to.clear();
        self.compose_thread_id.clear();
        self.compose_to.clear();
        self.compose_subject = subj;
        self.compose_body = body;
        self.focus_field(FocusField::ComposeTo);
        self.set_status("Forwarding message — enter recipient", false);
        true
    }

    pub fn edit_selected_draft(&mut self) -> bool {
        let Some(sel) = self.selected_mail().cloned() else {
            return false;
        };
        if sel.folder != MailFolder::Drafts {
            return false;
        }
        self.mail_composing = true;
        self.compose_editing_draft_id = Some(sel.id);
        self.compose_in_reply_to = sel.in_reply_to;
        self.compose_thread_id = sel.thread_id;
        self.compose_to = sel.to;
        self.compose_subject = sel.subject;
        self.compose_body = sel.body;
        self.focus_field(FocusField::ComposeBody);
        self.set_status("Editing draft", false);
        true
    }

    pub fn insert_signature(&mut self) {
        if self.mail_composing {
            if !self.compose_body.ends_with('\n') && !self.compose_body.is_empty() {
                self.compose_body.push('\n');
            }
            self.compose_body
                .push_str("\n--\nAlex Kim | FreeModOS MailStudio Pro");
            self.focus_field(FocusField::ComposeBody);
            self.set_status("Inserted signature", false);
        }
    }

    pub fn toggle_star_selected(&mut self) -> bool {
        let Some(id) = self.selected_msg_id else {
            return false;
        };
        if let Some(m) = self.messages.iter_mut().find(|m| m.id == id) {
            m.starred = !m.starred;
            let state = if m.starred { "Starred" } else { "Unstarred" };
            self.dirty = true;
            self.ensure_valid_mail_selection();
            self.set_status(format!("{state} message"), false);
            return true;
        }
        false
    }

    pub fn toggle_read_selected(&mut self) -> bool {
        let Some(id) = self.selected_msg_id else {
            return false;
        };
        if let Some(m) = self.messages.iter_mut().find(|m| m.id == id) {
            m.unread = !m.unread;
            let lbl = if m.unread { "unread" } else { "read" };
            self.dirty = true;
            self.set_status(format!("Marked message as {lbl}"), false);
            return true;
        }
        false
    }

    pub fn mark_all_folder_read(&mut self) {
        let mut count = 0usize;
        for m in &mut self.messages {
            if m.matches_folder(self.folder) && m.unread {
                m.unread = false;
                count += 1;
            }
        }
        if count > 0 {
            self.dirty = true;
        }
        self.set_status(format!("Marked {count} message(s) as read"), false);
    }

    pub fn archive_selected(&mut self) -> bool {
        let Some(id) = self.selected_msg_id else {
            return false;
        };
        if let Some(m) = self.messages.iter_mut().find(|m| m.id == id) {
            m.folder = MailFolder::Archive;
            m.unread = false;
            self.dirty = true;
            self.ensure_valid_mail_selection();
            self.set_status("Archived message", false);
            return true;
        }
        false
    }

    pub fn delete_selected_mail(&mut self) -> bool {
        let Some(id) = self.selected_msg_id else {
            return false;
        };
        if let Some(pos) = self.messages.iter().position(|m| m.id == id) {
            if self.messages[pos].folder == MailFolder::Trash {
                self.messages.remove(pos);
                self.set_status("Permanently deleted message from Trash", false);
            } else {
                self.messages[pos].folder = MailFolder::Trash;
                self.messages[pos].unread = false;
                self.set_status("Moved message to Trash", false);
            }
            self.dirty = true;
            self.ensure_valid_mail_selection();
            return true;
        }
        false
    }

    pub fn save_draft(&mut self, fs: &mut dyn FsBackend) -> bool {
        let to = String::from(self.compose_to.trim());
        let subject = if self.compose_subject.trim().is_empty() {
            String::from("(Untitled Draft)")
        } else {
            String::from(self.compose_subject.trim())
        };
        let body = self.compose_body.clone();
        let date = String::from("Fri, 25 Dec 2026 12:30:00 +0900");

        if let Some(did) = self.compose_editing_draft_id {
            if let Some(m) = self.messages.iter_mut().find(|m| m.id == did) {
                m.to = to;
                m.subject = subject;
                m.body = body;
                m.date = date.clone();
                m.short_date = make_short_date(&date);
                m.folder = MailFolder::Drafts;
                self.selected_msg_id = Some(did);
            }
        } else {
            let id = self.next_msg_id;
            self.next_msg_id += 1;
            let mid = format!("<draft-{id}@mailstudio.freemodos.local>");
            let tid = if self.compose_thread_id.is_empty() {
                mid.clone()
            } else {
                self.compose_thread_id.clone()
            };
            self.messages.insert(
                0,
                MailMessage {
                    id,
                    message_id: mid,
                    in_reply_to: self.compose_in_reply_to.clone(),
                    thread_id: tid,
                    from: String::from(DEFAULT_ACCOUNT),
                    to,
                    subject,
                    date: date.clone(),
                    short_date: make_short_date(&date),
                    body,
                    folder: MailFolder::Drafts,
                    unread: false,
                    starred: false,
                },
            );
            self.compose_editing_draft_id = Some(id);
            self.selected_msg_id = Some(id);
        }
        self.folder = MailFolder::Drafts;
        self.mail_composing = false;
        self.focus = FocusField::None;
        self.dirty = true;
        self.save_store(fs);
        self.set_status("Saved draft to Drafts folder", false);
        true
    }

    pub fn send_composed_mail(&mut self, fs: &mut dyn FsBackend) -> bool {
        let to = self.compose_to.trim();
        if to.is_empty() {
            self.set_status("Recipient (To:) cannot be empty", true);
            return false;
        }
        let subject = if self.compose_subject.trim().is_empty() {
            String::from("(No Subject)")
        } else {
            String::from(self.compose_subject.trim())
        };
        let body = self.compose_body.clone();
        let date = String::from("Fri, 25 Dec 2026 12:45:00 +0900");

        if let Some(did) = self.compose_editing_draft_id.take() {
            if let Some(pos) = self.messages.iter().position(|m| m.id == did) {
                self.messages.remove(pos);
            }
        }

        let id = self.next_msg_id;
        self.next_msg_id += 1;
        let mid = format!("<sent-{id}@mailstudio.freemodos.local>");
        let tid = if self.compose_thread_id.is_empty() {
            mid.clone()
        } else {
            self.compose_thread_id.clone()
        };
        let to_owned = String::from(to);
        let msg = MailMessage {
            id,
            message_id: mid,
            in_reply_to: self.compose_in_reply_to.clone(),
            thread_id: tid,
            from: String::from(DEFAULT_ACCOUNT),
            to: to_owned.clone(),
            subject,
            date: date.clone(),
            short_date: make_short_date(&date),
            body,
            folder: MailFolder::Sent,
            unread: false,
            starred: false,
        };

        let eml_text = write_eml(&msg);
        let eml_path = format!("/home/sent_{id}.eml");
        let _ = fs.write_file(&eml_path, eml_text.as_bytes());
        let _ = fs.write_file(EXPORT_EML_PATH, eml_text.as_bytes());

        self.messages.insert(0, msg);
        self.selected_msg_id = Some(id);
        self.folder = MailFolder::Sent;
        self.mail_composing = false;
        self.compose_to.clear();
        self.compose_subject.clear();
        self.compose_body.clear();
        self.compose_in_reply_to.clear();
        self.compose_thread_id.clear();
        self.focus = FocusField::None;
        self.dirty = true;
        self.save_store(fs);
        self.sem_log.log_net(
            now_ms(),
            "mail.send",
            &to_owned,
            &format!("id={id} eml={eml_path}"),
        );
        self.set_status(format!("Sent to Sent folder + exported {eml_path}"), false);
        true
    }

    pub fn send_quick_reply(&mut self, fs: &mut dyn FsBackend) -> bool {
        let reply_body = String::from(self.quick_reply.trim());
        if reply_body.is_empty() {
            self.set_status("Type a Quick Reply message first", true);
            return false;
        }
        let Some(sel) = self.selected_mail().cloned() else {
            self.set_status("Select a message before replying", true);
            return false;
        };
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to = sel.message_id;
        self.compose_thread_id = sel.thread_id;
        self.compose_to = if sel.folder == MailFolder::Sent {
            sel.to
        } else {
            sel.from
        };
        self.compose_subject = if sel.subject.starts_with("Re:") {
            sel.subject
        } else {
            format!("Re: {}", sel.subject)
        };
        self.compose_body = reply_body;
        self.quick_reply.clear();
        self.send_composed_mail(fs)
    }

    pub fn save_quick_reply_draft(&mut self, fs: &mut dyn FsBackend) -> bool {
        let Some(sel) = self.selected_mail().cloned() else {
            return false;
        };
        self.compose_editing_draft_id = None;
        self.compose_in_reply_to = sel.message_id;
        self.compose_thread_id = sel.thread_id;
        self.compose_to = sel.from;
        self.compose_subject = if sel.subject.starts_with("Re:") {
            sel.subject
        } else {
            format!("Re: {}", sel.subject)
        };
        self.compose_body = self.quick_reply.clone();
        self.quick_reply.clear();
        self.save_draft(fs)
    }

    // -----------------------------------------------------------------------
    // Calendar Queries & Actions
    // -----------------------------------------------------------------------

    pub fn month_grid(&self) -> [MonthCell; 42] {
        build_month_grid(self.cal_year, self.cal_month)
    }

    pub fn events_on_date(&self, ymd: &str) -> Vec<&CalendarEvent> {
        let mut out: Vec<&CalendarEvent> = self
            .events
            .iter()
            .filter(|e| e.date == ymd && e.matches_query(&self.search_query))
            .collect();
        out.sort_by(|a, b| a.start_time.cmp(&b.start_time));
        out
    }

    pub fn selected_day_event_ids(&self) -> Vec<u32> {
        self.events_on_date(&self.selected_date)
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    pub fn calendar_prev_month(&mut self) {
        let (y, m) = prev_month(self.cal_year, self.cal_month);
        self.cal_year = y;
        self.cal_month = m;
        self.select_calendar_date(&format_ymd(y, m, 1));
    }

    pub fn calendar_next_month(&mut self) {
        let (y, m) = next_month(self.cal_year, self.cal_month);
        self.cal_year = y;
        self.cal_month = m;
        self.select_calendar_date(&format_ymd(y, m, 1));
    }

    pub fn calendar_jump_today(&mut self) {
        self.cal_year = DEFAULT_YEAR;
        self.cal_month = DEFAULT_MONTH;
        self.select_calendar_date(&format_ymd(DEFAULT_YEAR, DEFAULT_MONTH, DEFAULT_DAY));
    }

    pub fn select_calendar_date(&mut self, ymd: &str) {
        if let Some((y, m, _)) = parse_ymd(ymd) {
            self.cal_year = y;
            self.cal_month = m;
        }
        self.selected_date = String::from(ymd);
        self.agenda_scroll = 0;
        let ids = self.selected_day_event_ids();
        self.selected_event_id = ids.first().copied();
        self.sync_event_form_from_selection();
        let cnt = ids.len();
        self.set_status(format!("Selected {ymd} ({cnt} event(s))"), false);
    }

    pub fn select_calendar_cell(&mut self, cell_idx: usize) -> bool {
        if cell_idx >= 42 {
            return false;
        }
        let grid = self.month_grid();
        let ymd = grid[cell_idx].ymd_string();
        self.select_calendar_date(&ymd);
        true
    }

    pub fn select_agenda_slot(&mut self, slot: usize) -> bool {
        let ids = self.selected_day_event_ids();
        let Some(&eid) = ids.get(self.agenda_scroll + slot) else {
            return false;
        };
        self.selected_event_id = Some(eid);
        self.sync_event_form_from_selection();
        true
    }

    pub fn sync_event_form_from_selection(&mut self) {
        if let Some(eid) = self.selected_event_id {
            if let Some(ev) = self.events.iter().find(|e| e.id == eid).cloned() {
                self.ev_title = ev.title;
                self.ev_date = ev.date;
                self.ev_start = ev.start_time;
                self.ev_end = ev.end_time;
                self.ev_location = ev.location;
                self.ev_notes = ev.notes;
                return;
            }
        }
        self.ev_title.clear();
        self.ev_date = self.selected_date.clone();
        self.ev_start = String::from("10:00");
        self.ev_end = String::from("11:00");
        self.ev_location.clear();
        self.ev_notes.clear();
    }

    pub fn start_new_event(&mut self) {
        self.mode = AppMode::Calendar;
        self.selected_event_id = None;
        self.ev_title.clear();
        self.ev_date = self.selected_date.clone();
        self.ev_start = String::from("10:00");
        self.ev_end = String::from("11:00");
        self.ev_location.clear();
        self.ev_notes.clear();
        self.focus_field(FocusField::EventTitle);
        self.set_status(format!("Creating event on {}", self.selected_date), false);
    }

    pub fn save_event(&mut self, fs: &mut dyn FsBackend) -> bool {
        let title = self.ev_title.trim();
        if title.is_empty() {
            self.set_status("Event Title cannot be empty", true);
            return false;
        }
        let date = if let Some((y, m, d)) = parse_ymd(&self.ev_date) {
            self.cal_year = y;
            self.cal_month = m;
            format_ymd(y, m, d)
        } else {
            self.set_status("Invalid Date format — use YYYY-MM-DD", true);
            return false;
        };
        let start = normalize_hhmm(&self.ev_start, "10:00");
        let end = normalize_hhmm(&self.ev_end, "11:00");
        let location = String::from(self.ev_location.trim());
        let notes = String::from(self.ev_notes.trim());

        if let Some(eid) = self.selected_event_id {
            if let Some(ev) = self.events.iter_mut().find(|e| e.id == eid) {
                ev.title = String::from(title);
                ev.date = date.clone();
                ev.start_time = start;
                ev.end_time = end;
                ev.location = location;
                ev.notes = notes;
            }
        } else {
            let id = self.next_event_id;
            self.next_event_id += 1;
            let uid = format!("evt-{}-{id}@mailstudio.freemodos.local", date.replace('-', ""));
            self.events.push(CalendarEvent {
                id,
                uid,
                title: String::from(title),
                date: date.clone(),
                start_time: start,
                end_time: end,
                location,
                notes,
                color_idx: (id % 4) as u8,
            });
            self.selected_event_id = Some(id);
        }
        self.selected_date = date.clone();
        self.ev_date = date;
        self.dirty = true;
        self.save_store(fs);
        self.set_status("Saved calendar event", false);
        true
    }

    pub fn delete_selected_event(&mut self, fs: &mut dyn FsBackend) -> bool {
        let Some(eid) = self.selected_event_id else {
            self.set_status("No event selected to delete", true);
            return false;
        };
        if let Some(pos) = self.events.iter().position(|e| e.id == eid) {
            self.events.remove(pos);
            let ids = self.selected_day_event_ids();
            self.selected_event_id = ids.first().copied();
            self.sync_event_form_from_selection();
            self.dirty = true;
            self.save_store(fs);
            self.set_status("Deleted calendar event", false);
            return true;
        }
        false
    }

    // -----------------------------------------------------------------------
    // Contacts Queries & Actions
    // -----------------------------------------------------------------------

    pub fn group_count(&self, group: ContactGroup) -> usize {
        self.contacts.iter().filter(|c| c.matches_group(group)).count()
    }

    pub fn filtered_contact_indices(&self) -> Vec<usize> {
        self.contacts
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.matches_group(self.contact_group_filter) && c.matches_query(&self.search_query)
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn selected_contact(&self) -> Option<&Contact> {
        let id = self.selected_contact_id?;
        self.contacts.iter().find(|c| c.id == id)
    }

    pub fn ensure_valid_contact_selection(&mut self) {
        let idxs = self.filtered_contact_indices();
        let ok = self
            .selected_contact_id
            .map(|id| idxs.iter().any(|&i| self.contacts[i].id == id))
            .unwrap_or(false);
        if !ok {
            self.selected_contact_id = idxs.first().map(|&i| self.contacts[i].id);
            self.sync_contact_form_from_selection();
        }
        let max_scroll = idxs.len().saturating_sub(VISIBLE_CONTACT_ROWS);
        if self.contact_list_scroll > max_scroll {
            self.contact_list_scroll = max_scroll;
        }
    }

    pub fn select_contact_group(&mut self, group: ContactGroup) {
        self.mode = AppMode::Contacts;
        self.contact_group_filter = group;
        self.contact_list_scroll = 0;
        self.ensure_valid_contact_selection();
        let cnt = self.filtered_contact_indices().len();
        self.set_status(format!("Contacts group: {} ({cnt})", group.label()), false);
    }

    pub fn select_contact_slot(&mut self, slot: usize) -> bool {
        let idxs = self.filtered_contact_indices();
        let Some(&idx) = idxs.get(self.contact_list_scroll + slot) else {
            return false;
        };
        let cid = self.contacts[idx].id;
        self.selected_contact_id = Some(cid);
        self.sync_contact_form_from_selection();
        self.set_status(format!("Selected contact: {}", self.ct_name), false);
        true
    }

    pub fn move_contact_selection(&mut self, delta: i32) {
        let idxs = self.filtered_contact_indices();
        if idxs.is_empty() {
            return;
        }
        let cur = self
            .selected_contact_id
            .and_then(|id| idxs.iter().position(|&i| self.contacts[i].id == id))
            .unwrap_or(0);
        let next = (cur as i32 + delta).clamp(0, idxs.len() as i32 - 1) as usize;
        if next < self.contact_list_scroll {
            self.contact_list_scroll = next;
        } else if next >= self.contact_list_scroll + VISIBLE_CONTACT_ROWS {
            self.contact_list_scroll = next + 1 - VISIBLE_CONTACT_ROWS;
        }
        self.select_contact_slot(next - self.contact_list_scroll);
    }

    pub fn sync_contact_form_from_selection(&mut self) {
        if let Some(c) = self.selected_contact().cloned() {
            self.ct_name = c.full_name;
            self.ct_email = c.email;
            self.ct_phone = c.phone;
            self.ct_org = c.organization;
            self.ct_role = c.role;
            self.ct_group = c.group;
            self.ct_notes = c.notes;
        } else {
            self.ct_name.clear();
            self.ct_email.clear();
            self.ct_phone.clear();
            self.ct_org.clear();
            self.ct_role.clear();
            self.ct_group = ContactGroup::Team;
            self.ct_notes.clear();
        }
    }

    pub fn start_new_contact(&mut self) {
        self.mode = AppMode::Contacts;
        self.selected_contact_id = None;
        self.ct_name.clear();
        self.ct_email.clear();
        self.ct_phone.clear();
        self.ct_org.clear();
        self.ct_role.clear();
        self.ct_group = if self.contact_group_filter == ContactGroup::All {
            ContactGroup::Team
        } else {
            self.contact_group_filter
        };
        self.ct_notes.clear();
        self.focus_field(FocusField::ContactName);
        self.set_status("Adding new contact", false);
    }

    pub fn cycle_contact_group(&mut self) {
        self.ct_group = self.ct_group.cycle_assigned();
        self.set_status(format!("Contact group set to {}", self.ct_group.label()), false);
    }

    pub fn save_contact(&mut self, fs: &mut dyn FsBackend) -> bool {
        let name = self.ct_name.trim();
        let email = self.ct_email.trim();
        if name.is_empty() && email.is_empty() {
            self.set_status("Contact Name or Email is required", true);
            return false;
        }
        let full_name = if name.is_empty() {
            String::from(email)
        } else {
            String::from(name)
        };

        if let Some(cid) = self.selected_contact_id {
            if let Some(c) = self.contacts.iter_mut().find(|c| c.id == cid) {
                c.full_name = full_name.clone();
                c.email = String::from(email);
                c.phone = String::from(self.ct_phone.trim());
                c.organization = String::from(self.ct_org.trim());
                c.role = String::from(self.ct_role.trim());
                c.group = self.ct_group;
                c.notes = String::from(self.ct_notes.trim());
            }
        } else {
            let id = self.next_contact_id;
            self.next_contact_id += 1;
            self.contacts.push(Contact {
                id,
                full_name: full_name.clone(),
                email: String::from(email),
                phone: String::from(self.ct_phone.trim()),
                organization: String::from(self.ct_org.trim()),
                role: String::from(self.ct_role.trim()),
                group: self.ct_group,
                notes: String::from(self.ct_notes.trim()),
            });
            self.selected_contact_id = Some(id);
        }
        self.dirty = true;
        self.save_store(fs);
        self.set_status(format!("Saved contact: {full_name}"), false);
        true
    }

    pub fn delete_selected_contact(&mut self, fs: &mut dyn FsBackend) -> bool {
        let Some(cid) = self.selected_contact_id else {
            self.set_status("No contact selected to delete", true);
            return false;
        };
        if let Some(pos) = self.contacts.iter().position(|c| c.id == cid) {
            let name = self.contacts[pos].full_name.clone();
            self.contacts.remove(pos);
            self.ensure_valid_contact_selection();
            self.dirty = true;
            self.save_store(fs);
            self.set_status(format!("Deleted contact: {name}"), false);
            return true;
        }
        false
    }

    /// One-click "Email Contact" button switching straight to Mail Composer!
    pub fn email_selected_contact(&mut self) -> bool {
        let recipient = if !self.ct_email.trim().is_empty() {
            if self.ct_name.trim().is_empty() {
                String::from(self.ct_email.trim())
            } else {
                format!("{} <{}>", self.ct_name.trim(), self.ct_email.trim())
            }
        } else if let Some(c) = self.selected_contact() {
            c.formatted_recipient()
        } else {
            self.set_status("Select a contact with an email address first", true);
            return false;
        };
        self.start_compose_to(&recipient, "", "");
        true
    }

    /// One-click "Schedule Meeting" handoff from Contacts to Calendar Event Editor.
    pub fn schedule_meeting_with_contact(&mut self) -> bool {
        let name = if !self.ct_name.trim().is_empty() {
            self.ct_name.clone()
        } else if let Some(c) = self.selected_contact() {
            c.full_name.clone()
        } else {
            return false;
        };
        let email = self.ct_email.clone();
        self.start_new_event();
        self.ev_title = format!("Sync with {name}");
        self.ev_notes = if email.is_empty() {
            format!("Attendee: {name}")
        } else {
            format!("Attendee: {name} <{email}>")
        };
        self.focus_field(FocusField::EventTitle);
        self.set_status(format!("Scheduling meeting with {name}"), false);
        true
    }

    // -----------------------------------------------------------------------
    // Local Persistence (`/home/.appdata/mailstudio`) & `/home` Import/Export
    // -----------------------------------------------------------------------

    pub fn load_store(&mut self, fs: &dyn FsBackend) {
        let mut loaded_any = false;
        if let Ok(bytes) = fs.read_file(STORE_MBOX, MAX_IO_BYTES) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(msgs) = parse_mbox(text, 1) {
                    if !msgs.is_empty() {
                        self.next_msg_id = msgs.iter().map(|m| m.id).max().unwrap_or(0) + 1;
                        self.messages = msgs;
                        self.ensure_valid_mail_selection();
                        loaded_any = true;
                    }
                }
            }
        }
        if let Ok(bytes) = fs.read_file(STORE_ICS, MAX_IO_BYTES) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(evts) = parse_ics(text, 1) {
                    if !evts.is_empty() {
                        self.next_event_id = evts.iter().map(|e| e.id).max().unwrap_or(0) + 1;
                        self.events = evts;
                        let ids = self.selected_day_event_ids();
                        self.selected_event_id = ids.first().copied();
                        self.sync_event_form_from_selection();
                        loaded_any = true;
                    }
                }
            }
        }
        if let Ok(bytes) = fs.read_file(STORE_VCF, MAX_IO_BYTES) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(cts) = parse_vcf(text, 1) {
                    if !cts.is_empty() {
                        self.next_contact_id = cts.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                        self.contacts = cts;
                        self.ensure_valid_contact_selection();
                        loaded_any = true;
                    }
                }
            }
        }
        if loaded_any {
            self.dirty = false;
            self.set_status("Loaded local PIM store from /home/.appdata/mailstudio", false);
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "store.load",
                STORE_DIR,
                &format!(
                    "mail={} ev={} ct={}",
                    self.messages.len(),
                    self.events.len(),
                    self.contacts.len()
                ),
            );
        }
    }

    pub fn save_store(&mut self, fs: &mut dyn FsBackend) -> bool {
        let _ = fs.ensure_dir_tree(STORE_DIR);
        let mbox = write_mbox(&self.messages);
        let ics = write_ics(&self.events);
        let vcf = write_vcf(&self.contacts);
        let r1 = fs.write_file(STORE_MBOX, mbox.as_bytes());
        let r2 = fs.write_file(STORE_ICS, ics.as_bytes());
        let r3 = fs.write_file(STORE_VCF, vcf.as_bytes());
        if r1.is_ok() && r2.is_ok() && r3.is_ok() {
            self.dirty = false;
            self.set_status(
                format!(
                    "Saved store ({} mail, {} events, {} contacts) to {STORE_DIR}",
                    self.messages.len(),
                    self.events.len(),
                    self.contacts.len()
                ),
                false,
            );
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "store.save",
                STORE_DIR,
                &format!(
                    "mail={} ev={} ct={}",
                    self.messages.len(),
                    self.events.len(),
                    self.contacts.len()
                ),
            );
            true
        } else {
            self.set_status("Failed writing /home/.appdata/mailstudio", true);
            self.sem_log
                .log_error(now_ms(), 0, "store.save", STORE_DIR, "write failed");
            false
        }
    }

    pub fn export_selected_eml(&mut self, fs: &mut dyn FsBackend) -> bool {
        let Some(msg) = self.selected_mail().or_else(|| self.messages.first()).cloned() else {
            self.set_status("No message available to export", true);
            self.sem_log
                .log_error(now_ms(), 0, "export.eml", EXPORT_EML_PATH, "no message selected");
            return false;
        };
        let eml = write_eml(&msg);
        match fs.write_file(EXPORT_EML_PATH, eml.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!("Exported {EXPORT_EML_PATH} ({} B)", eml.len()),
                    false,
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.eml",
                    EXPORT_EML_PATH,
                    &format!("{}B", eml.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export EML failed: {e}"), true);
                self.sem_log
                    .log_error(now_ms(), 0, "export.eml", EXPORT_EML_PATH, &e);
                false
            }
        }
    }

    pub fn export_mbox_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let mbox = write_mbox(&self.messages);
        match fs.write_file(EXPORT_MBOX_PATH, mbox.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!(
                        "Exported {EXPORT_MBOX_PATH} ({} msg, {} B)",
                        self.messages.len(),
                        mbox.len()
                    ),
                    false,
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.mbox",
                    EXPORT_MBOX_PATH,
                    &format!("{} msg {}B", self.messages.len(), mbox.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export MBOX failed: {e}"), true);
                self.sem_log
                    .log_error(now_ms(), 0, "export.mbox", EXPORT_MBOX_PATH, &e);
                false
            }
        }
    }

    pub fn export_ics_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let ics = write_ics(&self.events);
        match fs.write_file(EXPORT_ICS_PATH, ics.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!(
                        "Exported {EXPORT_ICS_PATH} ({} events, {} B)",
                        self.events.len(),
                        ics.len()
                    ),
                    false,
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.ics",
                    EXPORT_ICS_PATH,
                    &format!("{} ev {}B", self.events.len(), ics.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export ICS failed: {e}"), true);
                self.sem_log
                    .log_error(now_ms(), 0, "export.ics", EXPORT_ICS_PATH, &e);
                false
            }
        }
    }

    pub fn export_vcf_file(&mut self, fs: &mut dyn FsBackend) -> bool {
        let vcf = write_vcf(&self.contacts);
        match fs.write_file(EXPORT_VCF_PATH, vcf.as_bytes()) {
            Ok(()) => {
                self.set_status(
                    format!(
                        "Exported {EXPORT_VCF_PATH} ({} contacts, {} B)",
                        self.contacts.len(),
                        vcf.len()
                    ),
                    false,
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.vcf",
                    EXPORT_VCF_PATH,
                    &format!("{} ct {}B", self.contacts.len(), vcf.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export VCF failed: {e}"), true);
                self.sem_log
                    .log_error(now_ms(), 0, "export.vcf", EXPORT_VCF_PATH, &e);
                false
            }
        }
    }

    pub fn import_from_home(&mut self, fs: &dyn FsBackend) -> usize {
        let Ok(entries) = fs.list_dir("/home") else {
            self.set_status("Could not list /home for import", true);
            self.sem_log
                .log_error(now_ms(), 0, "import.home", "/home", "list_dir failed");
            return 0;
        };
        let mut imported_msgs = 0usize;
        let mut imported_evts = 0usize;
        let mut imported_cts = 0usize;

        for ent in entries {
            if ent.is_dir {
                continue;
            }
            let lower = ent.name.to_ascii_lowercase();
            let full_path = format!("/home/{}", ent.name);
            let Ok(bytes) = fs.read_file(&full_path, MAX_IO_BYTES) else {
                continue;
            };
            let Ok(text) = core::str::from_utf8(&bytes) else {
                continue;
            };

            if lower.ends_with(".eml") {
                if let Ok(mut msg) = parse_eml(text, self.next_msg_id) {
                    if !self.messages.iter().any(|m| m.message_id == msg.message_id) {
                        msg.id = self.next_msg_id;
                        self.next_msg_id += 1;
                        self.messages.insert(0, msg);
                        imported_msgs += 1;
                    }
                }
            } else if lower.ends_with(".mbox") {
                if let Ok(msgs) = parse_mbox(text, self.next_msg_id) {
                    for mut msg in msgs {
                        if !self.messages.iter().any(|m| m.message_id == msg.message_id) {
                            msg.id = self.next_msg_id;
                            self.next_msg_id += 1;
                            self.messages.push(msg);
                            imported_msgs += 1;
                        }
                    }
                }
            } else if lower.ends_with(".ics") {
                if let Ok(evts) = parse_ics(text, self.next_event_id) {
                    for mut ev in evts {
                        if !self.events.iter().any(|e| e.uid == ev.uid) {
                            ev.id = self.next_event_id;
                            self.next_event_id += 1;
                            self.events.push(ev);
                            imported_evts += 1;
                        }
                    }
                }
            } else if lower.ends_with(".vcf") {
                if let Ok(cts) = parse_vcf(text, self.next_contact_id) {
                    for mut ct in cts {
                        let email_k = extract_email_addr(&ct.email);
                        let dup = !ct.email.is_empty()
                            && self
                                .contacts
                                .iter()
                                .any(|c| extract_email_addr(&c.email).eq_ignore_ascii_case(&email_k));
                        if !dup {
                            ct.id = self.next_contact_id;
                            self.next_contact_id += 1;
                            self.contacts.push(ct);
                            imported_cts += 1;
                        }
                    }
                }
            }
        }

        let total = imported_msgs + imported_evts + imported_cts;
        if total > 0 {
            self.dirty = true;
            self.ensure_valid_mail_selection();
            self.sync_event_form_from_selection();
            self.ensure_valid_contact_selection();
            self.set_status(
                format!(
                    "Imported {total} item(s) from /home ({imported_msgs} mail, {imported_evts} ev, {imported_cts} ct)"
                ),
                false,
            );
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "import.home",
                "/home",
                &format!("+{total} ({imported_msgs}m {imported_evts}e {imported_cts}c)"),
            );
        } else {
            self.set_status("No new .eml/.mbox/.ics/.vcf items found in /home", false);
        }
        total
    }

    // -----------------------------------------------------------------------
    // Deterministic Pointer Hit-Testing
    // -----------------------------------------------------------------------

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for m in AppMode::ALL {
            if Layout::mode_tab(m).contains_point(x, y) {
                return Some(HitTarget::ModeTab(m));
            }
        }
        if Layout::search_input().contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }
        if Layout::clear_search_btn().contains_point(x, y) {
            return Some(HitTarget::ClearSearch);
        }
        if Layout::theme_btn().contains_point(x, y) {
            return Some(HitTarget::ThemeBtn);
        }
        for btn in TopIoBtn::ALL {
            if Layout::top_io_btn(btn).contains_point(x, y) {
                return Some(HitTarget::TopIo(btn));
            }
        }

        match self.mode {
            AppMode::Mail => {
                if Layout::sidebar_primary_btn().contains_point(x, y) {
                    return Some(HitTarget::MailComposeBtn);
                }
                for (i, f) in MailFolder::ALL.iter().copied().enumerate() {
                    if Layout::mail_folder_rect(i).contains_point(x, y) {
                        return Some(HitTarget::MailFolder(f));
                    }
                }
                if Layout::mail_filter_all_btn().contains_point(x, y) {
                    return Some(HitTarget::MailFilterAll);
                }
                if Layout::mail_filter_unread_btn().contains_point(x, y) {
                    return Some(HitTarget::MailFilterUnread);
                }
                if Layout::list_up_btn().contains_point(x, y) {
                    return Some(HitTarget::MailListUp);
                }
                if Layout::list_down_btn().contains_point(x, y) {
                    return Some(HitTarget::MailListDown);
                }
                let idxs = self.filtered_mail_indices();
                let vis = idxs
                    .len()
                    .saturating_sub(self.mail_list_scroll)
                    .min(VISIBLE_MAIL_ROWS);
                for slot in 0..vis {
                    if Layout::list_row_rect(slot).contains_point(x, y) {
                        return Some(HitTarget::MailRow(slot));
                    }
                }

                if self.mail_composing {
                    if Layout::compose_send_btn().contains_point(x, y) {
                        return Some(HitTarget::ComposeSend);
                    }
                    if Layout::compose_draft_btn().contains_point(x, y) {
                        return Some(HitTarget::ComposeSaveDraft);
                    }
                    if Layout::compose_sig_btn().contains_point(x, y) {
                        return Some(HitTarget::ComposeSignature);
                    }
                    if Layout::compose_cancel_btn().contains_point(x, y) {
                        return Some(HitTarget::ComposeCancel);
                    }
                    if Layout::compose_to_input().contains_point(x, y) {
                        return Some(HitTarget::ComposeToInput);
                    }
                    if Layout::compose_subject_input().contains_point(x, y) {
                        return Some(HitTarget::ComposeSubjectInput);
                    }
                    if Layout::compose_body_input().contains_point(x, y) {
                        return Some(HitTarget::ComposeBodyInput);
                    }
                } else {
                    for btn in MailReaderBtn::ALL {
                        if Layout::mail_reader_btn(btn).contains_point(x, y) {
                            return Some(HitTarget::MailReaderAction(btn));
                        }
                    }
                    if Layout::mail_reader_up_btn().contains_point(x, y) {
                        return Some(HitTarget::MailReaderScrollUp);
                    }
                    if Layout::mail_reader_down_btn().contains_point(x, y) {
                        return Some(HitTarget::MailReaderScrollDown);
                    }
                    if Layout::mail_body_rect().contains_point(x, y) {
                        return Some(HitTarget::MailReaderBody);
                    }
                    if Layout::quick_reply_input().contains_point(x, y) {
                        return Some(HitTarget::QuickReplyInput);
                    }
                    if Layout::quick_reply_send_btn().contains_point(x, y) {
                        return Some(HitTarget::QuickReplySend);
                    }
                    if Layout::quick_reply_draft_btn().contains_point(x, y) {
                        return Some(HitTarget::QuickReplyDraft);
                    }
                    if Layout::quick_reply_popout_btn().contains_point(x, y) {
                        return Some(HitTarget::QuickReplyPopout);
                    }
                    if Layout::mail_mark_all_read_btn().contains_point(x, y) {
                        return Some(HitTarget::MailMarkAllRead);
                    }
                }
            }
            AppMode::Calendar => {
                if Layout::cal_prev_btn().contains_point(x, y) {
                    return Some(HitTarget::CalPrevMonth);
                }
                if Layout::cal_today_btn().contains_point(x, y) {
                    return Some(HitTarget::CalToday);
                }
                if Layout::cal_next_btn().contains_point(x, y) {
                    return Some(HitTarget::CalNextMonth);
                }
                if Layout::cal_new_event_btn().contains_point(x, y) {
                    return Some(HitTarget::CalNewEvent);
                }
                if Layout::cal_export_ics_btn().contains_point(x, y) {
                    return Some(HitTarget::CalExportIcs);
                }
                for i in 0..42 {
                    if Layout::cal_day_cell(i).contains_point(x, y) {
                        return Some(HitTarget::CalDayCell(i));
                    }
                }
                let day_ids = self.selected_day_event_ids();
                let vis = day_ids
                    .len()
                    .saturating_sub(self.agenda_scroll)
                    .min(VISIBLE_AGENDA_ROWS);
                for slot in 0..vis {
                    if Layout::agenda_row_rect(slot).contains_point(x, y) {
                        return Some(HitTarget::AgendaRow(slot));
                    }
                }
                if Layout::ev_form_new_btn().contains_point(x, y) {
                    return Some(HitTarget::EventFormNew);
                }
                if Layout::ev_form_save_btn().contains_point(x, y)
                    || Layout::ev_bottom_save_btn().contains_point(x, y)
                {
                    return Some(HitTarget::EventFormSave);
                }
                if Layout::ev_form_del_btn().contains_point(x, y)
                    || Layout::ev_bottom_del_btn().contains_point(x, y)
                {
                    return Some(HitTarget::EventFormDelete);
                }
                if Layout::ev_bottom_ics_btn().contains_point(x, y) {
                    return Some(HitTarget::CalExportIcs);
                }
                if Layout::ev_title_input().contains_point(x, y) {
                    return Some(HitTarget::EventTitleInput);
                }
                if Layout::ev_date_input().contains_point(x, y) {
                    return Some(HitTarget::EventDateInput);
                }
                if Layout::ev_start_input().contains_point(x, y) {
                    return Some(HitTarget::EventStartInput);
                }
                if Layout::ev_end_input().contains_point(x, y) {
                    return Some(HitTarget::EventEndInput);
                }
                if Layout::ev_location_input().contains_point(x, y) {
                    return Some(HitTarget::EventLocationInput);
                }
                if Layout::ev_notes_input().contains_point(x, y) {
                    return Some(HitTarget::EventNotesInput);
                }
            }
            AppMode::Contacts => {
                if Layout::sidebar_primary_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactNewBtn);
                }
                for (i, g) in ContactGroup::FILTERS.iter().copied().enumerate() {
                    if Layout::contact_group_rect(i).contains_point(x, y) {
                        return Some(HitTarget::ContactGroupFilter(g));
                    }
                }
                if Layout::list_up_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactListUp);
                }
                if Layout::list_down_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactListDown);
                }
                let idxs = self.filtered_contact_indices();
                let vis = idxs
                    .len()
                    .saturating_sub(self.contact_list_scroll)
                    .min(VISIBLE_CONTACT_ROWS);
                for slot in 0..vis {
                    if Layout::list_row_rect(slot).contains_point(x, y) {
                        return Some(HitTarget::ContactRow(slot));
                    }
                }
                if Layout::contact_email_btn().contains_point(x, y)
                    || Layout::contact_bottom_email_btn().contains_point(x, y)
                {
                    return Some(HitTarget::ContactEmailBtn);
                }
                if Layout::contact_save_btn().contains_point(x, y)
                    || Layout::contact_bottom_save_btn().contains_point(x, y)
                {
                    return Some(HitTarget::ContactSaveBtn);
                }
                if Layout::contact_del_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactDeleteBtn);
                }
                if Layout::contact_vcf_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactExportVcfBtn);
                }
                if Layout::contact_bottom_meeting_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactScheduleBtn);
                }
                if Layout::contact_group_cycle_btn().contains_point(x, y) {
                    return Some(HitTarget::ContactGroupCycleBtn);
                }
                if Layout::contact_name_input().contains_point(x, y) {
                    return Some(HitTarget::ContactNameInput);
                }
                if Layout::contact_email_input().contains_point(x, y) {
                    return Some(HitTarget::ContactEmailInput);
                }
                if Layout::contact_phone_input().contains_point(x, y) {
                    return Some(HitTarget::ContactPhoneInput);
                }
                if Layout::contact_org_input().contains_point(x, y) {
                    return Some(HitTarget::ContactOrgInput);
                }
                if Layout::contact_role_input().contains_point(x, y) {
                    return Some(HitTarget::ContactRoleInput);
                }
                if Layout::contact_notes_input().contains_point(x, y) {
                    return Some(HitTarget::ContactNotesInput);
                }
            }
        }
        None
    }
}
