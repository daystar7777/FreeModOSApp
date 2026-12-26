//! Permanent Execution History & Failure Diagnostics Store (`no_std + alloc`).
//!
//! Records every launch attempt, session duration, arcade coin count, input profile,
//! exit status, and actionable failure diagnostics into append-only JSONL logs
//! (`sessions.jsonl`, `failures.jsonl`) plus per-CRC32 aggregated statistics.

use alloc::{format, string::String, vec::Vec};

use crate::crc::{format_crc32, SystemKind};

pub const MAX_HISTORY_RECORDS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Ok,
    AuditFail,
    Unsupported,
    PatchFail,
    CoreCrash,
    AudioFallback,
    Interrupted,
}

impl RunStatus {
    pub fn code(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::AuditFail => "AUDIT_FAIL",
            Self::Unsupported => "UNSUPPORTED",
            Self::PatchFail => "PATCH_FAIL",
            Self::CoreCrash => "CORE_CRASH",
            Self::AudioFallback => "AUDIO_FALLBACK",
            Self::Interrupted => "INTERRUPTED",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim() {
            "OK" => Self::Ok,
            "AUDIT_FAIL" => Self::AuditFail,
            "UNSUPPORTED" => Self::Unsupported,
            "PATCH_FAIL" => Self::PatchFail,
            "CORE_CRASH" => Self::CoreCrash,
            "AUDIO_FALLBACK" => Self::AudioFallback,
            _ => Self::Interrupted,
        }
    }

    pub fn is_failure(self) -> bool {
        !matches!(self, Self::Ok | Self::AudioFallback)
    }

    pub fn label_short(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::AuditFail => "AUDIT",
            Self::Unsupported => "UNSUP",
            Self::PatchFail => "PATCH",
            Self::CoreCrash => "CRASH",
            Self::AudioFallback => "MUTE",
            Self::Interrupted => "ABORT",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRecord {
    pub run_id: u64,
    pub started_ms: u64,
    pub ended_ms: u64,
    pub duration_sec: u32,
    pub rom_title: String,
    pub rom_path: String,
    pub crc32: u32,
    pub system: String,
    pub core: String,
    pub bios: String,
    pub patch: String,
    pub input_profile: String,
    pub pads_connected: u8,
    pub coins_inserted: u32,
    pub audio_ok: bool,
    pub status: RunStatus,
    pub error_code: String,
    pub error_detail: String,
    pub recovery_hint: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameStats {
    pub crc32: u32,
    pub rom_title: String,
    pub total_runs: u32,
    pub ok_runs: u32,
    pub fail_runs: u32,
    pub total_play_sec: u64,
    pub total_coins: u64,
    pub last_status: String,
    pub last_run_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryStore {
    pub next_run_id: u64,
    pub records: Vec<RunRecord>,
    pub stats: Vec<GameStats>,
    pub dirty: bool,
}

fn esc_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn unesc_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_str_field(line: &str, key: &str) -> String {
    let pat = format!("\"{key}\":\"");
    let Some(start) = line.find(&pat) else {
        return String::new();
    };
    let rest = &line[start + pat.len()..];
    let mut esc = false;
    let mut end = rest.len();
    for (i, ch) in rest.char_indices() {
        if esc {
            esc = false;
            continue;
        }
        if ch == '\\' {
            esc = true;
        } else if ch == '"' {
            end = i;
            break;
        }
    }
    unesc_json(&rest[..end])
}

fn extract_u64_field(line: &str, key: &str) -> u64 {
    let pat = format!("\"{key}\":");
    let Some(start) = line.find(&pat) else {
        return 0;
    };
    let rest = &line[start + pat.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().unwrap_or(0)
}

fn extract_bool_field(line: &str, key: &str) -> bool {
    let pat = format!("\"{key}\":true");
    line.contains(&pat)
}

fn parse_hex_u32(s: &str) -> u32 {
    u32::from_str_radix(s.trim(), 16).unwrap_or(0)
}

impl RunRecord {
    pub fn to_jsonl_line(&self) -> String {
        format!(
            "{{\"run_id\":{},\"started_ms\":{},\"ended_ms\":{},\"duration_sec\":{},\"rom_title\":\"{}\",\"rom_path\":\"{}\",\"crc32\":\"{}\",\"system\":\"{}\",\"core\":\"{}\",\"bios\":\"{}\",\"patch\":\"{}\",\"input_profile\":\"{}\",\"pads_connected\":{},\"coins_inserted\":{},\"audio_ok\":{},\"status\":\"{}\",\"error_code\":\"{}\",\"error_detail\":\"{}\",\"recovery_hint\":\"{}\"}}",
            self.run_id,
            self.started_ms,
            self.ended_ms,
            self.duration_sec,
            esc_json(&self.rom_title),
            esc_json(&self.rom_path),
            format_crc32(self.crc32),
            esc_json(&self.system),
            esc_json(&self.core),
            esc_json(&self.bios),
            esc_json(&self.patch),
            esc_json(&self.input_profile),
            self.pads_connected,
            self.coins_inserted,
            if self.audio_ok { "true" } else { "false" },
            self.status.code(),
            esc_json(&self.error_code),
            esc_json(&self.error_detail),
            esc_json(&self.recovery_hint),
        )
    }

    pub fn from_jsonl_line(line: &str) -> Option<Self> {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return None;
        }
        let run_id = extract_u64_field(trimmed, "run_id");
        let rom_title = extract_str_field(trimmed, "rom_title");
        if run_id == 0 && rom_title.is_empty() {
            return None;
        }
        Some(Self {
            run_id,
            started_ms: extract_u64_field(trimmed, "started_ms"),
            ended_ms: extract_u64_field(trimmed, "ended_ms"),
            duration_sec: extract_u64_field(trimmed, "duration_sec") as u32,
            rom_title,
            rom_path: extract_str_field(trimmed, "rom_path"),
            crc32: parse_hex_u32(&extract_str_field(trimmed, "crc32")),
            system: extract_str_field(trimmed, "system"),
            core: extract_str_field(trimmed, "core"),
            bios: extract_str_field(trimmed, "bios"),
            patch: extract_str_field(trimmed, "patch"),
            input_profile: extract_str_field(trimmed, "input_profile"),
            pads_connected: extract_u64_field(trimmed, "pads_connected") as u8,
            coins_inserted: extract_u64_field(trimmed, "coins_inserted") as u32,
            audio_ok: extract_bool_field(trimmed, "audio_ok"),
            status: RunStatus::parse(&extract_str_field(trimmed, "status")),
            error_code: extract_str_field(trimmed, "error_code"),
            error_detail: extract_str_field(trimmed, "error_detail"),
            recovery_hint: extract_str_field(trimmed, "recovery_hint"),
        })
    }
}

impl HistoryStore {
    pub fn new() -> Self {
        Self {
            next_run_id: 1,
            records: Vec::new(),
            stats: Vec::new(),
            dirty: false,
        }
    }

    pub fn record_run(&mut self, mut rec: RunRecord) -> u64 {
        if rec.run_id == 0 {
            rec.run_id = self.next_run_id.max(1);
        }
        self.next_run_id = self.next_run_id.max(rec.run_id + 1);
        self.accumulate_stats(&rec);
        self.records.push(rec);
        if self.records.len() > MAX_HISTORY_RECORDS {
            let excess = self.records.len() - MAX_HISTORY_RECORDS;
            self.records.drain(0..excess);
        }
        self.dirty = true;
        self.next_run_id - 1
    }

    pub fn record_failure(
        &mut self,
        now_ms: u64,
        title: &str,
        path: &str,
        crc32: u32,
        system: SystemKind,
        core: &str,
        patch: &str,
        profile: &str,
        status: RunStatus,
        error_code: &str,
        error_detail: &str,
        recovery_hint: &str,
    ) -> u64 {
        self.record_run(RunRecord {
            run_id: 0,
            started_ms: now_ms,
            ended_ms: now_ms,
            duration_sec: 0,
            rom_title: String::from(title),
            rom_path: String::from(path),
            crc32,
            system: String::from(system.short_label()),
            core: String::from(core),
            bios: String::from("none"),
            patch: String::from(patch),
            input_profile: String::from(profile),
            pads_connected: 0,
            coins_inserted: 0,
            audio_ok: false,
            status,
            error_code: String::from(error_code),
            error_detail: String::from(error_detail),
            recovery_hint: String::from(recovery_hint),
        })
    }

    fn accumulate_stats(&mut self, rec: &RunRecord) {
        if let Some(st) = self.stats.iter_mut().find(|s| s.crc32 == rec.crc32 && rec.crc32 != 0) {
            st.total_runs = st.total_runs.saturating_add(1);
            if rec.status.is_failure() {
                st.fail_runs = st.fail_runs.saturating_add(1);
            } else {
                st.ok_runs = st.ok_runs.saturating_add(1);
            }
            st.total_play_sec = st.total_play_sec.saturating_add(u64::from(rec.duration_sec));
            st.total_coins = st.total_coins.saturating_add(u64::from(rec.coins_inserted));
            st.last_status = String::from(rec.status.code());
            st.last_run_ms = rec.ended_ms;
            return;
        }
        self.stats.push(GameStats {
            crc32: rec.crc32,
            rom_title: rec.rom_title.clone(),
            total_runs: 1,
            ok_runs: u32::from(!rec.status.is_failure()),
            fail_runs: u32::from(rec.status.is_failure()),
            total_play_sec: u64::from(rec.duration_sec),
            total_coins: u64::from(rec.coins_inserted),
            last_status: String::from(rec.status.code()),
            last_run_ms: rec.ended_ms,
        });
    }

    pub fn failure_count(&self) -> usize {
        self.records.iter().filter(|r| r.status.is_failure()).count()
    }

    pub fn ok_count(&self) -> usize {
        self.records.iter().filter(|r| !r.status.is_failure()).count()
    }

    pub fn total_coins(&self) -> u64 {
        self.records.iter().map(|r| u64::from(r.coins_inserted)).sum()
    }

    pub fn stats_for_crc(&self, crc: u32) -> Option<&GameStats> {
        self.stats.iter().find(|s| s.crc32 == crc && crc != 0)
    }

    pub fn serialize_sessions_jsonl(&self) -> String {
        let mut out = String::new();
        for r in &self.records {
            out.push_str(&r.to_jsonl_line());
            out.push('\n');
        }
        out
    }

    pub fn serialize_failures_jsonl(&self) -> String {
        let mut out = String::new();
        for r in self.records.iter().filter(|r| r.status.is_failure()) {
            out.push_str(&r.to_jsonl_line());
            out.push('\n');
        }
        out
    }

    pub fn load_jsonl(&mut self, text: &str) {
        self.records.clear();
        self.stats.clear();
        self.next_run_id = 1;
        for line in text.lines() {
            if let Some(rec) = RunRecord::from_jsonl_line(line) {
                self.next_run_id = self.next_run_id.max(rec.run_id + 1);
                self.accumulate_stats(&rec);
                self.records.push(rec);
            }
        }
        if self.records.len() > MAX_HISTORY_RECORDS {
            let excess = self.records.len() - MAX_HISTORY_RECORDS;
            self.records.drain(0..excess);
        }
        self.dirty = false;
    }

    /// Exports a human-readable diagnostic report of all recorded runs and failures.
    pub fn export_diagnostic_report(&self) -> String {
        let mut out = format!(
            "RetroMod Execution & Failure Diagnostic Report\nTotal runs: {} (OK: {}, Failures: {}, Total Coins: {})\n\n",
            self.records.len(),
            self.ok_count(),
            self.failure_count(),
            self.total_coins()
        );
        for r in self.records.iter().rev() {
            out.push_str(&format!(
                "#{} [{}] {} ({}, CRC {}) dur={}s coins={} patch='{}'\n",
                r.run_id,
                r.status.code(),
                r.rom_title,
                r.system,
                format_crc32(r.crc32),
                r.duration_sec,
                r.coins_inserted,
                r.patch
            ));
            if r.status.is_failure() {
                out.push_str(&format!(
                    "   ERR {}: {}\n   HINT: {}\n",
                    r.error_code, r.error_detail, r.recovery_hint
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_sessions_and_failures_jsonl() {
        let mut h = HistoryStore::new();
        h.record_run(RunRecord {
            run_id: 0,
            started_ms: 1000,
            ended_ms: 61000,
            duration_sec: 60,
            rom_title: String::from("RetroPong (MIT)"),
            rom_path: String::from("builtin://chip8/retropong.ch8"),
            crc32: 0x1122_3344,
            system: String::from("CHIP-8"),
            core: String::from("retromod-chip8-0.1"),
            bios: String::from("none"),
            patch: String::new(),
            input_profile: String::from("arcade"),
            pads_connected: 1,
            coins_inserted: 4,
            audio_ok: true,
            status: RunStatus::Ok,
            error_code: String::new(),
            error_detail: String::new(),
            recovery_hint: String::new(),
        });
        h.record_failure(
            62000,
            "BadMapper.nes",
            "/home/roms/BadMapper.nes",
            0xDEAD_BEEF,
            SystemKind::Nes,
            "retromod-nes-0.1",
            "",
            "arcade",
            RunStatus::Unsupported,
            "NES_MAPPER_163",
            "NES Mapper #163 is not implemented in Phase 1",
            "Use NROM(0), UxROM(2), or CNROM(3) ROMs",
        );

        assert_eq!(h.ok_count(), 1);
        assert_eq!(h.failure_count(), 1);
        assert_eq!(h.total_coins(), 4);

        let all_jsonl = h.serialize_sessions_jsonl();
        let fail_jsonl = h.serialize_failures_jsonl();
        assert_eq!(all_jsonl.lines().count(), 2);
        assert_eq!(fail_jsonl.lines().count(), 1);
        assert!(fail_jsonl.contains("NES_MAPPER_163"));

        let mut h2 = HistoryStore::new();
        h2.load_jsonl(&all_jsonl);
        assert_eq!(h2.records.len(), 2);
        assert_eq!(h2.failure_count(), 1);
        assert_eq!(h2.stats_for_crc(0x1122_3344).unwrap().total_coins, 4);
        assert_eq!(h2.stats_for_crc(0xDEAD_BEEF).unwrap().fail_runs, 1);
    }
}
