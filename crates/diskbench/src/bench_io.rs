//! Real FreeModOS storage I/O benchmark engine & persistence under `/home/.appdata/diskbench`.
//! Runs incrementally step-by-step on the main loop so the GUI stays 100% responsive,
//! animates live progress bars, cleans up temporary files on finish/cancel/drop, and never panics.

use crate::engine::{
    deserialize_history, fill_pattern_buffer, format_mbps_x100, random_block_offset,
    serialize_history, verify_pattern_buffer, AppState, BenchmarkRun, DataPattern, IoMetric,
    RunProgress, TestKind, VolumeInfo, APPDATA_DIR, APPDATA_ROOT, HISTORY_PATH, REPORT_PATH,
    TEMP_BENCH_PATH,
};
use abi::{Errno, O_CREAT, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY, SEEK_SET};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use userlib::syscall;

const BUF_CAP: usize = 256 * 1024;
const MIB: u64 = 1024 * 1024;

pub fn ensure_appdata_dir() -> Result<(), Errno> {
    match syscall::mkdir(APPDATA_ROOT.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => {}
        Err(e) => return Err(e),
    }
    match syscall::mkdir(APPDATA_DIR.as_bytes()) {
        Ok(()) | Err(Errno::EEXIST) => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn query_volume_info() -> VolumeInfo {
    match syscall::statfs(b"/home") {
        Ok(st) => {
            let raw_label = core::str::from_utf8(&st.label).unwrap_or("").trim();
            let label = if raw_label.is_empty() {
                String::from("HOME")
            } else {
                raw_label.to_string()
            };
            VolumeInfo {
                mount: String::from("/home"),
                label,
                fs_type: String::from("FAT32"),
                total_bytes: st.total_bytes,
                free_bytes: st.free_bytes,
                cluster_bytes: st.cluster_bytes.max(512),
                read_only: (st.flags & abi::STATFS_RO) != 0,
                live: true,
            }
        }
        Err(_) => VolumeInfo::fallback(),
    }
}

pub fn current_timestamp() -> String {
    match syscall::utc_calendar() {
        Ok(t) if t.year > 0 && t.year < 10000 => format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            t.year, t.month, t.day, t.hour, t.minute, t.second
        ),
        _ => {
            let secs = syscall::clock_ns() / 1_000_000_000;
            let mins = secs / 60;
            let rem = secs % 60;
            format!("Up {mins:02}m {rem:02}s")
        }
    }
}

fn write_exact_chunked(fd: u32, mut data: &[u8]) -> Result<(), Errno> {
    while !data.is_empty() {
        let want = data.len().min(abi::MAX_USER_IO_LEN);
        let n = syscall::write(fd, &data[..want])?;
        if n == 0 {
            return Err(Errno::EIO);
        }
        data = &data[n..];
    }
    Ok(())
}

fn write_exact_bulk(fd: u32, mut data: &[u8]) -> Result<(), Errno> {
    while !data.is_empty() {
        let want = data.len().min(abi::MAX_FILE_WRITE_LEN);
        let n = syscall::write_file_bulk(fd, &data[..want])?;
        if n == 0 {
            return Err(Errno::EIO);
        }
        data = &data[n..];
    }
    Ok(())
}

fn read_exact_at(fd: u32, mut offset: u64, mut dst: &mut [u8]) -> Result<(), Errno> {
    while !dst.is_empty() {
        let want = dst.len().min(abi::MAX_FILE_WRITE_LEN);
        let n = match syscall::read_at_advance(fd, &mut dst[..want], offset) {
            Ok(n) => n,
            Err(Errno::ENOSYS) => {
                let small = dst.len().min(abi::MAX_USER_IO_LEN);
                syscall::seek(fd, offset as i64, SEEK_SET)?;
                syscall::read(fd, &mut dst[..small])?
            }
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Err(Errno::EIO);
        }
        offset = offset.saturating_add(n as u64);
        dst = &mut dst[n..];
    }
    Ok(())
}

pub fn load_history() -> Option<Vec<BenchmarkRun>> {
    let fd = syscall::open(HISTORY_PATH.as_bytes(), O_RDONLY).ok()?;
    let mut raw = Vec::new();
    let mut tmp = [0u8; 4096];
    let max_bytes = 64 * 1024;
    loop {
        match syscall::read(fd, &mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > max_bytes {
                    break;
                }
                raw.extend_from_slice(&tmp[..n]);
            }
            Err(_) => break,
        }
    }
    let _ = syscall::close(fd);
    let text = core::str::from_utf8(&raw).ok()?;
    let runs = deserialize_history(text);
    if runs.is_empty() { None } else { Some(runs) }
}

pub fn save_history(runs: &[BenchmarkRun]) -> Result<(), Errno> {
    ensure_appdata_dir()?;
    let text = serialize_history(runs);
    let fd = syscall::open(HISTORY_PATH.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
    let res = write_exact_chunked(fd, text.as_bytes());
    let close_res = syscall::close(fd);
    res.and(close_res)
}

pub fn export_report(run: &BenchmarkRun, vol: &VolumeInfo) -> (bool, bool) {
    let text = run.format_text_report(vol);
    let saved = (|| -> Result<(), Errno> {
        ensure_appdata_dir()?;
        let fd = syscall::open(REPORT_PATH.as_bytes(), O_CREAT | O_WRONLY | O_TRUNC)?;
        let res = write_exact_chunked(fd, text.as_bytes());
        let close_res = syscall::close(fd);
        res.and(close_res)
    })()
    .is_ok();
    let copied = uitk::clipboard::fs_set(uitk::clipboard::CF_UTF8, text.as_bytes()).is_ok();
    (saved, copied)
}

pub fn cleanup_temp_file() {
    let _ = syscall::unlink(TEMP_BENCH_PATH.as_bytes());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    InitTest,
    PrepRandFile,
    SeqWrite,
    SeqRead,
    RandWrite,
    RandRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOutcome {
    Running,
    Finished,
    Failed,
}

pub struct BenchRunner {
    queue: Vec<TestKind>,
    run_all: bool,
    q_idx: usize,
    pass_idx: u32,
    total_passes: u32,
    size_mib: u32,
    pattern: DataPattern,
    phase: Phase,
    fd: Option<u32>,
    buf: Vec<u8>,
    rbuf: Vec<u8>,
    step_done: usize,
    step_total: usize,
    file_offset: u64,
    pass_io_ns: u64,
    pass_bytes: u64,
    agg_w_bytes: u64,
    agg_w_ops: u64,
    agg_w_ns: u64,
    agg_w_min_us: u64,
    agg_w_max_us: u64,
    agg_r_bytes: u64,
    agg_r_ops: u64,
    agg_r_ns: u64,
    agg_r_min_us: u64,
    agg_r_max_us: u64,
    verified: bool,
    rng: u64,
    pass_seed: u64,
}

impl Drop for BenchRunner {
    fn drop(&mut self) {
        self.close_fd();
        cleanup_temp_file();
    }
}

impl BenchRunner {
    pub fn start(state: &mut AppState, single: Option<TestKind>) -> Result<Self, String> {
        state.volume = query_volume_info();
        let Some(safe_mib) = state.volume.safe_test_size_mib(state.config.size_mib) else {
            return Err(String::from(
                "Cannot benchmark: /home is read-only or has < 3 MiB free space",
            ));
        };
        if let Err(e) = ensure_appdata_dir() {
            return Err(format!("Cannot create {APPDATA_DIR}: {}", userlib::io::errno_name(e)));
        }
        cleanup_temp_file();

        let (queue, run_all) = match single {
            Some(k) => (vec![k], false),
            None => (TestKind::ALL.to_vec(), true),
        };
        let total_passes = state.config.passes.clamp(1, 5);
        let pattern = state.config.pattern;

        // Prepare active_run for live real measurements.
        if run_all || !state.active_run.is_real {
            let mut cfg = state.config;
            cfg.size_mib = safe_mib;
            let mut live = BenchmarkRun::empty_live(state.next_run_id, current_timestamp(), cfg);
            if !run_all {
                live.label = format!("Live {} #{}", queue[0].short_name(), state.next_run_id);
            }
            state.active_run = live;
        } else {
            state.active_run.timestamp = current_timestamp();
            state.active_run.size_mib = safe_mib;
            state.active_run.passes = total_passes;
            state.active_run.pattern = pattern;
            for &k in &queue {
                state.active_run.results[k.index()] = Default::default();
            }
        }

        state.progress = RunProgress {
            running: true,
            run_all,
            active_test: Some(queue[0]),
            is_write: true,
            current_pass: 1,
            total_passes,
            phase_pct: 0,
            overall_pct: 0,
            detail: format!("Preparing {} ({} MiB x {}x)...", queue[0].short_name(), safe_mib, total_passes),
        };
        state.status_msg = state.progress.detail.clone();

        Ok(Self {
            queue,
            run_all,
            q_idx: 0,
            pass_idx: 0,
            total_passes,
            size_mib: safe_mib,
            pattern,
            phase: Phase::InitTest,
            fd: None,
            buf: vec![0u8; BUF_CAP],
            rbuf: vec![0u8; BUF_CAP],
            step_done: 0,
            step_total: 1,
            file_offset: 0,
            pass_io_ns: 0,
            pass_bytes: 0,
            agg_w_bytes: 0,
            agg_w_ops: 0,
            agg_w_ns: 0,
            agg_w_min_us: 0,
            agg_w_max_us: 0,
            agg_r_bytes: 0,
            agg_r_ops: 0,
            agg_r_ns: 0,
            agg_r_min_us: 0,
            agg_r_max_us: 0,
            verified: true,
            rng: 0,
            pass_seed: 0,
        })
    }

    fn close_fd(&mut self) {
        if let Some(fd) = self.fd.take() {
            let _ = syscall::close(fd);
        }
    }

    pub fn cancel(&mut self, state: &mut AppState) {
        self.close_fd();
        cleanup_temp_file();
        state.progress = RunProgress::default();
        state.volume = query_volume_info();
        state.status_msg = String::from("Benchmark stopped • Temporary file cleaned up");
    }

    fn current_kind(&self) -> TestKind {
        self.queue[self.q_idx]
    }

    fn reset_test_aggregates(&mut self) {
        self.pass_idx = 0;
        self.agg_w_bytes = 0;
        self.agg_w_ops = 0;
        self.agg_w_ns = 0;
        self.agg_w_min_us = 0;
        self.agg_w_max_us = 0;
        self.agg_r_bytes = 0;
        self.agg_r_ops = 0;
        self.agg_r_ns = 0;
        self.agg_r_min_us = 0;
        self.agg_r_max_us = 0;
        self.verified = true;
    }

    fn update_progress(&self, state: &mut AppState, is_write: bool, label: &str) {
        let phase_pct = if self.step_total == 0 {
            100
        } else {
            ((self.step_done * 100) / self.step_total).min(100) as u32
        };
        let tests_n = self.queue.len().max(1) as u32;
        let passes_n = self.total_passes.max(1);
        let sub_phases = passes_n * 2;
        let done_sub = self.pass_idx * 2 + if is_write { 0 } else { 1 };
        let test_pct = ((done_sub * 100) + phase_pct) / sub_phases.max(1);
        let overall_pct = (((self.q_idx as u32) * 100) + test_pct.min(100)) / tests_n;
        let kind = self.current_kind();
        state.progress = RunProgress {
            running: true,
            run_all: self.run_all,
            active_test: Some(kind),
            is_write,
            current_pass: self.pass_idx + 1,
            total_passes: self.total_passes,
            phase_pct,
            overall_pct: overall_pct.min(99),
            detail: format!(
                "{} {} (Pass {}/{}) — {}%",
                kind.short_name(),
                label,
                self.pass_idx + 1,
                self.total_passes,
                phase_pct
            ),
        };
        state.status_msg = state.progress.detail.clone();
    }

    fn record_write_pass(&mut self, state: &mut AppState) {
        let kind = self.current_kind();
        let ops = (self.pass_bytes / kind.block_bytes() as u64).max(1);
        let pass_us = (self.pass_io_ns / (ops.saturating_mul(1000)).max(1)).max(1);
        self.agg_w_bytes = self.agg_w_bytes.saturating_add(self.pass_bytes);
        self.agg_w_ops = self.agg_w_ops.saturating_add(ops);
        self.agg_w_ns = self.agg_w_ns.saturating_add(self.pass_io_ns.max(1));
        self.agg_w_min_us = if self.agg_w_min_us == 0 { pass_us } else { self.agg_w_min_us.min(pass_us) };
        self.agg_w_max_us = self.agg_w_max_us.max(pass_us);
        let m = IoMetric::from_measurement(
            self.agg_w_bytes,
            self.agg_w_ops,
            self.agg_w_ns,
            self.agg_w_min_us,
            self.agg_w_max_us,
        );
        state.active_run.results[kind.index()].write = m;
    }

    fn record_read_pass(&mut self, state: &mut AppState) {
        let kind = self.current_kind();
        let ops = (self.pass_bytes / kind.block_bytes() as u64).max(1);
        let pass_us = (self.pass_io_ns / (ops.saturating_mul(1000)).max(1)).max(1);
        self.agg_r_bytes = self.agg_r_bytes.saturating_add(self.pass_bytes);
        self.agg_r_ops = self.agg_r_ops.saturating_add(ops);
        self.agg_r_ns = self.agg_r_ns.saturating_add(self.pass_io_ns.max(1));
        self.agg_r_min_us = if self.agg_r_min_us == 0 { pass_us } else { self.agg_r_min_us.min(pass_us) };
        self.agg_r_max_us = self.agg_r_max_us.max(pass_us);
        let m = IoMetric::from_measurement(
            self.agg_r_bytes,
            self.agg_r_ops,
            self.agg_r_ns,
            self.agg_r_min_us,
            self.agg_r_max_us,
        );
        let slot = &mut state.active_run.results[kind.index()];
        slot.read = m;
        slot.verified = self.verified;
        if !self.verified {
            state.active_run.verified = false;
        }
    }

    fn fail(&mut self, state: &mut AppState, msg: String) -> StepOutcome {
        self.close_fd();
        cleanup_temp_file();
        state.progress = RunProgress::default();
        state.volume = query_volume_info();
        state.status_msg = msg;
        StepOutcome::Failed
    }

    fn finish_all(&mut self, state: &mut AppState) -> StepOutcome {
        self.close_fd();
        cleanup_temp_file();
        state.progress = RunProgress::default();
        state.volume = query_volume_info();
        state.active_run.is_real = true;
        state.active_run.timestamp = current_timestamp();
        let finished = state.active_run.clone();
        state.record_real_run(finished);
        let _ = save_history(&state.history);
        let summary_kind = if self.run_all {
            TestKind::Seq1M
        } else {
            self.queue.first().copied().unwrap_or(TestKind::Seq1M)
        };
        let summary_res = state.active_run.results[summary_kind.index()];
        let sum_r = format_mbps_x100(summary_res.read.mbps_x100);
        let sum_w = format_mbps_x100(summary_res.write.mbps_x100);
        state.status_msg = format!(
            "Completed {}  •  Score {} pts  •  {} R/W {sum_r}/{sum_w} MB/s  •  Saved",
            state.active_run.label,
            state.active_run.composite_score(),
            summary_kind.short_name()
        );
        StepOutcome::Finished
    }

    pub fn step(&mut self, state: &mut AppState) -> StepOutcome {
        if self.q_idx >= self.queue.len() {
            return self.finish_all(state);
        }
        let kind = self.current_kind();
        let file_bytes = (self.size_mib as u64) * MIB;

        match self.phase {
            Phase::InitTest => {
                self.close_fd();
                cleanup_temp_file();
                self.reset_test_aggregates();
                if kind.is_random() {
                    let fd = match syscall::open(
                        TEMP_BENCH_PATH.as_bytes(),
                        O_RDWR | O_CREAT | O_TRUNC,
                    ) {
                        Ok(fd) => fd,
                        Err(e) => {
                            return self.fail(
                                state,
                                format!("Open temp file failed: {}", userlib::io::errno_name(e)),
                            );
                        }
                    };
                    self.fd = Some(fd);
                    self.step_done = 0;
                    self.step_total = ((file_bytes as usize) / BUF_CAP).max(1);
                    self.buf.fill(0);
                    self.phase = Phase::PrepRandFile;
                    self.update_progress(state, true, "Alloc");
                } else {
                    if let Err(e) = self.begin_seq_write(kind, file_bytes) {
                        return self.fail(
                            state,
                            format!("SeqWrite open failed: {}", userlib::io::errno_name(e)),
                        );
                    }
                    self.update_progress(state, true, "Write");
                }
                StepOutcome::Running
            }
            Phase::PrepRandFile => {
                let Some(fd) = self.fd else {
                    return self.fail(state, String::from("Missing temp fd"));
                };
                if let Err(e) = write_exact_bulk(fd, &self.buf[..BUF_CAP]) {
                    return self.fail(
                        state,
                        format!("Pre-alloc failed: {}", userlib::io::errno_name(e)),
                    );
                }
                self.step_done += 1;
                if self.step_done >= self.step_total {
                    self.begin_rand_write(kind);
                    self.update_progress(state, true, "Write");
                } else {
                    self.update_progress(state, true, "Alloc");
                }
                StepOutcome::Running
            }
            Phase::SeqWrite => {
                let Some(fd) = self.fd else {
                    return self.fail(state, String::from("Missing write fd"));
                };
                let chunk = kind.io_chunk_bytes().min(BUF_CAP);
                fill_pattern_buffer(&mut self.buf[..chunk], self.pattern, self.step_done as u64);
                let t0 = syscall::clock_ns();
                let res = write_exact_bulk(fd, &self.buf[..chunk]);
                let t1 = syscall::clock_ns();
                if let Err(e) = res {
                    return self.fail(
                        state,
                        format!("Write failed: {}", userlib::io::errno_name(e)),
                    );
                }
                self.pass_io_ns = self.pass_io_ns.saturating_add(t1.saturating_sub(t0));
                self.pass_bytes = self.pass_bytes.saturating_add(chunk as u64);
                self.step_done += 1;

                if self.step_done >= self.step_total {
                    let c0 = syscall::clock_ns();
                    self.close_fd();
                    let c1 = syscall::clock_ns();
                    self.pass_io_ns = self.pass_io_ns.saturating_add(c1.saturating_sub(c0));
                    self.record_write_pass(state);

                    match syscall::open(TEMP_BENCH_PATH.as_bytes(), O_RDONLY) {
                        Ok(rfd) => {
                            self.fd = Some(rfd);
                            self.step_done = 0;
                            self.file_offset = 0;
                            self.pass_io_ns = 0;
                            self.pass_bytes = 0;
                            self.phase = Phase::SeqRead;
                            self.update_progress(state, false, "Read");
                        }
                        Err(e) => {
                            return self.fail(
                                state,
                                format!("Read reopen failed: {}", userlib::io::errno_name(e)),
                            );
                        }
                    }
                } else {
                    self.update_progress(state, true, "Write");
                }
                StepOutcome::Running
            }
            Phase::SeqRead => {
                let Some(fd) = self.fd else {
                    return self.fail(state, String::from("Missing read fd"));
                };
                let chunk = kind.io_chunk_bytes().min(BUF_CAP);
                let t0 = syscall::clock_ns();
                let res = read_exact_at(fd, self.file_offset, &mut self.rbuf[..chunk]);
                let t1 = syscall::clock_ns();
                if let Err(e) = res {
                    return self.fail(
                        state,
                        format!("Read failed: {}", userlib::io::errno_name(e)),
                    );
                }
                self.pass_io_ns = self.pass_io_ns.saturating_add(t1.saturating_sub(t0));
                if !verify_pattern_buffer(&self.rbuf[..chunk], self.pattern, self.step_done as u64) {
                    self.verified = false;
                }
                self.file_offset = self.file_offset.saturating_add(chunk as u64);
                self.pass_bytes = self.pass_bytes.saturating_add(chunk as u64);
                self.step_done += 1;

                if self.step_done >= self.step_total {
                    self.close_fd();
                    cleanup_temp_file();
                    self.record_read_pass(state);
                    self.pass_idx += 1;
                    if self.pass_idx < self.total_passes {
                        if let Err(e) = self.begin_seq_write(kind, file_bytes) {
                            return self.fail(
                                state,
                                format!("Next pass open failed: {}", userlib::io::errno_name(e)),
                            );
                        }
                        self.update_progress(state, true, "Write");
                    } else {
                        self.q_idx += 1;
                        self.phase = Phase::InitTest;
                        if self.q_idx >= self.queue.len() {
                            return self.finish_all(state);
                        }
                    }
                } else {
                    self.update_progress(state, false, "Read");
                }
                StepOutcome::Running
            }
            Phase::RandWrite => {
                let Some(fd) = self.fd else {
                    return self.fail(state, String::from("Missing rand fd"));
                };
                let blk = kind.block_bytes().min(BUF_CAP);
                let batch = if blk <= 4096 { 16 } else { 4 };
                let end = (self.step_done + batch).min(self.step_total);
                while self.step_done < end {
                    let off = random_block_offset(&mut self.rng, file_bytes, blk as u64);
                    fill_pattern_buffer(&mut self.buf[..blk], self.pattern, off);
                    let t0 = syscall::clock_ns();
                    let res = syscall::seek(fd, off as i64, SEEK_SET)
                        .and_then(|_| write_exact_bulk(fd, &self.buf[..blk]));
                    let t1 = syscall::clock_ns();
                    if let Err(e) = res {
                        return self.fail(
                            state,
                            format!("Random write failed: {}", userlib::io::errno_name(e)),
                        );
                    }
                    self.pass_io_ns = self.pass_io_ns.saturating_add(t1.saturating_sub(t0));
                    self.pass_bytes = self.pass_bytes.saturating_add(blk as u64);
                    self.step_done += 1;
                }

                if self.step_done >= self.step_total {
                    self.record_write_pass(state);
                    self.rng = self.pass_seed;
                    self.step_done = 0;
                    self.pass_io_ns = 0;
                    self.pass_bytes = 0;
                    self.phase = Phase::RandRead;
                    self.update_progress(state, false, "Read");
                } else {
                    self.update_progress(state, true, "Write");
                }
                StepOutcome::Running
            }
            Phase::RandRead => {
                let Some(fd) = self.fd else {
                    return self.fail(state, String::from("Missing rand read fd"));
                };
                let blk = kind.block_bytes().min(BUF_CAP);
                let batch = if blk <= 4096 { 16 } else { 4 };
                let end = (self.step_done + batch).min(self.step_total);
                while self.step_done < end {
                    let off = random_block_offset(&mut self.rng, file_bytes, blk as u64);
                    let t0 = syscall::clock_ns();
                    let res = read_exact_at(fd, off, &mut self.rbuf[..blk]);
                    let t1 = syscall::clock_ns();
                    if let Err(e) = res {
                        return self.fail(
                            state,
                            format!("Random read failed: {}", userlib::io::errno_name(e)),
                        );
                    }
                    self.pass_io_ns = self.pass_io_ns.saturating_add(t1.saturating_sub(t0));
                    if !verify_pattern_buffer(&self.rbuf[..blk], self.pattern, off) {
                        self.verified = false;
                    }
                    self.pass_bytes = self.pass_bytes.saturating_add(blk as u64);
                    self.step_done += 1;
                }

                if self.step_done >= self.step_total {
                    self.record_read_pass(state);
                    self.pass_idx += 1;
                    if self.pass_idx < self.total_passes {
                        self.begin_rand_write(kind);
                        self.update_progress(state, true, "Write");
                    } else {
                        self.close_fd();
                        cleanup_temp_file();
                        self.q_idx += 1;
                        self.phase = Phase::InitTest;
                        if self.q_idx >= self.queue.len() {
                            return self.finish_all(state);
                        }
                    }
                } else {
                    self.update_progress(state, false, "Read");
                }
                StepOutcome::Running
            }
        }
    }

    fn begin_seq_write(&mut self, kind: TestKind, file_bytes: u64) -> Result<(), Errno> {
        let fd = syscall::open(TEMP_BENCH_PATH.as_bytes(), O_WRONLY | O_CREAT | O_TRUNC)?;
        let chunk = kind.io_chunk_bytes().min(BUF_CAP);
        self.fd = Some(fd);
        self.step_done = 0;
        self.step_total = ((file_bytes as usize) / chunk).max(1);
        self.file_offset = 0;
        self.pass_io_ns = 0;
        self.pass_bytes = 0;
        self.phase = Phase::SeqWrite;
        Ok(())
    }

    fn begin_rand_write(&mut self, kind: TestKind) {
        self.pass_seed = 0x51A7_BEEF_0001u64
            ^ ((self.pass_idx as u64 + 1) << 16)
            ^ ((kind.index() as u64 + 1) << 8)
            ^ (self.size_mib as u64);
        self.rng = self.pass_seed;
        self.step_done = 0;
        self.step_total = kind.random_ops_for_size(self.size_mib).max(4);
        self.pass_io_ns = 0;
        self.pass_bytes = 0;
        self.phase = Phase::RandWrite;
    }
}
