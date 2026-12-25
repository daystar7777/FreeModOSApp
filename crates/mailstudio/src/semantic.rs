//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for MailStudio Pro.
//!
//! Exposes 42+ labeled interactive controls across Mail, Calendar, and Contacts views
//! (and 44+ right in the default Mail workspace) while staying strictly within
//! `app_semantic::MAX_NODES` (96) and window bounds `900x600`.

use alloc::format;
use alloc::string::String;
use app_semantic::{sanitize_utf8, SemanticAction, SemanticOutcome, SemanticTree, VALUE_MAX};

use crate::engine::{
    AppMode, FocusField, Layout, MailReaderBtn, MailStudioState, StudioTheme, TopIoBtn,
    VISIBLE_AGENDA_ROWS, VISIBLE_CONTACT_ROWS, VISIBLE_MAIL_ROWS,
};
use crate::model::{
    display_sender_name, month_name, ContactGroup, MailFolder,
};

// ===========================================================================
// Stable Semantic Node IDs
// ===========================================================================

// Top Bar 1 (10..=16)
pub const ID_TAB_MAIL: u32 = 10;
pub const ID_TAB_CALENDAR: u32 = 11;
pub const ID_TAB_CONTACTS: u32 = 12;
pub const ID_INPUT_SEARCH: u32 = 13;
pub const ID_BTN_CLEAR_SEARCH: u32 = 14;
pub const ID_LBL_SUMMARY_PILL: u32 = 15;
pub const ID_BTN_THEME: u32 = 16;

// Top Bar 2: Open Format I/O & Quick Create (20..=29)
pub const ID_BTN_EXPORT_EML: u32 = 20;
pub const ID_BTN_EXPORT_MBOX: u32 = 21;
pub const ID_BTN_EXPORT_ICS: u32 = 22;
pub const ID_BTN_EXPORT_VCF: u32 = 23;
pub const ID_BTN_IMPORT_HOME: u32 = 24;
pub const ID_BTN_SAVE_STORE: u32 = 25;
pub const ID_BTN_QUICK_MAIL: u32 = 26;
pub const ID_BTN_QUICK_EVENT: u32 = 27;
pub const ID_BTN_QUICK_CONTACT: u32 = 28;
pub const ID_LBL_RFC_BADGE: u32 = 29;

// Mail Mode Controls (30..=79)
pub const ID_BTN_COMPOSE: u32 = 30;
pub const ID_FOLDER_BASE: u32 = 31; // 31..=36 (Inbox..Trash)
pub const ID_BTN_FILTER_ALL: u32 = 37;
pub const ID_BTN_FILTER_UNREAD: u32 = 38;
pub const ID_BTN_MAIL_LIST_UP: u32 = 39;
pub const ID_BTN_MAIL_LIST_DOWN: u32 = 40;
pub const ID_MSG_ITEM_BASE: u32 = 41; // 41..=47 (up to 7 visible messages)

pub const ID_BTN_REPLY: u32 = 50;
pub const ID_BTN_FORWARD: u32 = 51;
pub const ID_BTN_STAR: u32 = 52;
pub const ID_BTN_TOGGLE_READ: u32 = 53;
pub const ID_BTN_ARCHIVE: u32 = 54;
pub const ID_BTN_DELETE_MAIL: u32 = 55;
pub const ID_BTN_SAVE_MSG_EML: u32 = 56;
pub const ID_BTN_READER_UP: u32 = 57;
pub const ID_BTN_READER_DOWN: u32 = 58;
pub const ID_MAIL_READER_DOC: u32 = 59;
pub const ID_INPUT_QUICK_REPLY: u32 = 60;
pub const ID_BTN_QUICK_REPLY_SEND: u32 = 61;
pub const ID_BTN_QUICK_REPLY_DRAFT: u32 = 62;
pub const ID_BTN_QUICK_REPLY_POPOUT: u32 = 63;
pub const ID_BTN_MARK_ALL_READ: u32 = 64;

pub const ID_BTN_COMPOSE_SEND: u32 = 70;
pub const ID_BTN_COMPOSE_DRAFT: u32 = 71;
pub const ID_BTN_COMPOSE_SIG: u32 = 72;
pub const ID_BTN_COMPOSE_CANCEL: u32 = 73;
pub const ID_INPUT_COMPOSE_TO: u32 = 74;
pub const ID_INPUT_COMPOSE_SUBJECT: u32 = 75;
pub const ID_INPUT_COMPOSE_BODY: u32 = 76;

// Calendar Mode Controls (100..=165)
pub const ID_BTN_CAL_PREV: u32 = 100;
pub const ID_BTN_CAL_TODAY: u32 = 101;
pub const ID_BTN_CAL_NEXT: u32 = 102;
pub const ID_LBL_CAL_MONTH: u32 = 103;
pub const ID_BTN_CAL_NEW_EVENT: u32 = 104;
pub const ID_BTN_CAL_EXPORT_ICS: u32 = 105;
pub const ID_CAL_DAY_BASE: u32 = 110; // 110..=151 (42 day cells)
pub const ID_AGENDA_ITEM_BASE: u32 = 152; // 152..=155 (4 agenda slots)
pub const ID_BTN_EV_SAVE: u32 = 156;
pub const ID_BTN_EV_DELETE: u32 = 157;
pub const ID_INPUT_EV_TITLE: u32 = 158;
pub const ID_INPUT_EV_DATE: u32 = 159;
pub const ID_INPUT_EV_START: u32 = 160;
pub const ID_INPUT_EV_END: u32 = 161;
pub const ID_INPUT_EV_LOCATION: u32 = 162;
pub const ID_INPUT_EV_NOTES: u32 = 163;

// Contacts Mode Controls (200..=239)
pub const ID_BTN_CONTACT_NEW: u32 = 200;
pub const ID_CONTACT_GROUP_BASE: u32 = 201; // 201..=204 (All, Team, Partners, Personal)
pub const ID_BTN_CONTACT_LIST_UP: u32 = 205;
pub const ID_BTN_CONTACT_LIST_DOWN: u32 = 206;
pub const ID_CONTACT_ITEM_BASE: u32 = 210; // 210..=216 (up to 7 contacts)
pub const ID_BTN_CONTACT_EMAIL: u32 = 220;
pub const ID_BTN_CONTACT_SAVE: u32 = 221;
pub const ID_BTN_CONTACT_DELETE: u32 = 222;
pub const ID_BTN_CONTACT_EXPORT_VCF: u32 = 223;
pub const ID_BTN_CONTACT_SCHEDULE: u32 = 224;
pub const ID_BTN_CONTACT_GROUP_CYCLE: u32 = 225;
pub const ID_INPUT_CONTACT_NAME: u32 = 226;
pub const ID_INPUT_CONTACT_EMAIL: u32 = 227;
pub const ID_INPUT_CONTACT_PHONE: u32 = 228;
pub const ID_INPUT_CONTACT_ORG: u32 = 229;
pub const ID_INPUT_CONTACT_ROLE: u32 = 230;
pub const ID_INPUT_CONTACT_NOTES: u32 = 231;

// Status Bar (250..=251)
pub const ID_STATUS_LEFT: u32 = 250;
pub const ID_STATUS_RIGHT: u32 = 251;

/// Side effects requested by `handle_semantic_act` so the OS event loop (or test harness)
/// runs `FsBackend` I/O cleanly outside pure state mutations.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub export_eml: bool,
    pub export_mbox: bool,
    pub export_ics: bool,
    pub export_vcf: bool,
    pub import_home: bool,
    pub save_store: bool,
    pub send_composed: bool,
    pub save_draft: bool,
    pub send_quick_reply: bool,
    pub save_quick_draft: bool,
    pub save_event: bool,
    pub delete_event: bool,
    pub save_contact: bool,
    pub delete_contact: bool,
}

pub fn build_semantic_tree(state: &MailStudioState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Bar 1: Mode Switcher Tabs, Global Search, Summary, Theme
    tree.tab(
        ID_TAB_MAIL,
        Layout::mode_tab(AppMode::Mail),
        &format!("Mail ({} unread)", state.total_unread_count()),
        state.mode == AppMode::Mail,
        false,
    );
    tree.tab(
        ID_TAB_CALENDAR,
        Layout::mode_tab(AppMode::Calendar),
        &format!("Calendar ({})", state.events.len()),
        state.mode == AppMode::Calendar,
        false,
    );
    tree.tab(
        ID_TAB_CONTACTS,
        Layout::mode_tab(AppMode::Contacts),
        &format!("Contacts ({})", state.contacts.len()),
        state.mode == AppMode::Contacts,
        false,
    );
    tree.textbox(
        ID_INPUT_SEARCH,
        Layout::search_input(),
        "Search Mail, Events, and Contacts",
        &state.search_query,
        state.focus == FocusField::Search,
    );
    tree.button(
        ID_BTN_CLEAR_SEARCH,
        Layout::clear_search_btn(),
        "Clear Search",
        !state.search_query.is_empty(),
        false,
    );
    tree.label(
        ID_LBL_SUMMARY_PILL,
        Layout::summary_pill(),
        &format!(
            "{} Unread · {} {}",
            state.total_unread_count(),
            month_name(state.cal_month),
            state.cal_year
        ),
    );
    tree.button(
        ID_BTN_THEME,
        Layout::theme_btn(),
        match state.theme {
            StudioTheme::Light => "Theme: Light",
            StudioTheme::Dark => "Theme: Dark",
        },
        true,
        state.theme == StudioTheme::Dark,
    );

    // 2. Top Bar 2: Open PIM Format I/O & Quick Create
    tree.button(
        ID_BTN_EXPORT_EML,
        Layout::top_io_btn(TopIoBtn::ExportEml),
        "Export EML (.eml)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_MBOX,
        Layout::top_io_btn(TopIoBtn::ExportMbox),
        "Export MBOX (.mbox)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_ICS,
        Layout::top_io_btn(TopIoBtn::ExportIcs),
        "Export Calendar (.ics)",
        true,
        false,
    );
    tree.button(
        ID_BTN_EXPORT_VCF,
        Layout::top_io_btn(TopIoBtn::ExportVcf),
        "Export Contacts (.vcf)",
        true,
        false,
    );
    tree.button(
        ID_BTN_IMPORT_HOME,
        Layout::top_io_btn(TopIoBtn::ImportHome),
        "Import from /home",
        true,
        false,
    );
    tree.button(
        ID_BTN_SAVE_STORE,
        Layout::top_io_btn(TopIoBtn::SaveStore),
        "Save Local PIM Store",
        true,
        false,
    );
    tree.button(
        ID_BTN_QUICK_MAIL,
        Layout::top_io_btn(TopIoBtn::QuickMail),
        "Quick New Mail",
        true,
        false,
    );
    tree.button(
        ID_BTN_QUICK_EVENT,
        Layout::top_io_btn(TopIoBtn::QuickEvent),
        "Quick New Event",
        true,
        false,
    );
    tree.button(
        ID_BTN_QUICK_CONTACT,
        Layout::top_io_btn(TopIoBtn::QuickContact),
        "Quick New Contact",
        true,
        false,
    );
    tree.label(ID_LBL_RFC_BADGE, Layout::rfc_badge_rect(), "RFC 5322/5545/6350");

    // 3. Mode-Specific Interactive Controls
    match state.mode {
        AppMode::Mail => build_mail_semantic(&mut tree, state),
        AppMode::Calendar => build_calendar_semantic(&mut tree, state),
        AppMode::Contacts => build_contacts_semantic(&mut tree, state),
    }

    // 4. Status Bar
    let status_left = format!(
        "{} | {}",
        if state.dirty { "Modified" } else { "Synced" },
        state.status_msg
    );
    tree.label(ID_STATUS_LEFT, Layout::status_left_rect(), &status_left);

    let status_right = format!(
        "Mail:{} ({}u) | Events:{} | Contacts:{} | {}",
        state.messages.len(),
        state.total_unread_count(),
        state.events.len(),
        state.contacts.len(),
        state.theme.label()
    );
    tree.label(ID_STATUS_RIGHT, Layout::status_right_rect(), &status_right);

    tree
}

fn build_mail_semantic(tree: &mut SemanticTree, state: &MailStudioState) {
    tree.button(
        ID_BTN_COMPOSE,
        Layout::sidebar_primary_btn(),
        "Compose New Mail",
        true,
        state.mail_composing,
    );

    for (i, folder) in MailFolder::ALL.iter().copied().enumerate() {
        let count = state.folder_count(folder);
        let unread = state.folder_unread_count(folder);
        let lbl = if unread > 0 {
            format!("Folder {} ({} unread / {})", folder.label(), unread, count)
        } else {
            format!("Folder {} ({})", folder.label(), count)
        };
        tree.button(
            ID_FOLDER_BASE + i as u32,
            Layout::mail_folder_rect(i),
            &lbl,
            true,
            state.folder == folder,
        );
    }

    tree.button(
        ID_BTN_FILTER_ALL,
        Layout::mail_filter_all_btn(),
        "Show All Messages",
        true,
        !state.unread_only,
    );
    tree.button(
        ID_BTN_FILTER_UNREAD,
        Layout::mail_filter_unread_btn(),
        "Filter Unread Only",
        true,
        state.unread_only,
    );

    let idxs = state.filtered_mail_indices();
    tree.button(
        ID_BTN_MAIL_LIST_UP,
        Layout::list_up_btn(),
        "Scroll Mail List Up",
        state.mail_list_scroll > 0,
        false,
    );
    tree.button(
        ID_BTN_MAIL_LIST_DOWN,
        Layout::list_down_btn(),
        "Scroll Mail List Down",
        state.mail_list_scroll + VISIBLE_MAIL_ROWS < idxs.len(),
        false,
    );

    let vis = idxs
        .len()
        .saturating_sub(state.mail_list_scroll)
        .min(VISIBLE_MAIL_ROWS);
    for slot in 0..vis {
        let m = &state.messages[idxs[state.mail_list_scroll + slot]];
        let prefix = if m.unread { "[Unread] " } else { "" };
        let star = if m.starred { "* " } else { "" };
        let lbl = format!("{prefix}{star}{}: {}", display_sender_name(&m.from), m.subject);
        let val = format!("{} | {}", m.short_date, m.snippet());
        tree.list_item(
            ID_MSG_ITEM_BASE + slot as u32,
            Layout::list_row_rect(slot),
            &lbl,
            &val,
            state.selected_msg_id == Some(m.id),
        );
    }

    if state.mail_composing {
        tree.button(
            ID_BTN_COMPOSE_SEND,
            Layout::compose_send_btn(),
            "Send Mail",
            true,
            false,
        );
        tree.button(
            ID_BTN_COMPOSE_DRAFT,
            Layout::compose_draft_btn(),
            "Save Draft",
            true,
            false,
        );
        tree.button(
            ID_BTN_COMPOSE_SIG,
            Layout::compose_sig_btn(),
            "Insert Signature",
            true,
            false,
        );
        tree.button(
            ID_BTN_COMPOSE_CANCEL,
            Layout::compose_cancel_btn(),
            "Cancel Compose",
            true,
            false,
        );
        tree.textbox(
            ID_INPUT_COMPOSE_TO,
            Layout::compose_to_input(),
            "Compose To",
            &state.compose_to,
            state.focus == FocusField::ComposeTo,
        );
        tree.textbox(
            ID_INPUT_COMPOSE_SUBJECT,
            Layout::compose_subject_input(),
            "Compose Subject",
            &state.compose_subject,
            state.focus == FocusField::ComposeSubject,
        );
        tree.textbox(
            ID_INPUT_COMPOSE_BODY,
            Layout::compose_body_input(),
            "Compose Body",
            &state.compose_body,
            state.focus == FocusField::ComposeBody,
        );
    } else {
        let sel = state.selected_mail();
        let has_sel = sel.is_some();
        let is_starred = sel.map(|m| m.starred).unwrap_or(false);
        let is_unread = sel.map(|m| m.unread).unwrap_or(false);
        let is_draft = sel.map(|m| m.folder == MailFolder::Drafts).unwrap_or(false);

        tree.button(
            ID_BTN_REPLY,
            Layout::mail_reader_btn(MailReaderBtn::Reply),
            "Reply to Message",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_FORWARD,
            Layout::mail_reader_btn(MailReaderBtn::Forward),
            "Forward Message",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_STAR,
            Layout::mail_reader_btn(MailReaderBtn::Star),
            if is_starred { "Unstar Message" } else { "Star Message" },
            has_sel,
            is_starred,
        );
        tree.button(
            ID_BTN_TOGGLE_READ,
            Layout::mail_reader_btn(MailReaderBtn::ToggleRead),
            if is_unread { "Mark Read" } else { "Mark Unread" },
            has_sel,
            is_unread,
        );
        tree.button(
            ID_BTN_ARCHIVE,
            Layout::mail_reader_btn(MailReaderBtn::Archive),
            "Archive Message",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_DELETE_MAIL,
            Layout::mail_reader_btn(MailReaderBtn::Delete),
            "Delete Message",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_SAVE_MSG_EML,
            Layout::mail_reader_btn(MailReaderBtn::SaveEmlOrEdit),
            if is_draft { "Edit Draft" } else { "Save Message EML" },
            has_sel,
            false,
        );

        tree.button(
            ID_BTN_READER_UP,
            Layout::mail_reader_up_btn(),
            "Scroll Reader Up",
            state.reader_scroll > 0,
            false,
        );
        tree.button(
            ID_BTN_READER_DOWN,
            Layout::mail_reader_down_btn(),
            "Scroll Reader Down",
            has_sel,
            false,
        );

        let thread_cnt = state.thread_messages_for_selected().len();
        let reader_val = match sel {
            Some(m) => sanitize_utf8(
                &format!(
                    "{} | From: {} | {} msg(s) | {}",
                    m.subject,
                    display_sender_name(&m.from),
                    thread_cnt,
                    m.snippet()
                ),
                VALUE_MAX,
            ),
            None => String::from("No message selected"),
        };
        tree.document(
            ID_MAIL_READER_DOC,
            Layout::mail_body_rect(),
            "Email Thread Reader",
            &reader_val,
            false,
        );

        tree.textbox(
            ID_INPUT_QUICK_REPLY,
            Layout::quick_reply_input(),
            "Quick Reply Message",
            &state.quick_reply,
            state.focus == FocusField::QuickReply,
        );
        tree.button(
            ID_BTN_QUICK_REPLY_SEND,
            Layout::quick_reply_send_btn(),
            "Send Quick Reply",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_QUICK_REPLY_DRAFT,
            Layout::quick_reply_draft_btn(),
            "Save Quick Draft",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_QUICK_REPLY_POPOUT,
            Layout::quick_reply_popout_btn(),
            "Open Full Composer",
            has_sel,
            false,
        );
        tree.button(
            ID_BTN_MARK_ALL_READ,
            Layout::mail_mark_all_read_btn(),
            "Mark Folder Read",
            true,
            false,
        );
    }
}

fn build_calendar_semantic(tree: &mut SemanticTree, state: &MailStudioState) {
    tree.button(
        ID_BTN_CAL_PREV,
        Layout::cal_prev_btn(),
        "Previous Month",
        true,
        false,
    );
    tree.button(
        ID_BTN_CAL_TODAY,
        Layout::cal_today_btn(),
        "Jump to Today",
        true,
        false,
    );
    tree.button(
        ID_BTN_CAL_NEXT,
        Layout::cal_next_btn(),
        "Next Month",
        true,
        false,
    );
    tree.heading(
        ID_LBL_CAL_MONTH,
        Layout::cal_month_title_rect(),
        &format!("{} {}", month_name(state.cal_month), state.cal_year),
    );
    tree.button(
        ID_BTN_CAL_NEW_EVENT,
        Layout::cal_new_event_btn(),
        "Add New Event",
        true,
        state.selected_event_id.is_none(),
    );
    tree.button(
        ID_BTN_CAL_EXPORT_ICS,
        Layout::cal_export_ics_btn(),
        "Export Calendar ICS",
        true,
        false,
    );

    let grid = state.month_grid();
    for (idx, cell) in grid.iter().enumerate() {
        let ymd = cell.ymd_string();
        let evs = state.events_on_date(&ymd);
        let lbl = if evs.is_empty() {
            format!("Day {ymd}")
        } else {
            format!("Day {ymd} ({} event)", evs.len())
        };
        tree.button(
            ID_CAL_DAY_BASE + idx as u32,
            Layout::cal_day_cell(idx),
            &lbl,
            true,
            state.selected_date == ymd,
        );
    }

    let day_ids = state.selected_day_event_ids();
    let vis = day_ids
        .len()
        .saturating_sub(state.agenda_scroll)
        .min(VISIBLE_AGENDA_ROWS);
    for slot in 0..vis {
        let eid = day_ids[state.agenda_scroll + slot];
        if let Some(ev) = state.events.iter().find(|e| e.id == eid) {
            let lbl = format!("{}-{} {}", ev.start_time, ev.end_time, ev.title);
            tree.list_item(
                ID_AGENDA_ITEM_BASE + slot as u32,
                Layout::agenda_row_rect(slot),
                &lbl,
                &ev.location,
                state.selected_event_id == Some(ev.id),
            );
        }
    }

    tree.button(
        ID_BTN_EV_SAVE,
        Layout::ev_bottom_save_btn(),
        "Save Event",
        true,
        false,
    );
    tree.button(
        ID_BTN_EV_DELETE,
        Layout::ev_bottom_del_btn(),
        "Delete Event",
        state.selected_event_id.is_some(),
        false,
    );
    tree.textbox(
        ID_INPUT_EV_TITLE,
        Layout::ev_title_input(),
        "Event Title",
        &state.ev_title,
        state.focus == FocusField::EventTitle,
    );
    tree.textbox(
        ID_INPUT_EV_DATE,
        Layout::ev_date_input(),
        "Event Date (YYYY-MM-DD)",
        &state.ev_date,
        state.focus == FocusField::EventDate,
    );
    tree.textbox(
        ID_INPUT_EV_START,
        Layout::ev_start_input(),
        "Event Start Time",
        &state.ev_start,
        state.focus == FocusField::EventStart,
    );
    tree.textbox(
        ID_INPUT_EV_END,
        Layout::ev_end_input(),
        "Event End Time",
        &state.ev_end,
        state.focus == FocusField::EventEnd,
    );
    tree.textbox(
        ID_INPUT_EV_LOCATION,
        Layout::ev_location_input(),
        "Event Location",
        &state.ev_location,
        state.focus == FocusField::EventLocation,
    );
    tree.textbox(
        ID_INPUT_EV_NOTES,
        Layout::ev_notes_input(),
        "Event Notes",
        &state.ev_notes,
        state.focus == FocusField::EventNotes,
    );
}

fn build_contacts_semantic(tree: &mut SemanticTree, state: &MailStudioState) {
    tree.button(
        ID_BTN_CONTACT_NEW,
        Layout::sidebar_primary_btn(),
        "Add New Contact",
        true,
        state.selected_contact_id.is_none(),
    );

    for (i, group) in ContactGroup::FILTERS.iter().copied().enumerate() {
        let lbl = format!("Group {} ({})", group.label(), state.group_count(group));
        tree.button(
            ID_CONTACT_GROUP_BASE + i as u32,
            Layout::contact_group_rect(i),
            &lbl,
            true,
            state.contact_group_filter == group,
        );
    }

    let idxs = state.filtered_contact_indices();
    tree.button(
        ID_BTN_CONTACT_LIST_UP,
        Layout::list_up_btn(),
        "Scroll Contacts Up",
        state.contact_list_scroll > 0,
        false,
    );
    tree.button(
        ID_BTN_CONTACT_LIST_DOWN,
        Layout::list_down_btn(),
        "Scroll Contacts Down",
        state.contact_list_scroll + VISIBLE_CONTACT_ROWS < idxs.len(),
        false,
    );

    let vis = idxs
        .len()
        .saturating_sub(state.contact_list_scroll)
        .min(VISIBLE_CONTACT_ROWS);
    for slot in 0..vis {
        let c = &state.contacts[idxs[state.contact_list_scroll + slot]];
        let val = format!("{} | {}", c.email, c.organization);
        tree.list_item(
            ID_CONTACT_ITEM_BASE + slot as u32,
            Layout::list_row_rect(slot),
            &c.full_name,
            &val,
            state.selected_contact_id == Some(c.id),
        );
    }

    tree.button(
        ID_BTN_CONTACT_EMAIL,
        Layout::contact_email_btn(),
        "Email Contact",
        !state.ct_email.trim().is_empty() || state.selected_contact().is_some(),
        false,
    );
    tree.button(
        ID_BTN_CONTACT_SAVE,
        Layout::contact_save_btn(),
        "Save Contact",
        true,
        false,
    );
    tree.button(
        ID_BTN_CONTACT_DELETE,
        Layout::contact_del_btn(),
        "Delete Contact",
        state.selected_contact_id.is_some(),
        false,
    );
    tree.button(
        ID_BTN_CONTACT_EXPORT_VCF,
        Layout::contact_vcf_btn(),
        "Export Contacts VCF",
        true,
        false,
    );
    tree.button(
        ID_BTN_CONTACT_SCHEDULE,
        Layout::contact_bottom_meeting_btn(),
        "Schedule Meeting with Contact",
        !state.ct_name.trim().is_empty() || state.selected_contact().is_some(),
        false,
    );
    tree.button(
        ID_BTN_CONTACT_GROUP_CYCLE,
        Layout::contact_group_cycle_btn(),
        &format!("Contact Group: {}", state.ct_group.label()),
        true,
        false,
    );

    tree.textbox(
        ID_INPUT_CONTACT_NAME,
        Layout::contact_name_input(),
        "Contact Full Name",
        &state.ct_name,
        state.focus == FocusField::ContactName,
    );
    tree.textbox(
        ID_INPUT_CONTACT_EMAIL,
        Layout::contact_email_input(),
        "Contact Email",
        &state.ct_email,
        state.focus == FocusField::ContactEmail,
    );
    tree.textbox(
        ID_INPUT_CONTACT_PHONE,
        Layout::contact_phone_input(),
        "Contact Phone",
        &state.ct_phone,
        state.focus == FocusField::ContactPhone,
    );
    tree.textbox(
        ID_INPUT_CONTACT_ORG,
        Layout::contact_org_input(),
        "Contact Organization",
        &state.ct_org,
        state.focus == FocusField::ContactOrg,
    );
    tree.textbox(
        ID_INPUT_CONTACT_ROLE,
        Layout::contact_role_input(),
        "Contact Role",
        &state.ct_role,
        state.focus == FocusField::ContactRole,
    );
    tree.textbox(
        ID_INPUT_CONTACT_NOTES,
        Layout::contact_notes_input(),
        "Contact Notes",
        &state.ct_notes,
        state.focus == FocusField::ContactNotes,
    );
}

fn handle_textbox_act(
    state: &mut MailStudioState,
    field: FocusField,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match action {
        SemanticAction::Focus | SemanticAction::Invoke => {
            state.focus_field(field);
            SemanticOutcome::Ok
        }
        SemanticAction::SetValue(val) => {
            state.set_field_value(field, val);
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

pub fn handle_semantic_act(
    state: &mut MailStudioState,
    node_id: u32,
    action: SemanticAction<'_>,
    effects: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        // Top Bar 1
        ID_TAB_MAIL => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.switch_mode(AppMode::Mail);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_CALENDAR => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.switch_mode(AppMode::Calendar);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_TAB_CONTACTS => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.switch_mode(AppMode::Contacts);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_SEARCH => handle_textbox_act(state, FocusField::Search, action),
        ID_BTN_CLEAR_SEARCH => match action {
            SemanticAction::Invoke => {
                state.clear_search();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_THEME => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_theme();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Top Bar 2: Open Format I/O & Quick Create
        ID_BTN_EXPORT_EML => match action {
            SemanticAction::Invoke => {
                effects.export_eml = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_MBOX => match action {
            SemanticAction::Invoke => {
                effects.export_mbox = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_ICS | ID_BTN_CAL_EXPORT_ICS => match action {
            SemanticAction::Invoke => {
                effects.export_ics = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EXPORT_VCF | ID_BTN_CONTACT_EXPORT_VCF => match action {
            SemanticAction::Invoke => {
                effects.export_vcf = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_IMPORT_HOME => match action {
            SemanticAction::Invoke => {
                effects.import_home = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAVE_STORE => match action {
            SemanticAction::Invoke => {
                effects.save_store = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_MAIL | ID_BTN_COMPOSE => match action {
            SemanticAction::Invoke => {
                state.start_compose_new();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_EVENT | ID_BTN_CAL_NEW_EVENT => match action {
            SemanticAction::Invoke => {
                state.start_new_event();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_CONTACT | ID_BTN_CONTACT_NEW => match action {
            SemanticAction::Invoke => {
                state.start_new_contact();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Mail Mode
        id if (ID_FOLDER_BASE..ID_FOLDER_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - ID_FOLDER_BASE) as usize;
                state.select_folder(MailFolder::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FILTER_ALL => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.unread_only = false;
                state.mail_list_scroll = 0;
                state.ensure_valid_mail_selection();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FILTER_UNREAD => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                state.unread_only = !state.unread_only;
                state.mail_list_scroll = 0;
                state.ensure_valid_mail_selection();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_MAIL_LIST_UP => match action {
            SemanticAction::Invoke => {
                state.mail_list_scroll = state.mail_list_scroll.saturating_sub(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_MAIL_LIST_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = state
                    .filtered_mail_indices()
                    .len()
                    .saturating_sub(VISIBLE_MAIL_ROWS);
                state.mail_list_scroll = (state.mail_list_scroll + 1).min(max_s);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_MSG_ITEM_BASE..ID_MSG_ITEM_BASE + VISIBLE_MAIL_ROWS as u32).contains(&id) => {
            let slot = (id - ID_MSG_ITEM_BASE) as usize;
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    if state.select_mail_slot(slot) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_REPLY => match action {
            SemanticAction::Invoke => {
                state.start_reply();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_FORWARD => match action {
            SemanticAction::Invoke => {
                state.start_forward();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_STAR => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_star_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_TOGGLE_READ => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_read_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_ARCHIVE => match action {
            SemanticAction::Invoke => {
                state.archive_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_DELETE_MAIL => match action {
            SemanticAction::Invoke => {
                state.delete_selected_mail();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SAVE_MSG_EML => match action {
            SemanticAction::Invoke => {
                if state
                    .selected_mail()
                    .map(|m| m.folder == MailFolder::Drafts)
                    .unwrap_or(false)
                {
                    state.edit_selected_draft();
                } else {
                    effects.export_eml = true;
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_READER_UP => match action {
            SemanticAction::Invoke => {
                state.reader_scroll = state.reader_scroll.saturating_sub(2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_READER_DOWN => match action {
            SemanticAction::Invoke => {
                state.reader_scroll += 2;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_MAIL_READER_DOC => match action {
            SemanticAction::Focus | SemanticAction::Select => {
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_QUICK_REPLY => handle_textbox_act(state, FocusField::QuickReply, action),
        ID_BTN_QUICK_REPLY_SEND => match action {
            SemanticAction::Invoke => {
                effects.send_quick_reply = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_REPLY_DRAFT => match action {
            SemanticAction::Invoke => {
                effects.save_quick_draft = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_QUICK_REPLY_POPOUT => match action {
            SemanticAction::Invoke => {
                let draft_txt = state.quick_reply.clone();
                if state.start_reply() && !draft_txt.is_empty() {
                    let existing = state.compose_body.clone();
                    state.compose_body = format!("{draft_txt}{existing}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_MARK_ALL_READ => match action {
            SemanticAction::Invoke => {
                state.mark_all_folder_read();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Mail Composer
        ID_BTN_COMPOSE_SEND => match action {
            SemanticAction::Invoke => {
                effects.send_composed = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COMPOSE_DRAFT => match action {
            SemanticAction::Invoke => {
                effects.save_draft = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COMPOSE_SIG => match action {
            SemanticAction::Invoke => {
                state.insert_signature();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COMPOSE_CANCEL => match action {
            SemanticAction::Invoke => {
                state.mail_composing = false;
                state.focus = FocusField::None;
                state.set_status("Closed composer", false);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_COMPOSE_TO => handle_textbox_act(state, FocusField::ComposeTo, action),
        ID_INPUT_COMPOSE_SUBJECT => handle_textbox_act(state, FocusField::ComposeSubject, action),
        ID_INPUT_COMPOSE_BODY => handle_textbox_act(state, FocusField::ComposeBody, action),

        // Calendar Mode
        ID_BTN_CAL_PREV => match action {
            SemanticAction::Invoke => {
                state.calendar_prev_month();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CAL_TODAY => match action {
            SemanticAction::Invoke => {
                state.calendar_jump_today();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CAL_NEXT => match action {
            SemanticAction::Invoke => {
                state.calendar_next_month();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_CAL_DAY_BASE..ID_CAL_DAY_BASE + 42).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - ID_CAL_DAY_BASE) as usize;
                if state.select_calendar_cell(idx) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_AGENDA_ITEM_BASE..ID_AGENDA_ITEM_BASE + VISIBLE_AGENDA_ROWS as u32)
            .contains(&id) =>
        {
            let slot = (id - ID_AGENDA_ITEM_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    if state.select_agenda_slot(slot) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_EV_SAVE => match action {
            SemanticAction::Invoke => {
                effects.save_event = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_EV_DELETE => match action {
            SemanticAction::Invoke => {
                effects.delete_event = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_EV_TITLE => handle_textbox_act(state, FocusField::EventTitle, action),
        ID_INPUT_EV_DATE => handle_textbox_act(state, FocusField::EventDate, action),
        ID_INPUT_EV_START => handle_textbox_act(state, FocusField::EventStart, action),
        ID_INPUT_EV_END => handle_textbox_act(state, FocusField::EventEnd, action),
        ID_INPUT_EV_LOCATION => handle_textbox_act(state, FocusField::EventLocation, action),
        ID_INPUT_EV_NOTES => handle_textbox_act(state, FocusField::EventNotes, action),

        // Contacts Mode
        id if (ID_CONTACT_GROUP_BASE..ID_CONTACT_GROUP_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - ID_CONTACT_GROUP_BASE) as usize;
                state.select_contact_group(ContactGroup::FILTERS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_LIST_UP => match action {
            SemanticAction::Invoke => {
                state.contact_list_scroll = state.contact_list_scroll.saturating_sub(1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_LIST_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = state
                    .filtered_contact_indices()
                    .len()
                    .saturating_sub(VISIBLE_CONTACT_ROWS);
                state.contact_list_scroll = (state.contact_list_scroll + 1).min(max_s);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_CONTACT_ITEM_BASE..ID_CONTACT_ITEM_BASE + VISIBLE_CONTACT_ROWS as u32)
            .contains(&id) =>
        {
            let slot = (id - ID_CONTACT_ITEM_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    if state.select_contact_slot(slot) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_CONTACT_EMAIL => match action {
            SemanticAction::Invoke => {
                state.email_selected_contact();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_SAVE => match action {
            SemanticAction::Invoke => {
                effects.save_contact = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_DELETE => match action {
            SemanticAction::Invoke => {
                effects.delete_contact = true;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_SCHEDULE => match action {
            SemanticAction::Invoke => {
                state.schedule_meeting_with_contact();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_CONTACT_GROUP_CYCLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.cycle_contact_group();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_INPUT_CONTACT_NAME => handle_textbox_act(state, FocusField::ContactName, action),
        ID_INPUT_CONTACT_EMAIL => handle_textbox_act(state, FocusField::ContactEmail, action),
        ID_INPUT_CONTACT_PHONE => handle_textbox_act(state, FocusField::ContactPhone, action),
        ID_INPUT_CONTACT_ORG => handle_textbox_act(state, FocusField::ContactOrg, action),
        ID_INPUT_CONTACT_ROLE => handle_textbox_act(state, FocusField::ContactRole, action),
        ID_INPUT_CONTACT_NOTES => handle_textbox_act(state, FocusField::ContactNotes, action),

        _ => SemanticOutcome::NotFound,
    }
}
