//! MindStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! XMind / Obsidian-Canvas-style Mindmap & Visual Diagramming Studio.
//!
//! Zero-float (`#![deny(clippy::float_arithmetic)]`), heap-boxed state for FreeModOS's
//! 64 KiB bare-metal user stack, 4 automatic layout engines, 5 visual themes,
//! 24-level Undo/Redo, OPML 2.0 / Mermaid / SVG 1.1 / PNG / Landscape PDF 1.4 / `.mind.json`,
//! and full OS-Native Semantic UI (`fmos-bus ui-tree` / `ui-act`).

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod io_formats;
mod layout;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use app_semantic::{
        dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, CURSOR_SIZEALL, KEY_FLAG_DOWN,
        MK_LBUTTON, MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE,
        POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN,
        VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{
        now_ms, FocusTarget, HitTarget, MindStudioState, ProgressBtn, Ribbon1Btn, Ribbon2Btn,
        UiLayout, WIN_H, WIN_W, WIN_X, WIN_Y,
    };
    use crate::model::{LayoutMode, Priority, ThemeId};
    use crate::semantic::{
        self, SemanticEffects, ID_BTN_ADD_CHILD, ID_BTN_ADD_SIBLING, ID_BTN_COLLAPSE_ALL,
        ID_BTN_CYCLE_THEME, ID_BTN_DELETE, ID_BTN_EXPAND_ALL, ID_BTN_FIT, ID_BTN_FOLD,
        ID_BTN_MOVE_DOWN, ID_BTN_MOVE_UP, ID_BTN_REDO, ID_BTN_SEARCH_CLEAR, ID_BTN_SEARCH_NEXT,
        ID_BTN_UNDO, ID_BTN_ZOOM_IN, ID_BTN_ZOOM_OUT, ID_CHK_FOLD, ID_COLOR_BASE, ID_DOC_CANVAS,
        ID_INPUT_LABEL, ID_INPUT_NOTE, ID_INPUT_PATH, ID_INPUT_SEARCH, ID_OUTLINE_LIST,
        ID_PRIORITY_BASE, ID_PROGRESS_BASE, ID_TAB_FISHBONE, ID_TAB_LOGIC, ID_TAB_ORG,
        ID_TAB_RADIAL, ID_THEME_BASE, NID_APP_CTL,
    };
    use crate::ui::{self, PointerUi};

    const VK_F2: u16 = 0x71;

    fn log_exit(state: &mut MindStudioState, client: &mut GuiClient, wid: u32, reason: &str) {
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
            "mindstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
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
                HitTarget::PathInput
                | HitTarget::SearchInput
                | HitTarget::LabelInput
                | HitTarget::NoteInput,
            ) => CURSOR_IBEAM,
            Some(HitTarget::CanvasEmpty) => CURSOR_SIZEALL,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn handle_ribbon1(state: &mut MindStudioState, fs: &mut NativeFs, btn: Ribbon1Btn) {
        let ts = now_ms();
        match btn {
            Ribbon1Btn::Save => {
                state.save_project_as(fs, LogActor::Human);
            }
            Ribbon1Btn::Load => {
                state.load_project_as(fs, LogActor::Human);
            }
            Ribbon1Btn::ImportOpml => {
                state.import_opml_file_as(fs, None, LogActor::Human);
            }
            Ribbon1Btn::ExportOpml => {
                state.export_opml_file_as(fs, LogActor::Human);
            }
            Ribbon1Btn::ExportMermaid => {
                state.export_mermaid_file_as(fs, LogActor::Human);
            }
            Ribbon1Btn::ExportSvg => {
                state.export_svg_file_as(fs, LogActor::Human);
            }
            Ribbon1Btn::ExportPng => {
                state.export_png_file_as(fs, LogActor::Human);
            }
            Ribbon1Btn::ExportPdf => {
                state.export_pdf_file_as(fs, LogActor::Human);
            }
            Ribbon1Btn::Undo => {
                state.undo();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_UNDO, "undo", "Mindmap", "ok");
            }
            Ribbon1Btn::Redo => {
                state.redo();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_REDO, "redo", "Mindmap", "ok");
            }
            Ribbon1Btn::CycleTheme => {
                state.cycle_theme();
                let d = state.map.theme.short_name();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_CYCLE_THEME, "theme", "Theme", d);
            }
        }
    }

    fn handle_ribbon2(state: &mut MindStudioState, btn: Ribbon2Btn) {
        let ts = now_ms();
        match btn {
            Ribbon2Btn::LayoutRadial => {
                state.set_layout_mode(LayoutMode::Radial);
                state
                    .sem_log
                    .log_human(ts, ID_TAB_RADIAL, "layout", "Radial", "select");
            }
            Ribbon2Btn::LayoutLogic => {
                state.set_layout_mode(LayoutMode::LogicRight);
                state
                    .sem_log
                    .log_human(ts, ID_TAB_LOGIC, "layout", "Logic", "select");
            }
            Ribbon2Btn::LayoutOrg => {
                state.set_layout_mode(LayoutMode::OrgDown);
                state
                    .sem_log
                    .log_human(ts, ID_TAB_ORG, "layout", "Org", "select");
            }
            Ribbon2Btn::LayoutFishbone => {
                state.set_layout_mode(LayoutMode::Fishbone);
                state
                    .sem_log
                    .log_human(ts, ID_TAB_FISHBONE, "layout", "Fishbone", "select");
            }
            Ribbon2Btn::AddChild => {
                if let Some(id) = state.add_child(None) {
                    let d = format!("id={id}");
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_ADD_CHILD, "node.add_child", "Topic", &d);
                }
            }
            Ribbon2Btn::AddSibling => {
                if let Some(id) = state.add_sibling(None) {
                    let d = format!("id={id}");
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_ADD_SIBLING, "node.add_sibling", "Topic", &d);
                }
            }
            Ribbon2Btn::Fold => {
                state.toggle_fold(state.selected_id);
                let d = format!("id={}", state.selected_id);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_FOLD, "node.fold", "Branch", &d);
            }
            Ribbon2Btn::Delete => {
                if state.delete_selected_subtree() {
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_DELETE, "node.delete", "Subtree", "ok");
                }
            }
            Ribbon2Btn::MoveUp => {
                state.reorder_selected(true);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_MOVE_UP, "node.move", "Branch", "up");
            }
            Ribbon2Btn::MoveDown => {
                state.reorder_selected(false);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_MOVE_DOWN, "node.move", "Branch", "down");
            }
            Ribbon2Btn::ZoomOut => {
                state.zoom_step(-15);
                let d = format!("{}%", state.zoom_pct);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_ZOOM_OUT, "zoom", "Canvas", &d);
            }
            Ribbon2Btn::Fit => {
                state.fit_view();
                state.set_status("Fitted canvas to view", false);
                let d = format!("{}%", state.zoom_pct);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_FIT, "zoom.fit", "Canvas", &d);
            }
            Ribbon2Btn::ZoomIn => {
                state.zoom_step(15);
                let d = format!("{}%", state.zoom_pct);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_ZOOM_IN, "zoom", "Canvas", &d);
            }
            Ribbon2Btn::SearchNext => {
                state.jump_next_search_match();
                let d = format!("id={}", state.selected_id);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_SEARCH_NEXT, "search.next", "Search", &d);
            }
            Ribbon2Btn::SearchClear => {
                state.clear_search();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_SEARCH_CLEAR, "search.clear", "Search", "ok");
            }
        }
    }

    fn handle_click(state: &mut MindStudioState, fs: &mut NativeFs, target: HitTarget) {
        let ts = now_ms();
        match target {
            HitTarget::Ribbon1(b) => handle_ribbon1(state, fs, b),
            HitTarget::Ribbon2(b) => handle_ribbon2(state, b),
            HitTarget::PathInput => {
                state.focus = FocusTarget::PathInput;
                state
                    .sem_log
                    .log_human(ts, ID_INPUT_PATH, "focus", "Project Path", "edit");
            }
            HitTarget::SearchInput => {
                state.focus = FocusTarget::SearchInput;
                state
                    .sem_log
                    .log_human(ts, ID_INPUT_SEARCH, "focus", "Search Topics", "edit");
            }
            HitTarget::LabelInput => {
                state.focus = FocusTarget::LabelInput;
                state
                    .sem_log
                    .log_human(ts, ID_INPUT_LABEL, "focus", "Topic Label", "edit");
            }
            HitTarget::NoteInput => {
                state.focus = FocusTarget::NoteInput;
                state
                    .sem_log
                    .log_human(ts, ID_INPUT_NOTE, "focus", "Topic Note", "edit");
            }
            HitTarget::ExpandAll => {
                state.expand_all();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_EXPAND_ALL, "expand_all", "Outline", "all");
            }
            HitTarget::CollapseAll => {
                state.collapse_all();
                state
                    .sem_log
                    .log_human(ts, ID_BTN_COLLAPSE_ALL, "collapse_all", "Outline", "all");
            }
            HitTarget::OutlineFold(idx) => {
                let rows = state.visible_outline();
                if let Some(r) = rows.get(idx) {
                    state.toggle_fold(r.id);
                    let d = format!("id={}", r.id);
                    state
                        .sem_log
                        .log_human(ts, ID_OUTLINE_LIST, "node.fold", "Outline", &d);
                }
            }
            HitTarget::OutlineRow(idx) => {
                let rows = state.visible_outline();
                if let Some(r) = rows.get(idx) {
                    state.select_node(r.id, true);
                    state.focus = FocusTarget::Canvas;
                    let d = format!("id={}", r.id);
                    state
                        .sem_log
                        .log_human(ts, ID_OUTLINE_LIST, "node.select", "Outline", &d);
                }
            }
            HitTarget::CanvasNode(id) => {
                state.select_node(id, false);
                state.focus = FocusTarget::Canvas;
                let d = format!("id={id}");
                state
                    .sem_log
                    .log_human(ts, ID_DOC_CANVAS, "node.select", "Canvas", &d);
            }
            HitTarget::CanvasFold(id) => {
                state.toggle_fold(id);
                let d = format!("id={id}");
                state
                    .sem_log
                    .log_human(ts, ID_DOC_CANVAS, "node.fold", "Canvas", &d);
            }
            HitTarget::CanvasEmpty => {
                state.focus = FocusTarget::Canvas;
            }
            HitTarget::PriorityBtn(p) => {
                state.set_selected_priority(p);
                let idx = Priority::ALL.iter().position(|&x| x == p).unwrap_or(0) as u32;
                state.sem_log.log_human(
                    ts,
                    ID_PRIORITY_BASE + idx,
                    "node.priority",
                    "Priority",
                    p.label(),
                );
            }
            HitTarget::ProgressBtn(b) => {
                state.apply_progress_btn(b);
                let idx = ProgressBtn::ALL.iter().position(|&x| x == b).unwrap_or(0) as u32;
                let d = format!(
                    "{}%",
                    state
                        .map
                        .node(state.selected_id)
                        .map(|n| n.progress)
                        .unwrap_or(0)
                );
                state
                    .sem_log
                    .log_human(ts, ID_PROGRESS_BASE + idx, "node.progress", "Progress", &d);
            }
            HitTarget::BranchColor(ci) => {
                state.set_selected_branch_color(ci);
                let d = format!("color={ci}");
                state
                    .sem_log
                    .log_human(ts, ID_COLOR_BASE + ci as u32, "node.color", "Branch", &d);
            }
            HitTarget::ThemeBtn(th) => {
                state.set_theme(th);
                let idx = ThemeId::ALL.iter().position(|&x| x == th).unwrap_or(0) as u32;
                state.sem_log.log_human(
                    ts,
                    ID_THEME_BASE + idx,
                    "theme",
                    "Theme",
                    th.short_name(),
                );
            }
            HitTarget::InspectorFoldCheck => {
                state.toggle_fold(state.selected_id);
                let d = format!("id={}", state.selected_id);
                state
                    .sem_log
                    .log_human(ts, ID_CHK_FOLD, "node.fold", "Inspector", &d);
            }
        }
    }

    fn handle_key(
        state: &mut MindStudioState,
        fs: &mut NativeFs,
        vk: u16,
        mods: u32,
        input: u32,
    ) -> bool {
        let ctrl = (mods & MOD_CTRL) != 0;
        let alt = (mods & MOD_ALT) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if alt {
            match vk {
                VK_UP => return state.reorder_selected(true),
                VK_DOWN => return state.reorder_selected(false),
                _ => return false,
            }
        }

        if ctrl {
            let ts = now_ms();
            match vk {
                0x53 => {
                    // Ctrl+S
                    state.save_project_as(fs, LogActor::Human);
                    return true;
                }
                0x4F => {
                    // Ctrl+O
                    state.load_project_as(fs, LogActor::Human);
                    return true;
                }
                0x46 => {
                    // Ctrl+F
                    state.focus = FocusTarget::SearchInput;
                    state
                        .sem_log
                        .log_human(ts, ID_INPUT_SEARCH, "key.search", "Ctrl+F", "focus");
                    return true;
                }
                0x5A if shift => {
                    let ok = state.redo();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_REDO, "key.redo", "Ctrl+Shift+Z", "ok");
                    return ok;
                }
                0x5A => {
                    let ok = state.undo();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_UNDO, "key.undo", "Ctrl+Z", "ok");
                    return ok;
                }
                0x59 => {
                    let ok = state.redo();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_REDO, "key.redo", "Ctrl+Y", "ok");
                    return ok;
                }
                0x30 => {
                    // Ctrl+0 Fit
                    state.fit_view();
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_FIT, "key.fit", "Ctrl+0", "fit");
                    return true;
                }
                _ => return false,
            }
        }

        let ts = now_ms();
        match vk {
            VK_ESCAPE => {
                state.focus = FocusTarget::Canvas;
                return true;
            }
            VK_F2 => {
                state.focus = FocusTarget::LabelInput;
                state
                    .sem_log
                    .log_human(ts, ID_INPUT_LABEL, "key.rename", "F2", "focus");
                return true;
            }
            VK_BACK => {
                if state.focus != FocusTarget::Canvas {
                    return state.backspace();
                }
            }
            VK_TAB => {
                if let Some(id) = state.add_child(None) {
                    let d = format!("id={id}");
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_ADD_CHILD, "key.add_child", "Tab", &d);
                }
                state.focus = FocusTarget::Canvas;
                return true;
            }
            VK_RETURN => match state.focus {
                FocusTarget::Canvas => {
                    if let Some(id) = state.add_sibling(None) {
                        let d = format!("id={id}");
                        state.sem_log.log_human(
                            ts,
                            ID_BTN_ADD_SIBLING,
                            "key.add_sibling",
                            "Enter",
                            &d,
                        );
                    }
                    return true;
                }
                FocusTarget::SearchInput => {
                    state.jump_next_search_match();
                    return true;
                }
                FocusTarget::PathInput => {
                    state.save_project_as(fs, LogActor::Human);
                    state.focus = FocusTarget::Canvas;
                    return true;
                }
                FocusTarget::LabelInput => {
                    let lbl = state
                        .map
                        .node(state.selected_id)
                        .map(|n| n.label.clone())
                        .unwrap_or_default();
                    state.focus = FocusTarget::Canvas;
                    state
                        .sem_log
                        .log_human(ts, ID_INPUT_LABEL, "label.commit", "Topic Label", &lbl);
                    return true;
                }
                FocusTarget::NoteInput => {
                    return state.insert_char('\n');
                }
            },
            VK_SPACE if state.focus == FocusTarget::Canvas => {
                let ok = state.toggle_fold(state.selected_id);
                let d = format!("id={}", state.selected_id);
                state
                    .sem_log
                    .log_human(ts, ID_BTN_FOLD, "key.fold", "Space", &d);
                return ok;
            }
            VK_DELETE if state.focus == FocusTarget::Canvas => {
                let ok = state.delete_selected_subtree();
                if ok {
                    state
                        .sem_log
                        .log_human(ts, ID_BTN_DELETE, "key.delete", "Delete", "ok");
                }
                return ok;
            }
            _ => {}
        }

        if state.focus == FocusTarget::Canvas {
            if let Some(ch) = decode_printable(vk, mods, input) {
                match ch {
                    '+' | '=' => {
                        state.zoom_step(15);
                        return true;
                    }
                    '-' => {
                        state.zoom_step(-15);
                        return true;
                    }
                    '0' => {
                        state.fit_view();
                        return true;
                    }
                    _ => {}
                }
            }
            return false;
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
        state: &MindStudioState,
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
            client.create_window(WIN_X, WIN_Y, WIN_W, WIN_H, WS_VISIBLE, 0, "MindStudio Pro")
        else {
            return 2;
        };

        let mut fs = NativeFs::new();
        // Heap-boxed state to remain safely inside FreeModOS's 64 KiB bare-metal user stack
        let mut state = Box::new(MindStudioState::new());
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
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let act_id = act.act_id;
                        let mut fx = SemanticEffects::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("mindstudio"),
                        );
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut fx)
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut state.sem_log, &inner_logs, act_id);
                        if fx.save_project {
                            state.save_project_as(&mut fs, LogActor::Agent);
                        }
                        if fx.load_project {
                            state.load_project_as(&fs, LogActor::Agent);
                        }
                        if fx.import_opml {
                            state.import_opml_file_as(&fs, None, LogActor::Agent);
                        }
                        if fx.export_opml {
                            state.export_opml_file_as(&mut fs, LogActor::Agent);
                        }
                        if fx.export_mermaid {
                            state.export_mermaid_file_as(&mut fs, LogActor::Agent);
                        }
                        if fx.export_svg {
                            state.export_svg_file_as(&mut fs, LogActor::Agent);
                        }
                        if fx.export_png {
                            state.export_png_file_as(&mut fs, LogActor::Agent);
                        }
                        if fx.export_pdf {
                            state.export_pdf_file_as(&mut fs, LogActor::Agent);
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
                            state.end_pan();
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
                            redraw |= handle_key(&mut state, &mut fs, k.vk, k.modifiers, k.input);
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut state, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let hit = state.hit_test(p.x, p.y);
                            ptr.hover = hit;
                            ptr.pressed = hit;
                            match hit {
                                Some(HitTarget::CanvasEmpty) => {
                                    state.focus = FocusTarget::Canvas;
                                    state.begin_pan(p.x, p.y);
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
                            } else if state.pan_drag.is_some() {
                                redraw |= state.update_pan(p.x, p.y);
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
                            if state.pan_drag.is_some() {
                                state.end_pan();
                                let d = format!("({},{})", state.pan_x, state.pan_y);
                                state.sem_log.log_human(
                                    now_ms(),
                                    ID_DOC_CANVAS,
                                    "pan.commit",
                                    "Mindmap Canvas",
                                    &d,
                                );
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
                            let ts = now_ms();
                            if UiLayout::outline_panel().contains_point(p.x, p.y) {
                                let total = state.visible_outline().len();
                                if p.wheel > 0 {
                                    state.outline_scroll = state.outline_scroll.saturating_sub(1);
                                } else if p.wheel < 0 && state.outline_scroll + 1 < total {
                                    state.outline_scroll += 1;
                                }
                                let d = format!("offset={}", state.outline_scroll);
                                state.sem_log.log_human(
                                    ts,
                                    ID_OUTLINE_LIST,
                                    "wheel.scroll",
                                    "Topic Outline",
                                    &d,
                                );
                                redraw = true;
                            } else if UiLayout::canvas_rect().contains_point(p.x, p.y) {
                                if p.wheel > 0 {
                                    state.zoom_step(15);
                                    let d = format!("{}%", state.zoom_pct);
                                    state.sem_log.log_human(
                                        ts,
                                        ID_DOC_CANVAS,
                                        "wheel.zoom",
                                        "Mindmap Canvas",
                                        &d,
                                    );
                                    redraw = true;
                                } else if p.wheel < 0 {
                                    state.zoom_step(-15);
                                    let d = format!("{}%", state.zoom_pct);
                                    state.sem_log.log_human(
                                        ts,
                                        ID_DOC_CANVAS,
                                        "wheel.zoom",
                                        "Mindmap Canvas",
                                        &d,
                                    );
                                    redraw = true;
                                }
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
        let state = engine::MindStudioState::new();
        println!("{}", semantic::schema_json(&state));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX,
        ST_INTERACTIVE,
    };
    use studio_io::{decode_png, parse_xml, FsBackend, MemoryFs};

    use crate::engine::{MindStudioState, ProgressBtn, MAX_UNDO, WIN_H, WIN_W};
    use crate::io_formats::{
        export_mermaid, export_opml, export_pdf, export_png, export_svg, import_opml,
        parse_mind_json, serialize_mind_json,
    };
    use crate::layout::compute_layout;
    use crate::model::{LayoutMode, MindMap, Priority, ThemeId};
    use crate::semantic::{
        self, SemanticEffects, COMMANDS, ID_BTN_ADD_CHILD, ID_BTN_ADD_SIBLING, ID_BTN_DELETE,
        ID_BTN_EXPORT_MERMAID, ID_BTN_EXPORT_OPML, ID_BTN_EXPORT_PDF, ID_BTN_EXPORT_PNG,
        ID_BTN_EXPORT_SVG, ID_BTN_FIT, ID_BTN_FOLD, ID_BTN_IMPORT_OPML, ID_BTN_LOAD,
        ID_BTN_MOVE_DOWN, ID_BTN_MOVE_UP, ID_BTN_REDO, ID_BTN_SAVE, ID_BTN_UNDO, ID_BTN_ZOOM_IN,
        ID_COLOR_BASE, ID_DOC_CANVAS, ID_INPUT_LABEL, ID_INPUT_NOTE, ID_INPUT_SEARCH,
        ID_OUTLINE_LIST, ID_OUTLINE_ROW_BASE, ID_PRIORITY_BASE, ID_PROGRESS_BASE,
        ID_SLIDER_PROGRESS, ID_TAB_FISHBONE, ID_TAB_LOGIC, ID_TAB_ORG, ID_TAB_RADIAL,
        ID_THEME_BASE, NID_APP_CTL,
    };

    #[test]
    fn preloaded_14_node_freemodos_roadmap_structure() {
        let map = MindMap::preset_freemodos_roadmap();
        assert_eq!(map.node_count(), 14);
        let root = map.node(map.root_id).expect("root exists");
        assert_eq!(root.label, "FreeModOS v0.6");
        assert_eq!(root.children.len(), 4);

        let branch_names: Vec<&str> = root
            .children
            .iter()
            .map(|&cid| map.node(cid).unwrap().label.as_str())
            .collect();
        assert_eq!(
            branch_names,
            vec!["Native Studio", "UpGet Ecosystem", "AI Agents", "OS Kernel"]
        );
        // Every node carries descriptive notes and valid progress/color
        for n in &map.nodes {
            assert!(!n.label.is_empty());
            assert!(!n.note.is_empty());
            assert!(n.progress <= 100);
            assert!(n.color_idx < 6);
        }
        assert!(map.average_progress() >= 70);
    }

    #[test]
    fn all_four_layout_engines_guarantee_zero_overlap() {
        let mut map = MindMap::preset_freemodos_roadmap();

        // Check default 14-node map across all 4 engines
        for mode in LayoutMode::ALL {
            map.layout = mode;
            let lay = compute_layout(&map);
            assert_eq!(lay.nodes.len(), 14, "mode {:?} node count", mode);
            assert!(
                !lay.has_overlap(),
                "mode {:?} produced overlapping bounding boxes!",
                mode
            );
            assert!(lay.edges.len() >= 13, "mode {:?} edge count", mode);
        }

        // Add deeper level-3 sub-branches and re-verify zero overlap on all 4 engines
        let c1 = map.add_child(3, "Bezier Curves Engine").unwrap();
        let _c2 = map.add_child(c1, "Zero-Float Evaluation").unwrap();
        let _c3 = map.add_child(3, "OPML 2.0 Importer").unwrap();
        let _c4 = map.add_child(12, "Capability Audit Log").unwrap();
        assert_eq!(map.node_count(), 18);

        for mode in LayoutMode::ALL {
            map.layout = mode;
            let lay = compute_layout(&map);
            assert_eq!(lay.nodes.len(), 18, "expanded mode {:?}", mode);
            assert!(
                !lay.has_overlap(),
                "expanded mode {:?} produced overlapping bounding boxes!",
                mode
            );
        }

        // Collapse one top-level branch and verify visible count drops and zero overlap holds
        assert!(map.toggle_collapse(2));
        for mode in LayoutMode::ALL {
            map.layout = mode;
            let lay = compute_layout(&map);
            assert!(lay.nodes.len() < 18);
            assert!(!lay.has_overlap(), "folded mode {:?} overlapped", mode);
        }
    }

    #[test]
    fn interactive_edit_fold_reorder_delete_and_24_level_undo_redo() {
        let mut st = MindStudioState::new();
        assert_eq!(st.map.node_count(), 14);

        // Select first branch ("Native Studio", id=2), fold & unfold
        assert!(st.select_node(2, true));
        assert!(st.toggle_fold(2));
        assert!(st.cached_layout.nodes.len() < 14);
        assert!(st.toggle_fold(2));
        assert_eq!(st.cached_layout.nodes.len(), 14);

        // Reorder branch Down then Up
        let orig_order = st.map.node(1).unwrap().children.clone();
        assert!(st.reorder_selected(false));
        assert_eq!(st.map.node(1).unwrap().children[1], 2);
        assert!(st.reorder_selected(true));
        assert_eq!(st.map.node(1).unwrap().children, orig_order);

        // Add child, add sibling, edit label/note/priority/progress, delete subtree
        let child_id = st.add_child(Some("Custom Subtopic")).unwrap();
        let sib_id = st.add_sibling(Some("Custom Sibling")).unwrap();
        assert_eq!(st.map.node_count(), 16);
        st.set_selected_label("Renamed Sibling");
        st.set_selected_note("Detailed technical note");
        st.set_selected_priority(Priority::P1);
        st.apply_progress_btn(ProgressBtn::ToggleDone);
        assert_eq!(st.map.node(sib_id).unwrap().label, "Renamed Sibling");
        assert_eq!(st.map.node(sib_id).unwrap().progress, 100);

        // Delete child_id and confirm subtree count drops
        assert!(st.select_node(child_id, false));
        assert!(st.delete_selected_subtree());
        assert_eq!(st.map.node_count(), 15);

        // Root cannot be deleted
        assert!(st.select_node(st.map.root_id, false));
        assert!(!st.delete_selected_subtree());

        // Stress-test exact 24-level Undo / Redo cap
        let mut st2 = MindStudioState::new();
        for i in 0..30 {
            let lbl = format!("Step {i}");
            st2.select_node(st2.map.root_id, false);
            st2.add_child(Some(&lbl)).unwrap();
        }
        assert_eq!(st2.map.node_count(), 14 + 30);
        assert_eq!(st2.undo_depth(), MAX_UNDO);

        let mut undone = 0;
        while st2.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert_eq!(st2.map.node_count(), 14 + 6);

        let mut redone = 0;
        while st2.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO);
        assert_eq!(st2.map.node_count(), 14 + 30);
    }

    #[test]
    fn search_jump_pan_zoom_fit_and_five_themes() {
        let mut st = MindStudioState::new();
        // Search across notes & labels (case-insensitive)
        st.set_search_query("pqc");
        assert_eq!(st.map.node(st.selected_id).unwrap().label, "Hybrid PQC FMP");

        st.set_search_query("studio");
        let first = st.selected_id;
        let second = st.jump_next_search_match().unwrap();
        assert_ne!(first, second);
        st.clear_search();
        assert!(st.search_matches().is_empty());

        // Zoom + Fit + Pan drag
        st.zoom_step(30);
        let z_hi = st.zoom_pct;
        st.zoom_step(-30);
        assert_eq!(st.zoom_pct, z_hi - 30);
        st.begin_pan(300, 300);
        assert!(st.update_pan(360, 260));
        st.end_pan();
        st.fit_view();
        assert!((25..=120).contains(&st.zoom_pct));

        // Verify ALL 4 layout modes fit completely inside canvas viewport after fit_view()
        let vp = crate::engine::UiLayout::canvas_rect();
        for mode in LayoutMode::ALL {
            st.set_layout_mode(mode);
            assert!((25..=120).contains(&st.zoom_pct));
            for ng in &st.cached_layout.nodes {
                let sr = crate::layout::screen_node_rect(ng, vp, st.pan_x, st.pan_y, st.zoom_pct);
                assert!(
                    sr.left >= vp.left && sr.right <= vp.right && sr.top >= vp.top && sr.bottom <= vp.bottom,
                    "Node #{} overflowed canvas in {:?}: sr={:?} vp={:?} zoom={}%",
                    ng.id,
                    mode,
                    sr,
                    vp,
                    st.zoom_pct
                );
                if ng.has_children {
                    let br = crate::layout::screen_fold_badge_rect(ng, sr, 24, 15);
                    let overlaps = br.left < sr.right && br.right > sr.left && br.top < sr.bottom && br.bottom > sr.top;
                    assert!(!overlaps, "Fold badge overlapped node #{} pill in {:?}", ng.id, mode);
                }
            }
        }
        st.set_layout_mode(LayoutMode::Radial);

        // All 5 themes cycle cleanly and return to MidnightNeon
        let start = st.map.theme;
        for _ in 0..ThemeId::ALL.len() {
            st.cycle_theme();
        }
        assert_eq!(st.map.theme, start);
    }

    #[test]
    fn opml_2_0_xml_export_and_import_roundtrip() {
        let mut map = MindMap::preset_freemodos_roadmap();
        // Add XML special chars & Korean UTF-8 to verify entity escaping round-trip
        let nid = map
            .add_child(2, "XML & <Quotes> \"한글\" Roadmap")
            .expect("add child");
        map.node_mut(nid).unwrap().note = String::from("Verify <tags> & \"quotes\" in OPML 2.0");
        map.node_mut(nid).unwrap().priority = Priority::P2;
        map.node_mut(nid).unwrap().progress = 75;

        let opml = export_opml(&map);
        assert!(opml.contains("<opml version=\"2.0\">"));
        assert!(opml.contains("<outline text="));
        assert!(opml.contains("_note="));
        // Validate XML DOM parsing via studio_io
        let dom = parse_xml(&opml).expect("valid OPML XML");
        assert_eq!(dom.local(), "opml");

        // Import back and verify full hierarchy, notes, priority, progress
        let back = import_opml(&opml).expect("import_opml succeeds");
        assert_eq!(back.node_count(), map.node_count());
        assert_eq!(back.node(back.root_id).unwrap().label, "FreeModOS v0.6");
        let found = back
            .nodes
            .iter()
            .find(|n| n.label == "XML & <Quotes> \"한글\" Roadmap")
            .expect("special-char node survived OPML round-trip");
        assert_eq!(found.note, "Verify <tags> & \"quotes\" in OPML 2.0");
        assert_eq!(found.priority, Priority::P2);
        assert_eq!(found.progress, 75);

        // Multi-outline OPML body (standard XMind / OmniOutliner format with multiple top outlines)
        let multi_opml = r#"<?xml version="1.0" encoding="UTF-8"?>
<opml version="2.0">
  <head><title>Sprint Plan</title></head>
  <body>
    <outline text="Backend"><outline text="API" _note="REST + IPC"/></outline>
    <outline text="Frontend"/>
  </body>
</opml>"#;
        let multi_map = import_opml(multi_opml).expect("multi-root OPML import");
        assert_eq!(multi_map.node_count(), 4);
        assert_eq!(multi_map.node(multi_map.root_id).unwrap().label, "Sprint Plan");
    }

    #[test]
    fn mermaid_mindmap_and_svg_1_1_validation_all_layouts() {
        let mut map = MindMap::preset_freemodos_roadmap();
        let mmd = export_mermaid(&map);
        assert!(mmd.contains("mindmap\n"));
        assert!(mmd.contains("  root((FreeModOS v0.6))"));
        assert!(mmd.contains("Native Studio"));
        assert!(mmd.contains("MindStudio Pro"));

        // Validate SVG 1.1 across all 4 layouts
        for mode in LayoutMode::ALL {
            map.layout = mode;
            let svg = export_svg(&map);
            assert!(svg.contains("<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\""));
            let dom = parse_xml(&svg).expect("valid SVG XML");
            assert_eq!(dom.local(), "svg");
            assert!(dom.find_all("rect").len() >= 14);
            assert!(dom.find_all("text").len() >= 14);
        }
    }

    #[test]
    fn raster_png_and_landscape_pdf_1_4_export() {
        let map = MindMap::preset_freemodos_roadmap();
        let png = export_png(&map);
        let decoded = decode_png(&png).expect("decode exported PNG");
        assert_eq!(decoded.width, 960);
        assert_eq!(decoded.height, 640);
        // Ensure pixels are non-uniform (diagram actually rendered!)
        let first_px = decoded.pixels[0];
        assert!(
            decoded.pixels.iter().any(|&p| p != first_px),
            "PNG must contain drawn diagram pixels"
        );

        let pdf = export_pdf(&map);
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let pdf_text = String::from_utf8_lossy(&pdf);
        // Landscape A4 MediaBox [0 0 842 595]
        assert!(pdf_text.contains("842 595"), "Expected Landscape A4 PDF dimensions");
        assert!(pdf_text.contains("FreeModOS v0.6"));
    }

    #[test]
    fn lossless_mind_json_roundtrip_and_fs_persistence() {
        let mut st = MindStudioState::new();
        st.set_layout_mode(LayoutMode::Fishbone);
        st.set_theme(ThemeId::PaperLight);
        let cid = st.add_child(Some("한글 \"노드\" & \\경로\\")).unwrap();
        st.set_selected_note("Line 1\nLine 2: \"quoted\"");
        st.set_selected_priority(Priority::P2);
        st.apply_progress_btn(ProgressBtn::Inc25);

        let mut fs = MemoryFs::new();
        assert!(st.save_project(&mut fs));
        let raw = fs.read_file(&st.path_input, 1024 * 1024).unwrap();
        let parsed = parse_mind_json(core::str::from_utf8(&raw).unwrap()).expect("parse .mind.json");
        assert_eq!(parsed.map, st.map);
        assert_eq!(parsed.selected_id, cid);
        assert_eq!(parsed.map.layout, LayoutMode::Fishbone);
        assert_eq!(parsed.map.theme, ThemeId::PaperLight);

        // Load back via MemoryFs into fresh state
        let mut st2 = MindStudioState::new();
        assert!(st2.load_project(&fs));
        assert_eq!(st2.map, st.map);
        assert_eq!(st2.selected_id, cid);

        // Also test export & import OPML through MemoryFs
        assert!(st.export_opml_file(&mut fs));
        assert!(st.export_mermaid_file(&mut fs));
        assert!(st.export_svg_file(&mut fs));
        assert!(st.export_png_file(&mut fs));
        assert!(st.export_pdf_file(&mut fs));
        let mut st3 = MindStudioState::new();
        assert!(st3.import_opml_file(&fs, Some("/home/.appdata/mindstudio/map.opml")));
        assert_eq!(st3.map.node_count(), st.map.node_count());
    }

    #[test]
    fn semantic_ui_45_plus_controls_invariants_and_dispatch() {
        let mut st = MindStudioState::new();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(ID_DOC_CANVAS).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(ID_BTN_FIT).unwrap().role, Role::Slider);
        assert_eq!(tree.find(ID_SLIDER_PROGRESS).unwrap().role, Role::Slider);
        assert_eq!(tree.find(ID_OUTLINE_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(
            tree.find(ID_OUTLINE_ROW_BASE).unwrap().parent_id,
            ID_OUTLINE_LIST
        );

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive >= 45,
            "Expected >= 45 labeled interactive controls, got {interactive}"
        );
        assert!(tree.len() <= app_semantic::MAX_NODES);

        let mut fx = SemanticEffects::default();

        // Switch layouts via tabs
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_LOGIC, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.layout, LayoutMode::LogicRight);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_ORG, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.layout, LayoutMode::OrgDown);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_FISHBONE, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.layout, LayoutMode::Fishbone);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_TAB_RADIAL, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );

        // Add child, edit label & note, priority, progress, color, theme, reorder, fold, delete, undo/redo
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_CHILD, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_LABEL,
                SemanticAction::SetValue("Semantic Branch"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_INPUT_NOTE,
                SemanticAction::SetValue("Created via OS Semantic UI"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_PRIORITY_BASE + 1, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_PROGRESS_BASE + 2, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_COLOR_BASE + 3, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_THEME_BASE + 2, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.theme, ThemeId::ForestMint);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ADD_SIBLING, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_MOVE_UP, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_MOVE_DOWN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_DELETE, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_UNDO, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_REDO, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );

        // Select outline row, toggle fold, search, zoom & fit
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_OUTLINE_ROW_BASE + 1, SemanticAction::Select, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_FOLD, SemanticAction::Toggle, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_INPUT_SEARCH, SemanticAction::SetValue("Kernel"), &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_ZOOM_IN, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, ID_BTN_FIT, SemanticAction::Invoke, &mut fx),
            SemanticOutcome::Ok
        );

        // Trigger all 8 FS actions
        for id in [
            ID_BTN_SAVE,
            ID_BTN_LOAD,
            ID_BTN_IMPORT_OPML,
            ID_BTN_EXPORT_OPML,
            ID_BTN_EXPORT_MERMAID,
            ID_BTN_EXPORT_SVG,
            ID_BTN_EXPORT_PNG,
            ID_BTN_EXPORT_PDF,
        ] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, id, SemanticAction::Invoke, &mut fx),
                SemanticOutcome::Ok
            );
        }
        assert!(
            fx.save_project
                && fx.load_project
                && fx.import_opml
                && fx.export_opml
                && fx.export_mermaid
                && fx.export_svg
                && fx.export_png
                && fx.export_pdf
        );

        // Re-validate semantic tree after all mutations
        let tree2 = semantic::build_semantic_tree(&st);
        tree2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    fn assert_valid_json(s: &str) {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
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
            fn val(&mut self) {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => self.i += 4,
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => self.i += 5,
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => self.i += 4,
                    other => panic!("unexpected JSON byte {:?} at {}", other, self.i),
                }
            }
            fn obj(&mut self) {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return;
                }
                loop {
                    self.ws();
                    self.str();
                    self.ws();
                    assert_eq!(self.peek(), Some(b':'));
                    self.i += 1;
                    self.val();
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return;
                        }
                        other => panic!("expected ',' or '}}' at {}: {:?}", self.i, other),
                    }
                }
            }
            fn arr(&mut self) {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return;
                }
                loop {
                    self.val();
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return;
                        }
                        other => panic!("expected ',' or ']' at {}: {:?}", self.i, other),
                    }
                }
            }
            fn str(&mut self) {
                assert_eq!(self.peek(), Some(b'"'));
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return;
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1
                                }
                                Some(b'u') => self.i += 5,
                                other => panic!("bad escape {:?} at {}", other, self.i),
                            }
                        }
                        c if c < 0x20 => panic!("control char {} at {}", c, self.i),
                        _ => self.i += 1,
                    }
                }
                panic!("unterminated JSON string");
            }
            fn num(&mut self) {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                assert!(self.i > start, "bad JSON number at {}", self.i);
            }
        }
        let mut p = P {
            b: s.as_bytes(),
            i: 0,
        };
        p.val();
        p.ws();
        assert_eq!(p.i, p.b.len(), "trailing bytes in JSON at {}", p.i);
    }

    #[test]
    fn semantic_v3_commands_sliders_scroll_and_setvalue_fallback() {
        let mut st = MindStudioState::new();
        let mut fx = SemanticEffects::default();

        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree.find(NID_APP_CTL).unwrap().states & CAP_COMMAND, 0);
        assert_ne!(tree.find(ID_BTN_FIT).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(ID_SLIDER_PROGRESS).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(tree.find(ID_OUTLINE_LIST).unwrap().states & CAP_SCROLL, 0);
        assert_ne!(tree.find(ID_DOC_CANVAS).unwrap().states & CAP_SCROLL, 0);

        // Layout, theme, node CRUD, priority, progress, color, fold, reorder
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("layout org"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.layout, LayoutMode::OrgDown);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::SetValue("theme ocean"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.theme, ThemeId::OceanSlate);

        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.add_child Semantic v3"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        let child_id = st.selected_id;
        assert_eq!(st.map.node(child_id).unwrap().label, "Semantic v3");
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.note Full control"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.node(child_id).unwrap().note, "Full control");
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.priority p1"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.node(child_id).unwrap().priority, Priority::P1);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_SLIDER_PROGRESS,
                SemanticAction::Adjust("=50"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.node(child_id).unwrap().progress, 50);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_SLIDER_PROGRESS,
                SemanticAction::Adjust("+25"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.node(child_id).unwrap().progress, 75);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.color amber"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.map.node(child_id).unwrap().color_idx, 3);

        // Zoom slider Adjust + Canvas Scroll/Adjust + Outline ScrollArea Scroll
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_BTN_FIT,
                SemanticAction::Adjust("=120"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_pct, 120);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_DOC_CANVAS,
                SemanticAction::Adjust("+15"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.zoom_pct, 135);
        let pan_before = (st.pan_x, st.pan_y);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_DOC_CANVAS,
                SemanticAction::Scroll("dx=40 dy=-20"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!((st.pan_x, st.pan_y), (pan_before.0 + 40, pan_before.1 - 20));
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                ID_OUTLINE_LIST,
                SemanticAction::Scroll("top"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.outline_scroll, 0);

        // Add sibling, search, fold, expand_all, collapse_all, exports, help/schema/status
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.add_sibling Sibling v3"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("node.move up"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("search Kernel"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("collapse_all"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("expand_all"),
                &mut fx
            ),
            SemanticOutcome::Ok
        );
        for cmd in [
            "save",
            "load",
            "import_opml",
            "export opml",
            "export mermaid",
            "export svg",
            "export png",
            "export pdf",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    NID_APP_CTL,
                    SemanticAction::Command(cmd),
                    &mut fx
                ),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }
        assert!(
            fx.save_project
                && fx.load_project
                && fx.import_opml
                && fx.export_opml
                && fx.export_mermaid
                && fx.export_svg
                && fx.export_png
                && fx.export_pdf
        );

        for bad in ["", "unknown", "layout spiral", "theme neon99", "node.priority p9", "export docx"]
        {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    NID_APP_CTL,
                    SemanticAction::Command(bad),
                    &mut fx
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut st = MindStudioState::new();
        assert!(!st.sem_log.is_empty());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let tree = semantic::build_semantic_tree(&st);
        let mut fx = SemanticEffects::default();
        let mut logger =
            core::mem::replace(&mut st.sem_log, SemanticLogger::new("mindstudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            55,
            Some(SemanticAction::SetValue("layout fishbone")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut fx),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.map.layout, LayoutMode::Fishbone);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "MindStudio Control");

        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let st = MindStudioState::new();
        let json = semantic::schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert_valid_json(&json);
        assert!(json.contains("\"app_id\":\"mindstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema_json missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert_valid_json(disk);
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "semantic.schema.json on disk must match semantic::schema_json(&MindStudioState::new())"
        );
    }

    #[test]
    fn write_v06_interop_verified_artifacts() {
        let st = MindStudioState::new();
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v06/mindstudio");
        std::fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v06/mindstudio");

        let opml = export_opml(&st.map);
        let mmd = export_mermaid(&st.map);
        let svg = export_svg(&st.map);
        let png = export_png(&st.map);
        let pdf = export_pdf(&st.map);
        let json = serialize_mind_json(&st.map, st.selected_id, st.pan_x, st.pan_y, st.zoom_pct);

        std::fs::write(out_dir.join("map.opml"), opml.as_bytes()).unwrap();
        std::fs::write(out_dir.join("map.mmd"), mmd.as_bytes()).unwrap();
        std::fs::write(out_dir.join("map.svg"), svg.as_bytes()).unwrap();
        std::fs::write(out_dir.join("map.png"), &png).unwrap();
        std::fs::write(out_dir.join("map.pdf"), &pdf).unwrap();
        std::fs::write(out_dir.join("map.mind.json"), json.as_bytes()).unwrap();

        assert!(out_dir.join("map.opml").metadata().unwrap().len() > 300);
        assert!(out_dir.join("map.mmd").metadata().unwrap().len() > 150);
        assert!(out_dir.join("map.svg").metadata().unwrap().len() > 1000);
        assert!(out_dir.join("map.png").metadata().unwrap().len() > 1000);
        assert!(out_dir.join("map.pdf").metadata().unwrap().len() > 1000);
        assert!(out_dir.join("map.mind.json").metadata().unwrap().len() > 1000);
    }
}
