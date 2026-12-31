//! Deterministic layout geometry and hit-testing for DualPane Commander.
//! Compiles on both host (`cargo test`) and FreeModOS bare-metal (`no_std`).
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const ROW_H: i32 = 21;
pub const PANE_HEADER_H: i32 = 26;
pub const PANE_COL_H: i32 = 22;
pub const PANE_FOOTER_H: i32 = 22;

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIDTH as i32, TITLEBAR_H)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneSide {
    Left,
    Right,
}

impl PaneSide {
    pub const fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Name,
    Ext,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    GoHome,
    GoWork,
    GoDocs,
    GoApps,
    FocusFilter,
    ClearFilter,
    SwapPanes,
    SyncPanes,
    ToggleHidden,
    TogglePreview,
    Refresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FKeyAction {
    View,
    Edit,
    Copy,
    Move,
    Rename,
    MkDir,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewAction {
    Inspect,
    CopyPath,
    ModeText,
    ModeHex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalHit {
    Backdrop,
    ViewerModeText,
    ViewerModeHex,
    ViewerCopy,
    ViewerClose,
    EditorSave,
    EditorCancel,
    InputField,
    ConfirmOk,
    ConfirmCancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Toolbar(ToolbarAction),
    PaneUp(PaneSide),
    PaneEqual(PaneSide),
    PaneSort(PaneSide, SortColumn),
    PaneRow(PaneSide, usize),
    PaneBody(PaneSide),
    Preview(PreviewAction),
    FKey(FKeyAction),
}

#[derive(Debug, Clone, Copy)]
pub struct PaneLayout {
    pub frame: Rect,
    pub header: Rect,
    pub badge: Rect,
    pub path_text: Rect,
    pub up_btn: Rect,
    pub eq_btn: Rect,
    pub col_bar: Rect,
    pub col_name: Rect,
    pub col_ext: Rect,
    pub col_size: Rect,
    pub list_rect: Rect,
    pub scrollbar: Rect,
    pub footer: Rect,
    pub visible_rows: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct PreviewLayout {
    pub meta_card: Rect,
    pub meta_header: Rect,
    pub inspect_btn: Rect,
    pub copy_path_btn: Rect,
    pub content_card: Rect,
    pub content_header: Rect,
    pub mode_text_btn: Rect,
    pub mode_hex_btn: Rect,
    pub content_body: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct AppLayout {
    pub toolbar_bg: Rect,
    pub btn_home: Rect,
    pub btn_work: Rect,
    pub btn_docs: Rect,
    pub btn_apps: Rect,
    pub filter_box: Rect,
    pub filter_clear: Rect,
    pub btn_swap: Rect,
    pub btn_sync: Rect,
    pub btn_hidden: Rect,
    pub btn_preview: Rect,
    pub btn_refresh: Rect,
    pub left: PaneLayout,
    pub right: PaneLayout,
    pub preview: Option<PreviewLayout>,
    pub fkeys: [(FKeyAction, Rect); 7],
    pub status_bar: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct ViewerModalLayout {
    pub card: Rect,
    pub header: Rect,
    pub btn_text: Rect,
    pub btn_hex: Rect,
    pub btn_copy: Rect,
    pub btn_close: Rect,
    pub body: Rect,
    pub footer: Rect,
    pub visible_lines: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct EditorModalLayout {
    pub card: Rect,
    pub header: Rect,
    pub body: Rect,
    pub footer: Rect,
    pub btn_save: Rect,
    pub btn_cancel: Rect,
    pub visible_lines: usize,
}

#[derive(Debug, Clone, Copy)]
pub struct DialogModalLayout {
    pub card: Rect,
    pub header: Rect,
    pub input: Rect,
    pub btn_ok: Rect,
    pub btn_cancel: Rect,
}

impl PaneLayout {
    pub fn row_rect(&self, row_i: usize) -> Rect {
        let row_y = self.list_rect.top + (row_i as i32) * ROW_H;
        Rect::new(self.list_rect.left, row_y, self.list_rect.right, row_y + ROW_H)
    }
}

impl AppLayout {
    pub fn compute(preview_open: bool) -> Self {
        let pane_top = 68;
        let pane_bottom = if preview_open { 374 } else { 498 };

        let left = compute_pane(8, pane_top, 398, pane_bottom - pane_top);
        let right = compute_pane(414, pane_top, 398, pane_bottom - pane_top);

        let preview = if preview_open {
            Some(PreviewLayout {
                meta_card: Rect::new(8, 378, 258, 498),
                meta_header: Rect::new(8, 378, 258, 400),
                inspect_btn: Rect::new(14, 473, 128, 493),
                copy_path_btn: Rect::new(134, 473, 252, 493),
                content_card: Rect::new(264, 378, 812, 498),
                content_header: Rect::new(264, 378, 812, 400),
                mode_text_btn: Rect::new(710, 380, 758, 398),
                mode_hex_btn: Rect::new(762, 380, 808, 398),
                content_body: Rect::new(268, 402, 808, 494),
            })
        } else {
            None
        };

        let actions = [
            FKeyAction::View,
            FKeyAction::Edit,
            FKeyAction::Copy,
            FKeyAction::Move,
            FKeyAction::Rename,
            FKeyAction::MkDir,
            FKeyAction::Delete,
        ];
        let mut fkeys = [(FKeyAction::View, Rect::EMPTY); 7];
        for (i, &act) in actions.iter().enumerate() {
            let x = 8 + (i as i32) * 115;
            fkeys[i] = (act, Rect::from_xywh(x, 502, 111, 30));
        }

        Self {
            toolbar_bg: Rect::new(1, TITLEBAR_H, WIDTH as i32 - 1, 65),
            btn_home: Rect::from_xywh(8, 37, 50, 24),
            btn_work: Rect::from_xywh(62, 37, 52, 24),
            btn_docs: Rect::from_xywh(118, 37, 50, 24),
            btn_apps: Rect::from_xywh(172, 37, 50, 24),
            filter_box: Rect::from_xywh(230, 37, 206, 24),
            filter_clear: Rect::from_xywh(414, 39, 20, 20),
            btn_swap: Rect::from_xywh(444, 37, 58, 24),
            btn_sync: Rect::from_xywh(506, 37, 58, 24),
            btn_hidden: Rect::from_xywh(568, 37, 68, 24),
            btn_preview: Rect::from_xywh(640, 37, 82, 24),
            btn_refresh: Rect::from_xywh(726, 37, 86, 24),
            left,
            right,
            preview,
            fkeys,
            status_bar: Rect::new(8, 536, 812, 557),
        }
    }

    pub fn pane(&self, side: PaneSide) -> &PaneLayout {
        match side {
            PaneSide::Left => &self.left,
            PaneSide::Right => &self.right,
        }
    }

    pub fn hit_test(&self, x: i32, y: i32, has_filter: bool) -> Option<HitTarget> {
        // Toolbar buttons
        if self.btn_home.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::GoHome));
        }
        if self.btn_work.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::GoWork));
        }
        if self.btn_docs.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::GoDocs));
        }
        if self.btn_apps.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::GoApps));
        }
        if has_filter && self.filter_clear.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::ClearFilter));
        }
        if self.filter_box.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::FocusFilter));
        }
        if self.btn_swap.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::SwapPanes));
        }
        if self.btn_sync.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::SyncPanes));
        }
        if self.btn_hidden.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::ToggleHidden));
        }
        if self.btn_preview.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::TogglePreview));
        }
        if self.btn_refresh.contains_point(x, y) {
            return Some(HitTarget::Toolbar(ToolbarAction::Refresh));
        }

        // Dual panes
        for (side, pane) in [(PaneSide::Left, &self.left), (PaneSide::Right, &self.right)] {
            if !pane.frame.contains_point(x, y) {
                continue;
            }
            if pane.up_btn.contains_point(x, y) {
                return Some(HitTarget::PaneUp(side));
            }
            if pane.eq_btn.contains_point(x, y) {
                return Some(HitTarget::PaneEqual(side));
            }
            if pane.col_name.contains_point(x, y) {
                return Some(HitTarget::PaneSort(side, SortColumn::Name));
            }
            if pane.col_ext.contains_point(x, y) {
                return Some(HitTarget::PaneSort(side, SortColumn::Ext));
            }
            if pane.col_size.contains_point(x, y) {
                return Some(HitTarget::PaneSort(side, SortColumn::Size));
            }
            if pane.list_rect.contains_point(x, y) {
                let rel_y = y - pane.list_rect.top;
                if rel_y >= 0 {
                    let row = (rel_y / ROW_H) as usize;
                    if row < pane.visible_rows {
                        return Some(HitTarget::PaneRow(side, row));
                    }
                }
            }
            return Some(HitTarget::PaneBody(side));
        }

        // Quick Preview panel
        if let Some(prev) = &self.preview {
            if prev.inspect_btn.contains_point(x, y) {
                return Some(HitTarget::Preview(PreviewAction::Inspect));
            }
            if prev.copy_path_btn.contains_point(x, y) {
                return Some(HitTarget::Preview(PreviewAction::CopyPath));
            }
            if prev.mode_text_btn.contains_point(x, y) {
                return Some(HitTarget::Preview(PreviewAction::ModeText));
            }
            if prev.mode_hex_btn.contains_point(x, y) {
                return Some(HitTarget::Preview(PreviewAction::ModeHex));
            }
        }

        // F-Key bar
        for &(act, rect) in &self.fkeys {
            if rect.contains_point(x, y) {
                return Some(HitTarget::FKey(act));
            }
        }

        None
    }
}

fn compute_pane(x: i32, y: i32, w: i32, h: i32) -> PaneLayout {
    let frame = Rect::from_xywh(x, y, w, h);
    let header = Rect::from_xywh(x, y, w, PANE_HEADER_H);
    let badge = Rect::from_xywh(x + 6, y + 4, 20, 18);
    let up_btn = Rect::from_xywh(frame.right - 60, y + 3, 27, 20);
    let eq_btn = Rect::from_xywh(frame.right - 30, y + 3, 25, 20);
    let path_text = Rect::new(x + 30, y + 4, up_btn.left - 4, y + 22);

    let col_y = header.bottom;
    let col_bar = Rect::from_xywh(x, col_y, w, PANE_COL_H);
    let col_name = Rect::from_xywh(x + 1, col_y, 240, PANE_COL_H);
    let col_ext = Rect::from_xywh(x + 241, col_y, 62, PANE_COL_H);
    let col_size = Rect::from_xywh(x + 303, col_y, w - 313, PANE_COL_H);

    let list_top = col_bar.bottom;
    let footer_top = frame.bottom - PANE_FOOTER_H;
    let list_h = (footer_top - list_top).max(ROW_H);
    let list_rect = Rect::new(x + 1, list_top, frame.right - 10, footer_top);
    let scrollbar = Rect::new(frame.right - 9, list_top + 2, frame.right - 2, footer_top - 2);
    let footer = Rect::new(x + 1, footer_top, frame.right - 1, frame.bottom - 1);
    let visible_rows = (list_h / ROW_H).max(1) as usize;

    PaneLayout {
        frame,
        header,
        badge,
        path_text,
        up_btn,
        eq_btn,
        col_bar,
        col_name,
        col_ext,
        col_size,
        list_rect,
        scrollbar,
        footer,
        visible_rows,
    }
}

pub fn viewer_modal_layout() -> ViewerModalLayout {
    let card = Rect::from_xywh(54, 62, 712, 438);
    let header = Rect::from_xywh(card.left, card.top, card.width(), 34);
    let btn_text = Rect::from_xywh(card.right - 256, card.top + 6, 54, 22);
    let btn_hex = Rect::from_xywh(card.right - 198, card.top + 6, 50, 22);
    let btn_copy = Rect::from_xywh(card.right - 144, card.top + 6, 68, 22);
    let btn_close = Rect::from_xywh(card.right - 72, card.top + 6, 62, 22);
    let footer = Rect::new(card.left, card.bottom - 26, card.right, card.bottom);
    let body = Rect::new(card.left + 8, header.bottom + 6, card.right - 8, footer.top - 4);
    let visible_lines = ((body.height()) / 18).max(1) as usize;
    ViewerModalLayout {
        card,
        header,
        btn_text,
        btn_hex,
        btn_copy,
        btn_close,
        body,
        footer,
        visible_lines,
    }
}

pub fn editor_modal_layout() -> EditorModalLayout {
    let card = Rect::from_xywh(64, 66, 692, 430);
    let header = Rect::from_xywh(card.left, card.top, card.width(), 34);
    let footer = Rect::new(card.left, card.bottom - 40, card.right, card.bottom);
    let body = Rect::new(card.left + 10, header.bottom + 8, card.right - 10, footer.top - 8);
    let btn_cancel = Rect::from_xywh(card.right - 102, footer.top + 8, 90, 24);
    let btn_save = Rect::from_xywh(btn_cancel.left - 102, footer.top + 8, 94, 24);
    let visible_lines = ((body.height() - 8) / 18).max(1) as usize;
    EditorModalLayout {
        card,
        header,
        body,
        footer,
        btn_save,
        btn_cancel,
        visible_lines,
    }
}

pub fn dialog_modal_layout() -> DialogModalLayout {
    let card = Rect::from_xywh(170, 174, 480, 186);
    let header = Rect::from_xywh(card.left, card.top, card.width(), 34);
    let input = Rect::from_xywh(card.left + 18, card.top + 86, card.width() - 36, 30);
    let btn_cancel = Rect::from_xywh(card.right - 106, card.bottom - 40, 88, 26);
    let btn_ok = Rect::from_xywh(btn_cancel.left - 110, card.bottom - 40, 100, 26);
    DialogModalLayout {
        card,
        header,
        input,
        btn_ok,
        btn_cancel,
    }
}

pub fn hit_test_viewer(x: i32, y: i32) -> ModalHit {
    let vl = viewer_modal_layout();
    if vl.btn_text.contains_point(x, y) {
        ModalHit::ViewerModeText
    } else if vl.btn_hex.contains_point(x, y) {
        ModalHit::ViewerModeHex
    } else if vl.btn_copy.contains_point(x, y) {
        ModalHit::ViewerCopy
    } else if vl.btn_close.contains_point(x, y) || !vl.card.contains_point(x, y) {
        ModalHit::ViewerClose
    } else {
        ModalHit::Backdrop
    }
}

pub fn hit_test_editor(x: i32, y: i32) -> ModalHit {
    let el = editor_modal_layout();
    if el.btn_save.contains_point(x, y) {
        ModalHit::EditorSave
    } else if el.btn_cancel.contains_point(x, y) {
        ModalHit::EditorCancel
    } else {
        ModalHit::Backdrop
    }
}

pub fn hit_test_dialog(x: i32, y: i32) -> ModalHit {
    let dl = dialog_modal_layout();
    if dl.btn_ok.contains_point(x, y) {
        ModalHit::ConfirmOk
    } else if dl.btn_cancel.contains_point(x, y) || !dl.card.contains_point(x, y) {
        ModalHit::ConfirmCancel
    } else if dl.input.contains_point(x, y) {
        ModalHit::InputField
    } else {
        ModalHit::Backdrop
    }
}
