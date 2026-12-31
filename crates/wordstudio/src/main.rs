//! WordStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! Microsoft Word-compatible `.docx` rich document processor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod docx;
mod engine;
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
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
        VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        FocusTarget, HitTarget, Layout, Ribbon1Btn, Ribbon2Btn, SidebarTab, WordStudioState,
        PAPER_OUTER_PAD_Y, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::ParaStyle;
    use crate::semantic::{self, SemanticEffects};
    use crate::ui::{self, PointerUi};

    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn log_exit(state: &mut WordStudioState, client: &mut GuiClient, wid: u32, reason: &str) {
        state.sem_log.record(
            now_ms(),
            0,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "wordstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn run_save_docx_logged(state: &mut WordStudioState, fs: &mut NativeFs, actor: LogActor) {
        let ts = now_ms();
        let path = state.file_path.clone();
        if state.save_docx_file(fs) {
            let final_path = state.file_path.clone();
            state
                .sem_log
                .log_file(ts, actor, "save.docx", &final_path, "ok");
        } else {
            let err = state.status_msg.clone();
            state
                .sem_log
                .log_error(ts, semantic::ID_BTN_SAVE_DOCX, "save.docx", &path, &err);
        }
    }

    fn run_export_pdf_logged(state: &mut WordStudioState, fs: &mut NativeFs, actor: LogActor) {
        let ts = now_ms();
        let path = state.file_path.clone();
        if state.export_pdf_file(fs) {
            state
                .sem_log
                .log_file(ts, actor, "export.pdf", &path, "ok");
        } else {
            let err = state.status_msg.clone();
            state
                .sem_log
                .log_error(ts, semantic::ID_BTN_EXPORT_PDF, "export.pdf", &path, &err);
        }
    }

    fn run_export_html_logged(state: &mut WordStudioState, fs: &mut NativeFs, actor: LogActor) {
        let ts = now_ms();
        let path = state.file_path.clone();
        if state.export_html_file(fs) {
            state
                .sem_log
                .log_file(ts, actor, "export.html", &path, "ok");
        } else {
            let err = state.status_msg.clone();
            state
                .sem_log
                .log_error(ts, semantic::NID_APP_CTL, "export.html", &path, &err);
        }
    }

    fn run_export_md_logged(state: &mut WordStudioState, fs: &mut NativeFs, actor: LogActor) {
        let ts = now_ms();
        let path = state.file_path.clone();
        if state.export_markdown_file(fs) {
            state.sem_log.log_file(ts, actor, "export.md", &path, "ok");
        } else {
            let err = state.status_msg.clone();
            state
                .sem_log
                .log_error(ts, semantic::ID_BTN_EXPORT_MD, "export.md", &path, &err);
        }
    }

    fn run_open_file_logged(
        state: &mut WordStudioState,
        fs: &NativeFs,
        path: &str,
        actor: LogActor,
    ) {
        let ts = now_ms();
        if state.open_file(fs, path) {
            state.sem_log.log_file(ts, actor, "doc.open", path, "ok");
        } else {
            let err = state.status_msg.clone();
            state
                .sem_log
                .log_error(ts, semantic::ID_BTN_OPEN_HOME, "doc.open", path, &err);
        }
    }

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
                HitTarget::PaperCanvas
                | HitTarget::PathInput
                | HitTarget::FindInput
                | HitTarget::ReplaceInput,
            ) => CURSOR_IBEAM,
            Some(
                HitTarget::Ribbon1(_)
                | HitTarget::Ribbon2(_)
                | HitTarget::FindNext
                | HitTarget::ReplaceOne
                | HitTarget::ReplaceAll
                | HitTarget::FindClose
                | HitTarget::SidebarTab(_)
                | HitTarget::SidebarRefresh
                | HitTarget::OutlineRow(_)
                | HitTarget::FileRow(_),
            ) => CURSOR_HAND,
            _ => CURSOR_ARROW,
        }
    }

    fn handle_ribbon1(state: &mut WordStudioState, fs: &mut NativeFs, btn: Ribbon1Btn) {
        let ts = now_ms();
        match btn {
            Ribbon1Btn::New => {
                state.new_document();
                state.sem_log.log_human(ts, semantic::ID_BTN_NEW, "ui.doc_new", "New Document", "click");
            }
            Ribbon1Btn::OpenHome => {
                let already_files = state.sidebar_tab == SidebarTab::Files;
                state.sidebar_tab = SidebarTab::Files;
                state.sidebar_scroll = 0;
                state.refresh_home_files(fs);
                let n = state.home_files.len();
                let msg = if already_files {
                    format!("Refreshed /home document list ({n} document(s))")
                } else {
                    format!("/home files ({n} document(s))")
                };
                state.set_status(msg, false);
                state.sem_log.log_human(ts, semantic::ID_BTN_OPEN_HOME, "ui.files_open", "/home", &format!("{n} files"));
            }
            Ribbon1Btn::SaveDocx => {
                state.sem_log.log_human(ts, semantic::ID_BTN_SAVE_DOCX, "ui.save_docx", "Save DOCX", "click");
                run_save_docx_logged(state, fs, LogActor::Human);
            }
            Ribbon1Btn::ExportPdf => {
                state.sem_log.log_human(ts, semantic::ID_BTN_EXPORT_PDF, "ui.export_pdf", "Export PDF", "click");
                run_export_pdf_logged(state, fs, LogActor::Human);
            }
            Ribbon1Btn::ExportMd => {
                state.sem_log.log_human(ts, semantic::ID_BTN_EXPORT_MD, "ui.export_md", "Export Markdown", "click");
                run_export_md_logged(state, fs, LogActor::Human);
            }
            Ribbon1Btn::Undo => {
                state.undo();
                state.sem_log.log_human(ts, semantic::ID_BTN_UNDO, "ui.undo", "Undo", "click");
            }
            Ribbon1Btn::Redo => {
                state.redo();
                state.sem_log.log_human(ts, semantic::ID_BTN_REDO, "ui.redo", "Redo", "click");
            }
            Ribbon1Btn::Find => {
                state.toggle_find_bar();
                state.sem_log.log_human(ts, semantic::ID_BTN_FIND, "ui.find_toggle", "Find Bar", if state.find_bar_open { "open" } else { "close" });
            }
            Ribbon1Btn::Theme => {
                state.toggle_theme();
                state.sem_log.log_human(ts, semantic::ID_BTN_THEME, "ui.theme", "Theme", state.theme.label());
            }
        }
    }

    fn handle_ribbon2(state: &mut WordStudioState, btn: Ribbon2Btn) {
        let ts = now_ms();
        match btn {
            Ribbon2Btn::Normal => {
                state.set_para_style(ParaStyle::Normal);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_NORMAL, "ui.style", "Normal", "click");
            }
            Ribbon2Btn::H1 => {
                state.set_para_style(ParaStyle::Heading1);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_H1, "ui.style", "Heading 1", "click");
            }
            Ribbon2Btn::H2 => {
                state.set_para_style(ParaStyle::Heading2);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_H2, "ui.style", "Heading 2", "click");
            }
            Ribbon2Btn::H3 => {
                state.set_para_style(ParaStyle::Heading3);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_H3, "ui.style", "Heading 3", "click");
            }
            Ribbon2Btn::Quote => {
                state.set_para_style(ParaStyle::Quote);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_QUOTE, "ui.style", "Quote", "click");
            }
            Ribbon2Btn::Code => {
                state.set_para_style(ParaStyle::Code);
                state.sem_log.log_human(ts, semantic::ID_BTN_STYLE_CODE, "ui.style", "Code", "click");
            }
            Ribbon2Btn::Bold => {
                state.toggle_bold();
                state.sem_log.log_human(ts, semantic::ID_BTN_BOLD, "ui.format_bold", "Bold", if state.typing_fmt.bold { "on" } else { "off" });
            }
            Ribbon2Btn::Italic => {
                state.toggle_italic();
                state.sem_log.log_human(ts, semantic::ID_BTN_ITALIC, "ui.format_italic", "Italic", if state.typing_fmt.italic { "on" } else { "off" });
            }
            Ribbon2Btn::Underline => {
                state.toggle_underline();
                state.sem_log.log_human(ts, semantic::ID_BTN_UNDERLINE, "ui.format_underline", "Underline", if state.typing_fmt.underline { "on" } else { "off" });
            }
            Ribbon2Btn::Color => {
                state.cycle_text_color();
                state.sem_log.log_human(ts, semantic::ID_BTN_COLOR, "ui.format_color", "Color", "cycle");
            }
            Ribbon2Btn::Bullet => {
                state.set_para_style(ParaStyle::Bullet);
                state.sem_log.log_human(ts, semantic::ID_BTN_BULLET, "ui.style", "Bullet", "click");
            }
            Ribbon2Btn::Numbered => {
                state.set_para_style(ParaStyle::Numbered);
                state.sem_log.log_human(ts, semantic::ID_BTN_NUMBERED, "ui.style", "Numbered", "click");
            }
            Ribbon2Btn::Align => {
                state.cycle_align();
                state.sem_log.log_human(ts, semantic::ID_BTN_ALIGN, "ui.align", "Align", state.active_align().short_label());
            }
            Ribbon2Btn::InsertTable => {
                state.insert_table(3, 3);
                state.sem_log.log_human(ts, semantic::ID_BTN_INSERT_TABLE, "ui.table_insert", "Table", "3x3");
            }
            Ribbon2Btn::AddRow => {
                state.table_add_row();
                state.sem_log.log_human(ts, semantic::ID_BTN_ADD_ROW, "ui.table_add_row", "Table", "click");
            }
            Ribbon2Btn::AddCol => {
                state.table_add_col();
                state.sem_log.log_human(ts, semantic::ID_BTN_ADD_COL, "ui.table_add_col", "Table", "click");
            }
            Ribbon2Btn::DelRow => {
                state.table_delete_row();
                state.sem_log.log_human(ts, semantic::ID_BTN_DEL_ROW, "ui.table_del_row", "Table", "click");
            }
            Ribbon2Btn::PageBreak => {
                state.insert_page_break();
                state.sem_log.log_human(ts, semantic::ID_BTN_PAGE_BREAK, "ui.page_break", "Page Break", "click");
            }
        }
    }

    fn handle_click(state: &mut WordStudioState, fs: &mut NativeFs, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::Ribbon1(btn) => handle_ribbon1(state, fs, btn),
            HitTarget::PathInput => {
                state.focus = FocusTarget::PathInput;
                state.sem_log.log_human(ts, semantic::ID_INPUT_PATH, "ui.focus", "File Path", "click");
            }
            HitTarget::Ribbon2(btn) => handle_ribbon2(state, btn),
            HitTarget::FindInput => {
                state.focus = FocusTarget::FindInput;
                state.sem_log.log_human(ts, semantic::ID_INPUT_FIND, "ui.focus", "Find Text", "click");
            }
            HitTarget::ReplaceInput => {
                state.focus = FocusTarget::ReplaceInput;
                state.sem_log.log_human(ts, semantic::ID_INPUT_REPLACE, "ui.focus", "Replace Text", "click");
            }
            HitTarget::FindNext => {
                state.find_next();
                state.sem_log.log_human(ts, semantic::ID_BTN_FIND_NEXT, "ui.find_next", "Find Next", "click");
            }
            HitTarget::ReplaceOne => {
                state.replace_current();
                state.sem_log.log_human(ts, semantic::ID_BTN_REPLACE, "ui.replace", "Replace", "click");
            }
            HitTarget::ReplaceAll => {
                let cnt = state.replace_all();
                state.sem_log.log_human(ts, semantic::ID_BTN_REPLACE_ALL, "ui.replace_all", "Replace All", &format!("{cnt} replaced"));
            }
            HitTarget::FindClose => {
                state.close_find_bar();
                state.sem_log.log_human(ts, semantic::ID_BTN_FIND_CLOSE, "ui.find_close", "Find Bar", "click");
            }
            HitTarget::SidebarTab(tab) => {
                state.sidebar_tab = tab;
                state.sidebar_scroll = 0;
                if tab == SidebarTab::Files {
                    state.refresh_home_files(fs);
                    state.sem_log.log_human(ts, semantic::ID_TAB_FILES, "ui.sidebar", "Files", "click");
                } else {
                    state.sem_log.log_human(ts, semantic::ID_TAB_OUTLINE, "ui.sidebar", "Outline", "click");
                }
            }
            HitTarget::SidebarRefresh => {
                state.refresh_home_files(fs);
                let n = state.home_files.len();
                state.set_status(format!("Refreshed /home ({n} document(s))"), false);
                state.sem_log.log_human(ts, semantic::ID_BTN_REFRESH_FILES, "ui.files_refresh", "/home", &format!("{n} files"));
            }
            HitTarget::OutlineRow(idx) => {
                let outline = state.outline();
                if let Some(item) = outline.get(idx) {
                    state.jump_to_block(item.block_idx);
                    state.set_status(format!("Jumped to {}", item.title), false);
                    state.sem_log.log_human(ts, semantic::ID_OUTLINE_ITEM_BASE, "ui.outline_jump", &item.title, &format!("block={}", item.block_idx));
                }
            }
            HitTarget::FileRow(idx) => {
                if let Some(ent) = state.home_files.get(idx) {
                    let path = ent.path.clone();
                    state.sem_log.log_human(ts, semantic::ID_FILE_ITEM_BASE, "ui.file_open", &path, "click");
                    run_open_file_logged(state, fs, &path, LogActor::Human);
                }
            }
            HitTarget::PaperCanvas | HitTarget::Scrollbar => {}
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut WordStudioState,
        fs: &mut NativeFs,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> bool {
        let ts = now_ms();
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if alt {
            return false;
        }

        if ctrl {
            match vk {
                0x4E => {
                    // Ctrl+N
                    state.new_document();
                    state.sem_log.log_human(ts, semantic::ID_BTN_NEW, "ui.doc_new", "New Document", "Ctrl+N");
                    return true;
                }
                0x4F => {
                    // Ctrl+O
                    handle_ribbon1(state, fs, Ribbon1Btn::OpenHome);
                    return true;
                }
                0x53 => {
                    // Ctrl+S
                    state.sem_log.log_human(ts, semantic::ID_BTN_SAVE_DOCX, "ui.save_docx", "Save DOCX", "Ctrl+S");
                    run_save_docx_logged(state, fs, LogActor::Human);
                    return true;
                }
                0x42 => {
                    // Ctrl+B
                    let ok = state.toggle_bold();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_BOLD, "ui.format_bold", "Bold", "Ctrl+B");
                    }
                    return ok;
                }
                0x49 => {
                    // Ctrl+I
                    let ok = state.toggle_italic();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_ITALIC, "ui.format_italic", "Italic", "Ctrl+I");
                    }
                    return ok;
                }
                0x55 => {
                    // Ctrl+U
                    let ok = state.toggle_underline();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_UNDERLINE, "ui.format_underline", "Underline", "Ctrl+U");
                    }
                    return ok;
                }
                0x46 => {
                    // Ctrl+F
                    state.open_find_bar(false);
                    state.sem_log.log_human(ts, semantic::ID_BTN_FIND, "ui.find_open", "Find Bar", "Ctrl+F");
                    return true;
                }
                0x48 => {
                    // Ctrl+H
                    state.open_find_bar(true);
                    state.sem_log.log_human(ts, semantic::ID_BTN_FIND, "ui.replace_open", "Find Bar", "Ctrl+H");
                    return true;
                }
                0x5A if shift => {
                    // Ctrl+Shift+Z
                    let ok = state.redo();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_REDO, "ui.redo", "Redo", "Ctrl+Shift+Z");
                    }
                    return ok;
                }
                0x5A => {
                    // Ctrl+Z
                    let ok = state.undo();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_UNDO, "ui.undo", "Undo", "Ctrl+Z");
                    }
                    return ok;
                }
                0x59 => {
                    // Ctrl+Y
                    let ok = state.redo();
                    if ok {
                        state.sem_log.log_human(ts, semantic::ID_BTN_REDO, "ui.redo", "Redo", "Ctrl+Y");
                    }
                    return ok;
                }
                0x43 => {
                    // Ctrl+C
                    let txt = state.copy_text();
                    copy_to_clipboard(client, &txt);
                    state.set_status(format!("Copied {} byte(s)", txt.len()), false);
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.copy", "Clipboard", &format!("{} B", txt.len()));
                    return true;
                }
                0x56 => {
                    // Ctrl+V
                    if let Some(clip) = paste_from_clipboard(client) {
                        let len = clip.len();
                        let ok = state.paste_text(&clip);
                        if ok {
                            state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.paste", "Clipboard", &format!("{len} B"));
                        }
                        return ok;
                    }
                    state.set_status("Clipboard is empty", false);
                    return true;
                }
                0x41 => {
                    // Ctrl+A
                    state.select_all_active();
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.select_all", "Document", "Ctrl+A");
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_ESCAPE => {
                if state.find_bar_open {
                    state.close_find_bar();
                    state.sem_log.log_human(ts, semantic::ID_BTN_FIND_CLOSE, "ui.find_close", "Find Bar", "Esc");
                    return true;
                }
                if state.focus != FocusTarget::Editor {
                    state.focus = FocusTarget::Editor;
                    return true;
                }
                if state.selection_range().is_some() {
                    state.clear_selection();
                    return true;
                }
                return false;
            }
            VK_TAB => {
                let ok = state.handle_tab(shift);
                if ok {
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.tab", "Document", if shift { "Shift+Tab" } else { "Tab" });
                }
                return ok;
            }
            VK_RETURN => {
                if state.focus == FocusTarget::PathInput {
                    run_save_docx_logged(state, fs, LogActor::Human);
                    state.focus = FocusTarget::Editor;
                    return true;
                }
                let ok = state.insert_newline();
                if ok {
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.edit", "Document", "newline");
                }
                return ok;
            }
            VK_BACK => {
                let ok = state.backspace();
                if ok {
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.edit", "Document", "backspace");
                }
                return ok;
            }
            VK_DELETE => {
                let ok = state.delete_forward();
                if ok {
                    state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.edit", "Document", "delete");
                }
                return ok;
            }
            VK_LEFT => {
                state.move_left(shift);
                return true;
            }
            VK_RIGHT => {
                state.move_right(shift);
                return true;
            }
            VK_UP => {
                state.move_up();
                return true;
            }
            VK_DOWN => {
                state.move_down();
                return true;
            }
            VK_HOME => {
                state.move_home(shift);
                return true;
            }
            VK_END => {
                state.move_end(shift);
                return true;
            }
            VK_PRIOR => {
                state.page_move(true);
                state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.scroll", "Document", "page_up");
                return true;
            }
            VK_NEXT => {
                state.page_move(false);
                state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.scroll", "Document", "page_down");
                return true;
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            let ok = state.insert_char(ch);
            if ok {
                state.sem_log.log_human(ts, semantic::ID_DOCUMENT, "ui.type", "Document", "char");
            }
            return ok;
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &WordStudioState,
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
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "WordStudio Pro")
        else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-allocate state to stay well inside FreeModOS's 64 KiB bare-metal user stack
        let mut state = Box::new(WordStudioState::new());
        state.refresh_home_files(&fs);
        state.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "files.scan",
            "/home",
            &format!("{} docs", state.home_files.len()),
        );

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
                        log_exit(&mut state, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut effects = SemanticEffects::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("wordstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut state.sem_log, &inner_logs, act_id);
                        if effects.refresh_home {
                            state.refresh_home_files(&fs);
                            state.sem_log.log_file(
                                now_ms(),
                                LogActor::Agent,
                                "files.refresh",
                                "/home",
                                &format!("{} docs", state.home_files.len()),
                            );
                        }
                        if effects.save_docx {
                            run_save_docx_logged(&mut state, &mut fs, LogActor::Agent);
                        }
                        if effects.export_pdf {
                            run_export_pdf_logged(&mut state, &mut fs, LogActor::Agent);
                        }
                        if effects.export_html {
                            run_export_html_logged(&mut state, &mut fs, LogActor::Agent);
                        }
                        if effects.export_md {
                            run_export_md_logged(&mut state, &mut fs, LogActor::Agent);
                        }
                        if let Some(open_p) = effects.open_path {
                            run_open_file_logged(&mut state, &fs, &open_p, LogActor::Agent);
                        }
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
                                log_exit(&mut state, &mut client, win.wid, "alt_f4");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            redraw |= handle_key(
                                &mut client,
                                &mut state,
                                &mut fs,
                                k.vk,
                                k.modifiers,
                                k.input,
                            );
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let ts = now_ms();
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            match hit {
                                Some(HitTarget::PaperCanvas) => {
                                    state.place_cursor_from_pixel(p.x, p.y);
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_DOCUMENT,
                                        "ui.cursor",
                                        "Document",
                                        &format!("block={}", state.cursor.block),
                                    );
                                }
                                Some(HitTarget::PathInput) => {
                                    state.focus = FocusTarget::PathInput;
                                }
                                Some(HitTarget::FindInput) => {
                                    state.focus = FocusTarget::FindInput;
                                }
                                Some(HitTarget::ReplaceInput) => {
                                    state.focus = FocusTarget::ReplaceInput;
                                }
                                Some(HitTarget::Scrollbar) => {
                                    let sb = Layout::scrollbar_rect(state.find_bar_open);
                                    let lay = state.layout();
                                    let vp_h = Layout::viewport_rect(state.find_bar_open).height();
                                    let max_s = (lay.total_height + PAPER_OUTER_PAD_Y * 2 - vp_h).max(0);
                                    let h = sb.height().max(1);
                                    let rel = (p.y - sb.top).clamp(0, h);
                                    state.scroll_y = (rel * max_s) / h;
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_SCROLL_SLIDER,
                                        "ui.scroll",
                                        "Document Scroll",
                                        &format!("y={}", state.scroll_y),
                                    );
                                }
                                None if win.is_in_titlebar(p.x, p.y) => {
                                    drag_win = Some((p.x, p.y));
                                }
                                _ => {}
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
                                }
                                redraw = true;
                            }
                            drag_win = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 {
                                -42
                            } else if p.wheel < 0 {
                                42
                            } else {
                                0
                            };
                            if step != 0 {
                                let ts = now_ms();
                                if Layout::sidebar_rect(state.find_bar_open)
                                    .contains_point(p.x, p.y)
                                {
                                    if step < 0 {
                                        state.sidebar_scroll =
                                            state.sidebar_scroll.saturating_sub(1);
                                    } else {
                                        state.sidebar_scroll += 1;
                                    }
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_SIDEBAR_SCROLL,
                                        "ui.wheel",
                                        "Sidebar",
                                        &format!("offset={}", state.sidebar_scroll),
                                    );
                                } else {
                                    state.scroll_paper(step);
                                    state.sem_log.log_human(
                                        ts,
                                        semantic::ID_DOCUMENT,
                                        "ui.wheel",
                                        "Document",
                                        &format!("y={}", state.scroll_y),
                                    );
                                }
                                redraw = true;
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
        let st = engine::WordStudioState::new();
        println!("{}", semantic::schema_json(&st));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{SemanticAction, SemanticOutcome};
    use studio_io::MemoryFs;

    use crate::docx::{
        export_markdown, export_pdf, export_plain_text, parse_docx, parse_markdown,
        parse_plain_text, write_docx,
    };
    use crate::engine::{FocusTarget, PaperTheme, SidebarTab, WordStudioState, WIN_H, WIN_W};
    use crate::model::{Align, DocBlock, Document, ParaStyle, Paragraph, RunFormat, TableBlock, TextRun};
    use crate::semantic::{
        self, SemanticEffects, ID_ACTIVE_EDITOR, ID_BTN_ADD_COL, ID_BTN_ADD_ROW, ID_BTN_ALIGN,
        ID_BTN_BOLD, ID_BTN_EXPORT_MD, ID_BTN_EXPORT_PDF, ID_BTN_FIND, ID_BTN_INSERT_TABLE,
        ID_BTN_ITALIC, ID_BTN_PAGE_BREAK, ID_BTN_REPLACE_ALL, ID_BTN_SAVE_DOCX, ID_BTN_STYLE_H1,
        ID_BTN_STYLE_H2, ID_BTN_THEME, ID_INPUT_FIND, ID_INPUT_PATH, ID_INPUT_REPLACE,
        ID_OUTLINE_ITEM_BASE, ID_TAB_FILES, ID_TAB_OUTLINE,
    };

    #[test]
    fn docx_full_roundtrip_styles_runs_lists_tables_pagebreaks_and_korean() {
        let mut doc = Document::starter();
        // Add centered H3 + right-aligned styled run + tab + Korean paragraph
        doc.blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
            ParaStyle::Heading3,
            Align::Center,
            vec![TextRun::plain("Centered Section 3 (중앙 정렬)")],
        )));
        doc.blocks.push(DocBlock::Paragraph(Paragraph::with_runs(
            ParaStyle::Normal,
            Align::Right,
            vec![
                TextRun::styled(
                    "BoldRed",
                    RunFormat {
                        bold: true,
                        italic: false,
                        underline: true,
                        color_xrgb: Some(0x00B9_1C1C),
                    },
                ),
                TextRun::plain("\t"),
                TextRun::styled(
                    "기울임 한글",
                    RunFormat {
                        bold: false,
                        italic: true,
                        underline: false,
                        color_xrgb: None,
                    },
                ),
            ],
        )));

        let bytes = write_docx(&doc);
        assert!(bytes.starts_with(b"PK\x03\x04"), "DOCX must be a valid ZIP");

        let parsed = parse_docx(&bytes).expect("parse_docx must succeed on our output");
        assert_eq!(parsed.title, doc.title);
        assert_eq!(parsed.author, doc.author);
        assert_eq!(parsed.header_text, doc.header_text);
        assert_eq!(parsed.footer_text, doc.footer_text);
        assert_eq!(parsed.blocks.len(), doc.blocks.len());

        // Heading 1
        let p0 = parsed.blocks[0].as_para().unwrap();
        assert_eq!(p0.style, ParaStyle::Heading1);
        assert_eq!(p0.plain_text(), "FreeModOS Product Specification");

        // Inline bold/italic/underline/color runs
        let p1 = parsed.blocks[1].as_para().unwrap();
        assert!(p1.runs.iter().any(|r| r.bold && r.color_xrgb == Some(0x001D_4ED8)));
        assert!(p1.runs.iter().any(|r| r.italic && r.text.contains("distraction-free")));
        assert!(p1.runs.iter().any(|r| r.underline && r.text.contains("PDF 1.4")));

        // Bullet & numbered lists
        assert!(parsed.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Bullet)));
        assert!(parsed.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Numbered)));
        assert!(parsed.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Quote)));
        assert!(parsed.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Code)));

        // PageBreak preserved
        assert!(parsed.blocks.iter().any(|b| matches!(b, DocBlock::PageBreak)));

        // Table exact cells preserved
        let tbl = parsed.blocks.iter().find_map(|b| b.as_table()).expect("table preserved");
        assert!(tbl.header_row);
        assert_eq!(tbl.row_count(), 4);
        assert_eq!(tbl.col_count(), 4);
        assert_eq!(tbl.cell(0, 0), Some("Capability"));
        assert_eq!(tbl.cell(1, 2), Some(".docx"));
        assert_eq!(tbl.cell(3, 3), Some("Verified"));

        // Centered Heading 3 & Right-aligned Korean + tab + color runs
        let last_h3 = parsed.blocks[parsed.blocks.len() - 2].as_para().unwrap();
        assert_eq!(last_h3.style, ParaStyle::Heading3);
        assert_eq!(last_h3.align, Align::Center);
        assert!(last_h3.plain_text().contains("중앙 정렬"));

        let last_p = parsed.blocks[parsed.blocks.len() - 1].as_para().unwrap();
        assert_eq!(last_p.align, Align::Right);
        assert_eq!(last_p.runs[0].text, "BoldRed");
        assert!(last_p.runs[0].bold && last_p.runs[0].underline);
        assert_eq!(last_p.runs[0].color_xrgb, Some(0x00B9_1C1C));
        assert!(last_p.plain_text().contains('\t'));
        assert!(last_p.runs.iter().any(|r| r.italic && r.text == "기울임 한글"));
    }

    #[test]
    fn markdown_plaintext_and_multipage_pdf_export_roundtrip() {
        let doc = Document::starter();

        // Markdown export + import
        let md = export_markdown(&doc);
        assert!(md.contains("# FreeModOS Product Specification"));
        assert!(md.contains("| Capability | WordStudio Pro | Format | Status |"));
        assert!(md.contains("---"));
        let from_md = parse_markdown(&md, "spec.md");
        assert_eq!(from_md.outline().len(), doc.outline().len());
        assert_eq!(from_md.table_count(), 1);
        assert!(from_md.blocks.iter().any(|b| matches!(b, DocBlock::PageBreak)));
        assert!(from_md.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Quote)));
        assert!(from_md.blocks.iter().any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Code)));

        // Plain text export + import
        let txt = export_plain_text(&doc);
        assert!(txt.contains("FreeModOS Product Specification"));
        let from_txt = parse_plain_text(&txt, "spec.txt");
        assert!(from_txt.word_count() >= 50);

        // Multi-page PDF 1.4 export
        let pdf = export_pdf(&doc);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let pdf_str = String::from_utf8_lossy(&pdf);
        assert!(pdf_str.contains("/Count 2"), "starter doc has a PageBreak -> 2 A4 pages");
    }

    #[test]
    fn editing_tables_find_replace_undo_redo_and_outline() {
        let mut st = WordStudioState::new();
        assert!(st.outline().len() >= 4);

        // Jump via outline to "Release Milestones"
        let outline = st.outline();
        let ms = outline.iter().find(|o| o.title.contains("Milestones")).unwrap();
        st.jump_to_block(ms.block_idx);
        assert_eq!(st.cursor.block, ms.block_idx);

        // New doc editing + mixed inline runs + Enter split + Backspace merge
        st.new_document();
        assert_eq!(st.doc.blocks.len(), 1);
        st.insert_str("Hello ");
        st.toggle_bold();
        st.insert_str("World");
        let p0 = st.doc.blocks[0].as_para().unwrap();
        assert_eq!(p0.plain_text(), "Hello World");
        assert_eq!(p0.runs.len(), 2);
        assert!(!p0.runs[0].bold);
        assert!(p0.runs[1].bold);

        st.insert_newline();
        assert_eq!(st.doc.blocks.len(), 2);
        st.insert_str("Second line");
        assert_eq!(st.doc.blocks[1].as_para().unwrap().plain_text(), "Second line");

        // Undo / Redo
        assert!(st.can_undo());
        st.undo();
        assert_eq!(st.doc.blocks[1].as_para().unwrap().plain_text(), "");
        st.redo();
        assert_eq!(st.doc.blocks[1].as_para().unwrap().plain_text(), "Second line");

        // Insert table, navigate with Tab, edit cells, add row/col, delete row
        st.insert_table(2, 2);
        let tbl_idx = st.cursor.block;
        st.set_active_block_text("Item");
        st.handle_tab(false); // -> (0, 1)
        st.set_active_block_text("Qty");
        st.handle_tab(false); // -> (1, 0)
        st.set_active_block_text("Apple");
        st.handle_tab(false); // -> (1, 1)
        st.set_active_block_text("42");
        st.handle_tab(false); // -> auto-adds row 2, moves to (2, 0)!
        assert_eq!(st.doc.blocks[tbl_idx].as_table().unwrap().row_count(), 3);
        st.set_active_block_text("Apple Pie");
        st.table_add_col();
        assert_eq!(st.doc.blocks[tbl_idx].as_table().unwrap().col_count(), 3);
        st.table_delete_row();
        assert_eq!(st.doc.blocks[tbl_idx].as_table().unwrap().row_count(), 2);

        // Find & Replace across paragraphs and table cells
        st.open_find_bar(false);
        st.set_find_query("apple");
        assert_eq!(st.find_matches.len(), 1);
        st.set_replace_query("Orange");
        let replaced = st.replace_all();
        assert_eq!(replaced, 1);
        assert_eq!(st.doc.blocks[tbl_idx].as_table().unwrap().cell(1, 0), Some("Orange"));

        // Save DOCX + Export PDF + Export MD + Re-open via MemoryFs
        let mut fs = MemoryFs::new();
        st.set_file_path("/home/report.docx");
        assert!(st.save_docx_file(&mut fs));
        assert!(st.export_pdf_file(&mut fs));
        assert!(st.export_markdown_file(&mut fs));
        assert!(st.home_files.iter().any(|f| f.name == "report.docx"));
        assert!(st.home_files.iter().any(|f| f.name == "report.pdf"));
        assert!(st.home_files.iter().any(|f| f.name == "report.md"));

        let mut st2 = WordStudioState::new();
        assert!(st2.open_file(&fs, "/home/report.docx"));
        assert_eq!(st2.doc.table_count(), 1);
        assert_eq!(
            st2.doc.blocks.iter().find_map(|b| b.as_table()).unwrap().cell(1, 0),
            Some("Orange")
        );
    }

    #[test]
    fn semantic_tree_invariants_and_agent_actions() {
        let mut st = WordStudioState::new();
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/notes.md", b"# Hello\n\nBody text");
        st.refresh_home_files(&fs);

        // Validate default state (Outline tab, Paper Light)
        let t1 = semantic::build_semantic_tree(&st);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&t1);

        // Validate with Find bar open + Files tab + Dark theme
        let mut eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_FIND, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_FILES, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.refresh_home);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_BTN_OPEN_HOME,
                SemanticAction::Invoke,
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_tab, SidebarTab::Files);
        assert!(st.status_msg.contains("Refreshed /home"));
        // Verify starter table gets content-weighted column widths summing to PAPER_CONTENT_W
        let lay = crate::engine::compute_paper_layout(&st.doc);
        let tbl_lay = lay
            .blocks
            .iter()
            .find_map(|b| match &b.kind {
                crate::engine::BlockLayoutKind::Table { col_widths, row_heights, .. } => {
                    Some((col_widths, row_heights))
                }
                _ => None,
            })
            .expect("starter doc contains comparison table");
        assert_eq!(tbl_lay.0.iter().sum::<i32>(), crate::engine::PAPER_CONTENT_W);
        assert!(tbl_lay.0[1] >= 200, "col 1 should fit 'Styles, Runs, Lists, Tables': {:?}", tbl_lay.0);
        assert!(tbl_lay.1.iter().all(|&rh| rh >= 28));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_THEME, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, PaperTheme::StudioDark);
        let t2 = semantic::build_semantic_tree(&st);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&t2);

        // Switch back to Outline, jump to heading 1, edit text, toggle styles, insert table
        eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_OUTLINE, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.sidebar_tab, SidebarTab::Outline);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_OUTLINE_ITEM_BASE + 1,
                SemanticAction::Select,
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_ACTIVE_EDITOR,
                SemanticAction::SetValue("Updated Architecture Section"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_text(), "Updated Architecture Section");

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_STYLE_H1, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_style(), Some(ParaStyle::Heading1));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_STYLE_H2, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_BOLD, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ITALIC, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ALIGN, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_INSERT_TABLE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_ROW, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_COL, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_PAGE_BREAK, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );

        // Find/Replace via Semantic UI
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_FIND,
                SemanticAction::SetValue("Architecture"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_REPLACE,
                SemanticAction::SetValue("Design"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_REPLACE_ALL, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(st.export_text_preview().contains("Updated Design Section"));

        // Path SetValue + Save/Export effects
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_PATH,
                SemanticAction::SetValue("/home/agent_out.docx"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focus, FocusTarget::PathInput);
        assert_eq!(st.file_path, "/home/agent_out.docx");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_SAVE_DOCX, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.save_docx);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_PDF, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.export_pdf);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_MD, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert!(eff.export_md);

        let t3 = semantic::build_semantic_tree(&st);
        t3.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&t3);
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    fn assert_no_overlapping_interactive_siblings(tree: &app_semantic::SemanticTree) {
        let interactive: Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & app_semantic::ST_INTERACTIVE) != 0)
            .collect();
        for (i, a) in interactive.iter().enumerate() {
            for b in &interactive[i + 1..] {
                if a.parent_id == b.parent_id {
                    let inter = a.rect.intersect(b.rect);
                    assert!(
                        inter.width() <= 0 || inter.height() <= 0,
                        "overlapping sibling interactive nodes {} ('{}', {:?}) and {} ('{}', {:?}) with parent {}",
                        a.id, a.label, a.rect, b.id, b.label, b.rect, a.parent_id
                    );
                }
            }
        }
    }

    #[test]
    fn html_export_standalone_and_file_io() {
        let mut st = WordStudioState::new();
        let html = crate::docx::export_html(&st.doc);
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<h1>FreeModOS Product Specification</h1>"));
        assert!(html.contains("<strong>ECMA-376 OOXML (.docx)</strong>"));
        assert!(html.contains("<em>fast, distraction-free writing</em>"));
        assert!(html.contains("<u>live headings, tables, and PDF 1.4 publishing</u>"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<hr class=\"page-break\">"));
        assert!(html.contains("한국어 문서 지원"));

        let mut fs = MemoryFs::new();
        st.set_file_path("/home/spec.docx");
        assert!(st.export_html_file(&mut fs));
        assert!(st.home_files.iter().any(|f| f.name == "spec.html" && f.kind_badge == "HTML"));
    }

    #[test]
    fn semantic_v3_commands_and_all_eight_actions() {
        use crate::semantic::{ID_BLOCK_BASE, ID_DOCUMENT, ID_SCROLL_SLIDER, ID_SIDEBAR_SCROLL, NID_APP_CTL};

        let mut st = WordStudioState::new();
        let mut fx = SemanticEffects::default();

        // SetValue fallback on NID_APP_CTL -> executes command
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("theme dark"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, PaperTheme::StudioDark);

        // Metadata / page layout commands
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.title \"Q4 Release Spec\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc.title, "Q4 Release Spec");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.header \"FreeModOS Office\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc.header_text, "FreeModOS Office");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.footer \"Confidential\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc.footer_text, "Confidential");

        // New doc, add blocks, styles, inline formatting, color, alignment, type
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.new"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("style h1"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("block.set \"Release Overview\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("block.add style=h2 Architecture"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("block.add style=normal \"Draft body\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("format.bold on"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("format.italic on"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("format.underline on"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("format.color blue"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("align center"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_align(), Align::Center);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("type \" extended\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.active_text().contains("extended"));

        // Table insert, cell edit, add row/col, del row, page break
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("table.insert rows=2 cols=2"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("table.cell r=1 c=0 text=\"Metric\""), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_text(), "Metric");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("table.add_row"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("table.add_col"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("table.del_row"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("page.break"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.doc.page_count(), 2);

        // Find, find.next, replace, find.close, outline.jump, block.select, block.delete
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("find Draft"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.find_matches.len(), 1);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("find.next"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("replace find=Draft with=Final all"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st.export_text_preview().contains("Final body"));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("find.close"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(!st.find_bar_open);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("outline.jump Architecture"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_text(), "Architecture");
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("block.select 0"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.cursor.block, 0);

        // Undo / redo, sidebar, files.refresh, path, open, save, export docx/pdf/html/md
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("block.delete"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("undo"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("redo"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("sidebar files"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.refresh_home);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("path /home/spec_v3.docx"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("doc.open /home/in.docx"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(fx.open_path.as_deref(), Some("/home/in.docx"));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("save"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.save_docx);
        for (cmd, check) in [
            ("export pdf", "pdf"),
            ("export html", "html"),
            ("export md", "md"),
        ] {
            let mut e = SemanticEffects::default();
            assert_eq!(
                semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(cmd), &mut e),
                SemanticOutcome::Ok
            );
            match check {
                "pdf" => assert!(e.export_pdf),
                "html" => assert!(e.export_html),
                "md" => assert!(e.export_md),
                _ => unreachable!(),
            }
        }

        // Scroll, Adjust, Document Command, Block selection, and off-screen active editor non-overlap check
        let mut st_scroll = WordStudioState::new();
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, ID_DOCUMENT, SemanticAction::Scroll("bottom"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st_scroll.scroll_y > 0);
        // Active block 0 is scrolled off-screen; tree must STILL have zero overlapping siblings!
        let scrolled_tree = semantic::build_semantic_tree(&st_scroll);
        scrolled_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&scrolled_tree);

        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, ID_SCROLL_SLIDER, SemanticAction::Adjust("min"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st_scroll.scroll_y, 0);
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, ID_SIDEBAR_SCROLL, SemanticAction::Scroll("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, ID_BLOCK_BASE, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_ne!(st_scroll.cursor.block, 0);

        // help, schema, status, Toggle/Invoke/Scroll/Adjust on NID_APP_CTL
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Command("help"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st_scroll.status_msg.contains("Commands"));
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Command("schema"), &mut fx),
            SemanticOutcome::Ok
        );
        assert!(st_scroll.status_msg.contains("Schema v3"));
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Command("status"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Scroll("down"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Adjust("min"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported cleanly
        for bad in ["", "unknown", "style h9", "export rtf", "theme neon", "align justify"] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st_scroll, NID_APP_CTL, SemanticAction::Command(bad), &mut fx),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        let final_tree = semantic::build_semantic_tree(&st_scroll);
        final_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_no_overlapping_interactive_siblings(&final_tree);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        use crate::semantic::NID_APP_CTL;
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        };

        let mut st = WordStudioState::new();
        let tree = semantic::build_semantic_tree(&st);
        let mut logger = SemanticLogger::new("wordstudio");
        let mut fx = SemanticEffects::default();

        let out = dispatch_action_logged(
            NID_APP_CTL,
            88,
            Some(SemanticAction::SetValue("theme dark")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut fx),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.theme, PaperTheme::StudioDark);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "WordStudio Pro Control");

        assert_logger_bounded_and_redacted(&mut logger);
        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_file() {
        use app_semantic::SCHEMA_JSON_MAX;

        let st = WordStudioState::new();
        let json = semantic::schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"wordstudio\""));
        for cmd in semantic::COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }

    #[test]
    fn interop_dump_and_external_python_docx_readback() {
        let dir = std::path::Path::new("/tmp/fmos_interop_wordstudio");
        if std::env::var("FMOS_DUMP_INTEROP").ok().as_deref() == Some("1") {
            std::fs::create_dir_all(dir).expect("create interop dump dir");
            let doc = Document::starter();
            std::fs::write(dir.join("sample.docx"), write_docx(&doc)).expect("write sample.docx");
            std::fs::write(dir.join("sample.pdf"), export_pdf(&doc)).expect("write sample.pdf");
            std::fs::write(dir.join("sample.md"), export_markdown(&doc)).expect("write sample.md");
        }

        let ext = dir.join("external_from_python.docx");
        if ext.exists() {
            let raw = std::fs::read(&ext).expect("read external_from_python.docx");
            let parsed = parse_docx(&raw).expect("parse external python-docx file");

            // Verify headings (English + Korean)
            let outline = parsed.outline();
            assert!(
                outline.iter().any(|o| o.level == 1 && o.title.contains("한국어")),
                "Expected H1 Korean heading, got {:?}",
                outline
            );
            assert!(
                outline.iter().any(|o| o.level == 2 && o.title.contains("Interop")),
                "Expected H2 English heading, got {:?}",
                outline
            );

            // Verify inline bold & italic runs
            let has_bold = parsed.blocks.iter().any(|b| {
                b.as_para()
                    .map(|p| p.runs.iter().any(|r| r.bold && !r.text.trim().is_empty()))
                    .unwrap_or(false)
            });
            let has_italic = parsed.blocks.iter().any(|b| {
                b.as_para()
                    .map(|p| p.runs.iter().any(|r| r.italic && !r.text.trim().is_empty()))
                    .unwrap_or(false)
            });
            assert!(has_bold, "Expected bold run from python-docx");
            assert!(has_italic, "Expected italic run from python-docx");

            // Verify bullet list detected
            assert!(
                parsed
                    .blocks
                    .iter()
                    .any(|b| matches!(b, DocBlock::Paragraph(p) if p.style == ParaStyle::Bullet)),
                "Expected bullet list item from python-docx"
            );

            // Verify 3x3 table cells
            let tbl = parsed
                .blocks
                .iter()
                .find_map(|b| b.as_table())
                .expect("Expected 3x3 table from python-docx");
            assert_eq!(tbl.row_count(), 3);
            assert_eq!(tbl.col_count(), 3);
            assert_eq!(tbl.cell(0, 0), Some("항목"));
            assert_eq!(tbl.cell(1, 1), Some("WordStudio"));
            assert_eq!(tbl.cell(2, 2), Some("OK"));
        }
    }

    #[test]
    fn table_block_bounds_and_normalization() {
        let t = TableBlock::from_rows(
            vec![vec!["A".into()], vec!["B".into(), "C".into(), "D".into()]],
            true,
        );
        assert_eq!(t.row_count(), 2);
        assert_eq!(t.col_count(), 3);
        assert_eq!(t.cell(0, 2), Some(""));
        assert_eq!(t.cell(1, 2), Some("D"));
    }

    #[test]
    fn pixel_hit_testing_clipboard_and_error_resilience() {
        let mut st = WordStudioState::new();
        // Click inside the paper viewport to focus the first block
        let vp = crate::engine::Layout::viewport_rect(false);
        let px = crate::engine::Layout::paper_left(false) + 60;
        let py = vp.top + 60;
        assert_eq!(st.hit_test(px, py), Some(crate::engine::HitTarget::PaperCanvas));
        st.place_cursor_from_pixel(px, py);
        assert_eq!(st.cursor.block, 0);

        // Clipboard copy / paste multi-line into new doc
        st.new_document();
        assert!(st.paste_text("First Line\nSecond Line\nThird Line"));
        assert_eq!(st.doc.paragraph_count(), 3);
        assert_eq!(st.copy_text(), "Third Line");

        // Selection formatting + copy
        st.select_all_active();
        assert_eq!(st.copy_text(), "Third Line");
        st.toggle_italic();
        st.toggle_underline();
        let p = st.doc.blocks[2].as_para().unwrap();
        assert!(p.runs.iter().all(|r| r.italic && r.underline));

        // Corrupt DOCX rejected gracefully without panic
        assert!(parse_docx(b"not a zip file").is_err());
        assert!(parse_docx(&[]).is_err());
    }
}
