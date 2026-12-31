//! Core DiskBench logic, metrics, persistence serialization, layout geometry,
//! and hit-testing. Uses 100% pure integer / fixed-point arithmetic (`no_std + alloc`)
//! so it compiles cleanly on both bare-metal `x86_64-unknown-none` and host `cargo test`.

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{
    LogActor, LogKind, LogLevel, SemanticAction, SemanticLogger, SemanticOutcome, NID_APP_CTL,
};
use gui_core::Rect;

pub use crate::semantic::{handle_semantic_act_with_action, sem_id};

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 800;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

pub const MAX_HISTORY: usize = 24;
pub const VISIBLE_HISTORY_ROWS: usize = 8;

pub const SIZE_OPTIONS_MIB: [u32; 5] = [1, 2, 4, 8, 16];
pub const PASS_OPTIONS: [u32; 4] = [1, 2, 3, 5];

pub const APPDATA_ROOT: &str = "/home/.appdata";
pub const APPDATA_DIR: &str = "/home/.appdata/diskbench";
pub const HISTORY_PATH: &str = "/home/.appdata/diskbench/history.tsv";
pub const REPORT_PATH: &str = "/home/.appdata/diskbench/report.txt";
pub const TEMP_BENCH_PATH: &str = "/home/.appdata/diskbench/bench.tmp";

/// The 4 CrystalDiskMark-inspired storage benchmark profiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum TestKind {
    Seq1M = 0,
    Seq128K = 1,
    Rnd4K = 2,
    Rnd64K = 3,
}

impl TestKind {
    pub const ALL: [TestKind; 4] = [
        TestKind::Seq1M,
        TestKind::Seq128K,
        TestKind::Rnd4K,
        TestKind::Rnd64K,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            TestKind::Seq1M => "SEQ1M",
            TestKind::Seq128K => "SEQ128K",
            TestKind::Rnd4K => "RND4K",
            TestKind::Rnd64K => "RND64K",
        }
    }

    pub const fn sub_label(self) -> &'static str {
        match self {
            TestKind::Seq1M => "Q1T1  1 MiB Seq",
            TestKind::Seq128K => "Q1T1  128 KiB Seq",
            TestKind::Rnd4K => "Q1T1  4 KiB Rand",
            TestKind::Rnd64K => "Q1T1  64 KiB Rand",
        }
    }

    /// Logical I/O block size used for IOPS & operation granularity.
    pub const fn block_bytes(self) -> usize {
        match self {
            TestKind::Seq1M => 1024 * 1024,
            TestKind::Seq128K => 128 * 1024,
            TestKind::Rnd4K => 4 * 1024,
            TestKind::Rnd64K => 64 * 1024,
        }
    }

    /// Syscall transfer chunk size (bounded to <= 256 KiB for FreeModOS `SYS_WRITE_BULK`).
    pub const fn io_chunk_bytes(self) -> usize {
        match self {
            TestKind::Seq1M => 256 * 1024,
            TestKind::Seq128K => 128 * 1024,
            TestKind::Rnd4K => 4 * 1024,
            TestKind::Rnd64K => 64 * 1024,
        }
    }

    pub const fn is_random(self) -> bool {
        matches!(self, TestKind::Rnd4K | TestKind::Rnd64K)
    }

    /// Number of random I/O operations per pass for the configured test file size.
    /// Bounded so interactive runs complete quickly even on emulated QEMU storage.
    pub const fn random_ops_for_size(self, size_mib: u32) -> usize {
        let s = if size_mib == 0 { 1 } else { size_mib as usize };
        match self {
            TestKind::Rnd4K => match size_mib {
                0..=1 => 128,
                2 => 192,
                3..=4 => 256,
                5..=8 => 384,
                _ => 512,
            },
            TestKind::Rnd64K => match size_mib {
                0..=1 => 16,
                2 => 32,
                3..=4 => 48,
                5..=8 => 64,
                _ => 96,
            },
            TestKind::Seq1M => s,
            TestKind::Seq128K => s * 8,
        }
    }
}

/// Payload pattern written during benchmark runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataPattern {
    Random,
    ZeroFill,
    Mixed,
}

impl DataPattern {
    pub const fn label(self) -> &'static str {
        match self {
            DataPattern::Random => "Random",
            DataPattern::ZeroFill => "Zero 0x00",
            DataPattern::Mixed => "Mixed 55/AA",
        }
    }

    pub const fn short(self) -> &'static str {
        match self {
            DataPattern::Random => "Rand",
            DataPattern::ZeroFill => "Zero",
            DataPattern::Mixed => "Mix",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            DataPattern::Random => DataPattern::ZeroFill,
            DataPattern::ZeroFill => DataPattern::Mixed,
            DataPattern::Mixed => DataPattern::Random,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            DataPattern::Random => "rand",
            DataPattern::ZeroFill => "zero",
            DataPattern::Mixed => "mixed",
        }
    }

    pub fn from_code(s: &str) -> Self {
        match s {
            "zero" => DataPattern::ZeroFill,
            "mixed" => DataPattern::Mixed,
            _ => DataPattern::Random,
        }
    }
}

/// Active primary readout unit across benchmark cards & charts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayUnit {
    Mbps,
    Iops,
    LatencyUs,
}

impl DisplayUnit {
    pub const fn label(self) -> &'static str {
        match self {
            DisplayUnit::Mbps => "MB/s",
            DisplayUnit::Iops => "IOPS",
            DisplayUnit::LatencyUs => "Lat us",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            DisplayUnit::Mbps => DisplayUnit::Iops,
            DisplayUnit::Iops => DisplayUnit::LatencyUs,
            DisplayUnit::LatencyUs => DisplayUnit::Mbps,
        }
    }
}

/// Top-level navigation tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Benchmark,
    Charts,
    History,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Benchmark, Tab::Charts, Tab::History];

    pub const fn title(self) -> &'static str {
        match self {
            Tab::Benchmark => "Benchmark",
            Tab::Charts => "Charts",
            Tab::History => "History",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Tab::Benchmark => Tab::Charts,
            Tab::Charts => Tab::History,
            Tab::History => Tab::Benchmark,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            Tab::Benchmark => Tab::History,
            Tab::Charts => Tab::Benchmark,
            Tab::History => Tab::Charts,
        }
    }
}

/// Measured or preset throughput/IOPS/latency for one direction (Read or Write).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoMetric {
    /// Decimal MB/s * 100 (e.g. 24840 = 248.40 MB/s).
    pub mbps_x100: u64,
    /// Operations per second.
    pub iops: u64,
    /// Mean latency per operation in microseconds.
    pub avg_lat_us: u64,
    /// Best (lowest) pass latency in microseconds.
    pub min_lat_us: u64,
    /// Worst (highest) pass latency in microseconds.
    pub max_lat_us: u64,
    /// Total bytes transferred across timed passes.
    pub bytes: u64,
    /// Total logical operations executed.
    pub ops: u64,
    /// Total timed I/O duration in nanoseconds.
    pub elapsed_ns: u64,
}

impl IoMetric {
    pub const EMPTY: Self = Self {
        mbps_x100: 0,
        iops: 0,
        avg_lat_us: 0,
        min_lat_us: 0,
        max_lat_us: 0,
        bytes: 0,
        ops: 0,
        elapsed_ns: 0,
    };

    /// Computes fixed-point MB/s (10^6 bytes/s, matching CrystalDiskMark MB/s convention),
    /// IOPS, and microsecond latency using overflow-safe 128-bit integer arithmetic.
    pub fn from_measurement(
        bytes: u64,
        ops: u64,
        elapsed_ns: u64,
        min_lat_us: u64,
        max_lat_us: u64,
    ) -> Self {
        if bytes == 0 || ops == 0 {
            return Self::EMPTY;
        }
        let ns = elapsed_ns.max(1) as u128;
        // MB/s = (bytes / 1_000_000) / (ns / 1_000_000_000) = bytes * 1000 / ns
        // MB/s * 100 = bytes * 100_000 / ns
        let mbps_x100 = ((bytes as u128).saturating_mul(100_000) / ns)
            .min(99_999_999) as u64;
        // IOPS = ops * 1_000_000_000 / ns
        let iops = ((ops as u128).saturating_mul(1_000_000_000) / ns)
            .min(99_999_999) as u64;
        // avg_lat_us = (ns / 1000) / ops = ns / (ops * 1000)
        let avg_lat_us = (ns / ((ops as u128).saturating_mul(1_000)).max(1)) as u64;
        let min_l = if min_lat_us == 0 { avg_lat_us } else { min_lat_us.min(avg_lat_us) };
        let max_l = if max_lat_us == 0 { avg_lat_us } else { max_lat_us.max(avg_lat_us) };
        Self {
            mbps_x100,
            iops,
            avg_lat_us: avg_lat_us.max(1),
            min_lat_us: min_l.max(1),
            max_lat_us: max_l.max(1),
            bytes,
            ops,
            elapsed_ns: elapsed_ns.max(1),
        }
    }

    /// Creates a preset metric entry from decimal MB/s * 100 and logical block size.
    pub fn from_preset(mbps_x100: u64, block_bytes: usize) -> Self {
        if mbps_x100 == 0 || block_bytes == 0 {
            return Self::EMPTY;
        }
        // bytes/sec = mbps_x100 * 10_000
        let bps = (mbps_x100 as u128) * 10_000;
        let iops = (bps / (block_bytes as u128)).max(1) as u64;
        let avg_lat_us = (1_000_000u64 / iops.max(1)).max(1);
        let min_lat_us = (avg_lat_us * 85 / 100).max(1);
        let max_lat_us = (avg_lat_us * 128 / 100).max(avg_lat_us);
        Self {
            mbps_x100,
            iops,
            avg_lat_us,
            min_lat_us,
            max_lat_us,
            bytes: (block_bytes as u64) * 64,
            ops: 64,
            elapsed_ns: avg_lat_us.saturating_mul(64_000),
        }
    }

    pub fn value_for_unit(self, unit: DisplayUnit) -> u64 {
        match unit {
            DisplayUnit::Mbps => self.mbps_x100,
            DisplayUnit::Iops => self.iops,
            DisplayUnit::LatencyUs => self.avg_lat_us,
        }
    }

    pub fn is_measured(self) -> bool {
        self.mbps_x100 > 0 || self.iops > 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TestResult {
    pub read: IoMetric,
    pub write: IoMetric,
    pub verified: bool,
}

/// Complete record of one benchmark run (either starter preset or live hardware run).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchmarkRun {
    pub id: u32,
    pub timestamp: String,
    pub label: String,
    pub is_real: bool,
    pub size_mib: u32,
    pub passes: u32,
    pub pattern: DataPattern,
    pub results: [TestResult; 4],
    pub verified: bool,
}

impl BenchmarkRun {
    pub fn empty_live(id: u32, timestamp: String, cfg: BenchConfig) -> Self {
        Self {
            id,
            timestamp,
            label: format!("Live Run #{id}"),
            is_real: true,
            size_mib: cfg.size_mib,
            passes: cfg.passes,
            pattern: cfg.pattern,
            results: [TestResult::default(); 4],
            verified: true,
        }
    }

    /// Weighted composite storage index (inspired by PCMark/AS SSD scoring).
    /// Balances sequential bandwidth (SEQ1M/SEQ128K) and random responsiveness (RND4K/RND64K).
    pub fn composite_score(&self) -> u32 {
        let s1_r = self.results[0].read.mbps_x100 / 100;
        let s1_w = self.results[0].write.mbps_x100 / 100;
        let s128_r = self.results[1].read.mbps_x100 / 100;
        let s128_w = self.results[1].write.mbps_x100 / 100;
        let r4_iops = self.results[2].read.iops + self.results[2].write.iops;
        let r64_r = self.results[3].read.mbps_x100 / 100;
        let r64_w = self.results[3].write.mbps_x100 / 100;

        let seq_pts = (s1_r + s1_w) * 12 / 10 + (s128_r + s128_w) * 8 / 10;
        let rnd_pts = (r4_iops / 25) + (r64_r + r64_w) * 2;
        (seq_pts + rnd_pts).min(99_999) as u32
    }

    pub fn storage_tier(&self) -> &'static str {
        let score = self.composite_score();
        let seq_r = self.results[0].read.mbps_x100 / 100;
        if score == 0 {
            "Unmeasured"
        } else if seq_r >= 1500 || score >= 6000 {
            "NVMe PCIe Class"
        } else if seq_r >= 420 || score >= 2500 {
            "SATA III SSD"
        } else if seq_r >= 140 || score >= 900 {
            "VirtIO / Fast Disk"
        } else if seq_r >= 40 || score >= 250 {
            "HDD / Standard"
        } else {
            "Emulated / Slow"
        }
    }

    pub fn max_value(&self, unit: DisplayUnit) -> u64 {
        let mut mx = 0u64;
        for r in &self.results {
            mx = mx.max(r.read.value_for_unit(unit));
            mx = mx.max(r.write.value_for_unit(unit));
        }
        mx
    }

    /// Serializes this run to a single tab-separated line (no embedded tabs/newlines).
    pub fn to_tsv_line(&self) -> String {
        let clean_label = sanitize_tsv_field(&self.label);
        let clean_ts = sanitize_tsv_field(&self.timestamp);
        let mut s = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.id,
            clean_ts,
            clean_label,
            if self.is_real { 1 } else { 0 },
            self.size_mib,
            self.passes,
            self.pattern.code(),
            if self.verified { 1 } else { 0 },
        );
        for r in &self.results {
            s.push_str(&format!(
                "\t{}\t{}\t{}\t{}\t{}\t{}",
                r.read.mbps_x100,
                r.read.iops,
                r.read.avg_lat_us,
                r.write.mbps_x100,
                r.write.iops,
                r.write.avg_lat_us,
            ));
        }
        s
    }

    /// Parses one TSV line safely, returning `None` on malformed or truncated input.
    pub fn from_tsv_line(line: &str) -> Option<Self> {
        let cols: Vec<&str> = line.trim_end_matches(&['\r', '\n'][..]).split('\t').collect();
        if cols.len() < 8 + 24 {
            return None;
        }
        let id = cols[0].parse::<u32>().ok()?;
        let timestamp = cols[1].to_string();
        let label = cols[2].to_string();
        let is_real = cols[3] == "1";
        let size_mib = cols[4].parse::<u32>().ok()?.clamp(1, 64);
        let passes = cols[5].parse::<u32>().ok()?.clamp(1, 16);
        let pattern = DataPattern::from_code(cols[6]);
        let verified = cols[7] != "0";

        let mut results = [TestResult::default(); 4];
        for i in 0..4 {
            let base = 8 + i * 6;
            let r_mb = cols[base].parse::<u64>().ok()?;
            let r_iops = cols[base + 1].parse::<u64>().ok()?;
            let r_us = cols[base + 2].parse::<u64>().ok()?;
            let w_mb = cols[base + 3].parse::<u64>().ok()?;
            let w_iops = cols[base + 4].parse::<u64>().ok()?;
            let w_us = cols[base + 5].parse::<u64>().ok()?;
            results[i] = TestResult {
                read: IoMetric {
                    mbps_x100: r_mb,
                    iops: r_iops,
                    avg_lat_us: r_us,
                    min_lat_us: (r_us * 88 / 100).max(u64::from(r_us > 0)),
                    max_lat_us: (r_us * 120 / 100).max(r_us),
                    bytes: 0,
                    ops: 0,
                    elapsed_ns: 0,
                },
                write: IoMetric {
                    mbps_x100: w_mb,
                    iops: w_iops,
                    avg_lat_us: w_us,
                    min_lat_us: (w_us * 88 / 100).max(u64::from(w_us > 0)),
                    max_lat_us: (w_us * 120 / 100).max(w_us),
                    bytes: 0,
                    ops: 0,
                    elapsed_ns: 0,
                },
                verified,
            };
        }

        Some(Self {
            id,
            timestamp,
            label,
            is_real,
            size_mib,
            passes,
            pattern,
            results,
            verified,
        })
    }

    /// Formats a clean CrystalDiskMark-style multi-line text report for clipboard or file export.
    pub fn format_text_report(&self, vol: &VolumeInfo) -> String {
        let mut out = String::new();
        out.push_str("------------------------------------------------------------------\n");
        out.push_str("  DiskBench 0.2.0 for FreeModOS (CrystalDiskMark-style Benchmark)\n");
        out.push_str("------------------------------------------------------------------\n");
        out.push_str(&format!(
            "  Run      : {} ({})\n",
            self.label,
            if self.is_real { "Real Measurement" } else { "Reference Preset" }
        ));
        out.push_str(&format!("  Time     : {}\n", self.timestamp));
        out.push_str(&format!(
            "  Target   : {} [{} {}]  {} / {} MiB free\n",
            vol.mount,
            vol.label,
            vol.fs_type,
            vol.free_mib(),
            vol.total_mib()
        ));
        out.push_str(&format!(
            "  Config   : {} MiB x {} pass(es) | Pattern: {} | Integrity: {}\n",
            self.size_mib,
            self.passes,
            self.pattern.label(),
            if self.verified { "Verified" } else { "Unchecked" }
        ));
        out.push_str(&format!(
            "  Score    : {} pts ({})\n",
            format_u64_commas(self.composite_score() as u64),
            self.storage_tier()
        ));
        out.push_str("------------------------------------------------------------------\n");
        out.push_str("  Profile   |   Read MB/s  |  Write MB/s  |  R IOPS  |  W IOPS\n");
        out.push_str("------------+--------------+--------------+----------+----------\n");
        for kind in TestKind::ALL {
            let r = self.results[kind.index()];
            out.push_str(&format!(
                "  {:9} | {:>12} | {:>12} | {:>8} | {:>8}\n",
                kind.short_name(),
                format_mbps_x100(r.read.mbps_x100),
                format_mbps_x100(r.write.mbps_x100),
                r.read.iops,
                r.write.iops,
            ));
        }
        out.push_str("------------------------------------------------------------------\n");
        out
    }
}

fn sanitize_tsv_field(s: &str) -> String {
    s.chars()
        .map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c })
        .collect()
}

pub const TSV_HEADER: &str = "diskbench_v1\tid\tts\tlabel\treal\tsize\tpasses\tpat\tver\tmetrics24";

pub fn serialize_history(runs: &[BenchmarkRun]) -> String {
    let mut out = String::from(TSV_HEADER);
    out.push('\n');
    for run in runs.iter().take(MAX_HISTORY) {
        out.push_str(&run.to_tsv_line());
        out.push('\n');
    }
    out
}

pub fn deserialize_history(text: &str) -> Vec<BenchmarkRun> {
    let mut runs = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        if idx == 0 && line.starts_with("diskbench_v1") {
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Some(run) = BenchmarkRun::from_tsv_line(line) {
            runs.push(run);
            if runs.len() >= MAX_HISTORY {
                break;
            }
        }
    }
    runs
}

/// Real volume metadata queried from `statfs("/home")` (or clean fallback on host/offline).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeInfo {
    pub mount: String,
    pub label: String,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub cluster_bytes: u32,
    pub read_only: bool,
    pub live: bool,
}

impl VolumeInfo {
    pub fn fallback() -> Self {
        Self {
            mount: String::from("/home"),
            label: String::from("FREEMODOS"),
            fs_type: String::from("FAT32"),
            total_bytes: 256 * 1024 * 1024,
            free_bytes: 184 * 1024 * 1024,
            cluster_bytes: 4096,
            read_only: false,
            live: false,
        }
    }

    pub fn total_mib(&self) -> u64 {
        self.total_bytes / (1024 * 1024)
    }

    pub fn free_mib(&self) -> u64 {
        self.free_bytes / (1024 * 1024)
    }

    pub fn used_mib(&self) -> u64 {
        self.total_mib().saturating_sub(self.free_mib())
    }

    pub fn used_pct(&self) -> u32 {
        if self.total_bytes == 0 {
            return 0;
        }
        let used = self.total_bytes.saturating_sub(self.free_bytes);
        ((used.saturating_mul(100)) / self.total_bytes).min(100) as u32
    }

    /// Returns the largest safe test size (MiB) given available free space (reserving 2 MiB headroom).
    pub fn safe_test_size_mib(&self, requested_mib: u32) -> Option<u32> {
        if self.read_only {
            return None;
        }
        let free_m = self.free_mib();
        // If statfs was unavailable (`!live`), allow the requested size and let open/write verify.
        if !self.live || self.total_bytes == 0 {
            return Some(requested_mib.clamp(1, 16));
        }
        if free_m < 3 {
            return None;
        }
        let max_safe = (free_m - 2).min(16) as u32;
        Some(requested_mib.min(max_safe).max(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BenchConfig {
    pub size_mib: u32,
    pub passes: u32,
    pub pattern: DataPattern,
    pub unit: DisplayUnit,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            size_mib: 1,
            passes: 2,
            pattern: DataPattern::Random,
            unit: DisplayUnit::Mbps,
        }
    }
}

impl BenchConfig {
    pub fn cycle_size(&mut self) {
        let idx = SIZE_OPTIONS_MIB
            .iter()
            .position(|&v| v == self.size_mib)
            .unwrap_or(0);
        self.size_mib = SIZE_OPTIONS_MIB[(idx + 1) % SIZE_OPTIONS_MIB.len()];
    }

    pub fn cycle_passes(&mut self) {
        let idx = PASS_OPTIONS
            .iter()
            .position(|&v| v == self.passes)
            .unwrap_or(0);
        self.passes = PASS_OPTIONS[(idx + 1) % PASS_OPTIONS.len()];
    }

    pub fn cycle_pattern(&mut self) {
        self.pattern = self.pattern.next();
    }

    pub fn cycle_unit(&mut self) {
        self.unit = self.unit.next();
    }
}

/// Live progress state displayed while a real benchmark is executing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunProgress {
    pub running: bool,
    pub run_all: bool,
    pub active_test: Option<TestKind>,
    pub is_write: bool,
    pub current_pass: u32,
    pub total_passes: u32,
    /// 0..=100 within current phase.
    pub phase_pct: u32,
    /// 0..=100 across the whole queued run.
    pub overall_pct: u32,
    pub detail: String,
}

/// Reference storage tier benchmarks for the Charts comparison ladder.
pub struct ReferenceTier {
    pub name: &'static str,
    pub seq1m_read_x100: u64,
    pub rnd4k_read_x100: u64,
}

pub const REFERENCE_TIERS: [ReferenceTier; 4] = [
    ReferenceTier {
        name: "USB 2.0 Flash",
        seq1m_read_x100: 3_500,
        rnd4k_read_x100: 450,
    },
    ReferenceTier {
        name: "HDD 7200 RPM",
        seq1m_read_x100: 16_500,
        rnd4k_read_x100: 140,
    },
    ReferenceTier {
        name: "SATA III SSD",
        seq1m_read_x100: 53_500,
        rnd4k_read_x100: 4_500,
    },
    ReferenceTier {
        name: "NVMe Gen3 SSD",
        seq1m_read_x100: 285_000,
        rnd4k_read_x100: 6_850,
    },
];

/// Starter reference runs shown on first launch so the dashboard & charts look complete immediately.
pub fn starter_runs() -> Vec<BenchmarkRun> {
    let mk = |id, ts: &str, label: &str, sz, passes, seq1: (u64, u64), seq128: (u64, u64), r4: (u64, u64), r64: (u64, u64)| {
        BenchmarkRun {
            id,
            timestamp: ts.to_string(),
            label: label.to_string(),
            is_real: false,
            size_mib: sz,
            passes,
            pattern: DataPattern::Random,
            results: [
                TestResult {
                    read: IoMetric::from_preset(seq1.0, TestKind::Seq1M.block_bytes()),
                    write: IoMetric::from_preset(seq1.1, TestKind::Seq1M.block_bytes()),
                    verified: true,
                },
                TestResult {
                    read: IoMetric::from_preset(seq128.0, TestKind::Seq128K.block_bytes()),
                    write: IoMetric::from_preset(seq128.1, TestKind::Seq128K.block_bytes()),
                    verified: true,
                },
                TestResult {
                    read: IoMetric::from_preset(r4.0, TestKind::Rnd4K.block_bytes()),
                    write: IoMetric::from_preset(r4.1, TestKind::Rnd4K.block_bytes()),
                    verified: true,
                },
                TestResult {
                    read: IoMetric::from_preset(r64.0, TestKind::Rnd64K.block_bytes()),
                    write: IoMetric::from_preset(r64.1, TestKind::Rnd64K.block_bytes()),
                    verified: true,
                },
            ],
            verified: true,
        }
    };

    vec![
        mk(
            1,
            "Reference",
            "VirtIO Baseline",
            1,
            2,
            (24_840, 19_260),
            (21_580, 16_830),
            (2_840, 2_190),
            (14_250, 10_870),
        ),
        mk(
            2,
            "Reference",
            "SATA III SSD Ref",
            4,
            3,
            (53_420, 48_650),
            (49_200, 44_810),
            (4_480, 11_820),
            (31_260, 27_640),
        ),
        mk(
            3,
            "Reference",
            "NVMe Gen3 Ref",
            8,
            3,
            (284_050, 219_000),
            (241_020, 189_040),
            (6_850, 21_400),
            (118_000, 96_050),
        ),
    ]
}

/// Pure application state shared across UI rendering, host tests, and FreeModOS event loop.
#[derive(Clone, Debug)]
pub struct AppState {
    pub tab: Tab,
    pub config: BenchConfig,
    pub active_run: BenchmarkRun,
    pub history: Vec<BenchmarkRun>,
    pub selected_history: usize,
    pub baseline_idx: usize,
    pub history_scroll: usize,
    pub history_filter: String,
    pub next_run_id: u32,
    pub volume: VolumeInfo,
    pub progress: RunProgress,
    pub status_msg: String,
    pub hover: Option<Hit>,
    pub focused_node: Option<u32>,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new(loaded_history: Option<Vec<BenchmarkRun>>, volume: VolumeInfo) -> Self {
        let history = match loaded_history {
            Some(v) if !v.is_empty() => v,
            _ => starter_runs(),
        };
        let next_run_id = history.iter().map(|r| r.id).max().unwrap_or(0).saturating_add(1);
        let active_run = history[0].clone();
        let baseline_idx = if history.len() > 1 { 1 } else { 0 };
        let mut sem_log = SemanticLogger::new("diskbench");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "diskbench",
            &format!(
                "runs={} vol={} free={}/{}MiB",
                history.len(),
                volume.mount,
                volume.free_mib(),
                volume.total_mib()
            ),
        );
        Self {
            tab: Tab::Benchmark,
            config: BenchConfig::default(),
            active_run,
            history,
            selected_history: 0,
            baseline_idx,
            history_scroll: 0,
            history_filter: String::new(),
            next_run_id,
            volume,
            progress: RunProgress::default(),
            status_msg: String::from(
                "Ready  •  Click Run All or SEQ1M/RND4K to benchmark /home/.appdata/diskbench",
            ),
            hover: None,
            focused_node: None,
            sem_log,
        }
    }

    pub fn baseline_run(&self) -> &BenchmarkRun {
        self.history
            .get(self.baseline_idx)
            .unwrap_or(&self.active_run)
    }

    pub fn filtered_history_indices(&self) -> Vec<usize> {
        let q = ascii_lower_trim(&self.history_filter);
        if q.is_empty() {
            return (0..self.history.len()).collect();
        }
        let mut out = Vec::new();
        for (idx, run) in self.history.iter().enumerate() {
            let kind_tag = if run.is_real { "real live" } else { "ref reference" };
            if ascii_contains_ci(&run.label, &q)
                || ascii_contains_ci(&run.timestamp, &q)
                || ascii_contains_ci(run.storage_tier(), &q)
                || ascii_contains_ci(run.pattern.label(), &q)
                || ascii_contains_ci(kind_tag, &q)
            {
                out.push(idx);
            }
        }
        out
    }

    pub fn filtered_history_len(&self) -> usize {
        if self.history_filter.trim().is_empty() {
            self.history.len()
        } else {
            self.filtered_history_indices().len()
        }
    }

    pub fn can_scroll_history_down(&self) -> bool {
        let max_s = self.filtered_history_len().saturating_sub(VISIBLE_HISTORY_ROWS);
        self.history_scroll < max_s
    }

    pub fn set_history_filter(&mut self, query: &str) {
        let mut clean = String::new();
        for ch in query.chars() {
            if ch.is_ascii() && !ch.is_ascii_control() {
                if clean.len() >= 40 {
                    break;
                }
                clean.push(ch);
            }
        }
        self.history_filter = clean;
        self.history_scroll = 0;
        let filtered = self.filtered_history_indices();
        if let Some(&first) = filtered.first() {
            if !filtered.contains(&self.selected_history) {
                self.selected_history = first;
            }
        }
        self.clamp_history_scroll();
        if self.history_filter.trim().is_empty() {
            self.status_msg = format!("History filter cleared ({} saved runs)", self.history.len());
        } else {
            self.status_msg = format!(
                "Filter '{}': {} of {} saved runs",
                self.history_filter.trim(),
                filtered.len(),
                self.history.len()
            );
        }
    }

    pub fn clear_history_filter(&mut self) -> bool {
        if self.history_filter.is_empty() {
            return false;
        }
        self.set_history_filter("");
        true
    }

    pub fn is_filter_focused(&self) -> bool {
        self.tab == Tab::History && self.focused_node == Some(sem_id::HIST_FILTER)
    }

    pub fn focus_history_filter(&mut self) {
        self.tab = Tab::History;
        self.focused_node = Some(sem_id::HIST_FILTER);
        self.status_msg = String::from(
            "Filter history — type label, tier, or 'real'/'ref' (Esc to clear)",
        );
    }

    pub fn record_real_run(&mut self, mut run: BenchmarkRun) {
        run.id = self.next_run_id;
        self.next_run_id = self.next_run_id.saturating_add(1);
        if run.label.is_empty() || run.label.starts_with("Live Run #") {
            run.label = format!("Live Run #{}", run.id);
        }
        self.active_run = run.clone();
        // Insert newest run at front so it is immediately visible at top of History.
        self.history.insert(0, run);
        if self.history.len() > MAX_HISTORY {
            self.history.truncate(MAX_HISTORY);
        }
        self.selected_history = 0;
        self.history_scroll = 0;
        // Shift baseline index so it continues pointing to the same reference run.
        if self.baseline_idx + 1 < self.history.len() {
            self.baseline_idx += 1;
        }
    }

    pub fn load_selected_history(&mut self) -> bool {
        if let Some(run) = self.history.get(self.selected_history).cloned() {
            self.status_msg = format!("Loaded '{}' into Benchmark view", run.label);
            self.active_run = run;
            self.tab = Tab::Benchmark;
            self.focused_node = Some(sem_id::TAB_BENCH);
            true
        } else {
            false
        }
    }

    pub fn set_selected_as_baseline(&mut self) -> bool {
        if self.selected_history < self.history.len() {
            self.baseline_idx = self.selected_history;
            let name = self.history[self.baseline_idx].label.clone();
            self.status_msg = format!("Baseline set to '{}'", name);
            true
        } else {
            false
        }
    }

    pub fn cycle_baseline(&mut self) {
        if !self.history.is_empty() {
            self.baseline_idx = (self.baseline_idx + 1) % self.history.len();
            let name = self.history[self.baseline_idx].label.clone();
            self.status_msg = format!("Comparing against '{}'", name);
        }
    }

    pub fn cycle_baseline_rev(&mut self) {
        if !self.history.is_empty() {
            self.baseline_idx = (self.baseline_idx + self.history.len() - 1) % self.history.len();
            let name = self.history[self.baseline_idx].label.clone();
            self.status_msg = format!("Comparing against '{}'", name);
        }
    }

    pub fn delete_selected_history(&mut self) -> bool {
        if self.history.len() <= 1 || self.selected_history >= self.history.len() {
            self.status_msg = String::from("Keep at least one entry in history");
            return false;
        }
        let removed_idx = self.selected_history;
        let removed = self.history.remove(removed_idx);
        if removed_idx < self.baseline_idx {
            self.baseline_idx = self.baseline_idx.saturating_sub(1);
        } else if self.baseline_idx >= self.history.len() {
            self.baseline_idx = self.history.len() - 1;
        }
        if self.selected_history >= self.history.len() {
            self.selected_history = self.history.len() - 1;
        }
        let filtered = self.filtered_history_indices();
        if let Some(&first) = filtered.first() {
            if !filtered.contains(&self.selected_history) {
                self.selected_history = first;
            }
        }
        self.clamp_history_scroll();
        self.status_msg = format!("Deleted '{}'", removed.label);
        true
    }

    pub fn move_history_selection(&mut self, delta: i32) {
        let filtered = self.filtered_history_indices();
        if filtered.is_empty() {
            return;
        }
        let cur_pos = filtered
            .iter()
            .position(|&orig| orig == self.selected_history)
            .unwrap_or(0);
        let max_pos = (filtered.len() - 1) as i32;
        let next_pos = (cur_pos as i32 + delta).clamp(0, max_pos) as usize;
        self.selected_history = filtered[next_pos];
        if next_pos < self.history_scroll {
            self.history_scroll = next_pos;
        } else if next_pos >= self.history_scroll + VISIBLE_HISTORY_ROWS {
            self.history_scroll = next_pos + 1 - VISIBLE_HISTORY_ROWS;
        }
        self.clamp_history_scroll();
        let vis = next_pos.saturating_sub(self.history_scroll);
        if !self.is_filter_focused() && vis < VISIBLE_HISTORY_ROWS {
            self.focused_node = Some(sem_id::HIST_ROW_BASE + vis as u32);
        }
        if let Some(run) = self.history.get(self.selected_history) {
            self.status_msg = format!(
                "Selected '{}' ({} pts, {})",
                run.label,
                format_u64_commas(run.composite_score() as u64),
                run.storage_tier()
            );
        }
    }

    pub fn clamp_history_scroll(&mut self) {
        let max_scroll = self.filtered_history_len().saturating_sub(VISIBLE_HISTORY_ROWS);
        if self.history_scroll > max_scroll {
            self.history_scroll = max_scroll;
        }
    }

    pub fn scroll_history_by(&mut self, delta: i32) -> bool {
        let max_scroll = self.filtered_history_len().saturating_sub(VISIBLE_HISTORY_ROWS);
        let old = self.history_scroll;
        if delta < 0 {
            self.history_scroll = self
                .history_scroll
                .saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.history_scroll = self
                .history_scroll
                .saturating_add(delta as usize)
                .min(max_scroll);
        }
        self.history_scroll != old
    }

    pub fn scroll_history_to(&mut self, pos: usize) -> bool {
        let max_scroll = self.filtered_history_len().saturating_sub(VISIBLE_HISTORY_ROWS);
        let clamped = pos.min(max_scroll);
        if self.history_scroll == clamped {
            return false;
        }
        self.history_scroll = clamped;
        true
    }

    pub fn status_summary(&self) -> String {
        if self.progress.running {
            format!(
                "tab={} | RUNNING {}% ({}) | {}x {}MiB {}",
                self.tab.title(),
                self.progress.overall_pct,
                self.progress.detail,
                self.config.passes,
                self.config.size_mib,
                self.config.pattern.short()
            )
        } else {
            format!(
                "tab={} | {} ({} pts) | {}x {}MiB {} {} | {}/{}MiB free",
                self.tab.title(),
                self.active_run.label,
                format_u64_commas(self.active_run.composite_score() as u64),
                self.config.passes,
                self.config.size_mib,
                self.config.pattern.short(),
                self.config.unit.label(),
                self.volume.free_mib(),
                self.volume.total_mib()
            )
        }
    }

    pub fn switch_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.focused_node = Some(match tab {
            Tab::Benchmark => sem_id::TAB_BENCH,
            Tab::Charts => sem_id::TAB_CHARTS,
            Tab::History => sem_id::TAB_HISTORY,
        });
        if !self.progress.running {
            self.status_msg = match tab {
                Tab::Benchmark => format!(
                    "Benchmark view  •  {} ({} pts)",
                    self.active_run.label,
                    format_u64_commas(self.active_run.composite_score() as u64)
                ),
                Tab::Charts => format!(
                    "Charts view  •  {} vs {}",
                    self.active_run.label,
                    self.baseline_run().label
                ),
                Tab::History => format!(
                    "History view  •  {} saved run(s)  •  [Ctrl+F] Filter",
                    self.history.len()
                ),
            };
        }
    }

    pub fn move_benchmark_focus(&mut self, delta: i32) {
        let cur = match self.focused_node {
            Some(id) if (sem_id::RUN_SEQ1M..=sem_id::RUN_RND64K).contains(&id) => {
                (id - sem_id::RUN_SEQ1M) as i32
            }
            _ => {
                if delta > 0 { -1 } else { 4 }
            }
        };
        let next = (cur + delta).clamp(0, 3) as usize;
        let kind = TestKind::ALL[next];
        self.focused_node = Some(sem_id::RUN_SEQ1M + next as u32);
        if !self.progress.running {
            self.status_msg = format!(
                "Focused {} ({})  •  Press Enter to run single test",
                kind.short_name(),
                kind.sub_label()
            );
        }
    }

    pub fn reset_starters(&mut self) {
        let starters = starter_runs();
        for s in starters {
            if !self.history.iter().any(|h| !h.is_real && h.label == s.label) {
                self.history.push(s);
            }
        }
        if self.history.len() > MAX_HISTORY {
            self.history.truncate(MAX_HISTORY);
        }
        self.clamp_history_scroll();
        self.status_msg = String::from("Restored reference baseline presets");
    }
}

pub(crate) fn ascii_lower_trim(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(crate) fn ascii_contains_ci(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let h: String = haystack.chars().map(|c| c.to_ascii_lowercase()).collect();
    h.contains(needle_lower)
}

/// High-level action produced by click/keyboard handlers for the platform layer to execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Redraw,
    StartAll,
    StartSingle(TestKind),
    StopBench,
    RefreshVolume,
    ExportReport,
    PersistHistory,
}

/// Deterministic buffer filler & lightweight verification helpers (shared between engine & target).
pub fn xorshift64(state: &mut u64) -> u64 {
    let mut x = if *state == 0 { 0x9E37_79B9_7F4A_7C15 } else { *state };
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Fills a benchmark write buffer with the configured pattern and embeds a verifiable
/// block header `(magic ^ block_id)` in the first 8 bytes and last 8 bytes.
pub fn fill_pattern_buffer(buf: &mut [u8], pattern: DataPattern, block_id: u64) {
    match pattern {
        DataPattern::ZeroFill => {
            buf.fill(0);
        }
        DataPattern::Mixed => {
            for (i, b) in buf.iter_mut().enumerate() {
                *b = if (i & 1) == 0 { 0x55 } else { 0xAA };
            }
        }
        DataPattern::Random => {
            let mut rng = 0xD15C_BEEF_1234_5678u64 ^ block_id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            for chunk in buf.chunks_exact_mut(8) {
                chunk.copy_from_slice(&xorshift64(&mut rng).to_le_bytes());
            }
            let rem = buf.len() % 8;
            if rem > 0 {
                let tail = xorshift64(&mut rng).to_le_bytes();
                let start = buf.len() - rem;
                buf[start..].copy_from_slice(&tail[..rem]);
            }
        }
    }
    if buf.len() >= 16 {
        let tag = block_tag(pattern, block_id).to_le_bytes();
        buf[..8].copy_from_slice(&tag);
        let end = buf.len() - 8;
        buf[end..].copy_from_slice(&tag);
    }
}

pub const fn block_tag(pattern: DataPattern, block_id: u64) -> u64 {
    let salt = match pattern {
        DataPattern::Random => 0xA5A5_5A5A_D15B_E101,
        DataPattern::ZeroFill => 0x0000_0000_D15B_E202,
        DataPattern::Mixed => 0x55AA_55AA_D15B_E303,
    };
    salt ^ block_id.wrapping_mul(0x517C_C1B7_2722_0A95)
}

/// Fast O(1) verification that a read-back block still carries its written head & tail stamps.
pub fn verify_pattern_buffer(buf: &[u8], pattern: DataPattern, block_id: u64) -> bool {
    if buf.len() < 16 {
        return true;
    }
    let expected = block_tag(pattern, block_id).to_le_bytes();
    buf[..8] == expected && buf[buf.len() - 8..] == expected
}

/// Returns a block-aligned pseudo-random file offset strictly within `[0, file_size - block_size]`.
pub fn random_block_offset(rng: &mut u64, file_size: u64, block_size: u64) -> u64 {
    if block_size == 0 || file_size <= block_size {
        return 0;
    }
    let slots = file_size / block_size;
    if slots <= 1 {
        return 0;
    }
    (xorshift64(rng) % slots) * block_size
}

// ============================================================================
// Formatting Helpers (zero-float)
// ============================================================================

/// Formats `mbps_x100` (e.g. `24840` -> `"248.40"`, `284050` -> `"2840.5"`).
pub fn format_mbps_x100(v: u64) -> String {
    let whole = v / 100;
    let frac = v % 100;
    if whole >= 1000 {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

pub fn format_u64_commas(mut n: u64) -> String {
    if n < 1000 {
        return format!("{n}");
    }
    let mut parts = Vec::new();
    while n >= 1000 {
        parts.push(format!("{:03}", n % 1000));
        n /= 1000;
    }
    let mut out = format!("{n}");
    for p in parts.into_iter().rev() {
        out.push(',');
        out.push_str(&p);
    }
    out
}

/// Formats IOPS concisely (`7270` -> `"7,270"`, `125400` -> `"125.4k"`).
pub fn format_iops(iops: u64) -> String {
    if iops >= 100_000 {
        format!("{}.{}k", iops / 1000, (iops % 1000) / 100)
    } else {
        format_u64_commas(iops)
    }
}

/// Formats microsecond latency nicely (`85` -> `"85 us"`, `4020` -> `"4.02 ms"`).
pub fn format_latency_us(us: u64) -> String {
    if us == 0 {
        String::from("--")
    } else if us >= 100_000 {
        format!("{}.{} ms", us / 1000, (us % 1000) / 100)
    } else if us >= 1000 {
        format!("{}.{:02} ms", us / 1000, (us % 1000) / 10)
    } else {
        format!("{us} us")
    }
}

/// Formats metric primary value string and unit suffix according to `DisplayUnit`.
pub fn format_metric_primary(m: IoMetric, unit: DisplayUnit) -> (String, &'static str) {
    if !m.is_measured() {
        return (String::from("--"), unit.label());
    }
    match unit {
        DisplayUnit::Mbps => (format_mbps_x100(m.mbps_x100), "MB/s"),
        DisplayUnit::Iops => (format_iops(m.iops), "IOPS"),
        DisplayUnit::LatencyUs => {
            if m.avg_lat_us >= 1000 {
                (
                    format!("{}.{:02}", m.avg_lat_us / 1000, (m.avg_lat_us % 1000) / 10),
                    "ms",
                )
            } else {
                (format!("{}", m.avg_lat_us), "us")
            }
        }
    }
}

/// Secondary telemetry line shown beneath the main readout.
pub fn format_metric_secondary(m: IoMetric, unit: DisplayUnit) -> String {
    if !m.is_measured() {
        return String::from("Not run yet");
    }
    match unit {
        DisplayUnit::Mbps => format!("{} IOPS  •  {}", format_iops(m.iops), format_latency_us(m.avg_lat_us)),
        DisplayUnit::Iops => format!("{} MB/s  •  {}", format_mbps_x100(m.mbps_x100), format_latency_us(m.avg_lat_us)),
        DisplayUnit::LatencyUs => format!("{} MB/s  •  {} IOPS", format_mbps_x100(m.mbps_x100), format_iops(m.iops)),
    }
}

/// Signed percentage delta of `current` vs `baseline` (e.g. `"+14%"`, `"-8%"`, `"0%"`).
pub fn format_delta_pct(current: u64, baseline: u64) -> String {
    if baseline == 0 || current == 0 {
        return String::from("--");
    }
    if current >= baseline {
        let diff = ((current - baseline).saturating_mul(100) / baseline).min(999);
        if diff == 0 {
            String::from("0%")
        } else {
            format!("+{diff}%")
        }
    } else {
        let diff = ((baseline - current).saturating_mul(100) / baseline).min(99);
        if diff == 0 {
            String::from("0%")
        } else {
            format!("-{diff}%")
        }
    }
}

// ============================================================================
// Exact Layout Geometry & Hit Testing (800 x 560 window)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    VolumeBadge,
    // Benchmark tab
    RunAll,
    PassesBtn,
    SizeBtn,
    PatternBtn,
    UnitSeg(DisplayUnit),
    ExportBtn,
    RunSingle(TestKind),
    // Charts tab
    CycleBaseline,
    // History tab
    HistoryLoad,
    HistorySetBaseline,
    HistoryDelete,
    HistoryExport,
    HistoryRestorePresets,
    HistoryFilter,
    HistoryFilterClear,
    HistoryRow(usize),
    HistoryScrollUp,
    HistoryScrollDown,
}

pub mod layout {
    use super::*;

    pub const APP_CTL_RECT: Rect = Rect::from_xywh(1, 1, WIN_W as i32 - 2, TITLEBAR_H - 2);
    pub const HEADER_BAR: Rect = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, 68);
    pub const STATUS_BAR: Rect = Rect::new(1, 532, WIN_W as i32 - 1, WIN_H as i32 - 1);

    pub const fn tab_rect(tab: Tab) -> Rect {
        match tab {
            Tab::Benchmark => Rect::from_xywh(12, 37, 108, 26),
            Tab::Charts => Rect::from_xywh(126, 37, 94, 26),
            Tab::History => Rect::from_xywh(226, 37, 96, 26),
        }
    }

    pub const VOLUME_BADGE: Rect = Rect::from_xywh(456, 37, 330, 26);

    // Benchmark Tab toolbar (y = 76..112, height 36)
    pub const RUN_ALL_BTN: Rect = Rect::from_xywh(14, 76, 114, 36);
    pub const PASSES_BTN: Rect = Rect::from_xywh(136, 76, 98, 36);
    pub const SIZE_BTN: Rect = Rect::from_xywh(242, 76, 108, 36);
    pub const PATTERN_BTN: Rect = Rect::from_xywh(358, 76, 126, 36);
    pub const UNIT_BAR: Rect = Rect::from_xywh(492, 76, 180, 36);
    pub const EXPORT_BTN: Rect = Rect::from_xywh(680, 76, 106, 36);

    pub const fn unit_seg_rect(u: DisplayUnit) -> Rect {
        match u {
            DisplayUnit::Mbps => Rect::from_xywh(492, 76, 60, 36),
            DisplayUnit::Iops => Rect::from_xywh(552, 76, 60, 36),
            DisplayUnit::LatencyUs => Rect::from_xywh(612, 76, 60, 36),
        }
    }

    // 4 CrystalDiskMark benchmark rows (y = 142..362)
    pub const fn row_y(idx: usize) -> i32 {
        142 + (idx as i32) * 56
    }

    pub const fn row_btn_rect(kind: TestKind) -> Rect {
        Rect::from_xywh(14, row_y(kind.index()), 154, 50)
    }

    pub const fn row_read_rect(kind: TestKind) -> Rect {
        Rect::from_xywh(176, row_y(kind.index()), 300, 50)
    }

    pub const fn row_write_rect(kind: TestKind) -> Rect {
        Rect::from_xywh(484, row_y(kind.index()), 302, 50)
    }

    // Bottom split panels on Benchmark tab (y = 370..524)
    pub const BENCH_CHART_CARD: Rect = Rect::from_xywh(14, 370, 462, 154);
    pub const BENCH_HEALTH_CARD: Rect = Rect::from_xywh(484, 370, 302, 154);

    // Charts Tab controls & cards (aligned 36px toolbar height)
    pub const CHARTS_BASELINE_BTN: Rect = Rect::from_xywh(14, 76, 350, 36);
    pub const CHARTS_EXPORT_BTN: Rect = Rect::from_xywh(372, 76, 112, 36);
    pub const CHARTS_RUN_BTN: Rect = Rect::from_xywh(680, 76, 106, 36);
    pub const CHARTS_MAIN_CARD: Rect = Rect::from_xywh(14, 118, 772, 200);
    pub const CHARTS_LAT_CARD: Rect = Rect::from_xywh(14, 326, 392, 198);
    pub const CHARTS_TIER_CARD: Rect = Rect::from_xywh(414, 326, 372, 198);

    // History Tab controls & table (aligned 36px toolbar height + live filter box)
    pub const HIST_LOAD_BTN: Rect = Rect::from_xywh(14, 76, 90, 36);
    pub const HIST_BASE_BTN: Rect = Rect::from_xywh(110, 76, 92, 36);
    pub const HIST_DEL_BTN: Rect = Rect::from_xywh(208, 76, 74, 36);
    pub const HIST_EXPORT_BTN: Rect = Rect::from_xywh(288, 76, 80, 36);
    pub const HIST_PRESETS_BTN: Rect = Rect::from_xywh(374, 76, 104, 36);
    pub const HIST_FILTER_BOX: Rect = Rect::from_xywh(484, 76, 188, 36);
    pub const HIST_FILTER_CLEAR: Rect = Rect::from_xywh(646, 82, 22, 24);
    pub const HIST_RUN_BTN: Rect = Rect::from_xywh(680, 76, 106, 36);

    pub const HIST_TABLE_CARD: Rect = Rect::from_xywh(14, 118, 772, 272);
    pub const HIST_TABLE_HEADER: Rect = Rect::new(20, 122, 748, 144);
    pub const HIST_SCROLL_UP: Rect = Rect::from_xywh(752, 121, 28, 22);
    pub const HIST_SCROLL_DOWN: Rect = Rect::from_xywh(752, 362, 28, 22);
    pub const HIST_DETAIL_CARD: Rect = Rect::from_xywh(14, 398, 772, 126);

    pub const fn hist_row_rect(visible_idx: usize) -> Rect {
        Rect::from_xywh(20, 146 + (visible_idx as i32) * 29, 728, 27)
    }
}

pub fn hit_test(
    tab: Tab,
    x: i32,
    y: i32,
    history_len: usize,
    history_scroll: usize,
) -> Option<Hit> {
    for t in Tab::ALL {
        if layout::tab_rect(t).contains_point(x, y) {
            return Some(Hit::Tab(t));
        }
    }
    if layout::VOLUME_BADGE.contains_point(x, y) {
        return Some(Hit::VolumeBadge);
    }

    match tab {
        Tab::Benchmark => {
            if layout::RUN_ALL_BTN.contains_point(x, y) {
                return Some(Hit::RunAll);
            }
            if layout::PASSES_BTN.contains_point(x, y) {
                return Some(Hit::PassesBtn);
            }
            if layout::SIZE_BTN.contains_point(x, y) {
                return Some(Hit::SizeBtn);
            }
            if layout::PATTERN_BTN.contains_point(x, y) {
                return Some(Hit::PatternBtn);
            }
            for u in [DisplayUnit::Mbps, DisplayUnit::Iops, DisplayUnit::LatencyUs] {
                if layout::unit_seg_rect(u).contains_point(x, y) {
                    return Some(Hit::UnitSeg(u));
                }
            }
            if layout::EXPORT_BTN.contains_point(x, y) {
                return Some(Hit::ExportBtn);
            }
            for k in TestKind::ALL {
                if layout::row_btn_rect(k).contains_point(x, y) {
                    return Some(Hit::RunSingle(k));
                }
            }
        }
        Tab::Charts => {
            if layout::CHARTS_BASELINE_BTN.contains_point(x, y) {
                return Some(Hit::CycleBaseline);
            }
            if layout::CHARTS_EXPORT_BTN.contains_point(x, y) {
                return Some(Hit::ExportBtn);
            }
            for u in [DisplayUnit::Mbps, DisplayUnit::Iops, DisplayUnit::LatencyUs] {
                if layout::unit_seg_rect(u).contains_point(x, y) {
                    return Some(Hit::UnitSeg(u));
                }
            }
            if layout::CHARTS_RUN_BTN.contains_point(x, y) {
                return Some(Hit::RunAll);
            }
        }
        Tab::History => {
            if layout::HIST_LOAD_BTN.contains_point(x, y) {
                return Some(Hit::HistoryLoad);
            }
            if layout::HIST_BASE_BTN.contains_point(x, y) {
                return Some(Hit::HistorySetBaseline);
            }
            if layout::HIST_DEL_BTN.contains_point(x, y) {
                return Some(Hit::HistoryDelete);
            }
            if layout::HIST_EXPORT_BTN.contains_point(x, y) {
                return Some(Hit::HistoryExport);
            }
            if layout::HIST_PRESETS_BTN.contains_point(x, y) {
                return Some(Hit::HistoryRestorePresets);
            }
            if layout::HIST_FILTER_CLEAR.contains_point(x, y) {
                return Some(Hit::HistoryFilterClear);
            }
            if layout::HIST_FILTER_BOX.contains_point(x, y) {
                return Some(Hit::HistoryFilter);
            }
            if layout::HIST_RUN_BTN.contains_point(x, y) {
                return Some(Hit::RunAll);
            }
            if layout::HIST_SCROLL_UP.contains_point(x, y) {
                return Some(Hit::HistoryScrollUp);
            }
            if layout::HIST_SCROLL_DOWN.contains_point(x, y) {
                return Some(Hit::HistoryScrollDown);
            }
            for vis in 0..VISIBLE_HISTORY_ROWS {
                let row_idx = history_scroll + vis;
                if row_idx < history_len && layout::hist_row_rect(vis).contains_point(x, y) {
                    return Some(Hit::HistoryRow(row_idx));
                }
            }
        }
    }
    None
}

impl AppState {
    pub fn apply_click(&mut self, hit: Hit) -> Action {
        match hit {
            Hit::Tab(t) => {
                if self.tab != t {
                    self.switch_tab(t);
                    Action::Redraw
                } else {
                    self.focused_node = Some(match t {
                        Tab::Benchmark => sem_id::TAB_BENCH,
                        Tab::Charts => sem_id::TAB_CHARTS,
                        Tab::History => sem_id::TAB_HISTORY,
                    });
                    Action::None
                }
            }
            Hit::VolumeBadge => {
                self.focused_node = Some(sem_id::VOLUME_BTN);
                Action::RefreshVolume
            }
            Hit::RunAll => {
                self.focused_node = Some(sem_id::RUN_ALL);
                if self.progress.running {
                    Action::StopBench
                } else {
                    self.tab = Tab::Benchmark;
                    Action::StartAll
                }
            }
            Hit::RunSingle(k) => {
                self.focused_node = Some(sem_id::RUN_SEQ1M + k.index() as u32);
                if self.progress.running {
                    Action::StopBench
                } else {
                    self.tab = Tab::Benchmark;
                    Action::StartSingle(k)
                }
            }
            Hit::PassesBtn => {
                self.focused_node = Some(sem_id::PASSES);
                if !self.progress.running {
                    self.config.cycle_passes();
                    self.status_msg = format!("Pass count set to {}x", self.config.passes);
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::SizeBtn => {
                self.focused_node = Some(sem_id::SIZE);
                if !self.progress.running {
                    self.config.cycle_size();
                    self.status_msg = format!("Test file size set to {} MiB", self.config.size_mib);
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::PatternBtn => {
                self.focused_node = Some(sem_id::PATTERN);
                if !self.progress.running {
                    self.config.cycle_pattern();
                    self.status_msg = format!("Test pattern set to {}", self.config.pattern.label());
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::UnitSeg(u) => {
                self.focused_node = Some(match u {
                    DisplayUnit::Mbps => sem_id::UNIT_MBPS,
                    DisplayUnit::Iops => sem_id::UNIT_IOPS,
                    DisplayUnit::LatencyUs => sem_id::UNIT_LAT,
                });
                if self.config.unit != u {
                    self.config.unit = u;
                    self.status_msg = format!("Display unit switched to {}", u.label());
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::ExportBtn => {
                self.focused_node = Some(sem_id::EXPORT);
                Action::ExportReport
            }
            Hit::HistoryExport => {
                self.focused_node = Some(sem_id::HIST_EXPORT);
                Action::ExportReport
            }
            Hit::CycleBaseline => {
                self.focused_node = Some(sem_id::CHARTS_BASELINE);
                self.cycle_baseline();
                Action::Redraw
            }
            Hit::HistoryLoad => {
                if self.load_selected_history() {
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::HistorySetBaseline => {
                self.focused_node = Some(sem_id::HIST_BASE);
                if self.set_selected_as_baseline() {
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::HistoryDelete => {
                self.focused_node = Some(sem_id::HIST_DEL);
                if self.delete_selected_history() {
                    Action::PersistHistory
                } else {
                    Action::Redraw
                }
            }
            Hit::HistoryRestorePresets => {
                self.focused_node = Some(sem_id::HIST_PRESETS);
                self.reset_starters();
                Action::PersistHistory
            }
            Hit::HistoryFilter => {
                self.focus_history_filter();
                Action::Redraw
            }
            Hit::HistoryFilterClear => {
                if !self.history_filter.is_empty() {
                    self.clear_history_filter();
                    self.focused_node = Some(sem_id::HIST_FILTER);
                } else {
                    self.focus_history_filter();
                }
                Action::Redraw
            }
            Hit::HistoryRow(filtered_pos) => {
                let filtered = self.filtered_history_indices();
                if let Some(&orig_idx) = filtered.get(filtered_pos) {
                    self.selected_history = orig_idx;
                    let vis = filtered_pos.saturating_sub(self.history_scroll);
                    if vis < VISIBLE_HISTORY_ROWS {
                        self.focused_node = Some(sem_id::HIST_ROW_BASE + vis as u32);
                    }
                    self.status_msg = format!(
                        "Selected '{}' ({} pts, {})",
                        self.history[orig_idx].label,
                        format_u64_commas(self.history[orig_idx].composite_score() as u64),
                        self.history[orig_idx].storage_tier()
                    );
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::HistoryScrollUp => {
                self.focused_node = Some(sem_id::HIST_SCROLL_UP);
                if self.history_scroll > 0 {
                    self.history_scroll -= 1;
                    Action::Redraw
                } else {
                    Action::None
                }
            }
            Hit::HistoryScrollDown => {
                self.focused_node = Some(sem_id::HIST_SCROLL_DOWN);
                if self.can_scroll_history_down() {
                    self.history_scroll += 1;
                    Action::Redraw
                } else {
                    Action::None
                }
            }
        }
    }

    /// Handles normalized ASCII key commands (shared between target & host unit tests).
    pub fn apply_ascii_key(&mut self, ch: u8) -> Action {
        // When typing in the History filter textbox, route printable ASCII and Backspace to it.
        if self.is_filter_focused() {
            match ch {
                0x08 | 0x7F => {
                    if !self.history_filter.is_empty() {
                        let mut next = self.history_filter.clone();
                        next.pop();
                        self.set_history_filter(&next);
                        return Action::Redraw;
                    }
                    return Action::None;
                }
                b'\r' => {
                    let has_rows = !self.filtered_history_indices().is_empty();
                    self.focused_node = if has_rows {
                        Some(sem_id::HIST_ROW_BASE)
                    } else {
                        None
                    };
                    return Action::Redraw;
                }
                b'\t' => {
                    self.switch_tab(self.tab.next());
                    return Action::Redraw;
                }
                0x20..=0x7E => {
                    if self.history_filter.len() < 40 {
                        let mut next = self.history_filter.clone();
                        next.push(ch as char);
                        self.set_history_filter(&next);
                        return Action::Redraw;
                    }
                    return Action::None;
                }
                _ => return Action::None,
            }
        }

        match ch {
            b'\r' => {
                if self.tab == Tab::History {
                    if self.load_selected_history() {
                        Action::Redraw
                    } else {
                        Action::None
                    }
                } else if let Some(fid) = self.focused_node {
                    if !matches!(fid, sem_id::TAB_BENCH | sem_id::TAB_CHARTS | sem_id::TAB_HISTORY) {
                        let (outcome, act) =
                            handle_semantic_act_with_action(self, fid, SemanticAction::Invoke);
                        if outcome == SemanticOutcome::Ok {
                            return act;
                        }
                    }
                    if self.progress.running {
                        Action::StopBench
                    } else {
                        self.tab = Tab::Benchmark;
                        Action::StartAll
                    }
                } else if self.progress.running {
                    Action::StopBench
                } else {
                    self.tab = Tab::Benchmark;
                    Action::StartAll
                }
            }
            b' ' | b'r' | b'R' => {
                if self.progress.running {
                    Action::StopBench
                } else {
                    self.tab = Tab::Benchmark;
                    Action::StartAll
                }
            }
            b'1' => self.apply_click(Hit::RunSingle(TestKind::Seq1M)),
            b'2' => self.apply_click(Hit::RunSingle(TestKind::Seq128K)),
            b'3' => self.apply_click(Hit::RunSingle(TestKind::Rnd4K)),
            b'4' => self.apply_click(Hit::RunSingle(TestKind::Rnd64K)),
            b'p' | b'P' => self.apply_click(Hit::PassesBtn),
            b's' | b'S' => self.apply_click(Hit::SizeBtn),
            b'd' | b'D' => self.apply_click(Hit::PatternBtn),
            b'u' | b'U' => {
                self.config.cycle_unit();
                self.status_msg = format!("Display unit switched to {}", self.config.unit.label());
                Action::Redraw
            }
            b'b' | b'B' => {
                if self.tab == Tab::History {
                    self.set_selected_as_baseline();
                } else {
                    self.cycle_baseline();
                }
                Action::Redraw
            }
            b'c' | b'C' => Action::ExportReport,
            b'/' if self.tab == Tab::History => {
                self.focus_history_filter();
                Action::Redraw
            }
            b'\t' => {
                self.switch_tab(self.tab.next());
                Action::Redraw
            }
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_calculation_handles_throughput_iops_latency_and_zero_ns() {
        // 2 MiB (2_097_152 bytes) in 10 ms (10_000_000 ns) -> 209.71 MB/s
        let m = IoMetric::from_measurement(2_097_152, 2, 10_000_000, 4800, 5200);
        assert_eq!(m.mbps_x100, 20_971);
        assert_eq!(m.iops, 200);
        assert_eq!(m.avg_lat_us, 5000);
        assert_eq!(m.min_lat_us, 4800);
        assert_eq!(m.max_lat_us, 5200);

        // Zero ns must never divide by zero.
        let fast = IoMetric::from_measurement(4096, 1, 0, 0, 0);
        assert!(fast.mbps_x100 > 0);
        assert!(fast.iops > 0);
        assert_eq!(fast.avg_lat_us, 1);

        // Zero bytes returns EMPTY cleanly.
        assert_eq!(IoMetric::from_measurement(0, 10, 1000, 0, 0), IoMetric::EMPTY);
    }

    #[test]
    fn formatting_helpers_are_accurate_and_clean() {
        assert_eq!(format_mbps_x100(0), "0.00");
        assert_eq!(format_mbps_x100(24_840), "248.40");
        assert_eq!(format_mbps_x100(284_050), "2840.5");
        assert_eq!(format_u64_commas(999), "999");
        assert_eq!(format_u64_commas(12_345), "12,345");
        assert_eq!(format_u64_commas(1_000_000), "1,000,000");
        assert_eq!(format_iops(7_270), "7,270");
        assert_eq!(format_iops(125_400), "125.4k");
        assert_eq!(format_latency_us(0), "--");
        assert_eq!(format_latency_us(85), "85 us");
        assert_eq!(format_latency_us(4_020), "4.02 ms");
        assert_eq!(format_delta_pct(240, 200), "+20%");
        assert_eq!(format_delta_pct(150, 200), "-25%");
        assert_eq!(format_delta_pct(200, 200), "0%");
        assert_eq!(format_delta_pct(200, 0), "--");
    }

    #[test]
    fn pattern_buffer_fill_and_verify_integrity() {
        let mut buf = vec![0u8; 4096];
        for pat in [DataPattern::Random, DataPattern::ZeroFill, DataPattern::Mixed] {
            fill_pattern_buffer(&mut buf, pat, 42);
            assert!(verify_pattern_buffer(&buf, pat, 42));
            assert!(!verify_pattern_buffer(&buf, pat, 43));

            // Corrupt first byte -> verification detects corruption.
            buf[0] ^= 0x01;
            assert!(!verify_pattern_buffer(&buf, pat, 42));
        }
    }

    #[test]
    fn random_block_offset_is_aligned_and_in_bounds() {
        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        let file_size = 2 * 1024 * 1024;
        for &blk in &[4096u64, 65536u64] {
            for _ in 0..500 {
                let off = random_block_offset(&mut rng, file_size, blk);
                assert_eq!(off % blk, 0);
                assert!(off + blk <= file_size);
            }
        }
        // Degenerate sizes never panic.
        assert_eq!(random_block_offset(&mut rng, 0, 4096), 0);
        assert_eq!(random_block_offset(&mut rng, 4096, 4096), 0);
        assert_eq!(random_block_offset(&mut rng, 4096, 0), 0);
    }

    #[test]
    fn composite_score_orders_storage_tiers_monotonically() {
        let runs = starter_runs();
        assert_eq!(runs.len(), 3);
        let virtio = runs[0].composite_score();
        let sata = runs[1].composite_score();
        let nvme = runs[2].composite_score();
        assert!(virtio > 0);
        assert!(virtio < sata);
        assert!(sata < nvme);
        assert_eq!(runs[2].storage_tier(), "NVMe PCIe Class");
        assert_eq!(runs[1].storage_tier(), "SATA III SSD");
    }

    #[test]
    fn tsv_history_round_trip_and_corrupt_line_resilience() {
        let runs = starter_runs();
        let mut tsv = serialize_history(&runs);
        // Inject corrupt, truncated, and blank lines.
        tsv.push_str("\nnot\tenough\tcols\n");
        tsv.push_str("bad_id\t2026\tBad\t1\t1\t1\trand\t1\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\t0\n");

        let parsed = deserialize_history(&tsv);
        assert_eq!(parsed.len(), runs.len());
        for (a, b) in runs.iter().zip(parsed.iter()) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.label, b.label);
            assert_eq!(a.is_real, b.is_real);
            assert_eq!(a.size_mib, b.size_mib);
            assert_eq!(a.passes, b.passes);
            assert_eq!(a.pattern, b.pattern);
            for i in 0..4 {
                assert_eq!(a.results[i].read.mbps_x100, b.results[i].read.mbps_x100);
                assert_eq!(a.results[i].write.mbps_x100, b.results[i].write.mbps_x100);
                assert_eq!(a.results[i].read.iops, b.results[i].read.iops);
                assert_eq!(a.results[i].write.iops, b.results[i].write.iops);
            }
        }
    }

    #[test]
    fn text_report_contains_all_profiles_and_volume_info() {
        let vol = VolumeInfo::fallback();
        let run = &starter_runs()[0];
        let report = run.format_text_report(&vol);
        assert!(report.contains("DiskBench 0.2.0"));
        assert!(report.contains("/home"));
        assert!(report.contains("SEQ1M"));
        assert!(report.contains("SEQ128K"));
        assert!(report.contains("RND4K"));
        assert!(report.contains("RND64K"));
        assert!(report.contains("248.40"));
    }

    #[test]
    fn config_cycling_and_volume_space_clamping() {
        let mut cfg = BenchConfig::default();
        assert_eq!(cfg.size_mib, 1);
        cfg.cycle_size();
        assert_eq!(cfg.size_mib, 2);
        cfg.cycle_passes();
        assert_eq!(cfg.passes, 3);
        cfg.cycle_pattern();
        assert_eq!(cfg.pattern, DataPattern::ZeroFill);
        cfg.cycle_unit();
        assert_eq!(cfg.unit, DisplayUnit::Iops);

        let mut vol = VolumeInfo::fallback();
        vol.live = true;
        vol.free_bytes = 6 * 1024 * 1024;
        assert_eq!(vol.safe_test_size_mib(16), Some(4));
        vol.free_bytes = 2 * 1024 * 1024;
        assert_eq!(vol.safe_test_size_mib(1), None);
        vol.free_bytes = 50 * 1024 * 1024;
        vol.read_only = true;
        assert_eq!(vol.safe_test_size_mib(1), None);
    }

    #[test]
    fn layout_rects_fit_window_and_never_overlap() {
        let client = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
        let check_inside = |r: Rect| {
            assert!(!r.is_empty());
            assert_eq!(r.intersect(client), r, "rect {:?} exceeds client {:?}", r, client);
        };
        let bench_controls = [
            layout::RUN_ALL_BTN,
            layout::PASSES_BTN,
            layout::SIZE_BTN,
            layout::PATTERN_BTN,
            layout::UNIT_BAR,
            layout::EXPORT_BTN,
        ];
        for (i, &a) in bench_controls.iter().enumerate() {
            check_inside(a);
            for &b in &bench_controls[i + 1..] {
                assert!(a.intersect(b).is_empty(), "toolbar overlap: {:?} vs {:?}", a, b);
            }
        }
        for k in TestKind::ALL {
            let b = layout::row_btn_rect(k);
            let r = layout::row_read_rect(k);
            let w = layout::row_write_rect(k);
            check_inside(b);
            check_inside(r);
            check_inside(w);
            assert!(b.intersect(r).is_empty());
            assert!(r.intersect(w).is_empty());
            assert!(w.intersect(layout::BENCH_CHART_CARD).is_empty());
        }
        check_inside(layout::BENCH_CHART_CARD);
        check_inside(layout::BENCH_HEALTH_CARD);
        assert!(layout::BENCH_CHART_CARD.intersect(layout::BENCH_HEALTH_CARD).is_empty());
        check_inside(layout::CHARTS_MAIN_CARD);
        check_inside(layout::CHARTS_LAT_CARD);
        check_inside(layout::CHARTS_TIER_CARD);
        assert!(layout::CHARTS_LAT_CARD.intersect(layout::CHARTS_TIER_CARD).is_empty());
        check_inside(layout::HIST_TABLE_CARD);
        check_inside(layout::HIST_DETAIL_CARD);
        assert!(layout::HIST_TABLE_CARD.intersect(layout::HIST_DETAIL_CARD).is_empty());
    }

    #[test]
    fn hit_testing_and_state_actions_work_across_all_tabs() {
        let mut st = AppState::new(None, VolumeInfo::fallback());

        // Run All button center
        let r = layout::RUN_ALL_BTN;
        let hit = hit_test(st.tab, (r.left + r.right) / 2, (r.top + r.bottom) / 2, st.history.len(), 0);
        assert_eq!(hit, Some(Hit::RunAll));
        assert_eq!(st.apply_click(Hit::RunAll), Action::StartAll);

        // Single test row button (RND4K)
        let r4 = layout::row_btn_rect(TestKind::Rnd4K);
        let hit = hit_test(st.tab, (r4.left + r4.right) / 2, (r4.top + r4.bottom) / 2, st.history.len(), 0);
        assert_eq!(hit, Some(Hit::RunSingle(TestKind::Rnd4K)));

        // Switch to Charts tab via click
        let ct = layout::tab_rect(Tab::Charts);
        let hit = hit_test(st.tab, (ct.left + ct.right) / 2, (ct.top + ct.bottom) / 2, st.history.len(), 0);
        assert_eq!(hit, Some(Hit::Tab(Tab::Charts)));
        assert_eq!(st.apply_click(Hit::Tab(Tab::Charts)), Action::Redraw);
        assert_eq!(st.tab, Tab::Charts);

        // Switch to History tab & select row 1
        st.apply_click(Hit::Tab(Tab::History));
        let hr1 = layout::hist_row_rect(1);
        let hit = hit_test(st.tab, hr1.left + 10, hr1.top + 10, st.history.len(), 0);
        assert_eq!(hit, Some(Hit::HistoryRow(1)));
        st.apply_click(Hit::HistoryRow(1));
        assert_eq!(st.selected_history, 1);

        // Keyboard Tab cycles back to Benchmark
        assert_eq!(st.apply_ascii_key(b'\t'), Action::Redraw);
        assert_eq!(st.tab, Tab::Benchmark);
    }

    #[test]
    fn history_record_and_delete_stay_bounded_and_safe() {
        let mut st = AppState::new(None, VolumeInfo::fallback());
        let initial_len = st.history.len();
        for i in 0..(MAX_HISTORY + 5) {
            let mut run = BenchmarkRun::empty_live(0, format!("2026-12-25 00:00:{i:02}"), st.config);
            run.results[0].read = IoMetric::from_preset(30_000, 1024 * 1024);
            st.record_real_run(run);
        }
        assert_eq!(st.history.len(), MAX_HISTORY);
        assert!(st.history[0].is_real);
        assert!(st.history[0].id > initial_len as u32);
        assert!(st.baseline_idx < st.history.len());

        // Delete down to 1 entry; final delete is cleanly refused.
        while st.history.len() > 1 {
            assert!(st.delete_selected_history());
            assert!(st.selected_history < st.history.len());
            assert!(st.baseline_idx < st.history.len());
        }
        assert!(!st.delete_selected_history());
        assert_eq!(st.history.len(), 1);
    }

    #[test]
    fn charts_and_history_toolbars_fit_and_never_overlap() {
        let client = Rect::new(1, TITLEBAR_H, WIN_W as i32 - 1, WIN_H as i32 - 1);
        let check_disjoint = |rects: &[Rect]| {
            for (i, &a) in rects.iter().enumerate() {
                assert!(!a.is_empty());
                assert_eq!(a.intersect(client), a, "rect {:?} outside client", a);
                for &b in &rects[i + 1..] {
                    assert!(a.intersect(b).is_empty(), "overlap {:?} vs {:?}", a, b);
                }
            }
        };
        check_disjoint(&[
            layout::CHARTS_BASELINE_BTN,
            layout::CHARTS_EXPORT_BTN,
            layout::UNIT_BAR,
            layout::CHARTS_RUN_BTN,
        ]);
        check_disjoint(&[
            layout::HIST_LOAD_BTN,
            layout::HIST_BASE_BTN,
            layout::HIST_DEL_BTN,
            layout::HIST_EXPORT_BTN,
            layout::HIST_PRESETS_BTN,
            layout::HIST_FILTER_BOX,
            layout::HIST_RUN_BTN,
        ]);
    }

    #[test]
    fn history_filter_typing_and_delete_preserves_baseline() {
        let mut st = AppState::new(None, VolumeInfo::fallback());
        st.baseline_idx = 2; // NVMe Gen3 Ref
        st.selected_history = 0; // VirtIO Baseline
        assert!(st.delete_selected_history());
        // Baseline must shift down from index 2 to index 1 (still NVMe Gen3 Ref!)
        assert_eq!(st.history[st.baseline_idx].label, "NVMe Gen3 Ref");

        // Typing into focused filter box filters live and Enter returns to list
        st.focus_history_filter();
        assert!(st.is_filter_focused());
        assert_eq!(st.apply_ascii_key(b's'), Action::Redraw);
        assert_eq!(st.apply_ascii_key(b'a'), Action::Redraw);
        assert_eq!(st.history_filter, "sa");
        assert_eq!(st.filtered_history_len(), 1);
        assert_eq!(st.apply_ascii_key(b'\r'), Action::Redraw);
        assert!(!st.is_filter_focused());
        // Enter on History list loads selected run into Benchmark view
        assert_eq!(st.apply_ascii_key(b'\r'), Action::Redraw);
        assert_eq!(st.tab, Tab::Benchmark);
        assert_eq!(st.active_run.label, "SATA III SSD Ref");
    }

}
