//! NoteStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! local-first 3-level notebooks & freeform 2D canvas notes studio.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod io_formats;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_CROSS, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL,
        CURSOR_SIZENWSE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_ESCAPE, VK_RETURN, WS_VISIBLE,
    };

    use crate::engine::{
        DragOp, FocusTarget, HitTarget, Layout, NoteStudioState, RenameTarget, Ribbon1Btn,
        Ribbon2Btn, SidebarCrud, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::{ViewMode, BUILTIN_TAGS};
    use crate::semantic::{self, SemanticEffects};
    use crate::ui::{self, PointerUi};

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
                HitTarget::PathInput
                | HitTarget::SearchInput
                | HitTarget::HeaderTitleInput
                | HitTarget::BlockTitleInput
                | HitTarget::BlockBodyInput,
            ) => CURSOR_IBEAM,
            Some(HitTarget::BlockDrag(_)) => CURSOR_SIZEALL,
            Some(HitTarget::BlockResize(_)) => CURSOR_SIZENWSE,
            Some(HitTarget::SketchPad(_)) => CURSOR_CROSS,
            Some(
                HitTarget::Ribbon1(_)
                | HitTarget::Ribbon2(_)
                | HitTarget::TagFilter(_)
                | HitTarget::SidebarCrud(_)
                | HitTarget::NotebookRow(_)
                | HitTarget::SectionRow(_)
                | HitTarget::PageRow(_)
                | HitTarget::PageTagToggle(_)
                | HitTarget::ChecklistRow(_, _)
                | HitTarget::InspectorAction(_),
            ) => CURSOR_HAND,
            _ => CURSOR_ARROW,
        }
    }

    fn handle_ribbon1(state: &mut NoteStudioState, fs: &mut NativeFs, btn: Ribbon1Btn) {
        match btn {
            Ribbon1Btn::Save => {
                state.save_workspace(fs);
            }
            Ribbon1Btn::Load => {
                state.load_workspace(fs);
            }
            Ribbon1Btn::ImportMd => {
                state.import_markdown_or_text(fs, None);
            }
            Ribbon1Btn::ExportMd => {
                state.export_markdown_file(fs);
            }
            Ribbon1Btn::ExportHtml => {
                state.export_html_file(fs);
            }
            Ribbon1Btn::ExportPdf => {
                state.export_pdf_file(fs);
            }
            Ribbon1Btn::Undo => {
                state.undo();
            }
            Ribbon1Btn::Redo => {
                state.redo();
            }
            Ribbon1Btn::ViewMode => {
                state.view_mode = state.view_mode.toggle();
                state.scroll_x = 0;
                state.scroll_y = 0;
                let lbl = state.view_mode.short_label();
                state.set_status(format!("View Mode -> {lbl}"), false);
            }
            Ribbon1Btn::Grid => {
                state.grid = state.grid.next();
                let lbl = state.grid.short_label();
                state.set_status(format!("Canvas Grid -> {lbl}"), false);
            }
            Ribbon1Btn::Theme => {
                state.theme = state.theme.toggle();
                let lbl = state.theme.short_label();
                state.set_status(format!("Theme -> {lbl}"), false);
            }
        }
    }

    fn handle_ribbon2(state: &mut NoteStudioState, btn: Ribbon2Btn) {
        match btn {
            Ribbon2Btn::AddNote => state.add_note_card(),
            Ribbon2Btn::AddChecklist => state.add_checklist_card(),
            Ribbon2Btn::AddCode => state.add_code_card(),
            Ribbon2Btn::AddSticky => state.add_sticky_card(),
            Ribbon2Btn::AddTable => state.add_table_card(),
            Ribbon2Btn::AddSketch => state.add_sketch_card(),
            Ribbon2Btn::DeleteBlock => state.delete_selected_block(),
            Ribbon2Btn::ClearSearch => state.clear_search_and_filter(),
        }
    }

    fn handle_sidebar_crud(state: &mut NoteStudioState, crud: SidebarCrud) {
        match crud {
            SidebarCrud::AddNotebook => state.add_notebook(None),
            SidebarCrud::RenameNotebook => state.begin_rename(RenameTarget::Notebook),
            SidebarCrud::DeleteNotebook => state.delete_active_notebook(),
            SidebarCrud::AddSection => state.add_section(None),
            SidebarCrud::RenameSection => state.begin_rename(RenameTarget::Section),
            SidebarCrud::DeleteSection => state.delete_active_section(),
            SidebarCrud::AddPage => state.add_page(None),
            SidebarCrud::RenamePage => state.begin_rename(RenameTarget::Page),
            SidebarCrud::DeletePage => state.delete_active_page(),
        }
    }

    fn handle_click(state: &mut NoteStudioState, fs: &mut NativeFs, target: HitTarget) {
        match target {
            HitTarget::Ribbon1(btn) => handle_ribbon1(state, fs, btn),
            HitTarget::Ribbon2(btn) => handle_ribbon2(state, btn),
            HitTarget::PathInput => state.focus = FocusTarget::PathInput,
            HitTarget::SearchInput => state.focus = FocusTarget::SearchInput,
            HitTarget::TagFilter(0) => state.set_tag_filter(None),
            HitTarget::TagFilter(i) => {
                if let Some(&tag) = BUILTIN_TAGS.get(i - 1) {
                    state.set_tag_filter(Some(tag));
                }
            }
            HitTarget::SidebarCrud(c) => handle_sidebar_crud(state, c),
            HitTarget::NotebookRow(idx) => state.select_notebook(idx),
            HitTarget::SectionRow(idx) => state.select_section(idx),
            HitTarget::PageRow(idx) => {
                let filtered = state.filtered_pages();
                if let Some(pref) = filtered.get(idx) {
                    state.select_page_ref(pref);
                }
            }
            HitTarget::HeaderTitleInput => state.focus = FocusTarget::HeaderTitleInput,
            HitTarget::PageTagToggle(idx) => {
                if let Some(&tag) = BUILTIN_TAGS.get(idx) {
                    state.toggle_active_page_tag(tag);
                }
            }
            HitTarget::ChecklistRow(bi, ii) => {
                state.toggle_checklist_item(bi, ii);
            }
            HitTarget::TableCell(bi, r, c) => {
                state.selected_block = Some(bi);
                state.selected_table_cell = (r, c);
                state.focus = FocusTarget::BlockBodyInput;
                state.set_status(format!("Editing table cell R{}C{}", r + 1, c + 1), false);
            }
            HitTarget::BlockBody(bi) => {
                state.selected_block = Some(bi);
                state.focus = FocusTarget::BlockBodyInput;
            }
            HitTarget::BlockTitleInput => state.focus = FocusTarget::BlockTitleInput,
            HitTarget::BlockBodyInput => state.focus = FocusTarget::BlockBodyInput,
            HitTarget::InspectorAction(slot) => state.run_inspector_action(slot),
            HitTarget::CanvasEmpty => state.focus = FocusTarget::CanvasBody,
            HitTarget::BlockDrag(_) | HitTarget::BlockResize(_) | HitTarget::SketchPad(_) | HitTarget::Scrollbar => {}
        }
    }

    fn handle_key(
        state: &mut NoteStudioState,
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
                0x53 => {
                    // Ctrl+S
                    state.save_workspace(fs);
                    return true;
                }
                0x4F => {
                    // Ctrl+O
                    state.load_workspace(fs);
                    return true;
                }
                0x4E => {
                    // Ctrl+N
                    state.add_page(None);
                    return true;
                }
                0x46 => {
                    // Ctrl+F
                    state.focus = FocusTarget::SearchInput;
                    return true;
                }
                0x5A if shift => return state.redo(),
                0x5A => return state.undo(),
                0x59 => return state.redo(),
                0x4D => {
                    // Ctrl+M -> Canvas/Page mode
                    state.view_mode = state.view_mode.toggle();
                    return true;
                }
                0x44 => {
                    // Ctrl+D -> Light/Dark theme
                    state.theme = state.theme.toggle();
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_ESCAPE => {
                state.rename_target = RenameTarget::Page;
                state.focus = FocusTarget::CanvasBody;
                return true;
            }
            VK_BACK => return state.backspace(),
            VK_RETURN => {
                if state.focus == FocusTarget::PathInput {
                    state.save_workspace(fs);
                    state.focus = FocusTarget::CanvasBody;
                    return true;
                }
                return state.insert_newline();
            }
            _ => {}
        }

        if let Some(ch) = decode_printable(vk, mods, input) {
            return state.insert_char(ch);
        }
        false
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &NoteStudioState,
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
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "NoteStudio Pro")
        else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-allocate state to stay safely inside FreeModOS's 64 KiB bare-metal user stack
        let mut state = Box::new(NoteStudioState::new());
        // If the user already saved a workspace in /home/.appdata/notestudio, restore it automatically
        let _ = state.load_workspace(&fs);
        if state.status_is_err {
            state.set_status(
                "Ready — Drag canvas cards, toggle checklists, or draw in Sketch!",
                false,
            );
        }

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
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::SemanticAct(act) => {
                        let mut effects = SemanticEffects::default();
                        let mutated = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut effects)
                            },
                        );
                        if effects.save_workspace {
                            state.save_workspace(&mut fs);
                        }
                        if effects.load_workspace {
                            state.load_workspace(&fs);
                        }
                        if effects.import_md {
                            state.import_markdown_or_text(&fs, None);
                        }
                        if effects.export_md {
                            state.export_markdown_file(&mut fs);
                        }
                        if effects.export_html {
                            state.export_html_file(&mut fs);
                        }
                        if effects.export_pdf {
                            state.export_pdf_file(&mut fs);
                        }
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerUi::default();
                            drag_win = None;
                            state.end_drag();
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) => {
                        if k.flags & KEY_FLAG_DOWN != 0 {
                            if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            redraw |= handle_key(&mut state, &mut fs, k.vk, k.modifiers, k.input);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            match hit {
                                Some(HitTarget::BlockDrag(bi))
                                    if state.view_mode == ViewMode::Canvas =>
                                {
                                    state.selected_block = Some(bi);
                                    if let Some(blk) = state.active_page().blocks.get(bi) {
                                        state.drag = Some(DragOp::MoveCard {
                                            block_idx: bi,
                                            start_px: p.x,
                                            start_py: p.y,
                                            orig_x: blk.x,
                                            orig_y: blk.y,
                                            pushed_undo: false,
                                        });
                                    }
                                }
                                Some(HitTarget::BlockResize(bi))
                                    if state.view_mode == ViewMode::Canvas =>
                                {
                                    state.selected_block = Some(bi);
                                    if let Some(blk) = state.active_page().blocks.get(bi) {
                                        state.drag = Some(DragOp::ResizeCard {
                                            block_idx: bi,
                                            start_px: p.x,
                                            start_py: p.y,
                                            orig_w: blk.w,
                                            orig_h: blk.h,
                                            pushed_undo: false,
                                        });
                                    }
                                }
                                Some(HitTarget::SketchPad(bi)) => {
                                    state.begin_sketch_stroke(bi, p.x, p.y);
                                }
                                Some(HitTarget::Scrollbar) => {
                                    let sb = Layout::scrollbar_rect();
                                    let vp_h = Layout::viewport_rect().height();
                                    let max_s = (state.total_content_height() - vp_h).max(0);
                                    let h = sb.height().max(1);
                                    let rel = (p.y - sb.top).clamp(0, h);
                                    state.scroll_y = (rel * max_s) / h;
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
                            } else if state.drag.is_some() {
                                redraw |= state.update_drag(p.x, p.y);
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
                            if state.drag.is_some() {
                                state.end_drag();
                                ptr.pressed = None;
                                redraw = true;
                            } else if let Some(target) = ptr.pressed.take() {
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
                                -36
                            } else if p.wheel < 0 {
                                36
                            } else {
                                0
                            };
                            if step != 0 {
                                if Layout::notebook_zone().contains_point(p.x, p.y) {
                                    if step < 0 {
                                        state.nb_scroll = state.nb_scroll.saturating_sub(1);
                                    } else if state.nb_scroll + 1 < state.workspace.notebooks.len()
                                    {
                                        state.nb_scroll += 1;
                                    }
                                } else if Layout::section_zone().contains_point(p.x, p.y) {
                                    if step < 0 {
                                        state.sec_scroll = state.sec_scroll.saturating_sub(1);
                                    } else if state.sec_scroll + 1
                                        < state.active_notebook().sections.len()
                                    {
                                        state.sec_scroll += 1;
                                    }
                                } else if Layout::page_zone().contains_point(p.x, p.y) {
                                    let max_p = state.filtered_pages().len();
                                    if step < 0 {
                                        state.page_scroll = state.page_scroll.saturating_sub(1);
                                    } else if state.page_scroll + 1 < max_p {
                                        state.page_scroll += 1;
                                    }
                                } else {
                                    state.scroll_viewport(step);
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
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{
        DragOp, NoteStudioState, RenameTarget, MAX_UNDO, WIN_H, WIN_W,
    };
    use crate::io_formats::{
        export_notebook_pdf, export_page_html, export_page_markdown, export_page_pdf,
        export_section_markdown, import_markdown_as_page, parse_workspace_json,
        serialize_workspace_json,
    };
    use crate::model::{BlockKind, StickyColor, ThemeMode, ViewMode};
    use crate::semantic::{
        self, SemanticEffects, ID_BLOCK_BASE, ID_BTN_ADD_CHECKLIST, ID_BTN_ADD_NB,
        ID_BTN_ADD_PAGE, ID_BTN_ADD_SEC, ID_BTN_ADD_SKETCH, ID_BTN_ADD_STICKY, ID_BTN_CLEAR_SEARCH,
        ID_BTN_EXPORT_HTML, ID_BTN_EXPORT_MD, ID_BTN_EXPORT_PDF, ID_BTN_LOAD, ID_BTN_SAVE,
        ID_BTN_THEME, ID_BTN_UNDO, ID_BTN_VIEW_MODE, ID_CHECKBOX_BASE, ID_INPUT_BLOCK_BODY,
        ID_INPUT_BLOCK_TITLE, ID_INPUT_HEADER_TITLE, ID_INPUT_SEARCH, ID_NB_ROW_BASE,
        ID_TAG_FILTER_BASE,
    };

    #[test]
    fn three_level_hierarchy_crud_and_rename() {
        let mut st = NoteStudioState::new();
        assert_eq!(st.workspace.notebooks.len(), 3);
        assert_eq!(st.active_notebook().name, "Work & Projects");
        assert_eq!(st.active_section().name, "Product Roadmap");
        assert_eq!(st.active_page().title, "FreeModOS Q4 Launch Canvas");
        assert_eq!(st.active_page().blocks.len(), 6);

        // Add & rename Notebook
        st.add_notebook(Some("Lab Experiments"));
        assert_eq!(st.workspace.notebooks.len(), 4);
        assert_eq!(st.active_notebook().name, "Lab Experiments");
        st.begin_rename(RenameTarget::Notebook);
        st.set_header_input_text("Kernel Lab");
        assert_eq!(st.active_notebook().name, "Kernel Lab");

        // Add & rename Section
        st.add_section(Some("Benchmarks"));
        assert_eq!(st.active_notebook().sections.len(), 2);
        st.begin_rename(RenameTarget::Section);
        st.set_header_input_text("Memory Benchmarks");
        assert_eq!(st.active_section().name, "Memory Benchmarks");

        // Add & rename Page
        st.add_page(Some("Run 1"));
        assert_eq!(st.active_section().pages.len(), 2);
        st.begin_rename(RenameTarget::Page);
        st.set_header_input_text("Run 1 — 64 KiB Stack");
        assert_eq!(st.active_page().title, "Run 1 — 64 KiB Stack");

        // Delete Page, Section, Notebook cleanly
        st.delete_active_page();
        assert_eq!(st.active_section().pages.len(), 1);
        st.delete_active_section();
        assert_eq!(st.active_notebook().sections.len(), 1);
        st.delete_active_notebook();
        assert_eq!(st.workspace.notebooks.len(), 3);
    }

    #[test]
    fn canvas_drag_resize_sketch_and_24_level_undo_redo() {
        let mut st = NoteStudioState::new();
        assert_eq!(st.view_mode, ViewMode::Canvas);
        let orig_x = st.active_page().blocks[0].x;
        let orig_y = st.active_page().blocks[0].y;

        // Simulate Canvas card drag
        st.drag = Some(DragOp::MoveCard {
            block_idx: 0,
            start_px: 100,
            start_py: 100,
            orig_x,
            orig_y,
            pushed_undo: false,
        });
        assert!(st.update_drag(164, 148));
        st.end_drag();
        assert_eq!(st.active_page().blocks[0].x, orig_x + 64);
        assert_eq!(st.active_page().blocks[0].y, orig_y + 48);

        // Undo restores exact card coordinates; Redo reapplies
        assert!(st.undo());
        assert_eq!(st.active_page().blocks[0].x, orig_x);
        assert_eq!(st.active_page().blocks[0].y, orig_y);
        assert!(st.redo());
        assert_eq!(st.active_page().blocks[0].x, orig_x + 64);

        // Freehand Ink Sketch stroke drawing on card index 5
        let sketch_idx = 5;
        let before_strokes = match &st.active_page().blocks[sketch_idx].kind {
            BlockKind::Sketch { strokes } => strokes.len(),
            _ => panic!("expected sketch card"),
        };
        let card_r = st.card_screen_rect(sketch_idx).unwrap();
        let pad = NoteStudioState::sketch_pad_rect_for_card(card_r);
        st.begin_sketch_stroke(sketch_idx, pad.left + 15, pad.top + 15);
        st.update_drag(pad.left + 60, pad.top + 45);
        st.update_drag(pad.left + 110, pad.top + 30);
        st.end_drag();
        let after_strokes = match &st.active_page().blocks[sketch_idx].kind {
            BlockKind::Sketch { strokes } => {
                assert!(strokes.last().unwrap().points.len() >= 2);
                strokes.len()
            }
            _ => panic!("expected sketch card"),
        };
        assert_eq!(after_strokes, before_strokes + 1);

        // Switch to Clean Page Mode and verify card rects stack vertically without overlap
        st.view_mode = ViewMode::CleanPage;
        let r0 = st.card_screen_rect(0).unwrap();
        let r1 = st.card_screen_rect(1).unwrap();
        assert!(r1.top >= r0.bottom, "Clean Page mode must stack cards vertically");

        // Verify 24-level Undo depth cap
        for i in 0..(MAX_UNDO + 6) {
            st.move_block_to(0, 20 + i as i32 * 5, 20);
        }
        let mut undo_steps = 0usize;
        while st.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO, "Undo stack must hold exactly 24 levels");
    }

    #[test]
    fn checklist_toggle_sticky_colors_and_table_editing() {
        let mut st = NoteStudioState::new();
        // Showcase Launch Readiness checklist is card 1 (3/5 done initially)
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((3, 5)));
        assert!(st.toggle_checklist_item(1, 3));
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((4, 5)));
        assert!(st.toggle_checklist_item(1, 0));
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((3, 5)));

        // Add Checklist item via inspector
        st.selected_block = Some(1);
        st.run_inspector_action(0); // +Item
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((3, 6)));

        // Cycle Sticky Callout color (Yellow -> Mint -> Sky -> Rose -> Yellow)
        st.selected_block = Some(3);
        st.run_inspector_action(0);
        assert!(matches!(
            st.active_page().blocks[3].kind,
            BlockKind::Sticky { color: StickyColor::Mint, .. }
        ));
        st.run_inspector_action(0);
        assert!(matches!(
            st.active_page().blocks[3].kind,
            BlockKind::Sticky { color: StickyColor::Sky, .. }
        ));
        st.run_inspector_action(0);
        assert!(matches!(
            st.active_page().blocks[3].kind,
            BlockKind::Sticky { color: StickyColor::Rose, .. }
        ));

        // Mini Table add row & add col
        st.selected_block = Some(4);
        st.run_inspector_action(0); // +Row
        st.run_inspector_action(1); // +Col
        match &st.active_page().blocks[4].kind {
            BlockKind::Table { rows } => {
                assert_eq!(rows.len(), 5);
                assert_eq!(rows[0].len(), 4);
            }
            _ => panic!("expected table card"),
        }
    }

    #[test]
    fn fulltext_search_across_notebooks_and_tag_filtering() {
        let mut st = NoteStudioState::new();

        // Full-text search matches page inside Personal notebook ("walnut plywood")
        st.set_search_query("walnut");
        let hits = st.filtered_pages();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].cross_notebook);
        assert_eq!(hits[0].nb_idx, 2); // Personal

        // Search inside Study & Research code card ("NoteStudioState")
        st.set_search_query("NoteStudioState");
        let hits = st.filtered_pages();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].nb_idx, 1);

        // Tag filter #meeting across all notebooks
        st.clear_search_and_filter();
        st.set_tag_filter(Some("#meeting"));
        let mh = st.filtered_pages();
        assert_eq!(mh.len(), 1);
        assert_eq!(
            st.workspace.notebooks[mh[0].nb_idx].sections[mh[0].sec_idx].pages[mh[0].page_idx].title,
            "Weekly Sync — Dec 25"
        );

        // Tag filter #todo returns multiple pages across Work & Personal
        st.set_tag_filter(Some("#todo"));
        assert!(st.filtered_pages().len() >= 4);

        // Combine tag #todo + query "Seoul"
        st.set_search_query("seoul");
        let combined = st.filtered_pages();
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].nb_idx, 2);
    }

    #[test]
    fn markdown_export_and_import_gfm_checklists_code_tables_stickies() {
        let mut st = NoteStudioState::new();
        let md = export_page_markdown(
            st.active_page(),
            &st.active_notebook().name,
            &st.active_section().name,
        );
        assert!(md.contains("# FreeModOS Q4 Launch Canvas"));
        assert!(md.contains("- [x] 3-level Notebooks > Sections > Pages"));
        assert!(md.contains("- [ ] Verify 64 KiB bare-metal stack budget"));
        assert!(md.contains("```bash\n"));
        assert!(md.contains("> **[Sticky: Yellow]**"));
        assert!(md.contains("| Module | Format | State |"));

        // Section export merges multiple pages separated by ---
        let sec_md = export_section_markdown(&st.active_notebook().name, st.active_section());
        assert!(sec_md.contains("---"));
        assert!(sec_md.contains("Weekly Sync"));

        // Import exported Markdown back into a brand-new page!
        let imported = import_markdown_as_page(&mut st.workspace, "fallback", &md);
        assert_eq!(imported.title, "FreeModOS Q4 Launch Canvas");
        assert!(imported.has_tag("#spec"));
        assert!(imported.has_tag("#todo"));
        assert!(imported.blocks.iter().any(|b| matches!(
            &b.kind,
            BlockKind::Checklist { items } if items.len() == 5 && items[0].checked && !items[4].checked
        )));
        assert!(imported
            .blocks
            .iter()
            .any(|b| matches!(&b.kind, BlockKind::Code { language, .. } if language == "bash")));
        assert!(imported
            .blocks
            .iter()
            .any(|b| matches!(&b.kind, BlockKind::Table { rows } if rows.len() == 4)));
        assert!(imported.blocks.iter().any(|b| matches!(
            &b.kind,
            BlockKind::Sticky { color: StickyColor::Yellow, .. }
        )));

        // Also test importing a .txt file via FsBackend
        let mut fs = MemoryFs::new();
        fs.insert_file(
            "/home/ideas.txt",
            b"# Quick Capture #idea\n\n- [x] Draft outline\n- [ ] Draw diagram\n",
        );
        assert!(st.import_markdown_or_text(&fs, Some("/home/ideas.txt")));
        assert_eq!(st.active_page().title, "Quick Capture #idea");
    }

    #[test]
    fn standalone_html_and_multipage_pdf_1_4_export() {
        let st = NoteStudioState::new();
        let html = export_page_html(
            st.active_page(),
            &st.active_notebook().name,
            &st.active_section().name,
            st.active_section().color.xrgb(),
        );
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<html"));
        assert!(html.contains("</html>"));
        assert!(html.contains("type=\"checkbox\""));
        assert!(html.contains("<pre><code>"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<svg "));
        assert!(html.contains("<polyline "));

        // Single-page PDF 1.4
        let page_pdf = export_page_pdf(
            st.active_page(),
            &st.active_notebook().name,
            &st.active_section().name,
            st.active_section().color.xrgb(),
        );
        assert!(page_pdf.starts_with(b"%PDF-1.4\n"));
        assert!(page_pdf.ends_with(b"%%EOF\n"));

        // Full notebook multi-page PDF 1.4 (Work & Projects has 3 pages across 2 sections)
        let nb_pdf = export_notebook_pdf(st.active_notebook());
        assert!(nb_pdf.starts_with(b"%PDF-1.4\n"));
        assert!(nb_pdf.ends_with(b"%%EOF\n"));
        let pdf_str = String::from_utf8_lossy(&nb_pdf);
        assert!(
            pdf_str.contains("/Count 3") || pdf_str.contains("/Count 4"),
            "Expected multi-page PDF for Work & Projects notebook"
        );
    }

    #[test]
    fn notestudio_json_workspace_roundtrip_and_fs_persistence() {
        let mut st = NoteStudioState::new();
        // Add Korean Unicode title + quotes/newlines to verify lossless JSON escaping
        st.add_page(Some("한글 노트 \"Canvas\" 테스트"));
        st.add_sticky_card();
        st.set_active_block_body("Line 1: \"quoted\" & \\backslash\\\nLine 2: 한글 지원!");

        let mut fs = MemoryFs::new();
        assert!(st.save_workspace(&mut fs));
        let raw = fs
            .read_file("/home/.appdata/notestudio/workspace.notestudio.json", 1024 * 1024)
            .expect("workspace file must exist");
        let text = core::str::from_utf8(&raw).unwrap();
        let parsed = parse_workspace_json(text).expect("parse_workspace_json must succeed");
        assert_eq!(parsed, st.workspace);

        // Load back into fresh state via MemoryFs
        let mut st2 = NoteStudioState::new();
        assert!(st2.load_workspace(&fs));
        assert_eq!(st2.workspace, st.workspace);
    }

    #[test]
    fn semantic_ui_tree_40_plus_controls_and_full_action_dispatch() {
        let mut st = NoteStudioState::new();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid(WIN_W as i32, WIN_H as i32);

        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 45,
            "Expected >= 45 labeled interactive semantic controls, got {interactive_count}"
        );

        let mut fx = SemanticEffects::default();

        // Toggle first checklist checkbox via SemanticAct
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((3, 5)));
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_CHECKBOX_BASE, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_page().blocks[1].checklist_progress(), Some((2, 5)));

        // Add Sticky, Checklist, Sketch cards via SemanticAct
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_STICKY, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_CHECKLIST, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_SKETCH, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_page().blocks.len(), 9);

        // Edit active block title & body + Page title
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BLOCK_BASE, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_BLOCK_TITLE,
                SemanticAction::SetValue("Updated Brief"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_BLOCK_BODY,
                SemanticAction::SetValue("Updated via Semantic UI!"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_HEADER_TITLE,
                SemanticAction::SetValue("Launch Canvas v2"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_page().title, "Launch Canvas v2");

        // Switch view mode, theme, search, tag filter, notebook, add nb/sec/page, undo
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_VIEW_MODE, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.view_mode, ViewMode::CleanPage);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_THEME, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.theme, ThemeMode::DarkStudio);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_SEARCH, SemanticAction::SetValue("Seoul"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAG_FILTER_BASE + 1, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_CLEAR_SEARCH, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_NB_ROW_BASE + 1, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.nb_idx, 1);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_NB, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_SEC, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_PAGE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_UNDO, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );

        // Verify FS effects triggers
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_SAVE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_LOAD, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_MD, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_HTML, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_EXPORT_PDF, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert!(fx.save_workspace && fx.load_workspace && fx.export_md && fx.export_html && fx.export_pdf);

        // Re-validate semantic tree after state mutations
        let tree2 = semantic::build_semantic_tree(&st);
        tree2.assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn write_v05_interop_sample_artifacts() {
        let st = NoteStudioState::new();
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v05/notestudio");
        std::fs::create_dir_all(out_dir).expect("create interop dir");

        let md = export_page_markdown(
            st.active_page(),
            &st.active_notebook().name,
            &st.active_section().name,
        );
        let html = export_page_html(
            st.active_page(),
            &st.active_notebook().name,
            &st.active_section().name,
            st.active_section().color.xrgb(),
        );
        let pdf = export_notebook_pdf(st.active_notebook());
        let json = serialize_workspace_json(&st.workspace);

        std::fs::write(out_dir.join("page.md"), md.as_bytes()).unwrap();
        std::fs::write(out_dir.join("page.html"), html.as_bytes()).unwrap();
        std::fs::write(out_dir.join("notebook.pdf"), &pdf).unwrap();
        std::fs::write(out_dir.join("workspace.notestudio.json"), json.as_bytes()).unwrap();

        assert!(out_dir.join("page.md").metadata().unwrap().len() > 200);
        assert!(out_dir.join("page.html").metadata().unwrap().len() > 1000);
        assert!(out_dir.join("notebook.pdf").metadata().unwrap().len() > 1000);
        assert!(out_dir.join("workspace.notestudio.json").metadata().unwrap().len() > 1000);
    }
}
