//! Pure `no_std + alloc` PIM data models, Gregorian calendar arithmetic,
//! and preloaded bilingual FreeModOS project starter data for MailStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const DEFAULT_ACCOUNT: &str = "Alex Kim <alex@freemodos.org>";
pub const DEFAULT_YEAR: i32 = 2026;
pub const DEFAULT_MONTH: u32 = 12;
pub const DEFAULT_DAY: u32 = 25;

// ===========================================================================
// UTF-8 safe cursor helpers
// ===========================================================================

pub fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    let ch = s[i..].chars().next().unwrap();
    i + ch.len_utf8()
}

pub fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h_low: String = haystack.chars().flat_map(|c| c.to_lowercase()).collect();
    let n_low: String = needle.chars().flat_map(|c| c.to_lowercase()).collect();
    h_low.contains(&n_low)
}

pub fn extract_email_addr(raw: &str) -> String {
    if let (Some(l), Some(r)) = (raw.find('<'), raw.rfind('>')) {
        if l + 1 < r {
            let inner = raw[l + 1..r].trim();
            if !inner.is_empty() {
                return String::from(inner);
            }
        }
    }
    for tok in raw.split_whitespace() {
        let clean = tok.trim_matches(|c: char| matches!(c, '<' | '>' | ',' | ';' | '"' | '\''));
        if clean.contains('@') {
            return String::from(clean);
        }
    }
    String::from("user@freemodos.local")
}

pub fn display_sender_name(from: &str) -> &str {
    let trimmed = from.trim();
    if let Some(lt) = trimmed.find('<') {
        let name = trimmed[..lt].trim().trim_matches('"');
        if !name.is_empty() {
            return name;
        }
        if let Some(gt) = trimmed.rfind('>') {
            if lt + 1 < gt {
                return trimmed[lt + 1..gt].trim();
            }
        }
    }
    trimmed
}

pub fn initials_for(name: &str) -> String {
    let mut out = String::new();
    for part in name.split_whitespace().take(2) {
        if let Some(ch) = part.chars().next() {
            for u in ch.to_uppercase() {
                out.push(u);
                break;
            }
        }
    }
    if out.is_empty() {
        out.push('?');
    }
    out
}

// ===========================================================================
// Mail Models
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailFolder {
    Inbox,
    Starred,
    Sent,
    Drafts,
    Archive,
    Trash,
}

impl MailFolder {
    pub const ALL: [Self; 6] = [
        Self::Inbox,
        Self::Starred,
        Self::Sent,
        Self::Drafts,
        Self::Archive,
        Self::Trash,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Starred => "Starred",
            Self::Sent => "Sent",
            Self::Drafts => "Drafts",
            Self::Archive => "Archive",
            Self::Trash => "Trash",
        }
    }

    pub fn from_name(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("sent") {
            Self::Sent
        } else if t.eq_ignore_ascii_case("drafts") || t.eq_ignore_ascii_case("draft") {
            Self::Drafts
        } else if t.eq_ignore_ascii_case("archive") {
            Self::Archive
        } else if t.eq_ignore_ascii_case("trash") || t.eq_ignore_ascii_case("deleted") {
            Self::Trash
        } else {
            Self::Inbox
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailMessage {
    pub id: u32,
    pub message_id: String,
    pub in_reply_to: String,
    pub thread_id: String,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub date: String,
    pub short_date: String,
    pub body: String,
    /// Stored folder (never `MailFolder::Starred`, which is a smart filter over `starred == true`).
    pub folder: MailFolder,
    pub unread: bool,
    pub starred: bool,
}

impl MailMessage {
    pub fn matches_folder(&self, view: MailFolder) -> bool {
        match view {
            MailFolder::Starred => self.starred && self.folder != MailFolder::Trash,
            other => self.folder == other,
        }
    }

    pub fn matches_query(&self, q: &str) -> bool {
        if q.trim().is_empty() {
            return true;
        }
        contains_ascii_ci(&self.from, q)
            || contains_ascii_ci(&self.to, q)
            || contains_ascii_ci(&self.subject, q)
            || contains_ascii_ci(&self.body, q)
    }

    pub fn snippet(&self) -> String {
        let mut s = String::new();
        for ch in self.body.chars() {
            let mapped = match ch {
                '\n' | '\r' | '\t' => ' ',
                c => c,
            };
            if mapped == ' ' && s.ends_with(' ') {
                continue;
            }
            s.push(mapped);
            if s.chars().count() >= 56 {
                break;
            }
        }
        String::from(s.trim())
    }
}

// ===========================================================================
// Calendar Models & Pure-Integer Gregorian Math
// ===========================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEvent {
    pub id: u32,
    pub uid: String,
    pub title: String,
    /// `YYYY-MM-DD`
    pub date: String,
    /// `HH:MM`
    pub start_time: String,
    /// `HH:MM`
    pub end_time: String,
    pub location: String,
    pub notes: String,
    pub color_idx: u8,
}

impl CalendarEvent {
    pub fn matches_query(&self, q: &str) -> bool {
        if q.trim().is_empty() {
            return true;
        }
        contains_ascii_ci(&self.title, q)
            || contains_ascii_ci(&self.location, q)
            || contains_ascii_ci(&self.notes, q)
            || contains_ascii_ci(&self.date, q)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthCell {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub in_current_month: bool,
}

impl MonthCell {
    pub fn ymd_string(self) -> String {
        format_ymd(self.year, self.month, self.day)
    }
}

pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: returns 0 = Sunday .. 6 = Saturday.
pub fn weekday_ymd(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let m = month.clamp(1, 12);
    let y = if m < 3 { year - 1 } else { year };
    let val = y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + day as i32;
    val.rem_euclid(7) as u32
}

pub fn prev_month(year: i32, month: u32) -> (i32, u32) {
    if month <= 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}

pub fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month >= 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

pub fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

pub fn weekday_short(wd: u32) -> &'static str {
    match wd % 7 {
        0 => "Sun",
        1 => "Mon",
        2 => "Tue",
        3 => "Wed",
        4 => "Thu",
        5 => "Fri",
        _ => "Sat",
    }
}

pub fn format_ymd(year: i32, month: u32, day: u32) -> String {
    format!("{:04}-{:02}-{:02}", year, month.clamp(1, 12), day.clamp(1, 31))
}

pub fn parse_ymd(s: &str) -> Option<(i32, u32, u32)> {
    let trimmed = s.trim();
    let mut parts = trimmed.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    Some((y, m, d))
}

pub fn normalize_hhmm(s: &str, fallback: &str) -> String {
    let t = s.trim();
    let mut parts = t.split(':');
    if let (Some(hs), Some(ms)) = (parts.next(), parts.next()) {
        if let (Ok(h), Ok(m)) = (hs.parse::<u32>(), ms.parse::<u32>()) {
            if h < 24 && m < 60 {
                return format!("{:02}:{:02}", h, m);
            }
        }
    }
    String::from(fallback)
}

/// Build a 6-row x 7-column (42-cell) interactive month grid starting on Sunday.
pub fn build_month_grid(year: i32, month: u32) -> [MonthCell; 42] {
    let first_wd = weekday_ymd(year, month, 1) as usize;
    let cur_days = days_in_month(year, month);
    let (py, pm) = prev_month(year, month);
    let prev_days = days_in_month(py, pm);
    let (ny, nm) = next_month(year, month);

    let mut grid = [MonthCell {
        year,
        month,
        day: 1,
        in_current_month: true,
    }; 42];

    for (idx, cell) in grid.iter_mut().enumerate() {
        if idx < first_wd {
            let d = prev_days - (first_wd - 1 - idx) as u32;
            *cell = MonthCell {
                year: py,
                month: pm,
                day: d,
                in_current_month: false,
            };
        } else if idx < first_wd + cur_days as usize {
            let d = (idx - first_wd + 1) as u32;
            *cell = MonthCell {
                year,
                month,
                day: d,
                in_current_month: true,
            };
        } else {
            let d = (idx - first_wd - cur_days as usize + 1) as u32;
            *cell = MonthCell {
                year: ny,
                month: nm,
                day: d,
                in_current_month: false,
            };
        }
    }
    grid
}

pub fn make_short_date(rfc_date: &str) -> String {
    // Expected e.g. "Fri, 25 Dec 2026 09:30:00 +0900" -> "Dec 25 09:30"
    let toks: Vec<&str> = rfc_date.split_whitespace().collect();
    if toks.len() >= 5 {
        let day = toks[1];
        let mon = toks[2];
        let hm = toks[4].get(..5).unwrap_or(toks[4]);
        return format!("{mon} {day} {hm}");
    }
    let mut out = String::new();
    for ch in rfc_date.chars().take(12) {
        out.push(ch);
    }
    if out.is_empty() {
        String::from("Dec 25")
    } else {
        out
    }
}

// ===========================================================================
// Contacts Models
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactGroup {
    All,
    Team,
    Partners,
    Personal,
}

impl ContactGroup {
    pub const FILTERS: [Self; 4] = [Self::All, Self::Team, Self::Partners, Self::Personal];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Team => "Team",
            Self::Partners => "Partners",
            Self::Personal => "Personal",
        }
    }

    pub fn cycle_assigned(self) -> Self {
        match self {
            Self::Team => Self::Partners,
            Self::Partners => Self::Personal,
            Self::Personal | Self::All => Self::Team,
        }
    }

    pub fn from_category(s: &str) -> Self {
        let low: String = s.trim().chars().flat_map(|c| c.to_lowercase()).collect();
        if low.contains("partner") || low.contains("client") || low.contains("vendor") {
            Self::Partners
        } else if low.contains("personal") || low.contains("family") || low.contains("friend") {
            Self::Personal
        } else {
            Self::Team
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub id: u32,
    pub full_name: String,
    pub email: String,
    pub phone: String,
    pub organization: String,
    pub role: String,
    pub group: ContactGroup,
    pub notes: String,
}

impl Contact {
    pub fn matches_group(&self, filter: ContactGroup) -> bool {
        filter == ContactGroup::All || self.group == filter
    }

    pub fn matches_query(&self, q: &str) -> bool {
        if q.trim().is_empty() {
            return true;
        }
        contains_ascii_ci(&self.full_name, q)
            || contains_ascii_ci(&self.email, q)
            || contains_ascii_ci(&self.phone, q)
            || contains_ascii_ci(&self.organization, q)
            || contains_ascii_ci(&self.role, q)
            || contains_ascii_ci(&self.notes, q)
    }

    pub fn formatted_recipient(&self) -> String {
        if self.full_name.trim().is_empty() {
            self.email.clone()
        } else if self.email.trim().is_empty() {
            self.full_name.clone()
        } else {
            format!("{} <{}>", self.full_name.trim(), self.email.trim())
        }
    }
}

// ===========================================================================
// Preloaded Bilingual FreeModOS Project Starter Dataset
// ===========================================================================

pub fn starter_messages() -> Vec<MailMessage> {
    vec![
        MailMessage {
            id: 1,
            message_id: String::from("<rel-v05-001@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-release-v05"),
            from: String::from("Minji Seo <minji.seo@freemodos.org>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("FreeModOS v0.5 Release Notice / 정식 릴리스 안내"),
            date: String::from("Fri, 25 Dec 2026 09:30:00 +0900"),
            short_date: String::from("Dec 25 09:30"),
            body: String::from(
                "안녕하세요 Alex,\n\n\
                 FreeModOS v0.5 웨이브 패키지 빌드와 하이브리드 PQC(Ed25519 + ML-DSA-65) 서명이 완료되었습니다.\n\n\
                 Release Highlights:\n\
                 - MailStudio Pro unified Mail / Calendar / Contacts PIM suite\n\
                 - RFC 5322 .eml, MBOX, RFC 5545 .ics, and RFC 6350 .vcf interop\n\
                 - Full OS-Native Semantic UI (fmos-bus ui-tree / ui-act)\n\n\
                 오늘 14:00 릴리스 점검 회의 전에 최종 테스트 결과를 공유해 주세요.\n\
                 Best regards,\n\
                 Minji Seo — Release Engineering",
            ),
            folder: MailFolder::Inbox,
            unread: true,
            starred: true,
        },
        MailMessage {
            id: 2,
            message_id: String::from("<design-rev-002@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-design-review"),
            from: String::from("Daniel Park <daniel.park@freemodos.org>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("Design Review: Coast UI & MailStudio Pro / 디자인 리뷰"),
            date: String::from("Thu, 24 Dec 2026 17:45:00 +0900"),
            short_date: String::from("Dec 24 17:45"),
            body: String::from(
                "Hi Alex,\n\n\
                 Coast UI 디자인 시스템 기준에 맞춘 MailStudio 3패널 레이아웃 시안을 검토했습니다.\n\
                 - Light/Dark 테마 대비 비율(AA+) 확인 완료\n\
                 - 월간 캘린더 도트 색상(Blue/Emerald/Amber/Violet) 적용 권장\n\
                 - 연락처 카드의 원클릭 Email Contact 버튼 배치가 아주 직관적입니다.\n\n\
                 12월 29일 디자인 리뷰 세션에서 최종 픽셀 QA를 진행합시다.\n\
                 — Daniel",
            ),
            folder: MailFolder::Inbox,
            unread: true,
            starred: false,
        },
        MailMessage {
            id: 3,
            message_id: String::from("<sync-wk52-003@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-weekly-sync"),
            from: String::from("Hana Kim <hana.kim@freemodos.org>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("Weekly Sync Agenda (2026-12-28) / 주간 개발 회의 안건"),
            date: String::from("Wed, 23 Dec 2026 11:20:00 +0900"),
            short_date: String::from("Dec 23 11:20"),
            body: String::from(
                "팀 여러분 안녕하세요,\n\n\
                 다음 주 월요일(2026-12-28 10:00) 주간 동기화 회의 안건입니다:\n\
                 1. Studio Suite 호환성 테스트 (DOCX, ICS, VCF, EML/MBOX)\n\
                 2. 64 KiB bare-metal 사용자 스택 안전성 점검\n\
                 3. App Store 양언어(한국어/영어) 카탈로그 게시 일정\n\n\
                 캘린더에 회의 일정을 등록해 두었습니다. 추가 안건은 답장으로 보내주세요.",
            ),
            folder: MailFolder::Inbox,
            unread: false,
            starred: true,
        },
        MailMessage {
            id: 4,
            message_id: String::from("<sec-adv-2026-04@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-security-adv"),
            from: String::from("Security Team <security@freemodos.org>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("Security Advisory: PQC Signing & Sandbox Audit / 보안 권고"),
            date: String::from("Tue, 22 Dec 2026 16:05:00 +0900"),
            short_date: String::from("Dec 22 16:05"),
            body: String::from(
                "FreeModOS Security Advisory #2026-04\n\n\
                 All native PIM packages must run strictly with minimal `home-files` capability\n\
                 and verify zero heap/stack overflows on untrusted .eml, .ics, and .vcf imports.\n\n\
                 보안 감사 결과:\n\
                 - 오프라인 로컬 저장소 `/home/.appdata/mailstudio` 격리 확인\n\
                 - 경로 탈출 및 비정상 헤더 방어 파싱 통과\n\
                 - 하이브리드 Ed25519 + ML-DSA-65 패키지 서명 필수",
            ),
            folder: MailFolder::Inbox,
            unread: true,
            starred: false,
        },
        MailMessage {
            id: 5,
            message_id: String::from("<partner-interop-005@openpim.dev>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-partner-interop"),
            from: String::from("Elena Rossi <elena.rossi@openpim.dev>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("RFC 5545 & vCard Interop Feedback / 표준 포맷 검증 결과"),
            date: String::from("Mon, 21 Dec 2026 15:10:00 +0900"),
            short_date: String::from("Dec 21 15:10"),
            body: String::from(
                "Hello Alex,\n\n\
                 We imported your exported calendar.ics and contacts.vcf into Thunderbird\n\
                 and Apple Contacts — every Korean UTF-8 SUMMARY, LOCATION, and FN field\n\
                 parsed cleanly without mojibake!\n\n\
                 Great work on keeping the format encoders strictly RFC-compliant.\n\
                 Cheers,\n\
                 Elena",
            ),
            folder: MailFolder::Inbox,
            unread: false,
            starred: false,
        },
        MailMessage {
            id: 6,
            message_id: String::from("<rel-v05-reply-006@freemodos.org>"),
            in_reply_to: String::from("<rel-v05-001@freemodos.org>"),
            thread_id: String::from("thread-release-v05"),
            from: String::from(DEFAULT_ACCOUNT),
            to: String::from("Minji Seo <minji.seo@freemodos.org>"),
            subject: String::from("Re: FreeModOS v0.5 Release Notice / 정식 릴리스 안내"),
            date: String::from("Fri, 25 Dec 2026 10:15:00 +0900"),
            short_date: String::from("Dec 25 10:15"),
            body: String::from(
                "안녕하세요 민지님,\n\n\
                 MailStudio Pro 단위 테스트와 .eml / .mbox / .ics / .vcf 라운드트립 검증 완료했습니다.\n\
                 오늘 14:00 릴리스 점검 회의에서 데모 진행하겠습니다.\n\n\
                 감사합니다,\n\
                 Alex",
            ),
            folder: MailFolder::Sent,
            unread: false,
            starred: false,
        },
        MailMessage {
            id: 7,
            message_id: String::from("<draft-roadmap-007@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-roadmap-2027"),
            from: String::from(DEFAULT_ACCOUNT),
            to: String::from("Hana Kim <hana.kim@freemodos.org>"),
            subject: String::from("Q1 2027 PIM Sync & IMAP Bridge Draft / 2027 로드맵 초안"),
            date: String::from("Fri, 25 Dec 2026 11:00:00 +0900"),
            short_date: String::from("Dec 25 11:00"),
            body: String::from(
                "초안 메모 (Draft):\n\
                 - Local-first MBOX/ICS/VCF persistence complete\n\
                 - Next: Optional TLS IMAP/SMTP + CalDAV/CardDAV bridge daemon\n\
                 - Multi-account filter rules & signature templates",
            ),
            folder: MailFolder::Drafts,
            unread: false,
            starred: false,
        },
        MailMessage {
            id: 8,
            message_id: String::from("<archive-v04-008@freemodos.org>"),
            in_reply_to: String::new(),
            thread_id: String::from("thread-archive-v04"),
            from: String::from("Build Bot <ci@freemodos.org>"),
            to: String::from(DEFAULT_ACCOUNT),
            subject: String::from("[Archived] FreeModOS v0.4 Milestone Complete"),
            date: String::from("Fri, 18 Dec 2026 20:00:00 +0900"),
            short_date: String::from("Dec 18 20:00"),
            body: String::from(
                "All 46 native App Store binaries built cleanly for x86_64-unknown-none.\n\
                 Zero compiler warnings, hybrid PQC signatures verified.",
            ),
            folder: MailFolder::Archive,
            unread: false,
            starred: false,
        },
    ]
}

pub fn starter_events() -> Vec<CalendarEvent> {
    vec![
        CalendarEvent {
            id: 1,
            uid: String::from("evt-20261225-01@mailstudio.freemodos.local"),
            title: String::from("v0.5 Release Freeze & Sign-off / 릴리스 점검"),
            date: String::from("2026-12-25"),
            start_time: String::from("14:00"),
            end_time: String::from("15:00"),
            location: String::from("Seoul HQ · Room A"),
            notes: String::from("Verify MailStudio .fmp package, RFC interop files, and PQC signatures."),
            color_idx: 0,
        },
        CalendarEvent {
            id: 2,
            uid: String::from("evt-20261225-02@mailstudio.freemodos.local"),
            title: String::from("RFC Interop Verification Lab"),
            date: String::from("2026-12-25"),
            start_time: String::from("16:30"),
            end_time: String::from("17:30"),
            location: String::from("QA Bench 2"),
            notes: String::from("Cross-check .eml, .mbox, .ics, and .vcf UTF-8 Korean exports."),
            color_idx: 1,
        },
        CalendarEvent {
            id: 3,
            uid: String::from("evt-20261228-03@mailstudio.freemodos.local"),
            title: String::from("Weekly Engineering Sync / 주간 개발 회의"),
            date: String::from("2026-12-28"),
            start_time: String::from("10:00"),
            end_time: String::from("11:00"),
            location: String::from("Main Conference Room"),
            notes: String::from("Host: Hana Kim. Review Studio Suite QA & Semantic UI telemetry."),
            color_idx: 0,
        },
        CalendarEvent {
            id: 4,
            uid: String::from("evt-20261229-04@mailstudio.freemodos.local"),
            title: String::from("Coast UI Design Review / 디자인 리뷰"),
            date: String::from("2026-12-29"),
            start_time: String::from("15:00"),
            end_time: String::from("16:00"),
            location: String::from("Design Studio B"),
            notes: String::from("Review MailStudio Pro Light/Dark palettes with Daniel Park."),
            color_idx: 3,
        },
        CalendarEvent {
            id: 5,
            uid: String::from("evt-20261230-05@mailstudio.freemodos.local"),
            title: String::from("Security Advisory Sign-off / 보안 감사"),
            date: String::from("2026-12-30"),
            start_time: String::from("11:00"),
            end_time: String::from("12:00"),
            location: String::from("SecOps War Room"),
            notes: String::from("Finalize home-files sandbox audit and zero-warning bare-metal build."),
            color_idx: 2,
        },
        CalendarEvent {
            id: 6,
            uid: String::from("evt-20261218-06@mailstudio.freemodos.local"),
            title: String::from("OpenPIM Partner Sync"),
            date: String::from("2026-12-18"),
            start_time: String::from("18:00"),
            end_time: String::from("19:00"),
            location: String::from("Remote Video Call"),
            notes: String::from("Interop test results with Elena Rossi (OpenPIM)."),
            color_idx: 1,
        },
    ]
}

pub fn starter_contacts() -> Vec<Contact> {
    vec![
        Contact {
            id: 1,
            full_name: String::from("Minji Seo (서민지)"),
            email: String::from("minji.seo@freemodos.org"),
            phone: String::from("+82-10-4102-8890"),
            organization: String::from("FreeModOS Core"),
            role: String::from("Release Lead"),
            group: ContactGroup::Team,
            notes: String::from("Handles App Store builds, staging keys, and wave release sign-offs."),
        },
        Contact {
            id: 2,
            full_name: String::from("Daniel Park (박다니엘)"),
            email: String::from("daniel.park@freemodos.org"),
            phone: String::from("+82-10-5234-1102"),
            organization: String::from("FreeModOS Design"),
            role: String::from("Principal UI Designer"),
            group: ContactGroup::Team,
            notes: String::from("Coast UI visual system, dark-mode contrast, and typography."),
        },
        Contact {
            id: 3,
            full_name: String::from("Hana Kim (김하나)"),
            email: String::from("hana.kim@freemodos.org"),
            phone: String::from("+82-10-6390-4418"),
            organization: String::from("FreeModOS Core"),
            role: String::from("Engineering Manager"),
            group: ContactGroup::Team,
            notes: String::from("Weekly sync organizer and Semantic UI roadmap owner."),
        },
        Contact {
            id: 4,
            full_name: String::from("Security Team"),
            email: String::from("security@freemodos.org"),
            phone: String::from("+82-2-6400-0911"),
            organization: String::from("FreeModOS SecOps"),
            role: String::from("Security Response"),
            group: ContactGroup::Team,
            notes: String::from("PQC hybrid signatures, capability audits, and advisory disclosures."),
        },
        Contact {
            id: 5,
            full_name: String::from("Elena Rossi"),
            email: String::from("elena.rossi@openpim.dev"),
            phone: String::from("+39-02-5550-1928"),
            organization: String::from("OpenPIM Consortium"),
            role: String::from("Standards Architect"),
            group: ContactGroup::Partners,
            notes: String::from("RFC 5322, RFC 5545 iCalendar, and RFC 6350 vCard interop partner."),
        },
        Contact {
            id: 6,
            full_name: String::from("Kenji Sato"),
            email: String::from("kenji.sato@pacificcloud.jp"),
            phone: String::from("+81-3-5550-7721"),
            organization: String::from("Pacific Cloud Labs"),
            role: String::from("Partner Engineer"),
            group: ContactGroup::Partners,
            notes: String::from("CJK UTF-8 font rendering and cross-locale MIME QA collaborator."),
        },
        Contact {
            id: 7,
            full_name: String::from("Jiwon Choi (최지원)"),
            email: String::from("jiwon.choi@example.kr"),
            phone: String::from("+82-10-7712-3345"),
            organization: String::from("Seoul Book Club"),
            role: String::from("Friend"),
            group: ContactGroup::Personal,
            notes: String::from("Weekend coffee & systems programming study group."),
        },
    ]
}
