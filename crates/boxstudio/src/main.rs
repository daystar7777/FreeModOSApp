//! BoxStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! guided VM profile manager & QCOW2/FAT32/MBR/GPT/ELF64/FMPK binary image inspector.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

extern crate alloc;

mod engine;
mod export;
mod inspector;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, CURSOR_ARROW, CURSOR_HAND, CURSOR_IBEAM, KEY_FLAG_DOWN, MK_LBUTTON,
        MOD_ALT, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN, POINTER_KIND_MOVE, POINTER_KIND_UP,
        POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP,
        WS_VISIBLE,
    };

    use crate::engine::{
        now_ms, AppTab, BoxStudioState, ExportKind, FocusField, HitTarget, WIN_H, WIN_W, WIN_X,
        WIN_Y,
    };
    use crate::semantic::{self, SemanticEffects, NID_APP_CTL};
    use crate::ui::{self, PointerUi};

    fn log_exit(state: &mut BoxStudioState, client: &mut GuiClient, wid: u32, reason: &str) {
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
            "boxstudio",
            reason,
        );
        let _ = state.sem_log.flush_to_os(client, wid);
    }

    fn copy_to_clipboard(client: &mut GuiClient, text: &str) {
        if client.clipboard_set_text(text).is_err() {
            let _ = uitk::clipboard::fs_set_text(text);
        }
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
                HitTarget::InputName
                | HitTarget::InputImagePath
                | HitTarget::InputSharedFolder
                | HitTarget::InputScanDir,
            ) => CURSOR_IBEAM,
            Some(_) => CURSOR_HAND,
            None => CURSOR_ARROW,
        }
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        state: &BoxStudioState,
        ptr: PointerUi,
    ) {
        {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, font, state, ptr, win.active);
        }
        let _ = client.commit_full(win);
    }

    fn apply_hit(
        client: &mut GuiClient,
        state: &mut BoxStudioState,
        fs: &mut NativeFs,
        hit: HitTarget,
    ) {
        let ts = now_ms();
        match hit {
            HitTarget::Tab(t) => {
                state.tab = t;
                state.focus = FocusField::None;
                let nid = match t {
                    AppTab::Profiles => semantic::ID_TAB_PROFILES,
                    AppTab::Inspector => semantic::ID_TAB_INSPECTOR,
                    AppTab::Preview => semantic::ID_TAB_PREVIEW,
                };
                state.sem_log.log_human(ts, nid, "tab", t.title(), "click");
            }
            HitTarget::Export(k) => {
                let nid = match k {
                    ExportKind::Json => semantic::ID_BTN_EXPORT_JSON,
                    ExportKind::QemuSh => semantic::ID_BTN_EXPORT_SH,
                    ExportKind::AuditMd => semantic::ID_BTN_EXPORT_MD,
                    ExportKind::AuditPdf => semantic::ID_BTN_EXPORT_PDF,
                };
                state.sem_log.log_human(ts, nid, "export", "toolbar", "click");
                let _ = state.export_artifact(fs, k);
            }
            HitTarget::NewProfile => {
                state.create_profile_from_tier(crate::model::VmTier::Custom);
                let nm = state.active_profile().name.clone();
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_NEW_PROFILE, "profile.new", &nm, "click");
            }
            HitTarget::CloneProfile => {
                state.clone_selected_profile();
                let nm = state.active_profile().name.clone();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_CLONE_PROFILE,
                    "profile.clone",
                    &nm,
                    "click",
                );
            }
            HitTarget::DeleteProfile => {
                let ok = state.delete_selected_profile();
                if ok {
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_DELETE_PROFILE,
                        "profile.delete",
                        "profile",
                        &format!("remaining={}", state.profiles.len()),
                    );
                }
            }
            HitTarget::ProfileRow(idx) => {
                if state.select_profile(idx) {
                    let nm = state.active_profile().name.clone();
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_LIST_PROFILES,
                        "profile.select",
                        &nm,
                        &format!("idx={idx}"),
                    );
                }
            }
            HitTarget::WizardTemplate(tier) => {
                state.create_profile_from_tier(tier);
                state.tab = AppTab::Profiles;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_WIZARD_CONSOLE,
                    "wizard.create",
                    tier.label(),
                    "click",
                );
            }
            HitTarget::QuickScanHome => {
                state.tab = AppTab::Inspector;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_QUICK_SCAN,
                    "scan",
                    &state.scan_dir.clone(),
                    "quick_scan",
                );
                state.scan_directory(fs);
            }
            HitTarget::QuickSample(s) => {
                state.inspect_sample(s);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_SAMPLE_QCOW2,
                    "inspect.sample",
                    s.label(),
                    "click",
                );
            }
            HitTarget::InputName => {
                state.focus = FocusField::ProfileName;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_INPUT_NAME, "focus", "VM Profile Name", "edit");
            }
            HitTarget::DiskFormatBtn => {
                state.cycle_disk_format();
                let lbl = state.active_profile().disk_format.label();
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_DISK_FORMAT,
                    "format",
                    "disk_format",
                    lbl,
                );
            }
            HitTarget::InputImagePath => {
                state.focus = FocusField::ImagePath;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_INPUT_IMAGE_PATH,
                    "focus",
                    "Disk Image Path",
                    "edit",
                );
            }
            HitTarget::InputSharedFolder => {
                state.focus = FocusField::SharedFolder;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_INPUT_SHARED_FOLDER,
                    "focus",
                    "Shared Folder Path",
                    "edit",
                );
            }
            HitTarget::VcpuDec => {
                state.adjust_vcpus(-1);
                let v = state.active_profile().vcpus;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_VCPU, "vcpu", "adjust", &format!("{v}"));
            }
            HitTarget::VcpuInc => {
                state.adjust_vcpus(1);
                let v = state.active_profile().vcpus;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_VCPU, "vcpu", "adjust", &format!("{v}"));
            }
            HitTarget::VcpuPreset(v) => {
                state.set_vcpus(v);
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_VCPU, "vcpu", "preset", &format!("{v}"));
            }
            HitTarget::RamDec => {
                state.adjust_ram(-64);
                let v = state.active_profile().ram_mib;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_RAM, "ram", "adjust", &format!("{v}"));
            }
            HitTarget::RamInc => {
                state.adjust_ram(64);
                let v = state.active_profile().ram_mib;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_RAM, "ram", "adjust", &format!("{v}"));
            }
            HitTarget::RamPreset(v) => {
                state.set_ram(v);
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_RAM, "ram", "preset", &format!("{v}"));
            }
            HitTarget::DiskDec => {
                state.adjust_disk(-64);
                let v = state.active_profile().disk_mib;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_DISK, "disk", "adjust", &format!("{v}"));
            }
            HitTarget::DiskInc => {
                state.adjust_disk(64);
                let v = state.active_profile().disk_mib;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_DISK, "disk", "adjust", &format!("{v}"));
            }
            HitTarget::DiskPreset(v) => {
                state.set_disk(v);
                state
                    .sem_log
                    .log_human(ts, semantic::ID_VAL_DISK, "disk", "preset", &format!("{v}"));
            }
            HitTarget::TierSelect(t) => {
                state.set_tier(t);
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_TIER_SLIM, "tier", t.as_str(), t.label());
            }
            HitTarget::DisplaySelect(d) => {
                state.set_display(d);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_DISP_VIRTIO,
                    "display",
                    d.as_str(),
                    d.label(),
                );
            }
            HitTarget::NetworkSelect(n) => {
                state.set_network(n);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_NET_NAT,
                    "network",
                    n.as_str(),
                    n.label(),
                );
            }
            HitTarget::BootSelect(b) => {
                state.set_boot_mode(b);
                state
                    .sem_log
                    .log_human(ts, semantic::ID_BTN_BOOT_UEFI, "boot", b.as_str(), b.label());
            }
            HitTarget::ToggleVirtioBlk => {
                state.toggle_virtio_blk();
                let on = state.active_profile().virtio_blk;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_CHK_VIRTIO_BLK,
                    "toggle",
                    "virtio-blk",
                    if on { "on" } else { "off" },
                );
            }
            HitTarget::ToggleShared9p => {
                state.toggle_shared_folder();
                let on = state.active_profile().shared_folder_enabled;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_CHK_SHARED_9P,
                    "toggle",
                    "shared-9p",
                    if on { "on" } else { "off" },
                );
            }
            HitTarget::ToggleSerialMcp => {
                state.toggle_serial_mcp();
                let on = state.active_profile().serial_mcp;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_CHK_SERIAL_MCP,
                    "toggle",
                    "serial-mcp",
                    if on { "on" } else { "off" },
                );
            }
            HitTarget::OpenPreviewBtn => {
                state.tab = AppTab::Preview;
                state.preview_mode = crate::engine::PreviewMode::QemuScript;
                state.preview_scroll = 0;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_OPEN_PREVIEW,
                    "preview",
                    "QEMU Launch .sh",
                    "open",
                );
            }
            HitTarget::InputScanDir => {
                state.focus = FocusField::ScanDir;
                state.sem_log.log_human(
                    ts,
                    semantic::ID_INPUT_SCAN_DIR,
                    "focus",
                    "Scan Directory Path",
                    "edit",
                );
            }
            HitTarget::RunScanBtn => {
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_RUN_SCAN,
                    "scan",
                    &state.scan_dir.clone(),
                    "click",
                );
                state.scan_directory(fs);
            }
            HitTarget::ImportJsonBtn => {
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_IMPORT_JSON,
                    "import.json",
                    "profile",
                    "click",
                );
                state.import_selected_box_json(fs);
            }
            HitTarget::FilesScrollUp => {
                state.scroll_files(-3);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_SCROLL_FILES,
                    "files.scroll",
                    "up",
                    &format!("pos={}", state.file_scroll),
                );
            }
            HitTarget::FilesScrollDown => {
                state.scroll_files(3);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_SCROLL_FILES,
                    "files.scroll",
                    "down",
                    &format!("pos={}", state.file_scroll),
                );
            }
            HitTarget::FileRow(idx) => {
                state.sem_log.log_human(
                    ts,
                    semantic::ID_SCROLL_FILES,
                    "inspect.file",
                    "file_row",
                    &format!("idx={idx}"),
                );
                state.select_scanned_file(fs, idx);
            }
            HitTarget::PreviewModeBtn(m) => {
                state.preview_mode = m;
                state.preview_scroll = 0;
                state
                    .sem_log
                    .log_human(ts, semantic::ID_DOC_PREVIEW, "preview", m.label(), "click");
            }
            HitTarget::CopyPreviewBtn => {
                let txt = state.active_preview_text();
                copy_to_clipboard(client, &txt);
                state.set_status(format!("Copied {} bytes to clipboard", txt.len()), false);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_BTN_COPY_PREVIEW,
                    "preview.copy",
                    state.preview_mode.label(),
                    &format!("{} B", txt.len()),
                );
            }
            HitTarget::PreviewScrollUp => {
                state.scroll_preview(-4);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_DOC_PREVIEW,
                    "preview.scroll",
                    "up",
                    &format!("pos={}", state.preview_scroll),
                );
            }
            HitTarget::PreviewScrollDown => {
                state.scroll_preview(4);
                state.sem_log.log_human(
                    ts,
                    semantic::ID_DOC_PREVIEW,
                    "preview.scroll",
                    "down",
                    &format!("pos={}", state.preview_scroll),
                );
            }
        }
    }

    fn handle_key(
        client: &mut GuiClient,
        state: &mut BoxStudioState,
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

        let ts = now_ms();
        if ctrl {
            match vk {
                0x53 => {
                    // Ctrl+S -> Export .box.json
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_EXPORT_JSON, "shortcut", "Ctrl+S", "export json");
                    let _ = state.export_artifact(fs, ExportKind::Json);
                    return true;
                }
                0x45 => {
                    // Ctrl+E -> Export QEMU .sh
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_EXPORT_SH, "shortcut", "Ctrl+E", "export sh");
                    let _ = state.export_artifact(fs, ExportKind::QemuSh);
                    return true;
                }
                0x50 => {
                    // Ctrl+P -> Export Audit PDF
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_EXPORT_PDF, "shortcut", "Ctrl+P", "export pdf");
                    let _ = state.export_artifact(fs, ExportKind::AuditPdf);
                    return true;
                }
                0x4D => {
                    // Ctrl+M -> Export Audit Markdown
                    state
                        .sem_log
                        .log_human(ts, semantic::ID_BTN_EXPORT_MD, "shortcut", "Ctrl+M", "export md");
                    let _ = state.export_artifact(fs, ExportKind::AuditMd);
                    return true;
                }
                0x43 => {
                    // Ctrl+C -> Copy preview
                    let txt = state.active_preview_text();
                    copy_to_clipboard(client, &txt);
                    state.set_status(format!("Copied {} bytes to clipboard", txt.len()), false);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_COPY_PREVIEW,
                        "shortcut",
                        "Ctrl+C",
                        &format!("{} B", txt.len()),
                    );
                    return true;
                }
                0x4E => {
                    // Ctrl+N -> New profile
                    state.create_profile_from_tier(crate::model::VmTier::Custom);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_NEW_PROFILE,
                        "shortcut",
                        "Ctrl+N",
                        "new profile",
                    );
                    return true;
                }
                0x44 => {
                    // Ctrl+D -> Clone profile
                    state.clone_selected_profile();
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_CLONE_PROFILE,
                        "shortcut",
                        "Ctrl+D",
                        "clone profile",
                    );
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            VK_ESCAPE => {
                if state.focus != FocusField::None {
                    state.focus = FocusField::None;
                    state
                        .sem_log
                        .log_human(ts, NID_APP_CTL, "key.escape", "focus", "cleared");
                    return true;
                }
                false
            }
            VK_TAB => {
                state.tab = if shift { state.tab.prev() } else { state.tab.next() };
                state.focus = FocusField::None;
                state
                    .sem_log
                    .log_human(ts, NID_APP_CTL, "key.tab", state.tab.title(), "switch");
                true
            }
            VK_BACK if state.focus != FocusField::None => {
                let changed = state.edit_focused_backspace();
                if changed {
                    state.sem_log.log_human(ts, NID_APP_CTL, "edit.text", "field", "backspace");
                }
                changed
            }
            VK_RETURN => {
                if state.focus == FocusField::ScanDir {
                    state.scan_directory(fs);
                    state.focus = FocusField::None;
                    return true;
                }
                if state.focus != FocusField::None {
                    state.focus = FocusField::None;
                    state
                        .sem_log
                        .log_human(ts, NID_APP_CTL, "edit.commit", "field", "enter");
                    return true;
                }
                false
            }
            VK_UP if state.focus == FocusField::None => match state.tab {
                AppTab::Profiles => {
                    if state.selected_profile > 0 {
                        state.select_profile(state.selected_profile - 1);
                        state.sem_log.log_human(
                            ts,
                            semantic::ID_LIST_PROFILES,
                            "key.up",
                            "profiles",
                            &format!("idx={}", state.selected_profile),
                        );
                        true
                    } else {
                        false
                    }
                }
                AppTab::Inspector => {
                    state.scroll_files(-1);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_SCROLL_FILES,
                        "key.up",
                        "files",
                        &format!("pos={}", state.file_scroll),
                    );
                    true
                }
                AppTab::Preview => {
                    state.scroll_preview(-2);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_DOC_PREVIEW,
                        "key.up",
                        "preview",
                        &format!("pos={}", state.preview_scroll),
                    );
                    true
                }
            },
            VK_DOWN if state.focus == FocusField::None => match state.tab {
                AppTab::Profiles => {
                    if state.selected_profile + 1 < state.profiles.len() {
                        state.select_profile(state.selected_profile + 1);
                        state.sem_log.log_human(
                            ts,
                            semantic::ID_LIST_PROFILES,
                            "key.down",
                            "profiles",
                            &format!("idx={}", state.selected_profile),
                        );
                        true
                    } else {
                        false
                    }
                }
                AppTab::Inspector => {
                    state.scroll_files(1);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_SCROLL_FILES,
                        "key.down",
                        "files",
                        &format!("pos={}", state.file_scroll),
                    );
                    true
                }
                AppTab::Preview => {
                    state.scroll_preview(2);
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_DOC_PREVIEW,
                        "key.down",
                        "preview",
                        &format!("pos={}", state.preview_scroll),
                    );
                    true
                }
            },
            VK_DELETE if state.focus == FocusField::None && state.tab == AppTab::Profiles => {
                let ok = state.delete_selected_profile();
                if ok {
                    state.sem_log.log_human(
                        ts,
                        semantic::ID_BTN_DELETE_PROFILE,
                        "key.delete",
                        "profile",
                        &format!("remaining={}", state.profiles.len()),
                    );
                }
                ok
            }
            _ => {
                if state.focus != FocusField::None {
                    if let Some(ch) = decode_printable(vk, mods, input) {
                        let changed = state.edit_focused_push(ch);
                        if changed {
                            state.sem_log.log_human(ts, NID_APP_CTL, "edit.text", "field", "char");
                        }
                        return changed;
                    }
                }
                false
            }
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W as usize * WIN_H as usize * 4) + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W as u32,
            WIN_H as u32,
            WS_VISIBLE,
            0,
            "BoxStudio Pro",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let mut fs = NativeFs::new();
        // Heap-allocate app state to keep bare-metal stack frame minimal (< 4 KiB of 64 KiB limit).
        let mut state = Box::new(BoxStudioState::new());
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
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ptr = PointerUi::default();
                            drag_win = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let act_id = act.act_id;
                        let pre_tree = semantic::build_semantic_tree(&state);
                        let mut eff = SemanticEffects::default();
                        let mut log_for_dispatch = core::mem::replace(
                            &mut state.sem_log,
                            SemanticLogger::new("boxstudio"),
                        );
                        let mutated = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                semantic::handle_semantic_act(&mut state, nid, action, &mut eff)
                            },
                        );
                        let inner_logs =
                            core::mem::replace(&mut state.sem_log, log_for_dispatch);
                        for e in inner_logs.entries() {
                            state.sem_log.record(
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
                        if eff.scan_home {
                            state.scan_directory(&fs);
                        }
                        if let Some(idx) = eff.inspect_file_idx {
                            state.select_scanned_file(&fs, idx);
                        }
                        if eff.import_json {
                            state.import_selected_box_json(&fs);
                        }
                        if let Some(kind) = eff.export {
                            let _ = state.export_artifact(&mut fs, kind);
                        }
                        if eff.copy_preview {
                            let txt = state.active_preview_text();
                            copy_to_clipboard(&mut client, &txt);
                            state.set_status(format!("Copied {} bytes to clipboard", txt.len()), false);
                        }
                        let _ = state.sem_log.flush_to_os(&mut client, win.wid);
                        if mutated {
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut state, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= handle_key(&mut client, &mut state, &mut fs, k.vk, k.modifiers, k.input);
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
                            if hit.is_none() {
                                state.focus = FocusField::None;
                                if win.is_in_titlebar(p.x, p.y) {
                                    drag_win = Some((p.x, p.y));
                                }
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
                                let cur = state.hit_test(p.x, p.y);
                                ptr.hover = cur;
                                if cur == Some(target) {
                                    apply_hit(&mut client, &mut state, &mut fs, target);
                                }
                                redraw = true;
                            }
                            drag_win = None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 { -2 } else if p.wheel < 0 { 2 } else { 0 };
                            if step != 0 {
                                let ts = now_ms();
                                match state.tab {
                                    AppTab::Inspector => {
                                        state.scroll_files(step);
                                        state.sem_log.log_human(
                                            ts,
                                            semantic::ID_SCROLL_FILES,
                                            "wheel.scroll",
                                            "files",
                                            &format!("delta={step}"),
                                        );
                                    }
                                    AppTab::Preview => {
                                        state.scroll_preview(step * 2);
                                        state.sem_log.log_human(
                                            ts,
                                            semantic::ID_DOC_PREVIEW,
                                            "wheel.scroll",
                                            "preview",
                                            &format!("delta={}", step * 2),
                                        );
                                    }
                                    AppTab::Profiles => {
                                        state.scroll_profiles(if step > 0 { 1 } else { -1 });
                                        state.sem_log.log_human(
                                            ts,
                                            semantic::ID_LIST_PROFILES,
                                            "wheel.scroll",
                                            "profiles",
                                            &format!("pos={}", state.profile_scroll),
                                        );
                                    }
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
fn main() {}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use app_semantic::{SemanticAction, SemanticOutcome, ST_INTERACTIVE};
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{AppTab, BoxStudioState, ExportKind, PreviewMode, WIN_H, WIN_W};
    use crate::export::{
        export_audit_markdown, export_audit_pdf, export_profile_json, export_qemu_script,
        parse_profile_json,
    };
    use crate::inspector::{
        inspect_bytes, make_sample_elf64, make_sample_fat32, make_sample_fmpk, make_sample_gpt_mbr,
        make_sample_qcow2, parse_elf64, parse_fat32_vbr, parse_fmpk, parse_gpt, parse_mbr,
        parse_qcow2, ImageKind, SampleKind,
    };
    use crate::model::{
        validate_profile, BootMode, DiskFormat, DisplayMode, NetworkMode, ValidationSeverity,
        VmProfile, VmTier,
    };
    use crate::semantic::{self, SemanticEffects};

    #[test]
    fn qcow2_binary_header_parsing() {
        let raw = make_sample_qcow2();
        let q = parse_qcow2(&raw).expect("valid QCOW2 header");
        assert_eq!(q.version, 3);
        assert_eq!(q.cluster_bits, 16);
        assert_eq!(q.cluster_size, 65_536);
        assert_eq!(q.virtual_size_bytes, 512 * 1024 * 1024);
        assert_eq!(q.backing_file.as_deref(), Some("base/freemodos-slim-v05.qcow2"));
        assert_eq!(q.nb_snapshots, 2);

        let rep = inspect_bytes("/home/dev.qcow2", &raw, raw.len() as u64);
        assert_eq!(rep.kind, ImageKind::Qcow2);
        assert!(rep.headline.contains("QCOW2 v3"));
        assert!(parse_qcow2(b"NOT_QCOW2").is_none());
    }

    #[test]
    fn fat32_vbr_bpb_binary_parsing() {
        let raw = make_sample_fat32();
        let fat = parse_fat32_vbr(&raw).expect("valid FAT32 VBR");
        assert_eq!(fat.oem_name, "FREEMOD5");
        assert_eq!(fat.bytes_per_sector, 512);
        assert_eq!(fat.sectors_per_cluster, 8);
        assert_eq!(fat.volume_label, "FREEMODOS");
        assert_eq!(fat.fs_type, "FAT32");
        assert_eq!(fat.total_mib, 160);
        assert_eq!(fat.boot_sig, 0xAA55);

        let rep = inspect_bytes("/home/freemodos-slim.img", &raw, raw.len() as u64);
        assert_eq!(rep.kind, ImageKind::Fat32Vbr);
        assert!(rep.headline.contains("160 MiB"));
    }

    #[test]
    fn gpt_and_mbr_partition_table_parsing() {
        let raw = make_sample_gpt_mbr();
        let gpt = parse_gpt(&raw).expect("valid GPT disk");
        assert_eq!(gpt.revision, 0x0001_0000);
        assert_eq!(gpt.partitions.len(), 2);
        assert_eq!(gpt.partitions[0].name, "FREEMODOS-ESP");
        assert_eq!(gpt.partitions[0].type_name, "EFI System (ESP)");
        assert_eq!(gpt.partitions[1].name, "FREEMODOS-HOME");
        assert!(gpt.protective_mbr.is_some());

        // Standalone MBR disk (no GPT at LBA 1)
        let mut mbr_only = vec![0u8; 512];
        mbr_only[440..444].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        mbr_only[446] = 0x80; // bootable
        mbr_only[446 + 4] = 0x0C; // FAT32 LBA
        mbr_only[446 + 8..446 + 12].copy_from_slice(&2048u32.to_le_bytes());
        mbr_only[446 + 12..446 + 16].copy_from_slice(&(40 * 2048u32).to_le_bytes());
        mbr_only[510] = 0x55;
        mbr_only[511] = 0xAA;

        let mbr = parse_mbr(&mbr_only).expect("valid MBR");
        assert_eq!(mbr.partitions.len(), 1);
        assert!(mbr.partitions[0].bootable);
        assert_eq!(mbr.partitions[0].part_type, 0x0C);
        assert_eq!(mbr.partitions[0].size_mib, 40);
        let rep = inspect_bytes("/home/mbr.img", &mbr_only, 512);
        assert_eq!(rep.kind, ImageKind::MbrDisk);
    }

    #[test]
    fn elf64_header_and_phdrs_parsing() {
        let raw = make_sample_elf64();
        let elf = parse_elf64(&raw).expect("valid ELF64");
        assert_eq!(elf.class_bits, 64);
        assert!(elf.is_little_endian);
        assert_eq!(elf.e_machine, 0x3E);
        assert_eq!(elf.machine_name, "x86_64 (AMD64)");
        assert_eq!(elf.entry_point, 0x0040_1000);
        assert_eq!(elf.phnum, 2);
        assert_eq!(elf.phdrs.len(), 2);
        assert_eq!(elf.phdrs[0].type_name, "PT_LOAD");

        let rep = inspect_bytes("/home/kernel.elf", &raw, raw.len() as u64);
        assert_eq!(rep.kind, ImageKind::Elf64);
        assert!(rep.headline.contains("x86_64"));
    }

    #[test]
    fn fmpk_package_header_and_manifest_parsing() {
        let raw = make_sample_fmpk();
        let fmp = parse_fmpk(&raw).expect("valid FMPK");
        assert_eq!(fmp.format_version, 1);
        assert_eq!(fmp.file_count, 1);
        assert_eq!(fmp.pkg_id, "boxstudio");
        assert_eq!(fmp.pkg_version, "0.1.0");
        assert_eq!(fmp.pkg_entry, "bin/boxstudio.elf");
        assert_eq!(fmp.files.len(), 1);
        assert_eq!(fmp.files[0].path, "bin/boxstudio.elf");

        let rep = inspect_bytes("/home/boxstudio-0.1.0.fmp", &raw, raw.len() as u64);
        assert_eq!(rep.kind, ImageKind::FmpkPackage);
        assert!(rep.headline.contains("boxstudio"));
    }

    #[test]
    fn three_tier_ram_and_disk_feasibility_validation() {
        // Official presets must all be bootable and PASS
        for preset in VmProfile::official_presets() {
            let r = validate_profile(&preset);
            assert!(r.is_bootable(), "Preset {} should be bootable", preset.name);
            assert_eq!(r.severity, ValidationSeverity::Ok, "Preset {} had {:?}", preset.name, r.items);
        }

        // Console < 152 MiB RAM triggers BLOCKED / Error
        let mut console = VmProfile::template_for_tier(VmTier::Console);
        console.ram_mib = 128;
        let rc = validate_profile(&console);
        assert_eq!(rc.severity, ValidationSeverity::Error);
        assert!(!rc.is_bootable());
        assert!(rc.items.iter().any(|it| it.code == "CONSOLE_RAM_LOW"));

        // Slim < 192 MiB RAM triggers BLOCKED / Error
        let mut slim = VmProfile::template_for_tier(VmTier::Slim);
        slim.ram_mib = 160;
        let rs = validate_profile(&slim);
        assert_eq!(rs.severity, ValidationSeverity::Error);
        assert!(rs.items.iter().any(|it| it.code == "SLIM_RAM_LOW"));

        // Slim with Headless display triggers Warning
        let mut slim_headless = VmProfile::template_for_tier(VmTier::Slim);
        slim_headless.display = DisplayMode::Headless;
        let rsh = validate_profile(&slim_headless);
        assert_eq!(rsh.severity, ValidationSeverity::Warning);
        assert!(rsh.items.iter().any(|it| it.code == "SLIM_DISPLAY"));

        // Full < 1024 MiB RAM or < 512 MiB disk triggers Error
        let mut full = VmProfile::template_for_tier(VmTier::Full);
        full.ram_mib = 512;
        full.disk_mib = 256;
        let rf = validate_profile(&full);
        assert_eq!(rf.severity, ValidationSeverity::Error);
        assert!(rf.items.iter().any(|it| it.code == "FULL_RAM_LOW"));
        assert!(rf.items.iter().any(|it| it.code == "FULL_DISK_LOW"));
    }

    #[test]
    fn qemu_launch_script_and_box_json_roundtrip() {
        let mut slim = VmProfile::template_for_tier(VmTier::Slim);
        slim.name = String::from("Slim QA \"Quoted\" Guest");
        slim.vcpus = 4;
        slim.ram_mib = 512;
        slim.disk_mib = 160;
        slim.disk_format = DiskFormat::Fat32;
        slim.display = DisplayMode::VirtioGpu;
        slim.network = NetworkMode::IsolatedNat;
        slim.boot_mode = BootMode::UefiOvmf;

        // .box.json round-trip
        let json = export_profile_json(&slim);
        assert!(json.contains("\"schema\": \"boxstudio.vm-profile.v1\""));
        let decoded = parse_profile_json(&json).expect("round-trip parse .box.json");
        assert_eq!(decoded, slim);

        // QEMU launch script flags
        let sh = export_qemu_script(&slim);
        assert!(sh.starts_with("#!/usr/bin/env bash\n"));
        assert!(sh.contains("-smp 4"));
        assert!(sh.contains("-m 512M"));
        assert!(sh.contains("-drive if=virtio,file='/home/images/freemodos-slim.img',format=raw"));
        assert!(sh.contains("-netdev user,id=net0,restrict=on"));
        assert!(sh.contains("-device virtio-gpu-pci"));
        assert!(sh.contains("OVMF_CODE"));

        // Console headless direct kernel + Offline network checks
        let mut console = VmProfile::template_for_tier(VmTier::Console);
        console.network = NetworkMode::Offline;
        let sh_c = export_qemu_script(&console);
        assert!(sh_c.contains("-kernel"));
        assert!(sh_c.contains("-display none"));
        assert!(sh_c.contains("-nic none"));
        assert!(sh_c.contains("-serial mon:stdio"));
    }

    #[test]
    fn markdown_and_pdf_audit_export_plus_interop_artifacts() {
        let slim = VmProfile::template_for_tier(VmTier::Slim);
        let qcow = make_sample_qcow2();
        let insp = inspect_bytes("/home/images/dev-sandbox.qcow2", &qcow, qcow.len() as u64);

        let md = export_audit_markdown(&slim, Some(&insp));
        assert!(md.contains("# BoxStudio Pro"));
        assert!(md.contains("FreeModOS Slim GUI (Default)"));
        assert!(md.contains("QCOW2 v3"));
        assert!(md.contains("qemu-system-x86_64"));

        let pdf = export_audit_pdf(&slim, Some(&insp));
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(pdf.len() > 800);

        // Also write verified interop artifacts to /tmp/fmos_interop_v05/boxstudio/
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v05/boxstudio");
        std::fs::create_dir_all(out_dir).expect("create interop output dir");
        std::fs::write(out_dir.join("profile.box.json"), export_profile_json(&slim))
            .expect("write profile.box.json");
        std::fs::write(out_dir.join("launch_slim.sh"), export_qemu_script(&slim))
            .expect("write launch_slim.sh");
        std::fs::write(out_dir.join("audit.md"), &md).expect("write audit.md");
        std::fs::write(out_dir.join("audit.pdf"), &pdf).expect("write audit.pdf");
    }

    #[test]
    fn fs_backend_scan_inspect_import_and_export_flow() {
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/images/slim.img", &make_sample_fat32());
        fs.insert_file("/home/images/sandbox.qcow2", &make_sample_qcow2());
        fs.insert_file("/home/apps/boxstudio.fmp", &make_sample_fmpk());

        let mut st = BoxStudioState::new();
        let n = st.scan_directory(&fs);
        assert_eq!(n, 3);
        assert!(st.inspection.is_some());

        // Export all 4 formats via FsBackend into /home/.appdata/boxstudio
        let p_json = st.export_artifact(&mut fs, ExportKind::Json).expect("export json");
        let p_sh = st.export_artifact(&mut fs, ExportKind::QemuSh).expect("export sh");
        let p_md = st.export_artifact(&mut fs, ExportKind::AuditMd).expect("export md");
        let p_pdf = st.export_artifact(&mut fs, ExportKind::AuditPdf).expect("export pdf");
        assert!(p_json.ends_with(".box.json"));
        assert!(p_sh.ends_with(".sh"));
        assert!(p_md.ends_with(".md"));
        assert!(p_pdf.ends_with(".pdf"));
        assert!(fs.read_file(&p_pdf, 64).unwrap().starts_with(b"%PDF-1.4\n"));

        // Re-scan and import exported .box.json
        st.scan_directory(&fs);
        let before = st.profiles.len();
        assert!(st.import_selected_box_json(&fs));
        assert_eq!(st.profiles.len(), before + 1);
    }

    #[test]
    fn semantic_tree_38_plus_controls_and_full_action_routing() {
        let mut st = BoxStudioState::new();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            interactive_count >= 38,
            "Expected >= 38 interactive semantic controls, found {interactive_count}"
        );

        // Route semantic actions across profile creation, resource tweaks, tier/display/net/boot, inspector, preview, exports
        let mut eff = SemanticEffects::default();
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_WIZARD_CONSOLE, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.profiles.len(), 5);
        assert_eq!(st.active_profile().tier, VmTier::Console);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_VAL_RAM, SemanticAction::SetValue("384"), &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().ram_mib, 384);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_VCPU_INC, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().vcpus, 3);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_TIER_SLIM, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().tier, VmTier::Slim);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_DISP_VIRTIO, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_NET_SLIRP, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_BOOT_UEFI, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_CHK_SHARED_9P, SemanticAction::Toggle, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_EXPORT_SH, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(eff.export, Some(ExportKind::QemuSh));

        // Switch to Inspector & inspect all 5 samples -> validate tree
        for (nid, sample) in [
            (semantic::ID_BTN_SAMPLE_QCOW2, SampleKind::Qcow2),
            (semantic::ID_BTN_SAMPLE_FAT32, SampleKind::Fat32),
            (semantic::ID_BTN_SAMPLE_GPT, SampleKind::GptMbr),
            (semantic::ID_BTN_SAMPLE_ELF64, SampleKind::Elf64),
            (semantic::ID_BTN_SAMPLE_FMPK, SampleKind::Fmpk),
        ] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, nid, SemanticAction::Invoke, &mut eff),
                SemanticOutcome::Ok
            );
            assert_eq!(st.tab, AppTab::Inspector);
            assert_eq!(st.active_sample, Some(sample));
            semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W, WIN_H);
        }

        // Switch to Preview tab and cycle modes -> validate tree
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_TAB_PREVIEW, SemanticAction::Select, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Preview);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_PREV_JSON, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.preview_mode, PreviewMode::JsonProfile);
        semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W, WIN_H);

        assert_eq!(
            semantic::handle_semantic_act(&mut st, semantic::ID_BTN_PREV_MD, SemanticAction::Invoke, &mut eff),
            SemanticOutcome::Ok
        );
        assert_eq!(st.preview_mode, PreviewMode::MarkdownAudit);
        semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_sliders_and_scroll() {
        use app_semantic::{Role, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

        let mut st = BoxStudioState::new();
        let tree = semantic::build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let ctl = tree.find(semantic::NID_APP_CTL).expect("NID_APP_CTL present");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(tree.find(semantic::ID_VAL_VCPU).unwrap().role, Role::Slider);
        assert_ne!(tree.find(semantic::ID_VAL_RAM).unwrap().states & CAP_ADJUST, 0);
        assert_eq!(tree.find(semantic::ID_LIST_PROFILES).unwrap().role, Role::ScrollArea);
        assert_ne!(tree.find(semantic::ID_LIST_PROFILES).unwrap().states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(semantic::ID_PROFILE_ROW_BASE).unwrap().parent_id,
            semantic::ID_LIST_PROFILES
        );

        let mut eff = SemanticEffects::default();

        // SetValue fallback on NID_APP_CTL routes identically to Command
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::NID_APP_CTL,
                SemanticAction::SetValue("profile.new console"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.profiles.len(), 5);
        assert_eq!(st.active_profile().tier, VmTier::Console);

        // Slider Adjust actions on vCPU, RAM, Disk
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_VAL_VCPU,
                SemanticAction::Adjust("+2"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().vcpus, 4);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_VAL_RAM,
                SemanticAction::Adjust("inc"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().ram_mib, 320);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_VAL_DISK,
                SemanticAction::Adjust("=256"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().disk_mib, 256);

        // Command surface coverage across all features
        for cmd in [
            "profile.name \"QA Sandbox\"",
            "profile.image /home/images/qa.qcow2",
            "profile.shared /home/qa-share",
            "vcpu +2",
            "ram =1024",
            "disk +128",
            "format qcow2",
            "tier custom",
            "display vga",
            "network user-slirp",
            "boot uefi-ovmf",
            "toggle virtio-blk off",
            "toggle shared-9p on",
            "toggle serial-mcp toggle",
            "validate",
            "profile.clone",
            "profile.scroll bottom",
            "profile.scroll top",
            "profile.select 0",
            "profile.delete",
            "tab inspector",
            "scan dir=/home/images",
            "inspect.sample elf64",
            "files.scroll top",
            "import.json",
            "preview qemu",
            "preview.scroll down",
            "preview.scroll top",
            "preview.copy",
            "export pdf",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    semantic::NID_APP_CTL,
                    SemanticAction::Command(cmd),
                    &mut eff
                ),
                SemanticOutcome::Ok,
                "Command failed: {cmd}"
            );
        }
        assert!(eff.scan_home);
        assert!(eff.import_json);
        assert!(eff.copy_preview);
        assert_eq!(eff.export, Some(ExportKind::AuditPdf));

        // Direct Scroll actions on ScrollArea and Document
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_LIST_PROFILES,
                SemanticAction::Scroll("down"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_DOC_PREVIEW,
                SemanticAction::Scroll("down"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_TAB_INSPECTOR,
                SemanticAction::Focus,
                &mut eff
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                semantic::ID_SCROLL_FILES,
                SemanticAction::Scroll("top"),
                &mut eff
            ),
            SemanticOutcome::Ok
        );

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "vcpu nope", "tier bogus", "export docx", "inspect.sample iso"] {
            assert_eq!(
                semantic::handle_semantic_act(
                    &mut st,
                    semantic::NID_APP_CTL,
                    SemanticAction::Command(bad),
                    &mut eff
                ),
                SemanticOutcome::Unsupported,
                "Expected Unsupported for {bad}"
            );
        }

        semantic::build_semantic_tree(&st).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        };

        let mut st = BoxStudioState::new();
        assert!(
            st.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "app.start lifecycle event must be logged on init"
        );

        let tree = semantic::build_semantic_tree(&st);
        let mut logger = SemanticLogger::new("boxstudio");
        let mut eff = SemanticEffects::default();
        let out = dispatch_action_logged(
            semantic::NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("ram =1024")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act, &mut eff),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.active_profile().ram_mib, 1024);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "BoxStudio Pro Control");

        assert_logger_bounded_and_redacted(&mut st.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        use app_semantic::SCHEMA_JSON_MAX;

        let st = BoxStudioState::new();
        let generated = semantic::schema_json(&st);
        assert!(
            generated.len() <= SCHEMA_JSON_MAX,
            "boxstudio schema exceeded 8 KiB: {} bytes",
            generated.len()
        );
        assert!(generated.contains("\"app_id\":\"boxstudio\""));
        for cmd in semantic::COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                generated.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, generated,
            "checked-in semantic.schema.json must match semantic::schema_json(&BoxStudioState::new())"
        );
    }

    #[test]
    fn pixel_hit_testing_and_text_editing_controls() {
        use crate::engine::{layout, FocusField, HitTarget};
        let mut st = BoxStudioState::new();
        assert_eq!(st.hit_test(layout::BTN_VCPU_INC.left + 4, layout::BTN_VCPU_INC.top + 4), Some(HitTarget::VcpuInc));
        assert_eq!(st.hit_test(layout::INPUT_NAME.left + 8, layout::INPUT_NAME.top + 8), Some(HitTarget::InputName));
        assert_eq!(st.hit_test(layout::BTN_QUICK_SCAN.left + 8, layout::BTN_QUICK_SCAN.top + 8), Some(HitTarget::QuickScanHome));

        st.focus = FocusField::ProfileName;
        let orig_len = st.active_profile().name.len();
        assert!(st.edit_focused_push('!'));
        assert_eq!(st.active_profile().name.len(), orig_len + 1);
        assert!(st.edit_focused_backspace());
        assert_eq!(st.active_profile().name.len(), orig_len);
    }

    #[test]
    fn real_compiled_elf64_and_fmpk_self_inspection() {
        let elf_path = std::path::Path::new(
            "/Users/exa/work/FreeModOS/appstore-apps/target-build/boxstudio/x86_64-unknown-none/release/boxstudio",
        );
        if elf_path.exists() {
            let raw = std::fs::read(elf_path).expect("read compiled boxstudio ELF");
            let head = &raw[..raw.len().min(65_536)];
            let rep = inspect_bytes("bin/boxstudio.elf", head, raw.len() as u64);
            assert_eq!(rep.kind, ImageKind::Elf64);
            if let crate::inspector::ParsedImage::Elf64(info) = rep.parsed {
                assert_eq!(info.class_bits, 64);
                assert_eq!(info.e_machine, 0x3E);
                assert!(info.phnum >= 1);
            } else {
                panic!("Expected Elf64 parsed variant");
            }
        }
        for ver in ["0.1.1", "0.1.0"] {
            let fmp_name = format!("boxstudio-{ver}.fmp");
            let fmp_path = std::path::Path::new(
                "/Users/exa/work/FreeModOS/appstore-apps/dist/boxstudio",
            )
            .join(&fmp_name);
            if fmp_path.exists() {
                let raw = std::fs::read(&fmp_path).expect("read packaged boxstudio .fmp");
                let head = &raw[..raw.len().min(65_536)];
                let rep = inspect_bytes(&fmp_name, head, raw.len() as u64);
                assert_eq!(rep.kind, ImageKind::FmpkPackage);
                if let crate::inspector::ParsedImage::Fmpk(info) = rep.parsed {
                    assert_eq!(info.pkg_id, "boxstudio");
                    assert_eq!(info.pkg_version, ver);
                    assert_eq!(info.pkg_entry, "bin/boxstudio.elf");
                    assert_eq!(info.file_count, 1);
                } else {
                    panic!("Expected Fmpk parsed variant");
                }
            }
        }
    }

    #[test]
    fn hex_preview_8_bytes_per_row_and_soft_wrap_preview_never_clip() {
        let qcow = make_sample_qcow2();
        let hex_lines = crate::inspector::format_hex_preview(&qcow, 64);
        assert_eq!(hex_lines.len(), 8);
        assert_eq!(hex_lines[0], "0000: 51 46 49 FB 00 00 00 03 |QFI.....|");
        for line in &hex_lines {
            assert_eq!(line.len(), 40, "8-byte hex+ASCII row should be 40 chars: {line}");
        }

        let slim = VmProfile::template_for_tier(VmTier::Slim);
        let script = export_qemu_script(&slim);
        let max_cols = crate::engine::PREVIEW_WRAP_COLS;
        assert_eq!(max_cols, 74);
        let wrapped = crate::engine::wrap_preview_lines(&script, max_cols);
        assert!(wrapped.len() > script.lines().count(), "Long QEMU lines should wrap");
        assert!(wrapped.iter().any(|r| r.line_no.is_none()), "Continuation rows omit line numbers");
        for row in &wrapped {
            assert!(
                row.text.chars().count() <= max_cols,
                "Wrapped row exceeded {max_cols} cols: {}",
                row.text
            );
        }
        let rejoined: String = wrapped.iter().map(|r| r.text.trim()).collect::<Vec<_>>().join(" ");
        assert!(rejoined.contains("OVMF_CODE.fd"));
    }
}
