//! MediaPlay Studio (`mediaplay`) — Native FreeModOS uitk Rust mpv-style media workbench.
//!
//! Features:
//! - Audio/video/image playlist management with drag-scrubbing timeline and chapter markers
//! - Synced SubRip (.srt) subtitle inspector, live inline editor, global/cue timing sync, and export
//! - Playback speed (0.50x..2.00x), Repeat Off/One/All, A-B loop, frame stepping, volume/mute, OSD
//! - Live procedural visual frame preview + local PPM/BMP frame rendering + `/home` media scanner
//! - Safe session/playlist/SRT persistence under `/home/.appdata/mediaplay/`

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

extern crate alloc;

mod engine;
mod layout;
#[cfg(target_os = "none")]
mod render;
mod semantic;

#[cfg(target_os = "none")]
mod app {
    use abi::{DirEntryEx, Errno, O_CREAT, O_DIRECTORY, O_RDONLY, O_TRUNC, O_WRONLY, WAIT_INFINITE};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;
    use app_semantic::{
        dispatch_semantic_act_logged, LogActor, LogKind, LogLevel, SemanticLogger,
    };
    use gui_core::Font8x16;
    use uitk::{vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::{io, syscall};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP, WS_VISIBLE,
    };

    use crate::engine::{now_ms, EditFocus, PlayerState};
    use crate::layout::{HitTarget, InspectorTab, Layout, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::render::{self, UiInteract};
    use crate::semantic::{
        self, SemanticEffect, NID_APP_CTL, NODE_ACTIVE_LIST, NODE_BTN_AB, NODE_BTN_CH_ADD,
        NODE_BTN_CH_APPLY, NODE_BTN_CH_DEL, NODE_BTN_FRAME_BACK, NODE_BTN_FRAME_FWD,
        NODE_BTN_LOOP, NODE_BTN_NEXT_CH, NODE_BTN_NEXT_TRACK, NODE_BTN_OSD, NODE_BTN_PLAY_PAUSE,
        NODE_BTN_PL_ADD, NODE_BTN_PL_DEL, NODE_BTN_PL_DOWN, NODE_BTN_PL_UP, NODE_BTN_PREV_CH,
        NODE_BTN_PREV_TRACK, NODE_BTN_SAVE, NODE_BTN_SCAN, NODE_BTN_SEEK_BACK, NODE_BTN_SEEK_FWD,
        NODE_BTN_SPEED, NODE_BTN_SUB_ADD, NODE_BTN_SUB_DEL, NODE_BTN_SUB_DELAY_MINUS,
        NODE_BTN_SUB_DELAY_PLUS, NODE_BTN_SUB_EXPORT, NODE_BTN_SUB_E_MINUS, NODE_BTN_SUB_E_PLUS,
        NODE_BTN_SUB_SHIFT_BACK, NODE_BTN_SUB_SHIFT_FWD, NODE_BTN_SUB_SYNC, NODE_BTN_SUB_S_MINUS,
        NODE_BTN_SUB_S_PLUS, NODE_CHK_CAPTIONS, NODE_CHK_MUTE, NODE_CHK_PL_SHUFFLE,
        NODE_CH_NAME_INPUT, NODE_CH_ROW_BASE, NODE_PL_ROW_BASE, NODE_SCRUBBER, NODE_SUB_ROW_BASE,
        NODE_SUB_TEXT_INPUT, NODE_TAB_CHAPTERS, NODE_TAB_PLAYLIST, NODE_TAB_SUBTITLES,
        NODE_VOLUME_BAR,
    };

    const APPDATA_ROOT: &str = "/home/.appdata";
    const APPDATA_DIR: &str = "/home/.appdata/mediaplay";
    const STATE_PATH: &str = "/home/.appdata/mediaplay/state.dat";
    const PLAYLIST_PATH: &str = "/home/.appdata/mediaplay/playlist.m3u";
    const ACTIVE_SRT_PATH: &str = "/home/.appdata/mediaplay/active.srt";
    const MAX_READ_BYTES: usize = 512 * 1024;
    const FRAME_PACE_NS: u64 = 80_000_000; // ~12.5 fps when playing (smooth & QEMU-friendly)

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        None,
        Window(i32, i32),
        Scrub,
        Volume,
    }

    fn log_exit(st: &mut PlayerState, client: &mut GuiClient, wid: u32, reason: &str) {
        st.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::Human,
            false,
            true,
            "app.exit",
            "mediaplay",
            reason,
        );
        let _ = st.sem_log.flush_to_os(client, wid);
    }

    fn ensure_appdata_dir() -> bool {
        let _ = syscall::mkdir(APPDATA_ROOT.as_bytes());
        match syscall::mkdir(APPDATA_DIR.as_bytes()) {
            Ok(()) | Err(Errno::EEXIST) => true,
            Err(_) => false,
        }
    }

    fn read_file_bounded(path: &str, max_bytes: usize) -> Option<Vec<u8>> {
        let fd = syscall::open(path.as_bytes(), O_RDONLY).ok()?;
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match syscall::read(fd, &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        let _ = syscall::close(fd);
                        return None;
                    }
                    out.extend_from_slice(&buf[..n]);
                }
                Err(_) => {
                    let _ = syscall::close(fd);
                    return None;
                }
            }
        }
        let _ = syscall::close(fd);
        Some(out)
    }

    fn write_file_safe(path: &str, data: &[u8]) -> bool {
        let Ok(fd) = syscall::open(path.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC) else {
            return false;
        };
        let ok = io::write_all(fd, data).is_ok();
        let _ = syscall::close(fd);
        ok
    }

    fn load_saved_session(st: &mut PlayerState) {
        let ts = now_ms();
        let mut loaded_any = false;
        if let Some(raw) = read_file_bounded(PLAYLIST_PATH, 128 * 1024) {
            if st.ingest_local_file(PLAYLIST_PATH, Some(&raw)) {
                loaded_any = true;
            }
        }
        if let Some(raw) = read_file_bounded(STATE_PATH, 64 * 1024) {
            if let Ok(text) = core::str::from_utf8(&raw) {
                st.apply_saved_state(text);
                loaded_any = true;
            }
        }
        if let Some(raw) = read_file_bounded(ACTIVE_SRT_PATH, 128 * 1024) {
            if st.ingest_local_file(ACTIVE_SRT_PATH, Some(&raw)) {
                loaded_any = true;
            }
        }
        if loaded_any {
            st.sem_log.log_file(
                ts,
                LogActor::App,
                "session.load",
                APPDATA_DIR,
                &format!("{} tracks", st.items.len()),
            );
        }
        st.dirty = false;
    }

    fn save_session(st: &mut PlayerState, actor: LogActor) {
        let ts = now_ms();
        if !ensure_appdata_dir() {
            st.status_msg = String::from("Could not create /home/.appdata/mediaplay");
            st.sem_log
                .log_error(ts, NODE_BTN_SAVE, "session.save", APPDATA_DIR, "mkdir failed");
            return;
        }
        let state_txt = st.serialize_state();
        let m3u_txt = st.export_playlist_m3u();
        let srt_txt = st.export_active_srt();
        let ok1 = write_file_safe(STATE_PATH, state_txt.as_bytes());
        let ok2 = write_file_safe(PLAYLIST_PATH, m3u_txt.as_bytes());
        let ok3 = write_file_safe(ACTIVE_SRT_PATH, srt_txt.as_bytes());
        if ok1 && ok2 && ok3 {
            st.dirty = false;
            st.status_msg =
                String::from("Saved session, playlist.m3u & active.srt to /home/.appdata/mediaplay");
            st.sem_log.log_file(
                ts,
                actor,
                "session.save",
                APPDATA_DIR,
                &format!("{} tracks", st.items.len()),
            );
        } else {
            st.status_msg = String::from("Partial save warning (check /home write permissions)");
            st.sem_log
                .log_error(ts, NODE_BTN_SAVE, "session.save", APPDATA_DIR, "partial write failure");
        }
    }

    fn persist_session_quiet(st: &mut PlayerState) {
        if !st.dirty || !ensure_appdata_dir() {
            return;
        }
        let state_txt = st.serialize_state();
        let m3u_txt = st.export_playlist_m3u();
        let srt_txt = st.export_active_srt();
        if write_file_safe(STATE_PATH, state_txt.as_bytes())
            && write_file_safe(PLAYLIST_PATH, m3u_txt.as_bytes())
            && write_file_safe(ACTIVE_SRT_PATH, srt_txt.as_bytes())
        {
            st.dirty = false;
        }
    }

    fn export_active_srt_file(st: &mut PlayerState, actor: LogActor) {
        let ts = now_ms();
        if !ensure_appdata_dir() {
            st.status_msg = String::from("Cannot access /home/.appdata/mediaplay");
            st.sem_log
                .log_error(ts, NODE_BTN_SUB_EXPORT, "srt.export", APPDATA_DIR, "mkdir failed");
            return;
        }
        let Some((slug, cue_count)) = st.current().map(|c| (c.slug(), c.subtitles.len())) else {
            return;
        };
        let path = format!("{APPDATA_DIR}/{slug}.srt");
        let srt = st.export_active_srt();
        if write_file_safe(&path, srt.as_bytes()) {
            let _ = write_file_safe(ACTIVE_SRT_PATH, srt.as_bytes());
            st.dirty = false;
            st.status_msg = format!("Exported {cue_count} cues -> {path}");
            st.sem_log.log_file(
                ts,
                actor,
                "srt.export",
                &path,
                &format!("{cue_count} cues {}B", srt.len()),
            );
        } else {
            st.status_msg = format!("Failed to write {path}");
            st.sem_log
                .log_error(ts, NODE_BTN_SUB_EXPORT, "srt.export", &path, "write failed");
        }
    }

    fn scan_home_media(st: &mut PlayerState, actor: LogActor) {
        let ts = now_ms();
        let dirs = [
            "/home",
            "/home/media",
            "/home/Documents",
            "/home/Downloads",
            APPDATA_DIR,
        ];
        let mut added = 0usize;
        let mut scanned_dirs = 0usize;

        for dir in dirs {
            let Ok(fd) = syscall::open(dir.as_bytes(), O_RDONLY | O_DIRECTORY) else {
                continue;
            };
            scanned_dirs += 1;
            let mut ent = DirEntryEx::EMPTY;
            for _ in 0..64 {
                match syscall::readdir_ex(fd, &mut ent) {
                    Ok(true) => {
                        if ent.is_dir != 0 {
                            continue;
                        }
                        let Ok(name) = core::str::from_utf8(ent.name_bytes()) else {
                            continue;
                        };
                        if name == "." || name == ".." || name.starts_with('.') {
                            continue;
                        }
                        let lower = name.to_ascii_lowercase();
                        let wants_read = lower.ends_with(".srt")
                            || lower.ends_with(".m3u")
                            || lower.ends_with(".m3u8")
                            || lower.ends_with(".ppm")
                            || lower.ends_with(".bmp");
                        let is_media = wants_read
                            || lower.ends_with(".mkv")
                            || lower.ends_with(".mp4")
                            || lower.ends_with(".webm")
                            || lower.ends_with(".avi")
                            || lower.ends_with(".fmv")
                            || lower.ends_with(".wav")
                            || lower.ends_with(".flac")
                            || lower.ends_with(".mp3")
                            || lower.ends_with(".ogg")
                            || lower.ends_with(".opus");
                        if !is_media {
                            continue;
                        }
                        let full = format!("{dir}/{name}");
                        let bytes = if wants_read {
                            read_file_bounded(&full, MAX_READ_BYTES)
                        } else {
                            None
                        };
                        if st.ingest_local_file(&full, bytes.as_deref()) {
                            added += 1;
                        }
                    }
                    _ => break,
                }
            }
            let _ = syscall::close(fd);
        }

        if added > 0 {
            st.dirty = true;
            st.status_msg = format!(
                "Scanned {scanned_dirs} /home folders • imported {added} media/SRT items"
            );
        } else {
            st.status_msg = format!(
                "Scanned {scanned_dirs} /home folders • playlist up to date ({} tracks)",
                st.items.len()
            );
        }
        st.sem_log.log_file(
            ts,
            actor,
            "media.scan",
            "/home",
            &format!("dirs={scanned_dirs} added={added}"),
        );
    }

    fn hit_now(lo: &Layout, st: &PlayerState, x: i32, y: i32) -> Option<HitTarget> {
        let sub_cnt = st.current().map(|c| c.subtitles.len()).unwrap_or(0);
        let ch_cnt = st.current().map(|c| c.chapters.len()).unwrap_or(0);
        lo.hit_test(
            x,
            y,
            st.tab,
            st.items.len(),
            st.pl_scroll,
            sub_cnt,
            st.sub_scroll,
            ch_cnt,
            st.ch_scroll,
        )
    }

    fn activate_target(st: &mut PlayerState, target: HitTarget, last_tick_ns: &mut u64) {
        let ts = now_ms();
        match target {
            HitTarget::BtnScanHome => {
                scan_home_media(st, LogActor::Human);
                st.sem_log
                    .log_human(ts, NODE_BTN_SCAN, "scan", "Home Media", "ok");
            }
            HitTarget::BtnOsd => {
                st.cycle_osd();
                let d = format!("level={}", st.osd_level);
                st.sem_log.log_human(ts, NODE_BTN_OSD, "osd", "OSD", &d);
            }
            HitTarget::BtnSubToggle | HitTarget::BtnSubToggleSmall => {
                st.toggle_subtitles();
                st.sem_log.log_human(
                    ts,
                    NODE_CHK_CAPTIONS,
                    "sub.toggle",
                    "Captions",
                    if st.subtitles_enabled { "on" } else { "off" },
                );
            }
            HitTarget::BtnSave => save_session(st, LogActor::Human),

            HitTarget::Viewport | HitTarget::BtnPlayPause => {
                st.edit_focus = EditFocus::None;
                st.toggle_play();
                *last_tick_ns = syscall::clock_ns();
                let title = String::from(st.current_title());
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_PLAY_PAUSE,
                    if st.playing { "play" } else { "pause" },
                    "Transport",
                    &title,
                );
            }
            HitTarget::Scrubber | HitTarget::VolumeBar => {}

            HitTarget::BtnPrevTrack => {
                st.prev_track();
                let title = String::from(st.current_title());
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_PREV_TRACK,
                    "track.prev",
                    "Playlist",
                    &title,
                );
            }
            HitTarget::BtnSeekBack => {
                st.seek_rel(-10_000);
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_BTN_SEEK_BACK, "seek", "Timeline", &d);
            }
            HitTarget::BtnSeekFwd => {
                st.seek_rel(10_000);
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_BTN_SEEK_FWD, "seek", "Timeline", &d);
            }
            HitTarget::BtnNextTrack => {
                st.next_track();
                let title = String::from(st.current_title());
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_NEXT_TRACK,
                    "track.next",
                    "Playlist",
                    &title,
                );
            }
            HitTarget::BtnPrevChapter => {
                st.prev_chapter();
                let d = format!("ch={}", st.selected_chapter);
                st.sem_log
                    .log_human(ts, NODE_BTN_PREV_CH, "chapter.prev", "Chapters", &d);
            }
            HitTarget::BtnNextChapter => {
                st.next_chapter();
                let d = format!("ch={}", st.selected_chapter);
                st.sem_log
                    .log_human(ts, NODE_BTN_NEXT_CH, "chapter.next", "Chapters", &d);
            }
            HitTarget::BtnSpeed => {
                st.cycle_speed();
                let d = st.speed_label();
                st.sem_log
                    .log_human(ts, NODE_BTN_SPEED, "speed", "Playback Speed", d);
            }
            HitTarget::BtnLoopMode => {
                st.cycle_loop_mode();
                let d = st.loop_mode.label();
                st.sem_log
                    .log_human(ts, NODE_BTN_LOOP, "loop", "Loop Mode", d);
            }
            HitTarget::BtnAbLoop => {
                st.cycle_ab_loop();
                let d = st.status_msg.clone();
                st.sem_log.log_human(ts, NODE_BTN_AB, "ab", "A-B Loop", &d);
            }

            HitTarget::BtnMute => {
                st.toggle_mute();
                st.sem_log.log_human(
                    ts,
                    NODE_CHK_MUTE,
                    "mute",
                    "Mute Audio",
                    if st.muted { "on" } else { "off" },
                );
            }
            HitTarget::BtnFrameBack => {
                st.frame_step(false);
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_BTN_FRAME_BACK, "frame.prev", "Viewport", &d);
            }
            HitTarget::BtnFrameFwd => {
                st.frame_step(true);
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_BTN_FRAME_FWD, "frame.next", "Viewport", &d);
            }
            HitTarget::BtnSubDelayMinus => {
                st.adjust_sub_delay(-100);
                let d = format!("{:+}ms", st.sub_delay_ms);
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_SUB_DELAY_MINUS,
                    "sub.delay",
                    "Subtitle Delay",
                    &d,
                );
            }
            HitTarget::BtnSubDelayPlus => {
                st.adjust_sub_delay(100);
                let d = format!("{:+}ms", st.sub_delay_ms);
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_SUB_DELAY_PLUS,
                    "sub.delay",
                    "Subtitle Delay",
                    &d,
                );
            }

            HitTarget::TabPlaylist => {
                st.switch_tab(InspectorTab::Playlist);
                st.sem_log
                    .log_human(ts, NODE_TAB_PLAYLIST, "tab", "Playlist", "select");
            }
            HitTarget::TabSubtitles => {
                st.switch_tab(InspectorTab::Subtitles);
                st.sem_log
                    .log_human(ts, NODE_TAB_SUBTITLES, "tab", "Subtitles", "select");
            }
            HitTarget::TabChapters => {
                st.switch_tab(InspectorTab::Chapters);
                st.sem_log
                    .log_human(ts, NODE_TAB_CHAPTERS, "tab", "Chapters", "select");
            }

            HitTarget::BtnPlAddDemo => {
                st.add_sample_item();
                let d = format!("tracks={}", st.items.len());
                st.sem_log
                    .log_human(ts, NODE_BTN_PL_ADD, "track.add", "Playlist", &d);
            }
            HitTarget::BtnPlUp => {
                st.move_active_track(true);
                let d = format!("idx={}", st.active_idx);
                st.sem_log
                    .log_human(ts, NODE_BTN_PL_UP, "track.up", "Playlist", &d);
            }
            HitTarget::BtnPlDown => {
                st.move_active_track(false);
                let d = format!("idx={}", st.active_idx);
                st.sem_log
                    .log_human(ts, NODE_BTN_PL_DOWN, "track.down", "Playlist", &d);
            }
            HitTarget::BtnPlRemove => {
                st.remove_active_track();
                let d = format!("tracks={}", st.items.len());
                st.sem_log
                    .log_human(ts, NODE_BTN_PL_DEL, "track.remove", "Playlist", &d);
            }
            HitTarget::BtnPlShuffle => {
                st.toggle_shuffle();
                st.sem_log.log_human(
                    ts,
                    NODE_CHK_PL_SHUFFLE,
                    "shuffle",
                    "Playlist",
                    if st.shuffle { "on" } else { "off" },
                );
            }
            HitTarget::PlaylistRow(idx) => {
                st.select_track(idx);
                let title = String::from(st.current_title());
                let d = format!("idx={}", idx);
                st.sem_log.log_human(
                    ts,
                    NODE_PL_ROW_BASE + idx.saturating_sub(st.pl_scroll) as u32,
                    "track.select",
                    &title,
                    &d,
                );
            }

            HitTarget::BtnSubAddCue => {
                st.add_cue_at_playhead();
                let d = format!("cue={}", st.selected_cue);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_ADD, "sub.add", "Subtitles", &d);
            }
            HitTarget::BtnSubDelCue => {
                st.delete_selected_cue();
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_DEL, "sub.delete", "Subtitles", "ok");
            }
            HitTarget::BtnSubShiftBack => {
                st.shift_all_cues(-500);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_SHIFT_BACK, "sub.shift", "Subtitles", "-500ms");
            }
            HitTarget::BtnSubShiftFwd => {
                st.shift_all_cues(500);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_SHIFT_FWD, "sub.shift", "Subtitles", "+500ms");
            }
            HitTarget::BtnSubExport => export_active_srt_file(st, LogActor::Human),
            HitTarget::SubtitleRow(idx) => {
                st.select_cue(idx);
                let d = format!("cue={}", idx);
                st.sem_log.log_human(
                    ts,
                    NODE_SUB_ROW_BASE + idx.saturating_sub(st.sub_scroll) as u32,
                    "sub.select",
                    "Subtitles",
                    &d,
                );
            }
            HitTarget::BtnSubStartMinus => {
                st.nudge_selected_cue(-500, 0);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_S_MINUS, "sub.nudge", "Cue Start", "-500ms");
            }
            HitTarget::BtnSubStartPlus => {
                st.nudge_selected_cue(500, 0);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_S_PLUS, "sub.nudge", "Cue Start", "+500ms");
            }
            HitTarget::BtnSubEndMinus => {
                st.nudge_selected_cue(0, -500);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_E_MINUS, "sub.nudge", "Cue End", "-500ms");
            }
            HitTarget::BtnSubEndPlus => {
                st.nudge_selected_cue(0, 500);
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_E_PLUS, "sub.nudge", "Cue End", "+500ms");
            }
            HitTarget::BtnSubSyncNow => {
                st.sync_selected_cue_to_playhead();
                st.sem_log
                    .log_human(ts, NODE_BTN_SUB_SYNC, "sub.sync", "Subtitles", "playhead");
            }
            HitTarget::SubTextInput => {
                st.focus_edit(EditFocus::SubtitleText);
                st.sem_log
                    .log_human(ts, NODE_SUB_TEXT_INPUT, "focus", "SRT Cue Text Editor", "edit");
            }

            HitTarget::BtnChAddHere => {
                st.add_chapter_at_playhead();
                let d = format!("ch={}", st.selected_chapter);
                st.sem_log
                    .log_human(ts, NODE_BTN_CH_ADD, "chapter.add", "Chapters", &d);
            }
            HitTarget::BtnChDel => {
                st.delete_selected_chapter();
                st.sem_log
                    .log_human(ts, NODE_BTN_CH_DEL, "chapter.delete", "Chapters", "ok");
            }
            HitTarget::ChapterRow(idx) => {
                st.jump_to_chapter(idx);
                let d = format!("ch={}", idx);
                st.sem_log.log_human(
                    ts,
                    NODE_CH_ROW_BASE + idx.saturating_sub(st.ch_scroll) as u32,
                    "chapter.select",
                    "Chapters",
                    &d,
                );
            }
            HitTarget::ChNameInput => {
                st.focus_edit(EditFocus::ChapterTitle);
                st.sem_log
                    .log_human(ts, NODE_CH_NAME_INPUT, "focus", "Chapter Title Editor", "edit");
            }
            HitTarget::BtnChApplyName => {
                st.apply_chapter_rename();
                let d = st.edit_buf.clone();
                st.sem_log
                    .log_human(ts, NODE_BTN_CH_APPLY, "chapter.rename", "Chapters", &d);
            }
        }
    }

    /// Returns `(redraw, quit)`.
    fn handle_key(
        st: &mut PlayerState,
        vk: u16,
        mods: u32,
        last_tick_ns: &mut u64,
    ) -> (bool, bool) {
        let ts = now_ms();
        if app_semantic::is_alt_f4(vk, mods) {
            return (false, true);
        }

        let ctrl = (mods & MOD_CTRL) != 0;
        let shift = (mods & MOD_SHIFT) != 0;

        if ctrl {
            if vk == b'S' as u16 {
                save_session(st, LogActor::Human);
                return (true, false);
            }
            if vk == b'E' as u16 {
                export_active_srt_file(st, LogActor::Human);
                return (true, false);
            }
            if vk == b'Q' as u16 {
                return (false, true);
            }
            if vk == b'U' as u16 && st.edit_focus != EditFocus::None {
                st.edit_clear();
                return (true, false);
            }
            return (false, false);
        }

        if vk == VK_TAB {
            st.cycle_tab_focus(shift);
            return (true, false);
        }

        if st.edit_focus != EditFocus::None {
            match vk {
                VK_ESCAPE => {
                    st.cancel_edit();
                    return (true, false);
                }
                VK_BACK => {
                    st.edit_backspace();
                    return (true, false);
                }
                VK_DELETE => {
                    st.edit_clear();
                    return (true, false);
                }
                VK_RETURN => {
                    let txt = st.edit_buf.clone();
                    if st.edit_focus == EditFocus::ChapterTitle {
                        st.apply_chapter_rename();
                        st.sem_log.log_human(
                            ts,
                            NODE_CH_NAME_INPUT,
                            "chapter.rename",
                            "Chapter Title Editor",
                            &txt,
                        );
                    } else {
                        st.edit_focus = EditFocus::None;
                        st.status_msg = String::from("Subtitle cue edit saved in memory");
                        st.sem_log.log_human(
                            ts,
                            NODE_SUB_TEXT_INPUT,
                            "sub.text",
                            "SRT Cue Text Editor",
                            &txt,
                        );
                    }
                    return (true, false);
                }
                _ => {
                    if let Some(ch) = vk_to_ascii(vk, mods) {
                        if (0x20..0x7F).contains(&ch) {
                            st.edit_push_char(ch as char);
                            return (true, false);
                        }
                    }
                    return (false, false);
                }
            }
        }

        match vk {
            VK_SPACE => {
                st.toggle_play();
                *last_tick_ns = syscall::clock_ns();
                let title = String::from(st.current_title());
                st.sem_log.log_human(
                    ts,
                    NODE_BTN_PLAY_PAUSE,
                    if st.playing { "key.play" } else { "key.pause" },
                    "Space",
                    &title,
                );
                (true, false)
            }
            VK_RETURN => {
                match st.tab {
                    InspectorTab::Playlist => {
                        st.toggle_play();
                        *last_tick_ns = syscall::clock_ns();
                    }
                    InspectorTab::Subtitles => st.focus_edit(EditFocus::SubtitleText),
                    InspectorTab::Chapters => st.focus_edit(EditFocus::ChapterTitle),
                }
                (true, false)
            }
            VK_LEFT => {
                st.seek_rel(if shift { -15_000 } else { -5_000 });
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_SCRUBBER, "key.seek", "Left", &d);
                (true, false)
            }
            VK_RIGHT => {
                st.seek_rel(if shift { 15_000 } else { 5_000 });
                let d = format!("{}ms", st.position_ms);
                st.sem_log
                    .log_human(ts, NODE_SCRUBBER, "key.seek", "Right", &d);
                (true, false)
            }
            VK_UP => {
                if shift {
                    st.adjust_volume(5);
                    let d = format!("{}%", st.volume);
                    st.sem_log
                        .log_human(ts, NODE_VOLUME_BAR, "key.volume", "Volume", &d);
                } else {
                    st.step_active_list(-1);
                }
                (true, false)
            }
            VK_DOWN => {
                if shift {
                    st.adjust_volume(-5);
                    let d = format!("{}%", st.volume);
                    st.sem_log
                        .log_human(ts, NODE_VOLUME_BAR, "key.volume", "Volume", &d);
                } else {
                    st.step_active_list(1);
                }
                (true, false)
            }
            VK_HOME => {
                st.seek_to(0);
                st.status_msg = String::from("Seek -> 00:00.0 (start)");
                st.sem_log
                    .log_human(ts, NODE_SCRUBBER, "key.seek", "Home", "0ms");
                (true, false)
            }
            VK_END => {
                if let Some(last_ch) = st.current().and_then(|c| c.chapters.len().checked_sub(1)) {
                    st.jump_to_chapter(last_ch);
                }
                (true, false)
            }
            VK_PRIOR => {
                st.prev_chapter();
                (true, false)
            }
            VK_NEXT => {
                st.next_chapter();
                (true, false)
            }
            VK_ESCAPE => (st.clear_or_escape(), false),
            _ => {
                let Some(ch) = vk_to_ascii(vk, mods) else {
                    return (false, false);
                };
                match ch {
                    b'm' | b'M' => {
                        st.toggle_mute();
                        st.sem_log.log_human(
                            ts,
                            NODE_CHK_MUTE,
                            "key.mute",
                            "Mute",
                            if st.muted { "on" } else { "off" },
                        );
                    }
                    b'v' | b'V' => {
                        st.toggle_subtitles();
                        st.sem_log.log_human(
                            ts,
                            NODE_CHK_CAPTIONS,
                            "key.sub",
                            "Captions",
                            if st.subtitles_enabled { "on" } else { "off" },
                        );
                    }
                    b'o' | b'O' => st.cycle_osd(),
                    b'l' | b'L' => st.cycle_loop_mode(),
                    b'a' | b'A' => st.cycle_ab_loop(),
                    b's' | b'S' => st.cycle_speed(),
                    b'n' | b'N' => st.next_track(),
                    b'p' | b'P' => st.prev_track(),
                    b'c' | b'C' => st.next_chapter(),
                    b'b' | b'B' => st.prev_chapter(),
                    b'z' | b'Z' => st.adjust_sub_delay(-100),
                    b'x' | b'X' => st.adjust_sub_delay(100),
                    b'+' | b'=' => {
                        st.adjust_volume(5);
                        let d = format!("{}%", st.volume);
                        st.sem_log
                            .log_human(ts, NODE_VOLUME_BAR, "key.volume", "Volume", &d);
                    }
                    b'-' => {
                        st.adjust_volume(-5);
                        let d = format!("{}%", st.volume);
                        st.sem_log
                            .log_human(ts, NODE_VOLUME_BAR, "key.volume", "Volume", &d);
                    }
                    b',' => st.frame_step(false),
                    b'.' => st.frame_step(true),
                    b'[' => st.step_speed(false),
                    b']' => st.step_speed(true),
                    b'1' => st.switch_tab(InspectorTab::Playlist),
                    b'2' => st.switch_tab(InspectorTab::Subtitles),
                    b'3' => st.switch_tab(InspectorTab::Chapters),
                    _ => return (false, false),
                }
                (true, false)
            }
        }
    }

    fn draw_frame(
        client: &mut GuiClient,
        win: &mut ShmWindow,
        font: &Font8x16<'_>,
        lo: &Layout,
        st: &PlayerState,
        ui: UiInteract,
    ) {
        let mut surf = client.surface_mut(win);
        render::paint(&mut surf, font, win.active, lo, st, ui);
        drop(surf);
        let _ = client.commit_full(win);
    }

    pub fn main(_args: &[u8]) -> i32 {
        let pool_bytes = (WIN_W as usize) * (WIN_H as usize) * 4 + 16_384;
        let Ok(mut client) = GuiClient::connect(CLIENT_FLAG_NONE, pool_bytes) else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "MediaPlay Studio",
        ) else {
            return 2;
        };

        let font = Font8x16::embedded();
        let lo = Layout::compute();
        let mut st = PlayerState::new();
        load_saved_session(&mut st);

        let mut ui = UiInteract::default();
        let mut drag = DragMode::None;
        let mut last_tick_ns = syscall::clock_ns();
        let mut semantic_hash: u64 = 0;
        let mut last_win_pos = (win.x, win.y);

        draw_frame(&mut client, &mut win, &font, &lo, &st, ui);
        semantic::build_semantic_tree(&lo, &st).commit_if_changed(
            &mut client,
            &win,
            &mut semantic_hash,
        );
        let _ = st.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;

            if st.playing {
                let now = syscall::clock_ns();
                let dt_ms = now.saturating_sub(last_tick_ns) / 1_000_000;
                if dt_ms >= 40 {
                    last_tick_ns = now;
                    redraw |= st.tick_ms(dt_ms.min(500));
                }
            }

            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        log_exit(&mut st, &mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            ui = UiInteract::default();
                            drag = DragMode::None;
                        }
                        redraw = true;
                    }
                    UiEvent::Key(k) if (k.flags & KEY_FLAG_DOWN) != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            log_exit(&mut st, &mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        let (r, quit) = handle_key(&mut st, k.vk, k.modifiers, &mut last_tick_ns);
                        if quit {
                            log_exit(&mut st, &mut client, win.wid, "ctrl_q");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= r;
                    }
                    UiEvent::SemanticAct(act) => {
                        let ts = now_ms();
                        let pre_tree = semantic::build_semantic_tree(&lo, &st);
                        let act_id = act.act_id;
                        let mut effect = SemanticEffect::None;
                        let mut log_for_dispatch =
                            core::mem::replace(&mut st.sem_log, SemanticLogger::new("mediaplay"));
                        let mutated = dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log_for_dispatch,
                            ts,
                            Some(&pre_tree),
                            |nid, action| {
                                let (outcome, eff) =
                                    semantic::handle_semantic_act_with_effect(&mut st, nid, action);
                                effect = eff;
                                outcome
                            },
                        );
                        let inner_logs = core::mem::replace(&mut st.sem_log, log_for_dispatch);
                        semantic::merge_semantic_log(&mut st.sem_log, &inner_logs, act_id);
                        if mutated {
                            match effect {
                                SemanticEffect::None => {}
                                SemanticEffect::ScanHome => scan_home_media(&mut st, LogActor::Agent),
                                SemanticEffect::SaveSession => save_session(&mut st, LogActor::Agent),
                                SemanticEffect::ExportSrt => {
                                    export_active_srt_file(&mut st, LogActor::Agent)
                                }
                                SemanticEffect::ResetPlayClock => {
                                    last_tick_ns = syscall::clock_ns();
                                }
                            }
                            if st.dirty && effect != SemanticEffect::SaveSession {
                                persist_session_quiet(&mut st);
                            }
                            redraw = true;
                        }
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if (p.buttons & MK_LBUTTON) != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                log_exit(&mut st, &mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            if win.is_in_titlebar(p.x, p.y) {
                                drag = DragMode::Window(p.x, p.y);
                                continue;
                            }
                            let hit = hit_now(&lo, &st, p.x, p.y);
                            ui.hover = hit;
                            ui.pressed = hit;
                            if hit != Some(HitTarget::SubTextInput)
                                && hit != Some(HitTarget::ChNameInput)
                            {
                                st.edit_focus = EditFocus::None;
                            }
                            let ts = now_ms();
                            match hit {
                                Some(HitTarget::Scrubber) => {
                                    drag = DragMode::Scrub;
                                    let ratio = lo.scrub_ratio_milli(p.x);
                                    st.seek_ratio_milli(ratio);
                                    last_tick_ns = syscall::clock_ns();
                                    let d = format!("{}ms", st.position_ms);
                                    st.sem_log.log_human(
                                        ts,
                                        NODE_SCRUBBER,
                                        "scrub",
                                        "Timeline Scrubber",
                                        &d,
                                    );
                                }
                                Some(HitTarget::VolumeBar) => {
                                    drag = DragMode::Volume;
                                    st.set_volume(lo.volume_from_x(p.x));
                                    let d = format!("{}%", st.volume);
                                    st.sem_log.log_human(
                                        ts,
                                        NODE_VOLUME_BAR,
                                        "volume",
                                        "Volume Slider",
                                        &d,
                                    );
                                }
                                _ => {}
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => match drag {
                            DragMode::Window(dx, dy) => {
                                let nx = p.screen_x - dx;
                                let ny = (p.screen_y - dy).max(0);
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            }
                            DragMode::Scrub => {
                                let ratio = lo.scrub_ratio_milli(p.x);
                                st.seek_ratio_milli(ratio);
                                last_tick_ns = syscall::clock_ns();
                                let d = format!("{}ms", st.position_ms);
                                st.sem_log.log_human(
                                    now_ms(),
                                    NODE_SCRUBBER,
                                    "scrub",
                                    "Timeline Scrubber",
                                    &d,
                                );
                                redraw = true;
                            }
                            DragMode::Volume => {
                                st.set_volume(lo.volume_from_x(p.x));
                                let d = format!("{}%", st.volume);
                                st.sem_log.log_human(
                                    now_ms(),
                                    NODE_VOLUME_BAR,
                                    "volume",
                                    "Volume Slider",
                                    &d,
                                );
                                redraw = true;
                            }
                            DragMode::None => {
                                let hov = hit_now(&lo, &st, p.x, p.y);
                                if ui.hover != hov {
                                    ui.hover = hov;
                                    redraw = true;
                                }
                            }
                        },
                        POINTER_KIND_UP => {
                            if let Some(target) = ui.pressed.take() {
                                let now_hit = hit_now(&lo, &st, p.x, p.y);
                                ui.hover = now_hit;
                                if now_hit == Some(target) {
                                    activate_target(&mut st, target, &mut last_tick_ns);
                                }
                                redraw = true;
                            }
                            drag = DragMode::None;
                        }
                        POINTER_KIND_WHEEL => {
                            let step = if p.wheel > 0 {
                                -1
                            } else if p.wheel < 0 {
                                1
                            } else {
                                0
                            };
                            if step != 0 {
                                let ts = now_ms();
                                if lo.panel_body.contains_point(p.x, p.y) {
                                    st.scroll_active_list(step);
                                    let (off, _, _) = st.scroll_active_list_bounds();
                                    let d = format!("offset={}", off);
                                    st.sem_log.log_human(
                                        ts,
                                        NODE_ACTIVE_LIST,
                                        "wheel.scroll",
                                        "Inspector List",
                                        &d,
                                    );
                                    redraw = true;
                                } else if lo.viewport.contains_point(p.x, p.y)
                                    || lo.volume_bar.contains_point(p.x, p.y)
                                {
                                    st.adjust_volume(-step * 5);
                                    let d = format!("{}%", st.volume);
                                    st.sem_log.log_human(
                                        ts,
                                        NODE_VOLUME_BAR,
                                        "wheel.volume",
                                        "Volume",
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
                draw_frame(&mut client, &mut win, &font, &lo, &st, ui);
            }
            if redraw || (win.x, win.y) != last_win_pos {
                last_win_pos = (win.x, win.y);
                semantic::build_semantic_tree(&lo, &st).commit_if_changed(
                    &mut client,
                    &win,
                    &mut semantic_hash,
                );
            }
            let _ = st.sem_log.flush_to_os(&mut client, win.wid);

            client.maybe_send_idle_ack(win.pending_commit);
            let wait_ns = if st.playing {
                FRAME_PACE_NS
            } else {
                WAIT_INFINITE
            };
            if client.is_disconnected() || client.wait_next(&[], wait_ns).is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let lo = layout::Layout::compute();
        let st = engine::PlayerState::new();
        println!("{}", semantic::schema_json(&lo, &st));
    }
}
