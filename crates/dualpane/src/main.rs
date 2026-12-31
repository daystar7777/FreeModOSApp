//! DualPane Commander — Native FreeModOS `uitk` dual-pane orthodox file manager.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod layout;
#[cfg(target_os = "none")]
mod native_fs;
#[cfg(target_os = "none")]
mod render;
mod semantic;

#[cfg(target_os = "none")]
mod app {
    use alloc::{format, string::String};

    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MK_RBUTTON, MOD_CTRL, MOD_SHIFT,
        POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT,
        VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::{
        engine::{
            now_ms, CommanderEngine, ModalState, PreviewMode, StatusKind, APPS_DIR, HOME_DIR,
            WORKSPACE_DIR, WORKSPACE_DOCS_DIR,
        },
        layout::{
            editor_modal_layout, hit_test_dialog, hit_test_editor, hit_test_viewer,
            viewer_modal_layout, AppLayout, FKeyAction, HitTarget, ModalHit, PaneSide,
            PreviewAction, ToolbarAction, HEIGHT, WIDTH, WIN_X, WIN_Y,
        },
        native_fs::NativeFs,
        render,
        semantic::{
            self, NID_APP_CTL, NODE_BTN_REFRESH, NODE_BTN_SWAP, NODE_BTN_SYNC, NODE_CHK_HIDDEN,
            NODE_CHK_PREVIEW, NODE_FILTER_BOX, NODE_FILTER_CLEAR, NODE_FKEY_COPY, NODE_FKEY_DELETE,
            NODE_FKEY_EDIT, NODE_FKEY_MKDIR, NODE_FKEY_MOVE, NODE_FKEY_RENAME, NODE_FKEY_VIEW,
            NODE_LEFT_LIST, NODE_LEFT_ROW_BASE, NODE_PANE_LEFT, NODE_PANE_RIGHT,
            NODE_PREVIEW_COPY_PATH, NODE_PREVIEW_HEX_MODE, NODE_PREVIEW_INSPECT,
            NODE_PREVIEW_TEXT_MODE, NODE_RIGHT_LIST, NODE_RIGHT_ROW_BASE, NODE_TAB_APPS,
            NODE_TAB_DOCS, NODE_TAB_HOME, NODE_TAB_WORK,
        },
    };

    const VK_F2: u16 = VK_F1 + 1;
    const VK_F3: u16 = VK_F1 + 2;
    const VK_F4: u16 = VK_F1 + 3;
    const VK_F5: u16 = VK_F1 + 4;
    const VK_F6: u16 = VK_F1 + 5;
    const VK_F7: u16 = VK_F1 + 6;
    const VK_F8: u16 = VK_F1 + 7;
    const VK_F9: u16 = VK_F1 + 8;

    const DOUBLE_CLICK_TICKS: u64 = 45;

    struct App {
        fs: NativeFs,
        engine: CommanderEngine,
        layout: AppLayout,
        hover: Option<HitTarget>,
        modal_hover: Option<ModalHit>,
        drag: Option<(i32, i32)>,
        semantic_hash: u64,
        last_win_pos: (i32, i32),
    }

    impl App {
        fn new() -> Self {
            let mut fs = NativeFs::new();
            let mut engine = CommanderEngine::new();
            let layout = AppLayout::compute(true);
            engine.init_and_seed(&mut fs, layout.left.visible_rows);
            let layout = AppLayout::compute(engine.preview_open);
            engine.left.ensure_cursor_visible(layout.left.visible_rows);
            engine.right.ensure_cursor_visible(layout.right.visible_rows);
            Self {
                fs,
                engine,
                layout,
                hover: None,
                modal_hover: None,
                drag: None,
                semantic_hash: 0,
                last_win_pos: (WIN_X, WIN_Y),
            }
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            self.last_win_pos = (win.x, win.y);
            let tree = semantic::build_semantic_tree(&self.engine, &self.layout);
            tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            self.engine.sem_log.record(
                now_ms(),
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "dualpane",
                reason,
            );
            let _ = self.engine.sem_log.flush_to_os(client, wid);
        }

        fn visible_rows(&self) -> usize {
            self.layout.left.visible_rows
        }

        fn sync_layout(&mut self) {
            self.layout = AppLayout::compute(self.engine.preview_open);
        }

        fn copy_to_clipboard(&mut self, text: &str, label: &str) {
            if uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, text.as_bytes()).is_ok() {
                self.engine
                    .set_status(format!("Copied {label} to clipboard"), StatusKind::Success);
            } else {
                self.engine
                    .set_status(format!("Clipboard unavailable ({label})"), StatusKind::Info);
            }
        }

        fn handle_toolbar(&mut self, act: ToolbarAction) {
            let ts = now_ms();
            let vr = self.visible_rows();
            let side = self.engine.active;
            match act {
                ToolbarAction::GoHome => {
                    self.engine.navigate_pane(&self.fs, side, HOME_DIR, None, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_TAB_HOME, "cd", HOME_DIR, "bookmark");
                }
                ToolbarAction::GoWork => {
                    self.engine.navigate_pane(&self.fs, side, WORKSPACE_DIR, None, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_TAB_WORK, "cd", WORKSPACE_DIR, "bookmark");
                }
                ToolbarAction::GoDocs => {
                    self.engine.navigate_pane(&self.fs, side, WORKSPACE_DOCS_DIR, None, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_TAB_DOCS, "cd", WORKSPACE_DOCS_DIR, "bookmark");
                }
                ToolbarAction::GoApps => {
                    self.engine.navigate_pane(&self.fs, side, APPS_DIR, None, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_TAB_APPS, "cd", APPS_DIR, "bookmark");
                }
                ToolbarAction::FocusFilter => {
                    self.engine.filter_focused = true;
                    self.engine.set_status(
                        "Type to filter active pane • Enter to keep • Esc to clear",
                        StatusKind::Info,
                    );
                    self.engine.sem_log.log_human(ts, NODE_FILTER_BOX, "focus", "filter", "active");
                }
                ToolbarAction::ClearFilter => {
                    self.engine.clear_filter(&self.fs, vr);
                    self.engine.sem_log.log_human(ts, NODE_FILTER_CLEAR, "filter", "clear", "ok");
                }
                ToolbarAction::SwapPanes => {
                    self.engine.swap_panes(&self.fs, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_BTN_SWAP, "swap", "panes", "ok");
                }
                ToolbarAction::SyncPanes => {
                    self.engine.sync_pane_to(&self.fs, side, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_BTN_SYNC, "sync", "panes", "ok");
                }
                ToolbarAction::ToggleHidden => {
                    self.engine.toggle_hidden(&self.fs, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_CHK_HIDDEN, "toggle", "hidden", if self.engine.show_hidden { "on" } else { "off" });
                }
                ToolbarAction::TogglePreview => {
                    let next_layout = AppLayout::compute(!self.engine.preview_open);
                    self.engine.toggle_preview(&self.fs, next_layout.left.visible_rows);
                    self.sync_layout();
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_CHK_PREVIEW, "toggle", "preview", if self.engine.preview_open { "on" } else { "off" });
                }
                ToolbarAction::Refresh => {
                    self.engine.reload_both(&self.fs, vr);
                    self.engine.set_status("Reloaded both panes from /home", StatusKind::Info);
                    self.engine.sem_log.log_human(ts, NODE_BTN_REFRESH, "refresh", "panes", "ok");
                }
            }
        }

        fn handle_fkey(&mut self, act: FKeyAction) {
            let ts = now_ms();
            match act {
                FKeyAction::View => {
                    self.engine.open_viewer(&self.fs);
                    self.engine.sem_log.log_human(ts, NODE_FKEY_VIEW, "fkey", "view", &self.engine.preview.name.clone());
                }
                FKeyAction::Edit => {
                    self.engine.open_editor(&self.fs);
                    self.engine.sem_log.log_human(ts, NODE_FKEY_EDIT, "fkey", "edit", &self.engine.preview.name.clone());
                }
                FKeyAction::Copy => {
                    self.engine.open_copy_modal();
                    self.engine.sem_log.log_human(ts, NODE_FKEY_COPY, "fkey", "copy", "open");
                }
                FKeyAction::Move => {
                    self.engine.open_move_modal();
                    self.engine.sem_log.log_human(ts, NODE_FKEY_MOVE, "fkey", "move", "open");
                }
                FKeyAction::Rename => {
                    self.engine.open_rename_modal();
                    self.engine.sem_log.log_human(ts, NODE_FKEY_RENAME, "fkey", "rename", "open");
                }
                FKeyAction::MkDir => {
                    self.engine.open_mkdir_modal();
                    self.engine.sem_log.log_human(ts, NODE_FKEY_MKDIR, "fkey", "mkdir", "open");
                }
                FKeyAction::Delete => {
                    self.engine.open_delete_modal();
                    self.engine.sem_log.log_human(ts, NODE_FKEY_DELETE, "fkey", "delete", "open");
                }
            }
        }

        fn handle_click(&mut self, x: i32, y: i32, right_btn: bool) -> bool {
            // Modal intercepts all pointer clicks
            if !matches!(self.engine.modal, ModalState::None) {
                return self.handle_modal_click(x, y);
            }

            let has_filter = !self.engine.active_pane().filter.is_empty();
            let Some(hit) = self.layout.hit_test(x, y, has_filter) else {
                self.engine.filter_focused = false;
                return false;
            };

            let ts = now_ms();
            let vr = self.visible_rows();
            match hit {
                HitTarget::Toolbar(act) if !right_btn => {
                    self.handle_toolbar(act);
                    true
                }
                HitTarget::PaneUp(side) if !right_btn => {
                    self.engine.active = side;
                    self.engine.filter_focused = false;
                    self.engine.go_parent(&self.fs, side, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, if side == PaneSide::Left { NODE_PANE_LEFT } else { NODE_PANE_RIGHT }, "cd", "..", &self.engine.pane(side).cwd.clone());
                    true
                }
                HitTarget::PaneEqual(side) if !right_btn => {
                    self.engine.active = side;
                    self.engine.filter_focused = false;
                    self.engine.sync_pane_to(&self.fs, side, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, NODE_BTN_SYNC, "sync", "pane", &self.engine.pane(side).cwd.clone());
                    true
                }
                HitTarget::PaneSort(side, col) if !right_btn => {
                    self.engine.filter_focused = false;
                    self.engine.set_sort(&self.fs, side, col, vr);
                    self.engine.save_state(&mut self.fs);
                    self.engine.sem_log.log_human(ts, if side == PaneSide::Left { NODE_PANE_LEFT } else { NODE_PANE_RIGHT }, "sort", "pane", &self.engine.status.clone());
                    true
                }
                HitTarget::PaneRow(side, row_i) => {
                    let row_nid = if side == PaneSide::Left {
                        NODE_LEFT_ROW_BASE + row_i as u32
                    } else {
                        NODE_RIGHT_ROW_BASE + row_i as u32
                    };
                    if right_btn {
                        self.engine.toggle_mark_at(&self.fs, side, row_i, vr);
                        self.engine.sem_log.log_human(ts, row_nid, "mark", "row", &self.engine.status.clone());
                        return true;
                    }
                    let now = syscall::ticks();
                    let clicked_idx = self.engine.select_row(&self.fs, side, row_i, vr);
                    if let Some(idx) = clicked_idx {
                        let is_dbl = self.engine.last_click.is_some_and(|(ps, pi, pt)| {
                            ps == side && pi == idx && now.saturating_sub(pt) <= DOUBLE_CLICK_TICKS
                        });
                        if is_dbl {
                            self.engine.last_click = None;
                            self.engine.enter_selected(&self.fs, vr);
                            self.engine.save_state(&mut self.fs);
                            self.engine.sem_log.log_human(ts, row_nid, "open", &self.engine.preview.name.clone(), "dblclick");
                        } else {
                            self.engine.last_click = Some((side, idx, now));
                            self.engine.sem_log.log_human(ts, row_nid, "select", &self.engine.preview.name.clone(), "click");
                        }
                    }
                    true
                }
                HitTarget::PaneBody(side) => {
                    self.engine.switch_pane(&self.fs, side);
                    self.engine.sem_log.log_human(ts, if side == PaneSide::Left { NODE_PANE_LEFT } else { NODE_PANE_RIGHT }, "pane", "switch", &self.engine.pane(side).cwd.clone());
                    true
                }
                HitTarget::Preview(act) if !right_btn => {
                    self.engine.filter_focused = false;
                    match act {
                        PreviewAction::Inspect => {
                            self.engine.open_viewer(&self.fs);
                            self.engine.sem_log.log_human(ts, NODE_PREVIEW_INSPECT, "preview", "inspect", &self.engine.preview.name.clone());
                        }
                        PreviewAction::CopyPath => {
                            let path = self.engine.preview.path.clone();
                            if !path.is_empty() {
                                self.copy_to_clipboard(&path, "path");
                                self.engine.sem_log.log_human(ts, NODE_PREVIEW_COPY_PATH, "copy_path", &path, "ok");
                            }
                        }
                        PreviewAction::ModeText => {
                            self.engine.preview_mode = PreviewMode::Text;
                            self.engine.set_status("Preview mode: Text", StatusKind::Info);
                            self.engine.save_state(&mut self.fs);
                            self.engine.sem_log.log_human(ts, NODE_PREVIEW_TEXT_MODE, "preview", "mode", "text");
                        }
                        PreviewAction::ModeHex => {
                            self.engine.preview_mode = PreviewMode::Hex;
                            self.engine.set_status("Preview mode: Hex", StatusKind::Info);
                            self.engine.save_state(&mut self.fs);
                            self.engine.sem_log.log_human(ts, NODE_PREVIEW_HEX_MODE, "preview", "mode", "hex");
                        }
                    }
                    true
                }
                HitTarget::FKey(act) if !right_btn => {
                    self.handle_fkey(act);
                    true
                }
                _ => false,
            }
        }

        fn handle_modal_click(&mut self, x: i32, y: i32) -> bool {
            let vr = self.visible_rows();
            match &self.engine.modal {
                ModalState::Viewer { .. } => match hit_test_viewer(x, y) {
                    ModalHit::ViewerModeText => {
                        if let ModalState::Viewer { mode, scroll, .. } = &mut self.engine.modal {
                            *mode = PreviewMode::Text;
                            *scroll = 0;
                        }
                        self.engine.set_status("Viewer mode: Text", StatusKind::Info);
                        true
                    }
                    ModalHit::ViewerModeHex => {
                        if let ModalState::Viewer { mode, scroll, .. } = &mut self.engine.modal {
                            *mode = PreviewMode::Hex;
                            *scroll = 0;
                        }
                        self.engine.set_status("Viewer mode: Hex", StatusKind::Info);
                        true
                    }
                    ModalHit::ViewerCopy => {
                        let text = match &self.engine.modal {
                            ModalState::Viewer { raw_text, .. } => raw_text.clone(),
                            _ => String::new(),
                        };
                        if !text.is_empty() {
                            self.copy_to_clipboard(&text, "file preview");
                        }
                        true
                    }
                    ModalHit::ViewerClose => {
                        self.engine.cancel_modal();
                        self.engine.set_status("Closed viewer", StatusKind::Info);
                        true
                    }
                    _ => false,
                },
                ModalState::Editor { scroll, .. } => {
                    let cur_scroll = *scroll;
                    match hit_test_editor(x, y) {
                        ModalHit::EditorSave => {
                            self.engine.save_editor(&mut self.fs, vr);
                            true
                        }
                        ModalHit::EditorCancel => {
                            self.engine.cancel_modal();
                            self.engine.set_status("Editor closed without saving", StatusKind::Info);
                            true
                        }
                        _ => {
                            let el = editor_modal_layout();
                            if el.body.contains_point(x, y) {
                                let rel_y = (y - (el.body.top + 6)).max(0) as usize;
                                let row = cur_scroll + rel_y / 18;
                                let text_x = el.body.left + 38;
                                let col = ((x - text_x).max(0) / 8) as usize;
                                self.engine.editor_set_cursor(row, col, el.visible_lines);
                                return true;
                            }
                            false
                        }
                    }
                }
                ModalState::Input { .. } => match hit_test_dialog(x, y) {
                    ModalHit::ConfirmOk => {
                        self.engine.confirm_modal(&mut self.fs, vr);
                        true
                    }
                    ModalHit::ConfirmCancel => {
                        self.engine.cancel_modal();
                        self.engine.set_status("Action cancelled", StatusKind::Info);
                        true
                    }
                    _ => false,
                },
                ModalState::ConfirmDelete { .. } => match hit_test_dialog(x, y) {
                    ModalHit::ConfirmOk => {
                        self.engine.confirm_modal(&mut self.fs, vr);
                        true
                    }
                    ModalHit::ConfirmCancel => {
                        self.engine.cancel_modal();
                        self.engine.set_status("Delete cancelled", StatusKind::Info);
                        true
                    }
                    _ => false,
                },
                ModalState::None => false,
            }
        }

        fn handle_wheel(&mut self, x: i32, y: i32, wheel: i32) -> bool {
            let step: isize = if wheel > 0 { -3 } else { 3 };
            match &self.engine.modal {
                ModalState::Viewer { .. } => {
                    let vl = viewer_modal_layout();
                    self.engine.viewer_scroll(step, vl.visible_lines);
                    return true;
                }
                ModalState::Editor { .. } => {
                    let el = editor_modal_layout();
                    self.engine.editor_move(step, 0, el.visible_lines);
                    return true;
                }
                ModalState::None => {}
                _ => return false,
            }
            let ts = now_ms();
            let vr = self.visible_rows();
            if self.layout.left.frame.contains_point(x, y) {
                self.engine.scroll_pane(crate::layout::PaneSide::Left, step, vr);
                self.engine.sem_log.log_human(ts, NODE_LEFT_LIST, "wheel.scroll", "left_pane", &format!("offset={}", self.engine.left.scroll));
                true
            } else if self.layout.right.frame.contains_point(x, y) {
                self.engine.scroll_pane(crate::layout::PaneSide::Right, step, vr);
                self.engine.sem_log.log_human(ts, NODE_RIGHT_LIST, "wheel.scroll", "right_pane", &format!("offset={}", self.engine.right.scroll));
                true
            } else {
                false
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;
            let alt = (mods & app_semantic::MOD_ALT_BIT) != 0;
            let vr = self.visible_rows();

            // 1. Active Modal keyboard routing
            match &self.engine.modal {
                ModalState::Viewer { .. } => {
                    let vl = viewer_modal_layout();
                    match vk {
                        VK_ESCAPE | VK_F3 => {
                            self.engine.cancel_modal();
                            self.engine.set_status("Closed viewer", StatusKind::Info);
                        }
                        VK_UP => self.engine.viewer_scroll(-1, vl.visible_lines),
                        VK_DOWN => self.engine.viewer_scroll(1, vl.visible_lines),
                        VK_PRIOR => self.engine.viewer_scroll(-(vl.visible_lines as isize), vl.visible_lines),
                        VK_NEXT => self.engine.viewer_scroll(vl.visible_lines as isize, vl.visible_lines),
                        VK_HOME => self.engine.viewer_scroll(-10000, vl.visible_lines),
                        VK_END => self.engine.viewer_scroll(10000, vl.visible_lines),
                        0x48 => {
                            // 'H' toggles Text/Hex inside viewer
                            let mut is_hex = false;
                            if let ModalState::Viewer { mode, scroll, .. } = &mut self.engine.modal {
                                *mode = if *mode == PreviewMode::Hex {
                                    PreviewMode::Text
                                } else {
                                    is_hex = true;
                                    PreviewMode::Hex
                                };
                                *scroll = 0;
                            }
                            self.engine.set_status(
                                if is_hex { "Viewer mode: Hex" } else { "Viewer mode: Text" },
                                StatusKind::Info,
                            );
                        }
                        0x54 => {
                            // 'T' switches to Text mode inside viewer
                            if let ModalState::Viewer { mode, scroll, .. } = &mut self.engine.modal {
                                *mode = PreviewMode::Text;
                                *scroll = 0;
                            }
                            self.engine.set_status("Viewer mode: Text", StatusKind::Info);
                        }
                        0x43 => {
                            // 'C' or Ctrl+C copies preview text
                            let text = match &self.engine.modal {
                                ModalState::Viewer { raw_text, .. } => raw_text.clone(),
                                _ => String::new(),
                            };
                            if !text.is_empty() {
                                self.copy_to_clipboard(&text, "file preview");
                            }
                        }
                        _ => return false,
                    }
                    return true;
                }
                ModalState::Editor { .. } => {
                    let el = editor_modal_layout();
                    if ctrl && vk == 0x53 {
                        // Ctrl+S save
                        self.engine.save_editor(&mut self.fs, vr);
                        return true;
                    }
                    match vk {
                        VK_ESCAPE => {
                            self.engine.cancel_modal();
                            self.engine.set_status("Editor closed without saving", StatusKind::Info);
                        }
                        VK_UP => self.engine.editor_move(-1, 0, el.visible_lines),
                        VK_DOWN => self.engine.editor_move(1, 0, el.visible_lines),
                        VK_PRIOR => self.engine.editor_move(-(el.visible_lines as isize), 0, el.visible_lines),
                        VK_NEXT => self.engine.editor_move(el.visible_lines as isize, 0, el.visible_lines),
                        VK_LEFT => self.engine.editor_move(0, -1, el.visible_lines),
                        VK_RIGHT => self.engine.editor_move(0, 1, el.visible_lines),
                        VK_HOME => self.engine.editor_home(),
                        VK_END => self.engine.editor_end(),
                        VK_RETURN => self.engine.editor_enter(el.visible_lines),
                        VK_BACK => self.engine.editor_backspace(el.visible_lines),
                        VK_DELETE => self.engine.editor_delete_forward(el.visible_lines),
                        VK_TAB => {
                            self.engine.editor_insert_char(' ', el.visible_lines);
                            self.engine.editor_insert_char(' ', el.visible_lines);
                        }
                        _ => {
                            if !ctrl && !alt {
                                if let Some(b) = vk_to_ascii(vk, mods) {
                                    if (0x20..=0x7E).contains(&b) {
                                        self.engine.editor_insert_char(b as char, el.visible_lines);
                                        return true;
                                    }
                                }
                            }
                            return false;
                        }
                    }
                    return true;
                }
                ModalState::Input { .. } => {
                    if ctrl && vk == 0x55 {
                        // Ctrl+U clears the input line quickly
                        if let ModalState::Input { value, error, .. } = &mut self.engine.modal {
                            value.clear();
                            error.clear();
                        }
                        return true;
                    }
                    match vk {
                        VK_ESCAPE => {
                            self.engine.cancel_modal();
                            self.engine.set_status("Action cancelled", StatusKind::Info);
                        }
                        VK_RETURN => {
                            self.engine.confirm_modal(&mut self.fs, vr);
                        }
                        VK_BACK => {
                            if let ModalState::Input { value, error, .. } = &mut self.engine.modal {
                                value.pop();
                                error.clear();
                            }
                        }
                        _ => {
                            if !ctrl && !alt {
                                if let Some(b) = vk_to_ascii(vk, mods) {
                                    if (0x20..=0x7E).contains(&b) {
                                        if let ModalState::Input { value, error, .. } =
                                            &mut self.engine.modal
                                        {
                                            if value.len() < 180 {
                                                value.push(b as char);
                                                error.clear();
                                            }
                                        }
                                        return true;
                                    }
                                }
                            }
                            return false;
                        }
                    }
                    return true;
                }
                ModalState::ConfirmDelete { .. } => {
                    match vk {
                        VK_ESCAPE | 0x4E => {
                            self.engine.cancel_modal();
                            self.engine.set_status("Delete cancelled", StatusKind::Info);
                        }
                        VK_RETURN | 0x59 => {
                            self.engine.confirm_modal(&mut self.fs, vr);
                        }
                        _ => return false,
                    }
                    return true;
                }
                ModalState::None => {}
            }

            // 2. Inline Filter Input focus
            if self.engine.filter_focused {
                if ctrl {
                    match vk {
                        0x55 => {
                            // Ctrl+U clears filter text while keeping filter focused
                            self.engine.apply_filter(&self.fs, String::new(), vr);
                            return true;
                        }
                        0x46 => return true, // Ctrl+F already focused
                        _ => return false,
                    }
                }
                match vk {
                    VK_ESCAPE => {
                        self.engine.clear_filter(&self.fs, vr);
                        return true;
                    }
                    VK_RETURN => {
                        self.engine.filter_focused = false;
                        return true;
                    }
                    VK_BACK => {
                        self.engine.filter_backspace(&self.fs, vr);
                        return true;
                    }
                    VK_DOWN => {
                        self.engine.filter_focused = false;
                        self.engine.move_cursor(&self.fs, 1, vr);
                        return true;
                    }
                    VK_UP => {
                        self.engine.filter_focused = false;
                        self.engine.move_cursor(&self.fs, -1, vr);
                        return true;
                    }
                    VK_TAB => {
                        self.engine.filter_focused = false;
                        self.engine.toggle_active_pane(&self.fs);
                        return true;
                    }
                    _ => {
                        if !alt {
                            if let Some(b) = vk_to_ascii(vk, mods) {
                                if (0x20..=0x7E).contains(&b) {
                                    self.engine.filter_push_char(&self.fs, b as char, vr);
                                    return true;
                                }
                            }
                        }
                        return false;
                    }
                }
            }

            // 3. Ctrl Shortcuts
            if ctrl {
                match vk {
                    0x55 => self.handle_toolbar(ToolbarAction::SwapPanes),     // Ctrl+U
                    0x45 => self.handle_toolbar(ToolbarAction::SyncPanes),     // Ctrl+E
                    0x48 => self.handle_toolbar(ToolbarAction::ToggleHidden),  // Ctrl+H
                    0x51 => self.handle_toolbar(ToolbarAction::TogglePreview), // Ctrl+Q
                    0x52 => self.handle_toolbar(ToolbarAction::Refresh),       // Ctrl+R
                    0x46 => self.handle_toolbar(ToolbarAction::FocusFilter),   // Ctrl+F
                    0x41 => self.engine.toggle_select_all(),                   // Ctrl+A
                    0x4E => self.engine.open_new_file_modal(),                 // Ctrl+N
                    0x43 => {
                        // Ctrl+C copies full path
                        let p = self.engine.preview.path.clone();
                        if !p.is_empty() {
                            self.copy_to_clipboard(&p, "path");
                        }
                    }
                    _ => return false,
                }
                return true;
            }

            // 4. Orthodox Commander Navigation & F-Key Workflow
            match vk {
                VK_TAB => self.engine.toggle_active_pane(&self.fs),
                VK_LEFT => self.engine.switch_pane(&self.fs, PaneSide::Left),
                VK_RIGHT => self.engine.switch_pane(&self.fs, PaneSide::Right),
                VK_UP => self.engine.move_cursor(&self.fs, -1, vr),
                VK_DOWN => self.engine.move_cursor(&self.fs, 1, vr),
                VK_PRIOR => self.engine.move_cursor(&self.fs, -(vr as isize), vr),
                VK_NEXT => self.engine.move_cursor(&self.fs, vr as isize, vr),
                VK_HOME => self.engine.jump_cursor(&self.fs, false, vr),
                VK_END => self.engine.jump_cursor(&self.fs, true, vr),
                VK_RETURN => {
                    self.engine.enter_selected(&self.fs, vr);
                    self.engine.save_state(&mut self.fs);
                }
                VK_BACK => {
                    let side = self.engine.active;
                    self.engine.go_parent(&self.fs, side, vr);
                    self.engine.save_state(&mut self.fs);
                }
                VK_SPACE | VK_INSERT => self.engine.toggle_mark_current(&self.fs, vr),
                VK_ESCAPE => self.engine.clear_filter(&self.fs, vr),
                0xBF => self.handle_toolbar(ToolbarAction::FocusFilter), // '/'
                VK_F2 => self.handle_toolbar(ToolbarAction::Refresh),
                VK_F3 => self.engine.open_viewer(&self.fs),
                VK_F4 => self.engine.open_editor(&self.fs),
                VK_F5 => self.engine.open_copy_modal(),
                VK_F6 => {
                    if shift {
                        self.engine.open_rename_modal();
                    } else {
                        self.engine.open_move_modal();
                    }
                }
                VK_F7 => self.engine.open_mkdir_modal(),
                VK_F8 | VK_DELETE => self.engine.open_delete_modal(),
                VK_F9 => self.engine.open_rename_modal(),
                _ => return false,
            }
            true
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow, font: &Font8x16<'_>) {
            let mut surf = client.surface_mut(win);
            render::paint(
                &mut surf,
                font,
                &self.engine,
                &self.layout,
                win.active,
                self.hover,
                self.modal_hover,
            );
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIDTH * HEIGHT * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIDTH,
            HEIGHT,
            WS_VISIBLE,
            0,
            "DualPane Commander",
        ) else {
            return 2;
        };
        let font = Font8x16::embedded();
        let mut app = App::new();
        app.draw(&mut client, &mut win, &font);
        let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => {
                        app.engine.save_state(&mut app.fs);
                        app.log_exit(&mut client, win.wid, "disconnected");
                        return 0;
                    }
                    UiEvent::CloseRequest(_) => {
                        app.engine.save_state(&mut app.fs);
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) | UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.drag = None;
                            app.hover = None;
                            app.modal_hover = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&app.engine, &app.layout);
                        let mut effects = semantic::SemanticSideEffects::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut app.engine.sem_log,
                            SemanticLogger::new("dualpane"),
                        );
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(
                                    &mut app.engine,
                                    &mut app.fs,
                                    &mut app.layout,
                                    nid,
                                    action,
                                    &mut effects,
                                )
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut app.engine.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            app.engine.sem_log.record(
                                e.ts_ms,
                                e.node_id,
                                if e.act_id != 0 { e.act_id } else { act_id },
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
                        let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);
                        if handled {
                            app.hover = None;
                            app.modal_hover = None;
                            if let Some((text, label)) = effects.copy_clipboard {
                                app.copy_to_clipboard(&text, label);
                            }
                            if effects.persist {
                                app.engine.save_state(&mut app.fs);
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.engine.save_state(&mut app.fs);
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let handled = app.handle_key(k.vk, k.modifiers);
                        if handled {
                            app.engine.sem_log.log_human(
                                now_ms(),
                                NID_APP_CTL,
                                "key.act",
                                "dualpane",
                                &app.engine.status.clone(),
                            );
                        }
                        redraw |= handled;
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.engine.save_state(&mut app.fs);
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            } else {
                                redraw |= app.handle_click(p.x, p.y, false);
                            }
                        }
                        POINTER_KIND_DOWN if p.buttons & MK_RBUTTON != 0 => {
                            redraw |= app.handle_click(p.x, p.y, true);
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                    app.publish_semantic(&mut client, &win);
                                }
                            } else {
                                match &app.engine.modal {
                                    ModalState::None => {
                                        app.modal_hover = None;
                                        let has_filter = !app.engine.active_pane().filter.is_empty();
                                        let next_hover = app.layout.hit_test(p.x, p.y, has_filter);
                                        if next_hover != app.hover {
                                            app.hover = next_hover;
                                            redraw = true;
                                        }
                                    }
                                    ModalState::Viewer { .. } => {
                                        let next = Some(hit_test_viewer(p.x, p.y));
                                        if next != app.modal_hover {
                                            app.modal_hover = next;
                                            redraw = true;
                                        }
                                    }
                                    ModalState::Editor { .. } => {
                                        let next = Some(hit_test_editor(p.x, p.y));
                                        if next != app.modal_hover {
                                            app.modal_hover = next;
                                            redraw = true;
                                        }
                                    }
                                    ModalState::Input { .. } | ModalState::ConfirmDelete { .. } => {
                                        let next = Some(hit_test_dialog(p.x, p.y));
                                        if next != app.modal_hover {
                                            app.modal_hover = next;
                                            redraw = true;
                                        }
                                    }
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 {
                                redraw |= app.handle_wheel(p.x, p.y, p.wheel);
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                app.draw(&mut client, &mut win, &font);
            } else if (win.x, win.y) != app.last_win_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.engine.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                app.engine.save_state(&mut app.fs);
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let mut fs = engine::MemoryFs::with_starter_tree();
        let mut eng = engine::CommanderEngine::new();
        let layout = layout::AppLayout::compute(true);
        eng.init_and_seed(&mut fs, layout.left.visible_rows);
        println!("{}", semantic::schema_json(&eng, &layout));
    }
}
