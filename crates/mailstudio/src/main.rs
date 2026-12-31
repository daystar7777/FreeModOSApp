//! MailStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! unified Mail, Calendar & Contacts PIM suite with RFC 5322 (.eml / MBOX),
//! RFC 5545 (.ics), and RFC 6350 (.vcf) read/write interoperability.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod formats;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
        VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        now_ms, AppMode, FocusField, HitTarget, Layout, MailReaderBtn, MailStudioState, TopIoBtn,
        VISIBLE_CONTACT_ROWS, VISIBLE_MAIL_ROWS, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::MailFolder;
    use crate::semantic::{
        self, SemanticEffects, ID_CONTACT_LIST_SCROLL, ID_MAIL_LIST_SCROLL, ID_MAIL_READER_DOC,
        NID_APP_CTL,
    };
    use crate::ui::{self, PointerUi};

    fn copy_to_clipboard(client: &mut GuiClient, text: &str) {
        if client.clipboard_set_text(text).is_err() {
            let _ = uitk::clipboard::fs_set_text(text);
        }
    }

    fn paste_from_clipboard(client: &mut GuiClient) -> Option<String> {
        client
            .clipboard_get_text()
            .or_else(uitk::clipboard::fs_get_text)
    }

    fn decode_printable(vk: u16, mods: u32, input: u32) -> Option<char> {
        if let Some(ch) = key_char(vk, mods, input) {
            if !ch.is_control() {
                return Some(ch);
            }
        }
        let b = vk_to_ascii(vk, mods)?;
        if (0x20..=0x7E).contains(&b) {
            Some(b as char)
        } else {
            None
        }
    }

    fn cursor_for_hit(hit: Option<HitTarget>) -> u32 {
        match hit {
            Some(
                HitTarget::SearchInput
                | HitTarget::QuickReplyInput
                | HitTarget::ComposeToInput
                | HitTarget::ComposeSubjectInput
                | HitTarget::ComposeBodyInput
                | HitTarget::EventTitleInput
                | HitTarget::EventDateInput
                | HitTarget::EventStartInput
                | HitTarget::EventEndInput
                | HitTarget::EventLocationInput
                | HitTarget::EventNotesInput
                | HitTarget::ContactNameInput
                | HitTarget::ContactEmailInput
                | HitTarget::ContactPhoneInput
                | HitTarget::ContactOrgInput
                | HitTarget::ContactRoleInput
                | HitTarget::ContactNotesInput,
            ) => CURSOR_IBEAM,
            Some(HitTarget::MailReaderBody) | None => CURSOR_ARROW,
            Some(_) => CURSOR_HAND,
        }
    }

    fn apply_semantic_effects(
        state: &mut MailStudioState,
        fs: &mut NativeFs,
        eff: SemanticEffects,
    ) {
        if eff.export_eml {
            state.export_selected_eml(fs);
        }
        if eff.export_mbox {
            state.export_mbox_file(fs);
        }
        if eff.export_ics {
            state.export_ics_file(fs);
        }
        if eff.export_vcf {
            state.export_vcf_file(fs);
        }
        if eff.import_home {
            state.import_from_home(fs);
        }
        if eff.save_store {
            state.save_store(fs);
        }
        if eff.send_composed {
            state.send_composed_mail(fs);
        }
        if eff.save_draft {
            state.save_draft(fs);
        }
        if eff.send_quick_reply {
            state.send_quick_reply(fs);
        }
        if eff.save_quick_draft {
            state.save_quick_reply_draft(fs);
        }
        if eff.save_event {
            state.save_event(fs);
        }
        if eff.delete_event {
            state.delete_selected_event(fs);
        }
        if eff.save_contact {
            state.save_contact(fs);
        }
        if eff.delete_contact {
            state.delete_selected_contact(fs);
        }
    }

    fn handle_click(state: &mut MailStudioState, fs: &mut NativeFs, target: HitTarget) {
        match target {
            HitTarget::ModeTab(m) => state.switch_mode(m),
            HitTarget::SearchInput => state.focus_field(FocusField::Search),
            HitTarget::ClearSearch => state.clear_search(),
            HitTarget::ThemeBtn => state.toggle_theme(),
            HitTarget::TopIo(btn) => match btn {
                TopIoBtn::ExportEml => {
                    state.export_selected_eml(fs);
                }
                TopIoBtn::ExportMbox => {
                    state.export_mbox_file(fs);
                }
                TopIoBtn::ExportIcs => {
                    state.export_ics_file(fs);
                }
                TopIoBtn::ExportVcf => {
                    state.export_vcf_file(fs);
                }
                TopIoBtn::ImportHome => {
                    state.import_from_home(fs);
                }
                TopIoBtn::SaveStore => {
                    state.save_store(fs);
                }
                TopIoBtn::QuickMail => state.start_compose_new(),
                TopIoBtn::QuickEvent => state.start_new_event(),
                TopIoBtn::QuickContact => state.start_new_contact(),
            },
            // Mail
            HitTarget::MailComposeBtn => state.start_compose_new(),
            HitTarget::MailFolder(f) => state.select_folder(f),
            HitTarget::MailFilterAll => {
                state.unread_only = false;
                state.mail_list_scroll = 0;
                state.ensure_valid_mail_selection();
            }
            HitTarget::MailFilterUnread => {
                state.unread_only = !state.unread_only;
                state.mail_list_scroll = 0;
                state.ensure_valid_mail_selection();
            }
            HitTarget::MailListUp => {
                state.mail_list_scroll = state.mail_list_scroll.saturating_sub(1);
            }
            HitTarget::MailListDown => {
                let max_s = state
                    .filtered_mail_indices()
                    .len()
                    .saturating_sub(VISIBLE_MAIL_ROWS);
                state.mail_list_scroll = (state.mail_list_scroll + 1).min(max_s);
            }
            HitTarget::MailRow(slot) => {
                state.select_mail_slot(slot);
            }
            HitTarget::MailReaderAction(btn) => match btn {
                MailReaderBtn::Reply => {
                    state.start_reply();
                }
                MailReaderBtn::Forward => {
                    state.start_forward();
                }
                MailReaderBtn::Star => {
                    state.toggle_star_selected();
                }
                MailReaderBtn::ToggleRead => {
                    state.toggle_read_selected();
                }
                MailReaderBtn::Archive => {
                    state.archive_selected();
                }
                MailReaderBtn::Delete => {
                    state.delete_selected_mail();
                }
                MailReaderBtn::SaveEmlOrEdit => {
                    if state
                        .selected_mail()
                        .map(|m| m.folder == MailFolder::Drafts)
                        .unwrap_or(false)
                    {
                        state.edit_selected_draft();
                    } else {
                        state.export_selected_eml(fs);
                    }
                }
            },
            HitTarget::MailReaderScrollUp => {
                state.reader_scroll = state.reader_scroll.saturating_sub(2);
            }
            HitTarget::MailReaderScrollDown => {
                state.reader_scroll += 2;
            }
            HitTarget::MailReaderBody => {
                state.focus = FocusField::None;
            }
            HitTarget::QuickReplyInput => state.focus_field(FocusField::QuickReply),
            HitTarget::QuickReplySend => {
                state.send_quick_reply(fs);
            }
            HitTarget::QuickReplyDraft => {
                state.save_quick_reply_draft(fs);
            }
            HitTarget::QuickReplyPopout => {
                let txt = state.quick_reply.clone();
                if state.start_reply() && !txt.is_empty() {
                    let existing = state.compose_body.clone();
                    state.compose_body = format!("{txt}{existing}");
                }
            }
            HitTarget::MailMarkAllRead => state.mark_all_folder_read(),
            HitTarget::ComposeSend => {
                state.send_composed_mail(fs);
            }
            HitTarget::ComposeSaveDraft => {
                state.save_draft(fs);
            }
            HitTarget::ComposeSignature => state.insert_signature(),
            HitTarget::ComposeCancel => {
                state.mail_composing = false;
                state.focus = FocusField::None;
                state.set_status("Closed composer", false);
            }
            HitTarget::ComposeToInput => state.focus_field(FocusField::ComposeTo),
            HitTarget::ComposeSubjectInput => state.focus_field(FocusField::ComposeSubject),
            HitTarget::ComposeBodyInput => state.focus_field(FocusField::ComposeBody),
            // Calendar
            HitTarget::CalPrevMonth => state.calendar_prev_month(),
            HitTarget::CalToday => state.calendar_jump_today(),
            HitTarget::CalNextMonth => state.calendar_next_month(),
            HitTarget::CalNewEvent | HitTarget::EventFormNew => state.start_new_event(),
            HitTarget::CalExportIcs => {
                state.export_ics_file(fs);
            }
            HitTarget::CalDayCell(idx) => {
                state.select_calendar_cell(idx);
            }
            HitTarget::AgendaRow(slot) => {
                state.select_agenda_slot(slot);
            }
            HitTarget::EventFormSave => {
                state.save_event(fs);
            }
            HitTarget::EventFormDelete => {
                state.delete_selected_event(fs);
            }
            HitTarget::EventTitleInput => state.focus_field(FocusField::EventTitle),
            HitTarget::EventDateInput => state.focus_field(FocusField::EventDate),
            HitTarget::EventStartInput => state.focus_field(FocusField::EventStart),
            HitTarget::EventEndInput => state.focus_field(FocusField::EventEnd),
            HitTarget::EventLocationInput => state.focus_field(FocusField::EventLocation),
            HitTarget::EventNotesInput => state.focus_field(FocusField::EventNotes),
            // Contacts
            HitTarget::ContactNewBtn => state.start_new_contact(),
            HitTarget::ContactGroupFilter(g) => state.select_contact_group(g),
            HitTarget::ContactListUp => {
                state.contact_list_scroll = state.contact_list_scroll.saturating_sub(1);
            }
            HitTarget::ContactListDown => {
                let max_s = state
                    .filtered_contact_indices()
                    .len()
                    .saturating_sub(VISIBLE_CONTACT_ROWS);
                state.contact_list_scroll = (state.contact_list_scroll + 1).min(max_s);
            }
            HitTarget::ContactRow(slot) => {
                state.select_contact_slot(slot);
            }
            HitTarget::ContactEmailBtn => {
                state.email_selected_contact();
            }
            HitTarget::ContactSaveBtn => {
                state.save_contact(fs);
            }
            HitTarget::ContactDeleteBtn => {
                state.delete_selected_contact(fs);
            }
            HitTarget::ContactExportVcfBtn => {
                state.export_vcf_file(fs);
            }
            HitTarget::ContactScheduleBtn => {
                state.schedule_meeting_with_contact();
            }
            HitTarget::ContactGroupCycleBtn => state.cycle_contact_group(),
            HitTarget::ContactNameInput => state.focus_field(FocusField::ContactName),
            HitTarget::ContactEmailInput => state.focus_field(FocusField::ContactEmail),
            HitTarget::ContactPhoneInput => state.focus_field(FocusField::ContactPhone),
            HitTarget::ContactOrgInput => state.focus_field(FocusField::ContactOrg),
            HitTarget::ContactRoleInput => state.focus_field(FocusField::ContactRole),
            HitTarget::ContactNotesInput => state.focus_field(FocusField::ContactNotes),
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut MailStudioState,
        fs: &mut NativeFs,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if alt {
            return false;
        }

        if ctrl {
            match vk {
                0x46 => {
                    // Ctrl+F -> Search
                    state.focus_field(FocusField::Search);
                    return true;
                }
                0x53 => {
                    // Ctrl+S -> Save Draft / Event / Contact / Store
                    match state.mode {
                        AppMode::Mail if state.mail_composing => {
                            state.save_draft(fs);
                        }
                        AppMode::Calendar => {
                            state.save_event(fs);
                        }
                        AppMode::Contacts => {
                            state.save_contact(fs);
                        }
                        _ => {
                            state.save_store(fs);
                        }
                    }
                    return true;
                }
                VK_RETURN => {
                    // Ctrl+Enter -> Send / Save active form
                    match state.mode {
                        AppMode::Mail if state.mail_composing => {
                            state.send_composed_mail(fs);
                        }
                        AppMode::Mail if state.focus == FocusField::QuickReply => {
                            state.send_quick_reply(fs);
                        }
                        AppMode::Calendar => {
                            state.save_event(fs);
                        }
                        AppMode::Contacts => {
                            state.save_contact(fs);
                        }
                        _ => return false,
                    }
                    return true;
                }
                0x43 => {
                    // Ctrl+C
                    if let Some(txt) = state.focused_str() {
                        let owned = String::from(txt);
                        copy_to_clipboard(client, &owned);
                        state.set_status(format!("Copied {} byte(s)", owned.len()), false);
                        return true;
                    }
                    return false;
                }
                0x56 => {
                    // Ctrl+V
                    if state.focus.is_text_input() {
                        if let Some(clip) = paste_from_clipboard(client) {
                            return state.insert_str(&clip);
                        }
                    }
                    return false;
                }
                0x4E => {
                    // Ctrl+N
                    match state.mode {
                        AppMode::Mail => state.start_compose_new(),
                        AppMode::Calendar => state.start_new_event(),
                        AppMode::Contacts => state.start_new_contact(),
                    }
                    return true;
                }
                _ => return false,
            }
        }

        if vk == VK_ESCAPE {
            if state.focus.is_text_input() {
                state.focus = FocusField::None;
                return true;
            }
            if state.mode == AppMode::Mail && state.mail_composing {
                state.mail_composing = false;
                state.set_status("Closed composer", false);
                return true;
            }
            return false;
        }

        if vk == VK_TAB {
            state.cycle_focus_tab(shift);
            return true;
        }

        // Active text field editing
        if state.focus.is_text_input() {
            match vk {
                VK_BACK => return state.backspace(),
                VK_DELETE => return state.delete_forward(),
                VK_LEFT => {
                    state.move_cursor_left();
                    return true;
                }
                VK_RIGHT => {
                    state.move_cursor_right();
                    return true;
                }
                VK_HOME => {
                    state.move_cursor_home();
                    return true;
                }
                VK_END => {
                    state.move_cursor_end();
                    return true;
                }
                VK_RETURN => {
                    if state.focus.is_multiline() {
                        return state.insert_char('\n');
                    }
                    if state.focus == FocusField::Search {
                        state.focus = FocusField::None;
                        return true;
                    }
                    state.cycle_focus_tab(false);
                    return true;
                }
                _ => {}
            }
            if let Some(ch) = decode_printable(vk, mods, input) {
                return state.insert_char(ch);
            }
            return false;
        }

        // Navigation & Single-Key Shortcuts (when no text field is focused)
        match vk {
            VK_UP => {
                match state.mode {
                    AppMode::Mail => state.move_mail_selection(-1),
                    AppMode::Contacts => state.move_contact_selection(-1),
                    AppMode::Calendar => state.calendar_prev_month(),
                }
                return true;
            }
            VK_DOWN => {
                match state.mode {
                    AppMode::Mail => state.move_mail_selection(1),
                    AppMode::Contacts => state.move_contact_selection(1),
                    AppMode::Calendar => state.calendar_next_month(),
                }
                return true;
            }
            VK_LEFT if state.mode == AppMode::Calendar => {
                state.calendar_prev_month();
                return true;
            }
            VK_RIGHT if state.mode == AppMode::Calendar => {
                state.calendar_next_month();
                return true;
            }
            VK_DELETE => {
                match state.mode {
                    AppMode::Mail => {
                        state.delete_selected_mail();
                    }
                    AppMode::Calendar => {
                        state.delete_selected_event(fs);
                    }
                    AppMode::Contacts => {
                        state.delete_selected_contact(fs);
                    }
                }
                return true;
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            match ch {
                '1' => {
                    state.switch_mode(AppMode::Mail);
                    return true;
                }
                '2' => {
                    state.switch_mode(AppMode::Calendar);
                    return true;
                }
                '3' => {
                    state.switch_mode(AppMode::Contacts);
                    return true;
                }
                '/' => {
                    state.focus_field(FocusField::Search);
                    return true;
                }
                'n' | 'N' => {
                    match state.mode {
                        AppMode::Mail => state.start_compose_new(),
                        AppMode::Calendar => state.start_new_event(),
                        AppMode::Contacts => state.start_new_contact(),
                    }
                    return true;
                }
                'r' | 'R' if state.mode == AppMode::Mail => {
                    state.start_reply();
                    return true;
                }
                's' | 'S' if state.mode == AppMode::Mail => {
                    state.toggle_star_selected();
                    return true;
                }
                'u' | 'U' if state.mode == AppMode::Mail => {
                    state.toggle_read_selected();
                    return true;
                }
                'e' | 'E' if state.mode == AppMode::Mail => {
                    state.archive_selected();
                    return true;
                }
                't' | 'T' => {
                    state.toggle_theme();
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &MailStudioState,
        ptr: PointerUi,
    ) {
        let mut surf = client.surface_mut(win);
        ui::render(&mut surf, font, win.active, state, ptr);
        drop(surf);
        let _ = client.commit_full(win);
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) =
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "MailStudio Pro")
        else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-allocate state to stay safely inside FreeModOS's 64 KiB bare-metal user stack
        let mut state = Box::new(MailStudioState::new());
        state.load_store(&fs);

        let font = Font8x16::embedded();
        let mut ptr = PointerUi::default();
        let mut drag_win: Option<(i32, i32)> = None;
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &state, ptr);
        semantic::build_semantic_tree(&state).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        state.sem_log.record(
                            now_ms(),
                            NID_APP_CTL,
                            0,
                            LogKind::Lifecycle,
                            LogLevel::Info,
                            LogActor::Human,
                            false,
                            true,
                            "app.exit",
                            "mailstudio",
                            "close_request",
                        );
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut effects = SemanticEffects::default();
                        let tree = semantic::build_semantic_tree(&state);
                        let mut logger = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("mailstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut logger,
                            now_ms(),
                            Some(&tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        let inner_log = core::mem::replace(&mut state.sem_log, logger);
                        for e in inner_log.entries() {
                            state.sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                e.act_id,
                                e.kind,
                                e.level,
                                e.actor,
                                e.sensitive,
                                e.no_coalesce,
                                &e.verb,
                                &e.target,
                                &e.detail,
                            );
                        }
                        apply_semantic_effects(&mut state, &mut fs, effects);
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerUi::default();
                            drag_win = None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) => {
                        if k.flags & KEY_FLAG_DOWN != 0 {
                            if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                                state.sem_log.record(
                                    now_ms(),
                                    NID_APP_CTL,
                                    0,
                                    LogKind::Lifecycle,
                                    LogLevel::Info,
                                    LogActor::Human,
                                    false,
                                    true,
                                    "app.exit",
                                    "mailstudio",
                                    "alt_f4",
                                );
                                let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if handle_key(
                                &mut client,
                                &mut state,
                                &mut fs,
                                k.vk,
                                k.modifiers,
                                k.input,
                            ) {
                                let detail = state.status_msg.clone();
                                state.sem_log.log_human(
                                    now_ms(),
                                    NID_APP_CTL,
                                    "key",
                                    state.mode.label(),
                                    &detail,
                                );
                                redraw = true;
                            }
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                state.sem_log.record(
                                    now_ms(),
                                    NID_APP_CTL,
                                    0,
                                    LogKind::Lifecycle,
                                    LogLevel::Info,
                                    LogActor::Human,
                                    false,
                                    true,
                                    "app.exit",
                                    "mailstudio",
                                    "close_button",
                                );
                                let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            if hit.is_none() && win.is_in_titlebar(p.x, p.y) {
                                drag_win = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = drag_win {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hit = state.hit_test(p.x, p.y);
                                if ptr.hover != hit {
                                    ptr.hover = hit;
                                    let _ = client.set_cursor(cursor_for_hit(hit));
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = ptr.pressed.take() {
                                let hit = state.hit_test(p.x, p.y);
                                ptr.hover = hit;
                                if hit == Some(target) {
                                    handle_click(&mut state, &mut fs, target);
                                    let detail = state.status_msg.clone();
                                    state.sem_log.log_human(
                                        now_ms(),
                                        NID_APP_CTL,
                                        "click",
                                        state.mode.label(),
                                        &detail,
                                    );
                                }
                                redraw = true;
                            }
                            drag_win = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let up = p.wheel > 0;
                            match state.mode {
                                AppMode::Mail => {
                                    if Layout::list_pane_rect().contains_point(p.x, p.y) {
                                        if up {
                                            state.mail_list_scroll =
                                                state.mail_list_scroll.saturating_sub(1);
                                        } else {
                                            let max_s = state
                                                .filtered_mail_indices()
                                                .len()
                                                .saturating_sub(VISIBLE_MAIL_ROWS);
                                            state.mail_list_scroll =
                                                (state.mail_list_scroll + 1).min(max_s);
                                        }
                                        state.sem_log.log_human(
                                            now_ms(),
                                            ID_MAIL_LIST_SCROLL,
                                            "wheel.scroll",
                                            "Mail Message List",
                                            &format!("offset={}", state.mail_list_scroll),
                                        );
                                        redraw = true;
                                    } else if Layout::detail_pane_rect().contains_point(p.x, p.y) {
                                        if up {
                                            state.reader_scroll =
                                                state.reader_scroll.saturating_sub(2);
                                        } else {
                                            state.reader_scroll += 2;
                                        }
                                        state.sem_log.log_human(
                                            now_ms(),
                                            ID_MAIL_READER_DOC,
                                            "wheel.scroll",
                                            "Email Thread Reader",
                                            &format!("line={}", state.reader_scroll),
                                        );
                                        redraw = true;
                                    }
                                }
                                AppMode::Contacts => {
                                    if Layout::list_pane_rect().contains_point(p.x, p.y) {
                                        if up {
                                            state.contact_list_scroll =
                                                state.contact_list_scroll.saturating_sub(1);
                                        } else {
                                            let max_s = state
                                                .filtered_contact_indices()
                                                .len()
                                                .saturating_sub(VISIBLE_CONTACT_ROWS);
                                            state.contact_list_scroll =
                                                (state.contact_list_scroll + 1).min(max_s);
                                        }
                                        state.sem_log.log_human(
                                            now_ms(),
                                            ID_CONTACT_LIST_SCROLL,
                                            "wheel.scroll",
                                            "Contacts List",
                                            &format!("offset={}", state.contact_list_scroll),
                                        );
                                        redraw = true;
                                    }
                                }
                                AppMode::Calendar => {}
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }

            if redraw {
                draw_frame(&mut client, &mut win, &font, &state, ptr);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                semantic::build_semantic_tree(&state).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            let _ = state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let state = engine::MailStudioState::new();
        println!("{}", semantic::schema_json(&state));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, SCHEMA_JSON_MAX,
        ST_INTERACTIVE, ST_SECRET,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{
        AppMode, FocusField, MailStudioState, StudioTheme, EXPORT_EML_PATH, EXPORT_ICS_PATH,
        EXPORT_MBOX_PATH, EXPORT_VCF_PATH, STORE_ICS, STORE_MBOX, STORE_VCF, WIN_H, WIN_W,
    };
    use crate::formats::{
        parse_eml, parse_ics, parse_mbox, parse_vcf, write_eml, write_ics, write_mbox, write_vcf,
    };
    use crate::model::{
        build_month_grid, days_in_month, starter_contacts, starter_events, starter_messages,
        weekday_ymd, ContactGroup, MailFolder,
    };
    use crate::semantic::{
        self, SemanticEffects, COMMANDS, ID_AGENDA_ITEM_BASE, ID_AGENDA_SCROLL, ID_BTN_ARCHIVE,
        ID_BTN_CAL_NEW_EVENT, ID_BTN_CAL_NEXT, ID_BTN_CAL_PREV, ID_BTN_COMPOSE,
        ID_BTN_COMPOSE_SEND, ID_BTN_CONTACT_EMAIL, ID_BTN_CONTACT_NEW, ID_BTN_CONTACT_SAVE,
        ID_BTN_EV_SAVE, ID_BTN_EXPORT_EML, ID_BTN_EXPORT_ICS, ID_BTN_EXPORT_VCF,
        ID_BTN_IMPORT_HOME, ID_BTN_STAR, ID_BTN_THEME, ID_CAL_DAY_BASE, ID_CONTACT_GROUP_BASE,
        ID_CONTACT_ITEM_BASE, ID_CONTACT_LIST_SCROLL, ID_FOLDER_BASE, ID_INPUT_ACCOUNT_PASSWORD,
        ID_INPUT_COMPOSE_BODY, ID_INPUT_COMPOSE_SUBJECT, ID_INPUT_COMPOSE_TO,
        ID_INPUT_CONTACT_EMAIL, ID_INPUT_CONTACT_NAME, ID_INPUT_EV_DATE, ID_INPUT_EV_LOCATION,
        ID_INPUT_EV_TITLE, ID_INPUT_SEARCH, ID_MAIL_LIST_SCROLL, ID_MAIL_READER_DOC,
        ID_MSG_ITEM_BASE, ID_STATUS_LEFT, ID_TAB_CALENDAR, ID_TAB_CONTACTS, ID_TAB_MAIL,
        NID_APP_CTL,
    };

    #[test]
    fn rfc5322_eml_roundtrip_korean_utf8_and_rfc2047_qp_multipart() {
        let msgs = starter_messages();
        let original = &msgs[0];
        let eml = write_eml(original);

        assert!(eml.contains("From: Minji Seo <minji.seo@freemodos.org>\r\n"));
        assert!(eml.contains("To: Alex Kim <alex@freemodos.org>\r\n"));
        assert!(eml.contains("Subject: FreeModOS v0.5 Release Notice / =?UTF-8?B?"));
        assert!(eml.contains("Message-ID: <rel-v05-001@freemodos.org>\r\n"));
        assert!(eml.contains("MIME-Version: 1.0\r\n"));
        assert!(eml.contains("Content-Type: text/plain; charset=UTF-8\r\n"));
        assert!(eml.contains("하이브리드 PQC"));

        let parsed = parse_eml(&eml, 99).expect("parse_eml must round-trip cleanly");
        assert_eq!(parsed.from, original.from);
        assert_eq!(parsed.to, original.to);
        assert_eq!(parsed.subject, original.subject);
        assert_eq!(parsed.message_id, original.message_id);
        assert_eq!(parsed.folder, MailFolder::Inbox);
        assert!(parsed.unread);
        assert!(parsed.starred);
        assert!(parsed.body.contains("하이브리드 PQC"));
        assert!(parsed.body.contains("MailStudio Pro"));

        // External RFC 2047 Base64 subject + multipart/alternative quoted-printable body
        let ext_eml = concat!(
            "From: =?UTF-8?B?7ISc66+87KeA?= <minji@freemodos.org>\r\n",
            "To: alex@freemodos.org\r\n",
            "Subject: =?UTF-8?B?7JWI64WV7ZWY7IS47JqU?= Test\r\n",
            "Date: Fri, 25 Dec 2026 09:00:00 +0900\r\n",
            "Message-ID: <ext-2047@example.org>\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"bndry42\"\r\n",
            "\r\n",
            "--bndry42\r\n",
            "Content-Type: text/plain; charset=UTF-8\r\n",
            "Content-Transfer-Encoding: quoted-printable\r\n",
            "\r\n",
            "Hello =ED=95=9C=EA=B8=80!\r\n",
            "--bndry42--\r\n"
        );
        let p2 = parse_eml(ext_eml, 100).expect("parse external RFC 2047 + QP multipart");
        assert!(p2.from.contains("서민지"));
        assert!(p2.subject.contains("안녕하세요"));
        assert_eq!(p2.body, "Hello 한글!");
    }

    #[test]
    fn rfc4155_mbox_roundtrip_with_korean_and_from_escaping() {
        let mut msgs = starter_messages();
        msgs[0].body.push_str("\nFrom the release desk: verify >From escaping.\n");

        let mbox = write_mbox(&msgs);
        assert!(mbox.starts_with("From minji.seo@freemodos.org "));
        assert!(mbox.contains("\n>From the release desk:"));

        let parsed = parse_mbox(&mbox, 1).expect("parse_mbox must round-trip all messages");
        assert_eq!(parsed.len(), msgs.len());
        assert_eq!(parsed[0].subject, msgs[0].subject);
        assert!(parsed[0].body.contains("\nFrom the release desk: verify >From escaping."));
        assert_eq!(parsed[5].folder, MailFolder::Sent);
        assert_eq!(parsed[6].folder, MailFolder::Drafts);
        assert_eq!(parsed[7].folder, MailFolder::Archive);
    }

    #[test]
    fn rfc5545_ics_icalendar_roundtrip_and_external_tzid_unfolding() {
        let events = starter_events();
        let ics = write_ics(&events);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
        assert!(ics.contains("BEGIN:VEVENT\r\n"));
        assert!(ics.contains("DTSTART:20261225T140000\r\n"));
        assert!(ics.contains("DTEND:20261225T150000\r\n"));
        assert!(ics.contains("SUMMARY:v0.5 Release Freeze & Sign-off / 릴리스 점검\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));

        let parsed = parse_ics(&ics, 1).expect("parse_ics round-trip");
        assert_eq!(parsed.len(), events.len());
        assert_eq!(parsed[0].title, events[0].title);
        assert_eq!(parsed[0].date, "2026-12-25");
        assert_eq!(parsed[0].start_time, "14:00");
        assert_eq!(parsed[0].end_time, "15:00");
        assert_eq!(parsed[0].location, events[0].location);
        assert_eq!(parsed[0].notes, events[0].notes);

        // External folded RFC 5545 with TZID parameter and escaped commas/newlines
        let ext_ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "BEGIN:VEVENT\r\n",
            "UID:ext-99@calendar.org\r\n",
            "DTSTART;TZID=Asia/Seoul:20270105T133000\r\n",
            "DTEND;TZID=Asia/Seoul:20270105T144500\r\n",
            "SUMMARY:Q1 Planning\\, Seoul\r\n",
            "  Team Kickoff\r\n",
            "LOCATION:Room 301\\; Tower A\r\n",
            "DESCRIPTION:Line 1\\n한글 메모\r\n",
            "END:VEVENT\r\n",
            "END:VCALENDAR\r\n"
        );
        let p2 = parse_ics(ext_ics, 50).expect("parse external TZID ICS");
        assert_eq!(p2.len(), 1);
        assert_eq!(p2[0].date, "2027-01-05");
        assert_eq!(p2[0].start_time, "13:30");
        assert_eq!(p2[0].end_time, "14:45");
        assert_eq!(p2[0].title, "Q1 Planning, Seoul Team Kickoff");
        assert_eq!(p2[0].location, "Room 301; Tower A");
        assert_eq!(p2[0].notes, "Line 1\n한글 메모");
    }

    #[test]
    fn rfc6350_vcf_vcard3_and_vcard4_roundtrip() {
        let contacts = starter_contacts();
        let vcf = write_vcf(&contacts);
        assert!(vcf.contains("BEGIN:VCARD\r\nVERSION:3.0\r\n"));
        assert!(vcf.contains("FN:Minji Seo (서민지)\r\n"));
        assert!(vcf.contains("EMAIL;TYPE=INTERNET:minji.seo@freemodos.org\r\n"));
        assert!(vcf.contains("TEL;TYPE=CELL:+82-10-4102-8890\r\n"));
        assert!(vcf.contains("ORG:FreeModOS Core\r\n"));
        assert!(vcf.contains("TITLE:Release Lead\r\n"));
        assert!(vcf.contains("END:VCARD\r\n"));

        let parsed = parse_vcf(&vcf, 1).expect("parse_vcf v3 round-trip");
        assert_eq!(parsed.len(), contacts.len());
        assert_eq!(parsed[0].full_name, contacts[0].full_name);
        assert_eq!(parsed[0].email, contacts[0].email);
        assert_eq!(parsed[0].phone, contacts[0].phone);
        assert_eq!(parsed[0].organization, contacts[0].organization);
        assert_eq!(parsed[0].role, contacts[0].role);
        assert_eq!(parsed[0].group, ContactGroup::Team);
        assert_eq!(parsed[4].group, ContactGroup::Partners);
        assert_eq!(parsed[6].group, ContactGroup::Personal);

        // External vCard 4.0 with grouped properties & tel: URI
        let v4 = concat!(
            "BEGIN:VCARD\r\n",
            "VERSION:4.0\r\n",
            "FN:Yuna Han (한유나)\r\n",
            "item1.EMAIL;TYPE=WORK:yuna@partner.io\r\n",
            "TEL;VALUE=uri:tel:+82-10-9999-1234\r\n",
            "ORG:Partner Studio\r\n",
            "TITLE:Director\r\n",
            "CATEGORIES:Partners\r\n",
            "NOTE:Met at FreeModOS Summit\\nFollow up in Q1\r\n",
            "END:VCARD\r\n"
        );
        let p4 = parse_vcf(v4, 20).expect("parse vCard 4.0");
        assert_eq!(p4.len(), 1);
        assert_eq!(p4[0].full_name, "Yuna Han (한유나)");
        assert_eq!(p4[0].email, "yuna@partner.io");
        assert_eq!(p4[0].phone, "+82-10-9999-1234");
        assert_eq!(p4[0].group, ContactGroup::Partners);
        assert!(p4[0].notes.contains('\n'));
    }

    #[test]
    fn mail_folder_search_reply_draft_star_archive_delete_and_sent_eml() {
        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();

        // Starter Inbox unread count
        assert_eq!(st.folder, MailFolder::Inbox);
        assert_eq!(st.folder_count(MailFolder::Inbox), 5);
        assert_eq!(st.folder_unread_count(MailFolder::Inbox), 3);

        // Search filter matches Korean & English
        st.set_field_value(FocusField::Search, "보안 권고");
        assert_eq!(st.filtered_mail_indices().len(), 1);
        st.clear_search();
        assert_eq!(st.filtered_mail_indices().len(), 5);

        // Star toggle & Starred smart folder
        st.select_mail_slot(1); // Design Review (unstarred -> starred)
        assert!(st.toggle_star_selected());
        st.select_folder(MailFolder::Starred);
        assert_eq!(st.filtered_mail_indices().len(), 3);

        // Reply -> Save Draft -> Edit Draft -> Send (produces Sent + /home/sent_*.eml!)
        st.select_folder(MailFolder::Inbox);
        st.select_mail_slot(0);
        assert!(st.start_reply());
        assert!(st.mail_composing);
        assert!(st.compose_subject.starts_with("Re:"));
        st.set_field_value(FocusField::ComposeBody, "확인 완료했습니다! 14:00 회의 참석합니다.");
        assert!(st.save_draft(&mut fs));
        assert_eq!(st.folder, MailFolder::Drafts);

        assert!(st.edit_selected_draft());
        assert!(st.send_composed_mail(&mut fs));
        assert_eq!(st.folder, MailFolder::Sent);
        assert!(fs.read_file(EXPORT_EML_PATH, 65536).is_ok());
        let sent_eml = String::from_utf8(fs.read_file(EXPORT_EML_PATH, 65536).unwrap()).unwrap();
        assert!(sent_eml.contains("확인 완료했습니다!"));
        assert!(fs.read_file(STORE_MBOX, 262144).is_ok());

        // Archive & Trash workflow
        st.select_folder(MailFolder::Inbox);
        let before_inbox = st.folder_count(MailFolder::Inbox);
        assert!(st.archive_selected());
        assert_eq!(st.folder_count(MailFolder::Inbox), before_inbox - 1);
        assert!(st.delete_selected_mail());
        assert_eq!(st.folder_count(MailFolder::Trash), 1);
    }

    #[test]
    fn calendar_month_grid_leap_years_and_event_crud() {
        // Verify Gregorian weekday math: 2026-12-01 = Tuesday (2), 2026-12-25 = Friday (5)
        assert_eq!(weekday_ymd(2026, 12, 1), 2);
        assert_eq!(weekday_ymd(2026, 12, 25), 5);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);

        let grid = build_month_grid(2026, 12);
        assert_eq!(grid.len(), 42);
        assert!(!grid[0].in_current_month); // Sun Nov 29
        assert_eq!((grid[0].month, grid[0].day), (11, 29));
        assert!(grid[2].in_current_month); // Tue Dec 1
        assert_eq!((grid[2].month, grid[2].day), (12, 1));
        assert_eq!((grid[2 + 24].month, grid[2 + 24].day), (12, 25)); // Fri Dec 25

        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();
        st.switch_mode(AppMode::Calendar);
        assert_eq!((st.cal_year, st.cal_month), (2026, 12));
        assert_eq!(st.events_on_date("2026-12-25").len(), 2);

        // Next month wraps 2026-12 -> 2027-01, Prev returns to 2026-12
        st.calendar_next_month();
        assert_eq!((st.cal_year, st.cal_month), (2027, 1));
        st.calendar_prev_month();
        assert_eq!((st.cal_year, st.cal_month), (2026, 12));

        // Add -> Edit -> Delete event
        st.start_new_event();
        st.set_field_value(FocusField::EventTitle, "New Year Planning / 신년 기획");
        st.set_field_value(FocusField::EventDate, "2026-12-31");
        st.set_field_value(FocusField::EventStart, "15:00");
        st.set_field_value(FocusField::EventEnd, "16:30");
        st.set_field_value(FocusField::EventLocation, "Boardroom 1");
        assert!(st.save_event(&mut fs));
        assert_eq!(st.events_on_date("2026-12-31").len(), 1);

        st.set_field_value(FocusField::EventLocation, "Boardroom 2");
        assert!(st.save_event(&mut fs));
        assert_eq!(st.events_on_date("2026-12-31")[0].location, "Boardroom 2");

        assert!(st.delete_selected_event(&mut fs));
        assert_eq!(st.events_on_date("2026-12-31").len(), 0);
    }

    #[test]
    fn contacts_filter_crud_and_one_click_email_and_meeting_handoff() {
        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();

        st.switch_mode(AppMode::Contacts);
        assert_eq!(st.filtered_contact_indices().len(), 7);

        st.select_contact_group(ContactGroup::Partners);
        assert_eq!(st.filtered_contact_indices().len(), 2);
        assert!(st.ct_email.contains("openpim.dev"));

        // Add new Personal contact
        st.start_new_contact();
        st.set_field_value(FocusField::ContactName, "Sora Lee (이소라)");
        st.set_field_value(FocusField::ContactEmail, "sora.lee@freemodos.org");
        st.set_field_value(FocusField::ContactPhone, "+82-10-2222-3333");
        st.set_field_value(FocusField::ContactOrg, "FreeModOS QA");
        st.set_field_value(FocusField::ContactRole, "QA Lead");
        st.cycle_contact_group();
        assert!(st.save_contact(&mut fs));
        assert_eq!(st.contacts.len(), 8);

        // One-click "Email Contact" -> switches straight to Mail Composer with prefilled To
        assert!(st.email_selected_contact());
        assert_eq!(st.mode, AppMode::Mail);
        assert!(st.mail_composing);
        assert_eq!(st.compose_to, "Sora Lee (이소라) <sora.lee@freemodos.org>");
        assert_eq!(st.focus, FocusField::ComposeSubject);

        // Switch back to Contacts & test "Schedule Meeting" handoff to Calendar
        st.switch_mode(AppMode::Contacts);
        assert!(st.schedule_meeting_with_contact());
        assert_eq!(st.mode, AppMode::Calendar);
        assert!(st.ev_title.contains("Sora Lee"));
    }

    #[test]
    fn persistent_store_and_home_import_export_with_dedup() {
        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();

        assert!(st.save_store(&mut fs));
        assert!(fs.read_file(STORE_MBOX, 262144).is_ok());
        assert!(fs.read_file(STORE_ICS, 262144).is_ok());
        assert!(fs.read_file(STORE_VCF, 262144).is_ok());

        // Export all 4 open industry formats to /home
        assert!(st.export_selected_eml(&mut fs));
        assert!(st.export_mbox_file(&mut fs));
        assert!(st.export_ics_file(&mut fs));
        assert!(st.export_vcf_file(&mut fs));
        assert!(fs.read_file(EXPORT_EML_PATH, 262144).is_ok());
        assert!(fs.read_file(EXPORT_MBOX_PATH, 262144).is_ok());
        assert!(fs.read_file(EXPORT_ICS_PATH, 262144).is_ok());
        assert!(fs.read_file(EXPORT_VCF_PATH, 262144).is_ok());

        // Add one brand-new external EML, ICS, and VCF to /home and import
        fs.insert_file(
            "/home/external.eml",
            b"From: Guest <guest@example.org>\r\nTo: alex@freemodos.org\r\nSubject: External Invite\r\nDate: Fri, 25 Dec 2026 18:00:00 +0900\r\nMessage-ID: <guest-ext-1@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\nWelcome aboard!\r\n",
        );
        fs.insert_file(
            "/home/external.ics",
            b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:ext-cal-777@example.org\r\nDTSTART:20261226T090000\r\nDTEND:20261226T100000\r\nSUMMARY:Imported External Sync\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        );
        fs.insert_file(
            "/home/external.vcf",
            b"BEGIN:VCARD\r\nVERSION:3.0\r\nFN:New Partner\r\nEMAIL:partner@newco.io\r\nCATEGORIES:Partners\r\nEND:VCARD\r\n",
        );

        let imported = st.import_from_home(&fs);
        assert_eq!(imported, 3);
        // Running import again deduplicates cleanly
        assert_eq!(st.import_from_home(&fs), 0);

        // Save store and reload into brand-new state
        assert!(st.save_store(&mut fs));
        let mut st2 = MailStudioState::new();
        st2.load_store(&fs);
        assert!(st2.messages.iter().any(|m| m.message_id == "<guest-ext-1@example.org>"));
        assert!(st2.events.iter().any(|e| e.uid == "ext-cal-777@example.org"));
        assert!(st2.contacts.iter().any(|c| c.email == "partner@newco.io"));
    }

    #[test]
    fn semantic_tree_42plus_controls_and_full_act_dispatch() {
        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();

        // 1. Default Mail Reader mode must be valid v3 and expose >= 42 interactive controls
        let mail_tree = semantic::build_semantic_tree(&st);
        mail_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let ctl = mail_tree.find(NID_APP_CTL).expect("NID_APP_CTL");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "MailStudio Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        let pwd = mail_tree.find(ID_INPUT_ACCOUNT_PASSWORD).expect("password node");
        assert_eq!(pwd.role, Role::Password);
        assert_ne!(pwd.states & ST_SECRET, 0);
        assert!(pwd.value.is_empty());
        assert_eq!(mail_tree.find(ID_MAIL_LIST_SCROLL).unwrap().role, Role::ScrollArea);
        assert_ne!(mail_tree.find(ID_MAIL_LIST_SCROLL).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(mail_tree.find(ID_MSG_ITEM_BASE).unwrap().parent_id, ID_MAIL_LIST_SCROLL);
        let mail_interactive = mail_tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            mail_interactive >= 42,
            "Expected >= 42 interactive controls in Mail mode, got {mail_interactive}"
        );

        // 2. Dispatch semantic actions across Mail mode
        let mut eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_THEME, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, StudioTheme::Dark);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_STAR, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ARCHIVE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_FOLDER_BASE + 4, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.folder, MailFolder::Archive);

        // Compose & Send via Semantic UI
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_COMPOSE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        let compose_tree = semantic::build_semantic_tree(&st);
        compose_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_COMPOSE_TO,
                SemanticAction::SetValue("minji.seo@freemodos.org"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_COMPOSE_SUBJECT,
                SemanticAction::SetValue("Semantic UI Dispatch Test"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_COMPOSE_BODY,
                SemanticAction::SetValue("Sent automatically via OP_SEMANTIC_ACT."),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_COMPOSE_SEND, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.send_composed);
        assert!(st.send_composed_mail(&mut fs));

        // 3. Switch to Calendar mode via Semantic UI, verify tree, navigate & add event
        eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_CALENDAR, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        let cal_tree = semantic::build_semantic_tree(&st);
        cal_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(cal_tree.find(ID_AGENDA_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(cal_tree.find(ID_AGENDA_ITEM_BASE).unwrap().parent_id, ID_AGENDA_SCROLL);
        let cal_interactive = cal_tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(cal_interactive >= 65, "Calendar tree should expose 42 day cells + controls");

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CAL_NEXT, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CAL_PREV, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_CAL_DAY_BASE + 26, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CAL_NEW_EVENT, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_EV_TITLE, SemanticAction::SetValue("Agent Sync"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_EV_DATE, SemanticAction::SetValue("2026-12-27"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_EV_LOCATION, SemanticAction::SetValue("Lab 4"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EV_SAVE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_event);
        assert!(st.save_event(&mut fs));

        // 4. Switch to Contacts mode via Semantic UI, add contact, filter, email handoff, export flags
        eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_CONTACTS, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        let ct_tree = semantic::build_semantic_tree(&st);
        ct_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(ct_tree.find(ID_CONTACT_LIST_SCROLL).unwrap().role, Role::ScrollArea);
        assert_eq!(ct_tree.find(ID_CONTACT_ITEM_BASE).unwrap().parent_id, ID_CONTACT_LIST_SCROLL);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_CONTACT_GROUP_BASE + 1, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CONTACT_NEW, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_CONTACT_NAME, SemanticAction::SetValue("Mina Jung"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_CONTACT_EMAIL, SemanticAction::SetValue("mina@freemodos.org"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CONTACT_SAVE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_contact);
        assert!(st.save_contact(&mut fs));

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CONTACT_EMAIL, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.mode, AppMode::Mail);
        assert!(st.mail_composing);
        assert!(st.compose_to.contains("mina@freemodos.org"));

        // Verify I/O export/import semantic flags + search
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_SEARCH, SemanticAction::SetValue("FreeModOS"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_EML, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_ICS, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_VCF, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_IMPORT_HOME, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_MAIL, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.export_eml && eff.export_ics && eff.export_vcf && eff.import_home);
    }

    #[test]
    fn write_interop_artifacts_and_reject_corrupt_inputs() {
        let dir = std::path::Path::new("/tmp/fmos_interop_v05/mailstudio");
        std::fs::create_dir_all(dir).expect("create interop artifact dir");

        let msgs = starter_messages();
        let events = starter_events();
        let contacts = starter_contacts();

        let eml = write_eml(&msgs[0]);
        let mbox = write_mbox(&msgs);
        let ics = write_ics(&events);
        let vcf = write_vcf(&contacts);

        std::fs::write(dir.join("message.eml"), eml.as_bytes()).expect("write message.eml");
        std::fs::write(dir.join("mailbox.mbox"), mbox.as_bytes()).expect("write mailbox.mbox");
        std::fs::write(dir.join("calendar.ics"), ics.as_bytes()).expect("write calendar.ics");
        std::fs::write(dir.join("contacts.vcf"), vcf.as_bytes()).expect("write contacts.vcf");

        // Re-read from disk and verify lossless parsing
        let r_eml = std::fs::read_to_string(dir.join("message.eml")).unwrap();
        let r_mbox = std::fs::read_to_string(dir.join("mailbox.mbox")).unwrap();
        let r_ics = std::fs::read_to_string(dir.join("calendar.ics")).unwrap();
        let r_vcf = std::fs::read_to_string(dir.join("contacts.vcf")).unwrap();

        assert_eq!(parse_eml(&r_eml, 1).unwrap().subject, msgs[0].subject);
        assert_eq!(parse_mbox(&r_mbox, 1).unwrap().len(), msgs.len());
        assert_eq!(parse_ics(&r_ics, 1).unwrap().len(), events.len());
        assert_eq!(parse_vcf(&r_vcf, 1).unwrap().len(), contacts.len());

        // Malformed inputs rejected gracefully without panic
        assert!(parse_eml("", 1).is_err());
        assert!(parse_eml("random garbage without headers", 1).is_err());
        assert!(parse_mbox("not an mbox", 1).is_err());
        assert!(parse_ics("not an ics", 1).is_err());
        assert!(parse_vcf("not a vcard", 1).is_err());
    }

    #[test]
    fn v3_commands_scroll_adjust_credential_redaction_and_schema_json_synced() {
        let mut st = MailStudioState::new();
        let mut fs = MemoryFs::new();
        let mut eff = SemanticEffects::default();
        assert!(!st.sem_log.is_empty());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("folder starred"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.folder, MailFolder::Starred);

        // Mail, Calendar, Contacts, and I/O commands via NID_APP_CTL
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("folder inbox"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("theme dark"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, StudioTheme::Dark);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("mail.filter unread"), &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.unread_only);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("mail.filter all"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search Release"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.search_query, "Release");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search clear"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("send to=minji.seo@freemodos.org subject=\"V3 Ready\" body=\"All checks passed.\""),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert!(eff.send_composed);
        assert!(st.send_composed_mail(&mut fs));

        // Scroll & Adjust on Mail list and Reader doc
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_MAIL_READER_DOC, SemanticAction::Scroll("down"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.reader_scroll, 2);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_MAIL_READER_DOC, SemanticAction::Adjust("+4"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.reader_scroll, 6);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_MAIL_LIST_SCROLL, SemanticAction::Scroll("top"), &mut eff),
            SemanticOutcome::Ok
        );

        // Calendar & Contacts commands
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("cal.event new title=\"Ship v3\" date=2026-12-30 start=09:00 end=10:00"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.ev_title, "Ship v3");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("cal.event save"), &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_event);
        assert!(st.save_event(&mut fs));

        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("contact.group partners"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.contact_group_filter, ContactGroup::Partners);

        // Strict credential/password redaction via BOTH account.config AND Role::Password node!
        let tree_mail = {
            st.switch_mode(AppMode::Mail);
            semantic::build_semantic_tree(&st)
        };
        let mut act_logger = SemanticLogger::new("mailstudio");

        let out_cfg = dispatch_action_logged(
            NID_APP_CTL,
            31,
            Some(SemanticAction::Command(
                "account.config imap=imap.secure.test:993 smtp=smtp.secure.test:587 user=alex@secure.test tls=on password=TopSecretMailPassword99",
            )),
            &mut act_logger,
            1000,
            Some(&tree_mail),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut eff),
        );
        assert_eq!(out_cfg, SemanticOutcome::Ok);
        assert_eq!(st.account.imap_host, "imap.secure.test");
        assert_eq!(st.account.smtp_host, "smtp.secure.test");
        assert!(st.account.has_password());
        assert!(!st.status_msg.contains("TopSecretMailPassword99"));

        let out_pwd = dispatch_action_logged(
            ID_INPUT_ACCOUNT_PASSWORD,
            32,
            Some(SemanticAction::SetValue("AnotherSecretAppPass77")),
            &mut act_logger,
            1200,
            Some(&tree_mail),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut eff),
        );
        assert_eq!(out_pwd, SemanticOutcome::Ok);
        assert!(st.account.has_password());
        assert_eq!(act_logger.last().unwrap().detail, "[REDACTED]");
        assert!(act_logger.last().unwrap().sensitive);

        // Verify ZERO plaintext secrets in SemanticTree, status bar, act_logger, or st.sem_log!
        let tree_after = semantic::build_semantic_tree(&st);
        tree_after.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        for n in tree_after.nodes() {
            assert!(!n.label.contains("TopSecretMailPassword99"));
            assert!(!n.value.contains("TopSecretMailPassword99"));
            assert!(!n.label.contains("AnotherSecretAppPass77"));
            assert!(!n.value.contains("AnotherSecretAppPass77"));
        }
        for e in act_logger.entries().iter().chain(st.sem_log.entries().iter()) {
            assert!(
                !e.detail.contains("TopSecretMailPassword99")
                    && !e.detail.contains("AnotherSecretAppPass77")
                    && !e.target.contains("TopSecretMailPassword99")
                    && !e.target.contains("AnotherSecretAppPass77"),
                "credential leaked in semantic log: {:?}",
                e
            );
        }

        // Help, schema, status, clear_secret, unsupported, not_found
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("account.clear_secret"), &mut eff),
            SemanticOutcome::Ok
        );
        assert!(!st.account.has_password());
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema"), &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("bogus_cmd"), &mut eff),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_STATUS_LEFT, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, 999999, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::NotFound
        );

        // Logged SetValue fallback + bounded/redacted logger contract
        let out_fb = dispatch_action_logged(
            NID_APP_CTL,
            33,
            Some(SemanticAction::SetValue("mode contacts")),
            &mut act_logger,
            2000,
            Some(&tree_after),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut eff),
        );
        assert_eq!(out_fb, SemanticOutcome::Ok);
        assert_eq!(st.mode, AppMode::Contacts);
        assert_eq!(act_logger.last().unwrap().kind, LogKind::Cmd);
        assert_logger_bounded_and_redacted(&mut act_logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);

        // Schema JSON bounded <= 8 KiB, valid, synced with disk
        let fresh = MailStudioState::new();
        let json = semantic::schema_json(&fresh);
        assert!(json.len() <= SCHEMA_JSON_MAX, "schema_json too large: {}", json.len());
        assert!(json.contains("\"app_id\":\"mailstudio\""));
        for cmd in COMMANDS {
            let needle = alloc::format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema_json missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, json, "checked-in semantic.schema.json must match semantic::schema_json(&MailStudioState::new())");
    }
}
