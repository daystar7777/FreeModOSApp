//! Cross-target File I/O operations for LoopStudio Pro using `studio_io::FsBackend`.
//! Supports 16-bit Stereo PCM WAV export, Standard MIDI File (`.mid`) export & import,
//! and `.loop.json` project save & load on both FreeModOS (`NativeFs`) and host (`MemoryFs`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::{format, string::String, vec::Vec};
use app_semantic::LogActor;
use studio_io::{encode_wav_stereo_i16, FsBackend};

use crate::dsp::{render_project, WaveTables};
use crate::model::{now_ms, FileListEntry, PlayMode, Project};

pub const HOME_DIR: &str = "/home";
pub const APPDATA_DIR: &str = "/home/.appdata/loopstudio";
const MAX_READ_BYTES: usize = 2 * 1024 * 1024;

pub fn refresh_files<F: FsBackend>(proj: &mut Project, fs: &F) {
    let mut found: Vec<FileListEntry> = Vec::new();
    for dir in [HOME_DIR, APPDATA_DIR] {
        if let Ok(entries) = fs.list_dir(dir) {
            for e in entries {
                if e.is_dir {
                    continue;
                }
                let lower = e.name.to_ascii_lowercase();
                if lower.ends_with(".loop.json") || lower.ends_with(".mid") || lower.ends_with(".wav") {
                    let path = format!("{}/{}", dir, e.name);
                    if !found.iter().any(|f| f.path == path) {
                        found.push(FileListEntry {
                            name: e.name,
                            path,
                            size: e.size,
                        });
                    }
                }
            }
        }
    }
    found.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    proj.home_files = found;
    proj.file_scroll = 0;
    if let Some(sel) = proj.selected_file {
        if sel >= proj.home_files.len() {
            proj.selected_file = None;
        }
    }
}

/// Export rendered 16-bit Stereo PCM WAV to `/home/<stem>.wav`.
pub fn export_wav_to_fs<F: FsBackend>(
    proj: &mut Project,
    wt: &WaveTables,
    fs: &mut F,
) -> Result<String, String> {
    let stem = proj.sanitized_stem();
    let path = format!("{}/{}.wav", HOME_DIR, stem);
    let rendered = render_project(proj, wt, proj.play_mode == PlayMode::Song);
    let wav_bytes = encode_wav_stereo_i16(&rendered.left, &rendered.right, rendered.sample_rate);
    if let Err(e) = fs.write_file(&path, &wav_bytes) {
        proj.sem_log.log_error(now_ms(), 0, "export.wav", &path, &e);
        return Err(e);
    }
    proj.master_peak = rendered.peak;
    proj.master_rms = rendered.rms;
    rendered.sample_scope(0, &mut proj.scope_l, &mut proj.scope_r);
    proj.status = format!(
        "Exported WAV: {} ({} KiB, {} Hz stereo)",
        path,
        (wav_bytes.len() + 512) / 1024,
        rendered.sample_rate
    );
    proj.status_ok = true;
    proj.sem_log.log_file(
        now_ms(),
        LogActor::App,
        "export.wav",
        &path,
        &format!("{}B {}Hz", wav_bytes.len(), rendered.sample_rate),
    );
    refresh_files(proj, fs);
    Ok(path)
}

/// Export Standard MIDI File (`.mid`) to `/home/<stem>.mid`.
pub fn export_midi_to_fs<F: FsBackend>(proj: &mut Project, fs: &mut F) -> Result<String, String> {
    let stem = proj.sanitized_stem();
    let path = format!("{}/{}.mid", HOME_DIR, stem);
    let midi_bytes = proj.export_midi_bytes(proj.play_mode == PlayMode::Song);
    if let Err(e) = fs.write_file(&path, &midi_bytes) {
        proj.sem_log.log_error(now_ms(), 0, "export.midi", &path, &e);
        return Err(e);
    }
    proj.status = format!("Exported MIDI: {} ({} B)", path, midi_bytes.len());
    proj.status_ok = true;
    proj.sem_log.log_file(
        now_ms(),
        LogActor::App,
        "export.midi",
        &path,
        &format!("{}B", midi_bytes.len()),
    );
    refresh_files(proj, fs);
    Ok(path)
}

/// Import Standard MIDI File (`.mid`) from `/home/<stem>.mid` (or selected `.mid` file).
pub fn import_midi_from_fs<F: FsBackend>(proj: &mut Project, fs: &F) -> Result<usize, String> {
    let stem = proj.sanitized_stem();
    let primary = format!("{}/{}.mid", HOME_DIR, stem);
    let path = if fs.read_file(&primary, 16).is_ok() {
        primary
    } else if let Some(idx) = proj.selected_file {
        if let Some(ent) = proj.home_files.get(idx) {
            if ent.name.to_ascii_lowercase().ends_with(".mid") {
                ent.path.clone()
            } else {
                primary
            }
        } else {
            primary
        }
    } else if let Some(ent) = proj
        .home_files
        .iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with(".mid"))
    {
        ent.path.clone()
    } else {
        primary
    };
    let bytes = match fs.read_file(&path, MAX_READ_BYTES) {
        Ok(b) => b,
        Err(e) => {
            proj.sem_log.log_error(now_ms(), 0, "import.midi", &path, &e);
            return Err(e);
        }
    };
    match proj.import_midi_bytes(&bytes) {
        Ok(n) => {
            proj.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "import.midi",
                &path,
                &format!("{} notes", n),
            );
            Ok(n)
        }
        Err(e) => {
            proj.sem_log.log_error(now_ms(), 0, "import.midi", &path, &e);
            Err(e)
        }
    }
}

/// Save `.loop.json` project to `/home/<stem>.loop.json`.
pub fn save_project_to_fs<F: FsBackend>(proj: &mut Project, fs: &mut F) -> Result<String, String> {
    let stem = proj.sanitized_stem();
    let path = format!("{}/{}.loop.json", HOME_DIR, stem);
    let json_text = proj.serialize_json();
    if let Err(e) = fs.write_file(&path, json_text.as_bytes()) {
        proj.sem_log.log_error(now_ms(), 0, "project.save", &path, &e);
        return Err(e);
    }
    proj.status = format!("Saved project: {} ({} B)", path, json_text.len());
    proj.status_ok = true;
    proj.sem_log.log_file(
        now_ms(),
        LogActor::App,
        "project.save",
        &path,
        &format!("{}B", json_text.len()),
    );
    refresh_files(proj, fs);
    Ok(path)
}

/// Load `.loop.json` project from `/home/<stem>.loop.json` (or selected `.loop.json` file).
pub fn load_project_from_fs<F: FsBackend>(proj: &mut Project, fs: &F) -> Result<String, String> {
    let stem = proj.sanitized_stem();
    let primary = format!("{}/{}.loop.json", HOME_DIR, stem);
    let path = if fs.read_file(&primary, 16).is_ok() {
        primary
    } else if let Some(idx) = proj.selected_file {
        if let Some(ent) = proj.home_files.get(idx) {
            if ent.name.to_ascii_lowercase().ends_with(".loop.json") {
                ent.path.clone()
            } else {
                primary
            }
        } else {
            primary
        }
    } else if let Some(ent) = proj
        .home_files
        .iter()
        .find(|e| e.name.to_ascii_lowercase().ends_with(".loop.json"))
    {
        ent.path.clone()
    } else {
        primary
    };
    let bytes = match fs.read_file(&path, MAX_READ_BYTES) {
        Ok(b) => b,
        Err(e) => {
            proj.sem_log.log_error(now_ms(), 0, "project.load", &path, &e);
            return Err(e);
        }
    };
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(_) => {
            let e = String::from("Project file is not UTF-8");
            proj.sem_log.log_error(now_ms(), 0, "project.load", &path, &e);
            return Err(e);
        }
    };
    if let Err(e) = proj.deserialize_json(&text) {
        proj.sem_log.log_error(now_ms(), 0, "project.load", &path, &e);
        return Err(e);
    }
    proj.sem_log.log_file(
        now_ms(),
        LogActor::App,
        "project.load",
        &path,
        &format!("{} BPM", proj.bpm),
    );
    Ok(path)
}

/// Open a clicked file from the quick file list (`.loop.json` or `.mid`).
pub fn open_listed_file<F: FsBackend>(proj: &mut Project, idx: usize, fs: &F) -> Result<(), String> {
    let Some(entry) = proj.home_files.get(idx).cloned() else {
        return Err(String::from("No file selected"));
    };
    proj.selected_file = Some(idx);
    let lower = entry.name.to_ascii_lowercase();
    if lower.ends_with(".loop.json") {
        let bytes = fs.read_file(&entry.path, MAX_READ_BYTES)?;
        let text = String::from_utf8(bytes).map_err(|_| String::from("Invalid UTF-8 JSON"))?;
        proj.deserialize_json(&text)?;
        proj.filename = entry.name.trim_end_matches(".loop.json").into();
        Ok(())
    } else if lower.ends_with(".mid") {
        let bytes = fs.read_file(&entry.path, MAX_READ_BYTES)?;
        proj.import_midi_bytes(&bytes)?;
        proj.filename = entry.name.trim_end_matches(".mid").into();
        Ok(())
    } else {
        proj.status = format!("WAV file: {} ({} B)", entry.name, entry.size);
        proj.status_ok = true;
        Ok(())
    }
}
