//! LogScope — Core document state, multi-facet filtering, 16-bucket stacked
//! severity histogram, exact integer p50/p95 latency & burst anomaly engine,
//! and real CSV / Postmortem Markdown / JSONL / `.logscope.json` I/O.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

use crate::layout::{HIST_BUCKETS, SERVICE_SLOT_COUNT, VISIBLE_LOG_ROWS};
use crate::model::{
    escape_csv_cell, escape_json_str, format_axis_time, format_rate_tenths, matches_query,
    parse_json_object, parse_json_string_array, parse_json_usize_array, parse_log_text,
    FocusField, InspectorTab, LogEntry, LogFormat, Severity,
};
use crate::showcase::{
    INCIDENT_LOG_48, SHOWCASE_DEFAULT_SELECTED_ID, SHOWCASE_INITIAL_BOOKMARKS,
};

pub const DEFAULT_LOG_PATH: &str = "/home/sample_incident.log";
pub const CSV_EXPORT_PATH: &str = "/home/logs_filtered.csv";
pub const MD_EXPORT_PATH: &str = "/home/incident_report.md";
pub const JSONL_EXPORT_PATH: &str = "/home/logs_filtered.jsonl";
pub const SESSION_EXPORT_PATH: &str = "/home/logscope.logscope.json";

pub const CANONICAL_SERVICES: [&str; SERVICE_SLOT_COUNT] = [
    "store-api",
    "pkgd",
    "netsrv",
    "peldr",
    "authd",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistogramBucket {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub counts: [usize; 5],
}

impl HistogramBucket {
    #[inline]
    pub fn total(&self) -> usize {
        self.counts[0] + self.counts[1] + self.counts[2] + self.counts[3] + self.counts[4]
    }

    #[inline]
    pub fn error_total(&self) -> usize {
        self.counts[Severity::Fatal.index()] + self.counts[Severity::Error.index()]
    }

    #[inline]
    pub fn count(&self, sev: Severity) -> usize {
        self.counts[sev.index()]
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AnomalySummary {
    pub total_matching: usize,
    pub error_count: usize,
    pub fatal_count: usize,
    /// Error rate in tenths of a percent (`292` -> `29.2%`), pure integer.
    pub error_rate_tenths: u32,
    pub p50_latency_ms: Option<u32>,
    pub p95_latency_ms: Option<u32>,
    pub max_latency_ms: Option<u32>,
    pub latency_samples: usize,
    pub peak_burst_bucket: Option<usize>,
    pub peak_burst_errors: usize,
    pub top_failing_service: String,
    pub top_failing_errors: usize,
}

impl AnomalySummary {
    pub fn error_rate_str(&self) -> String {
        format_rate_tenths(self.error_rate_tenths)
    }

    pub fn peak_burst_str(&self) -> String {
        match self.peak_burst_bucket {
            Some(b) if self.peak_burst_errors > 0 => {
                format!("Bin {} ({} err)", b + 1, self.peak_burst_errors)
            }
            _ => String::from("None (0 err)"),
        }
    }

    pub fn top_service_str(&self) -> String {
        if self.top_failing_errors == 0 || self.top_failing_service.is_empty() {
            String::from("None (0 err)")
        } else {
            format!("{} ({})", self.top_failing_service, self.top_failing_errors)
        }
    }

    pub fn latency_str(&self) -> String {
        match (self.p50_latency_ms, self.p95_latency_ms) {
            (Some(p50), Some(p95)) => format!("{p50} / {p95}ms"),
            _ => String::from("-- / --"),
        }
    }
}

/// Pure-integer nearest-rank percentile (`p` in `1..=100`) on a pre-sorted slice.
pub fn integer_percentile_sorted(sorted: &[u32], pct: usize) -> Option<u32> {
    let n = sorted.len();
    if n == 0 {
        return None;
    }
    let rank = (n * pct + 99) / 100;
    let idx = rank.saturating_sub(1).min(n - 1);
    Some(sorted[idx])
}

pub struct LogDocument {
    pub entries: Vec<LogEntry>,
    pub source_name: String,
    pub file_path: String,
    pub session_path: String,
    pub severity_mask: u8,
    pub service_filter: Option<String>,
    pub service_slots: [String; SERVICE_SLOT_COUNT],
    pub search_query: String,
    pub selected_bucket: Option<usize>,
    pub bookmarks_only: bool,
    pub selected_entry_id: Option<usize>,
    pub list_scroll: usize,
    pub tail_mode: bool,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub status: String,
    pub sem_log: SemanticLogger,

    // Cached derived analytics & filtered view (recomputed via `recompute()`)
    pub filtered_indices: Vec<usize>,
    pub buckets: [HistogramBucket; HIST_BUCKETS],
    pub bucket_span: (u64, u64),
    pub all_relative_ts: bool,
    pub severity_counts: [usize; 5],
    pub severity_total_facet: usize,
    pub format_counts: [usize; 4], // [Jsonl, Syslog, KernelCom2, Plain]
    pub bookmark_count: usize,
    pub anomaly: AnomalySummary,
}

impl LogDocument {
    pub fn new() -> Self {
        let mut doc = Self {
            entries: Vec::new(),
            source_name: String::from("incident-2026-12-26.mixed.log"),
            file_path: String::from(DEFAULT_LOG_PATH),
            session_path: String::from(SESSION_EXPORT_PATH),
            severity_mask: Severity::ALL_MASK,
            service_filter: None,
            service_slots: [
                String::from(CANONICAL_SERVICES[0]),
                String::from(CANONICAL_SERVICES[1]),
                String::from(CANONICAL_SERVICES[2]),
                String::from(CANONICAL_SERVICES[3]),
                String::from(CANONICAL_SERVICES[4]),
            ],
            search_query: String::new(),
            selected_bucket: None,
            bookmarks_only: false,
            selected_entry_id: None,
            list_scroll: 0,
            tail_mode: false,
            inspector_tab: InspectorTab::Fields,
            focus: FocusField::None,
            status: String::new(),
            sem_log: SemanticLogger::new("logscope"),
            filtered_indices: Vec::new(),
            buckets: [HistogramBucket::default(); HIST_BUCKETS],
            bucket_span: (0, 0),
            all_relative_ts: false,
            severity_counts: [0; 5],
            severity_total_facet: 0,
            format_counts: [0; 4],
            bookmark_count: 0,
            anomaly: AnomalySummary::default(),
        };
        doc.reload_demo();
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "logscope",
            &format!("events={} errors={}", doc.entries.len(), doc.anomaly.error_count),
        );
        doc
    }

    pub fn reload_demo(&mut self) {
        let mut entries = parse_log_text(INCIDENT_LOG_48);
        for bm_id in SHOWCASE_INITIAL_BOOKMARKS {
            if let Some(e) = entries.iter_mut().find(|e| e.id == bm_id) {
                e.bookmarked = true;
            }
        }
        self.entries = entries;
        self.source_name = String::from("incident-2026-12-26.mixed.log");
        self.severity_mask = Severity::ALL_MASK;
        self.service_filter = None;
        self.search_query.clear();
        self.selected_bucket = None;
        self.bookmarks_only = false;
        self.inspector_tab = InspectorTab::Fields;
        self.focus = FocusField::None;
        self.refresh_service_slots(true);
        self.selected_entry_id = Some(SHOWCASE_DEFAULT_SELECTED_ID);
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!(
            "Loaded 48-event mixed incident log (JSONL+Syslog+COM2) · {} errors · p95 {}ms",
            self.anomaly.error_count,
            self.anomaly.p95_latency_ms.unwrap_or(0)
        );
    }

    pub fn load_log_text(&mut self, text: &str, source_label: &str) {
        self.entries = parse_log_text(text);
        self.source_name = String::from(source_label);
        self.severity_mask = Severity::ALL_MASK;
        self.service_filter = None;
        self.search_query.clear();
        self.selected_bucket = None;
        self.bookmarks_only = false;
        self.list_scroll = 0;
        self.refresh_service_slots(false);
        self.selected_entry_id = self
            .entries
            .iter()
            .find(|e| e.level.is_error_or_fatal())
            .or_else(|| self.entries.first())
            .map(|e| e.id);
        self.recompute();
        if self.tail_mode {
            self.jump_tail();
        } else {
            self.ensure_selected_visible();
        }
        self.status = format!(
            "Loaded {} ({} events, {} errors)",
            self.source_name,
            self.entries.len(),
            self.anomaly.error_count
        );
    }

    fn refresh_service_slots(&mut self, prefer_canonical: bool) {
        if prefer_canonical {
            for (i, s) in CANONICAL_SERVICES.iter().enumerate() {
                self.service_slots[i] = String::from(*s);
            }
            return;
        }
        // Count occurrences per discovered service (descending)
        let mut counts: Vec<(String, usize)> = Vec::new();
        for e in &self.entries {
            if let Some(slot) = counts.iter_mut().find(|(name, _)| name == &e.service) {
                slot.1 += 1;
            } else {
                counts.push((e.service.clone(), 1));
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        // If all 5 canonical services exist, preserve canonical order for UX consistency
        let has_all_canon = CANONICAL_SERVICES
            .iter()
            .all(|cs| counts.iter().any(|(name, _)| name == cs));
        if has_all_canon {
            for (i, s) in CANONICAL_SERVICES.iter().enumerate() {
                self.service_slots[i] = String::from(*s);
            }
            return;
        }

        for i in 0..SERVICE_SLOT_COUNT {
            if let Some((name, _)) = counts.get(i) {
                self.service_slots[i] = name.clone();
            } else {
                self.service_slots[i] = String::from(CANONICAL_SERVICES[i]);
            }
        }
    }

    #[inline]
    pub fn bucket_index_for_ts(&self, ts_ms: u64) -> usize {
        let (start, end) = self.bucket_span;
        if end <= start {
            return 0;
        }
        let rel = ts_ms.saturating_sub(start) as u128;
        let span = (end - start) as u128;
        let idx = ((rel * HIST_BUCKETS as u128) / (span + 1)) as usize;
        idx.min(HIST_BUCKETS - 1)
    }

    fn matches_non_severity_non_bucket(&self, e: &LogEntry) -> bool {
        if self.bookmarks_only && !e.bookmarked {
            return false;
        }
        if let Some(ref svc) = self.service_filter {
            if !e.service.eq_ignore_ascii_case(svc) {
                return false;
            }
        }
        if !matches_query(e, &self.search_query) {
            return false;
        }
        true
    }

    /// Recompute timeline span, 16-bucket stacked histogram, faceted severity counts,
    /// filtered row list, and exact integer anomaly/latency metrics.
    pub fn recompute(&mut self) {
        // 1. Timeline span across all loaded entries
        self.all_relative_ts = !self.entries.is_empty()
            && self.entries.iter().all(|e| e.is_relative_ts);
        let min_ts = self.entries.iter().map(|e| e.ts_ms).min().unwrap_or(0);
        let max_ts = self.entries.iter().map(|e| e.ts_ms).max().unwrap_or(0);
        self.bucket_span = (min_ts, max_ts);

        let span = max_ts.saturating_sub(min_ts);
        let mut buckets = [HistogramBucket::default(); HIST_BUCKETS];
        for (i, b) in buckets.iter_mut().enumerate() {
            b.index = i;
            let b_start = min_ts.saturating_add(
                ((span as u128 * i as u128) / HIST_BUCKETS as u128) as u64,
            );
            let b_end = min_ts.saturating_add(
                ((span as u128 * (i + 1) as u128) / HIST_BUCKETS as u128) as u64,
            );
            b.start_ms = b_start;
            b.end_ms = b_end;
        }

        // 2. Dataset format & bookmark totals + histogram + faceted severity counts + filtered rows
        let mut fmt_counts = [0usize; 4];
        let mut bm_total = 0usize;
        let mut sev_counts = [0usize; 5];
        let mut filtered = Vec::new();

        for (idx, e) in self.entries.iter().enumerate() {
            let fi = match e.format {
                LogFormat::Jsonl => 0,
                LogFormat::Syslog => 1,
                LogFormat::KernelCom2 => 2,
                LogFormat::Plain => 3,
            };
            fmt_counts[fi] += 1;
            if e.bookmarked {
                bm_total += 1;
            }

            if !self.matches_non_severity_non_bucket(e) {
                continue;
            }
            let bidx = self.bucket_index_for_ts(e.ts_ms);
            let sev_ok = (self.severity_mask & e.level.bit()) != 0;

            // Histogram displays active severity+service+search+bookmark slice across all 16 buckets
            // so clicking a bucket isolates rows while preserving full timeline context.
            if sev_ok {
                buckets[bidx].counts[e.level.index()] += 1;
            }

            let bucket_ok = match self.selected_bucket {
                Some(sel_b) => sel_b == bidx,
                None => true,
            };
            if !bucket_ok {
                continue;
            }

            // Faceted severity counts (independent of severity_mask so toggled-off levels retain count)
            sev_counts[e.level.index()] += 1;

            if sev_ok {
                filtered.push(idx);
            }
        }

        self.format_counts = fmt_counts;
        self.bookmark_count = bm_total;
        self.buckets = buckets;
        self.severity_counts = sev_counts;
        self.severity_total_facet = sev_counts.iter().sum();
        self.filtered_indices = filtered;

        // 3. Reconcile selection & scroll bounds
        if let Some(sel_id) = self.selected_entry_id {
            if !self
                .filtered_indices
                .iter()
                .any(|&idx| self.entries[idx].id == sel_id)
            {
                self.selected_entry_id = self
                    .filtered_indices
                    .first()
                    .map(|&idx| self.entries[idx].id);
            }
        } else {
            self.selected_entry_id = self
                .filtered_indices
                .first()
                .map(|&idx| self.entries[idx].id);
        }
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_LOG_ROWS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }

        // 4. Anomaly & Latency Summary over currently filtered entries
        let mut error_count = 0usize;
        let mut fatal_count = 0usize;
        let mut latencies: Vec<u32> = Vec::new();
        let mut svc_errors: Vec<(&str, usize)> = Vec::new();
        let mut filtered_bucket_errors = [0usize; HIST_BUCKETS];
        let mut filtered_bucket_totals = [0usize; HIST_BUCKETS];

        for &idx in &self.filtered_indices {
            let e = &self.entries[idx];
            let bidx = self.bucket_index_for_ts(e.ts_ms);
            filtered_bucket_totals[bidx] += 1;
            if let Some(lat) = e.latency_ms {
                latencies.push(lat);
            }
            if e.level.is_error_or_fatal() {
                error_count += 1;
                filtered_bucket_errors[bidx] += 1;
                if e.level == Severity::Fatal {
                    fatal_count += 1;
                }
                if let Some(slot) = svc_errors.iter_mut().find(|(s, _)| *s == e.service.as_str()) {
                    slot.1 += 1;
                } else {
                    svc_errors.push((e.service.as_str(), 1));
                }
            }
        }

        latencies.sort_unstable();
        let total_matching = self.filtered_indices.len();
        let error_rate_tenths = if total_matching == 0 {
            0
        } else {
            (((error_count as u64) * 1000 + (total_matching as u64) / 2) / (total_matching as u64))
                as u32
        };

        let mut peak_bucket: Option<usize> = None;
        let mut peak_errors = 0usize;
        let mut peak_total = 0usize;
        for b in 0..HIST_BUCKETS {
            let errs = filtered_bucket_errors[b];
            let tot = filtered_bucket_totals[b];
            if errs > peak_errors || (errs > 0 && errs == peak_errors && tot > peak_total) {
                peak_errors = errs;
                peak_total = tot;
                peak_bucket = Some(b);
            }
        }

        svc_errors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let (top_svc, top_cnt) = svc_errors
            .first()
            .map(|&(s, c)| (String::from(s), c))
            .unwrap_or_else(|| (String::new(), 0));

        self.anomaly = AnomalySummary {
            total_matching,
            error_count,
            fatal_count,
            error_rate_tenths,
            p50_latency_ms: integer_percentile_sorted(&latencies, 50),
            p95_latency_ms: integer_percentile_sorted(&latencies, 95),
            max_latency_ms: latencies.last().copied(),
            latency_samples: latencies.len(),
            peak_burst_bucket: peak_bucket,
            peak_burst_errors: peak_errors,
            top_failing_service: top_svc,
            top_failing_errors: top_cnt,
        };
    }

    // ========================================================================
    // Filter, Navigation & Bookmark Operations
    // ========================================================================

    pub fn severity_enabled(&self, sev: Severity) -> bool {
        (self.severity_mask & sev.bit()) != 0
    }

    pub fn set_all_severities(&mut self) {
        self.severity_mask = Severity::ALL_MASK;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Severity: ALL ({} matching)", self.filtered_indices.len());
    }

    pub fn toggle_severity(&mut self, sev: Severity) {
        self.severity_mask ^= sev.bit();
        self.recompute();
        self.ensure_selected_visible();
        let state = if self.severity_enabled(sev) { "ON" } else { "OFF" };
        self.status = format!(
            "Severity {}: {} ({} matching)",
            sev.label(),
            state,
            self.filtered_indices.len()
        );
    }

    pub fn select_service_all(&mut self) {
        self.service_filter = None;
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Service: All ({} matching)", self.filtered_indices.len());
    }

    pub fn select_service_slot(&mut self, slot: usize) {
        if let Some(name) = self.service_slots.get(slot).cloned() {
            if self
                .service_filter
                .as_deref()
                .map(|cur| cur.eq_ignore_ascii_case(&name))
                .unwrap_or(false)
            {
                self.service_filter = None;
                self.recompute();
                self.ensure_selected_visible();
                self.status = format!("Service: All ({} matching)", self.filtered_indices.len());
            } else {
                self.service_filter = Some(name.clone());
                self.list_scroll = 0;
                self.recompute();
                self.ensure_selected_visible();
                self.status = format!(
                    "Service: {name} ({} matching)",
                    self.filtered_indices.len()
                );
            }
        }
    }

    pub fn set_search_query(&mut self, query: &str) {
        self.search_query = String::from(query);
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        if self.search_query.trim().is_empty() {
            self.status = format!("Search cleared ({} matching)", self.filtered_indices.len());
        } else {
            self.status = format!(
                "Filter '{}' -> {} matching",
                self.search_query,
                self.filtered_indices.len()
            );
        }
    }

    pub fn clear_search(&mut self) {
        self.set_search_query("");
    }

    pub fn toggle_bucket(&mut self, bucket: usize) {
        if bucket >= HIST_BUCKETS {
            return;
        }
        if self.selected_bucket == Some(bucket) {
            self.selected_bucket = None;
            self.recompute();
            self.ensure_selected_visible();
            self.status = format!("Time window: All ({} matching)", self.filtered_indices.len());
        } else {
            self.selected_bucket = Some(bucket);
            self.list_scroll = 0;
            self.recompute();
            self.ensure_selected_visible();
            let b = self.buckets[bucket];
            let t0 = format_axis_time(b.start_ms, self.all_relative_ts);
            let t1 = format_axis_time(b.end_ms, self.all_relative_ts);
            self.status = format!(
                "Isolated Bin {} ({t0}..{t1}) -> {} matching",
                bucket + 1,
                self.filtered_indices.len()
            );
        }
    }

    pub fn clear_bucket(&mut self) {
        self.selected_bucket = None;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Time window: All ({} matching)", self.filtered_indices.len());
    }

    pub fn toggle_bookmarks_only(&mut self) {
        self.bookmarks_only = !self.bookmarks_only;
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        let mode = if self.bookmarks_only { "ON" } else { "OFF" };
        self.status = format!(
            "Bookmarks Only: {mode} ({} matching)",
            self.filtered_indices.len()
        );
    }

    pub fn reset_all_filters(&mut self) {
        self.severity_mask = Severity::ALL_MASK;
        self.service_filter = None;
        self.search_query.clear();
        self.selected_bucket = None;
        self.bookmarks_only = false;
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("All filters reset ({} events)", self.filtered_indices.len());
    }

    pub fn selected_filtered_pos(&self) -> Option<usize> {
        let sel_id = self.selected_entry_id?;
        self.filtered_indices
            .iter()
            .position(|&idx| self.entries[idx].id == sel_id)
    }

    pub fn selected_entry(&self) -> Option<&LogEntry> {
        let sel_id = self.selected_entry_id?;
        self.entries.iter().find(|e| e.id == sel_id)
    }

    pub fn visible_rows_count(&self) -> usize {
        self.filtered_indices
            .len()
            .saturating_sub(self.list_scroll)
            .min(VISIBLE_LOG_ROWS)
    }

    pub fn ensure_selected_visible(&mut self) {
        if let Some(pos) = self.selected_filtered_pos() {
            if pos < self.list_scroll {
                self.list_scroll = pos;
            } else if pos >= self.list_scroll + VISIBLE_LOG_ROWS {
                self.list_scroll = pos + 1 - VISIBLE_LOG_ROWS;
            }
        }
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_LOG_ROWS);
        if self.list_scroll > max_scroll {
            self.list_scroll = max_scroll;
        }
    }

    pub fn select_visible_row(&mut self, vis_row: usize) -> bool {
        let fpos = self.list_scroll + vis_row;
        if let Some(&entry_idx) = self.filtered_indices.get(fpos) {
            let e = &self.entries[entry_idx];
            self.selected_entry_id = Some(e.id);
            self.status = format!(
                "Selected #{} [{}] {} ({})",
                e.id,
                e.level.label(),
                e.service,
                e.format.badge()
            );
            true
        } else {
            false
        }
    }

    pub fn move_selection(&mut self, delta: isize) -> bool {
        if self.filtered_indices.is_empty() {
            return false;
        }
        let cur = self.selected_filtered_pos().unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, (self.filtered_indices.len() - 1) as isize) as usize;
        let entry_idx = self.filtered_indices[next];
        self.selected_entry_id = Some(self.entries[entry_idx].id);
        self.ensure_selected_visible();
        true
    }

    pub fn scroll_list(&mut self, delta: isize) -> bool {
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_LOG_ROWS);
        let next = (self.list_scroll as isize + delta).clamp(0, max_scroll as isize) as usize;
        if next != self.list_scroll {
            self.list_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn set_scroll(&mut self, pos: usize) -> bool {
        let max_scroll = self.filtered_indices.len().saturating_sub(VISIBLE_LOG_ROWS);
        let next = pos.min(max_scroll);
        if next != self.list_scroll {
            self.list_scroll = next;
            true
        } else {
            false
        }
    }

    pub fn max_list_scroll(&self) -> usize {
        self.filtered_indices.len().saturating_sub(VISIBLE_LOG_ROWS)
    }

    pub fn set_tail_mode(&mut self, enabled: bool) {
        self.tail_mode = enabled;
        if enabled {
            self.jump_tail();
        }
        self.status = format!(
            "Tail mode: {} (offset {}/{})",
            if self.tail_mode { "ON" } else { "OFF" },
            self.list_scroll,
            self.max_list_scroll()
        );
    }

    pub fn toggle_tail_mode(&mut self) {
        let next = !self.tail_mode;
        self.set_tail_mode(next);
    }

    pub fn jump_tail(&mut self) -> bool {
        if let Some(&last_idx) = self.filtered_indices.last() {
            self.selected_entry_id = Some(self.entries[last_idx].id);
            self.list_scroll = self.max_list_scroll();
            self.status = format!(
                "Tailed to #{} ({} matching)",
                self.entries[last_idx].id,
                self.filtered_indices.len()
            );
            true
        } else {
            self.list_scroll = 0;
            false
        }
    }

    pub fn select_entry_by_id(&mut self, id: usize) -> bool {
        if let Some(pos) = self
            .filtered_indices
            .iter()
            .position(|&idx| self.entries[idx].id == id)
        {
            let e = &self.entries[self.filtered_indices[pos]];
            self.selected_entry_id = Some(e.id);
            let lvl = e.level.label();
            let svc = e.service.clone();
            let fmt = e.format.badge();
            self.ensure_selected_visible();
            self.status = format!("Selected #{id} [{lvl}] {svc} ({fmt})");
            true
        } else {
            false
        }
    }

    pub fn set_severity_enabled(&mut self, sev: Severity, enabled: bool) {
        if enabled {
            self.severity_mask |= sev.bit();
        } else {
            self.severity_mask &= !sev.bit();
        }
        self.recompute();
        self.ensure_selected_visible();
        let state = if enabled { "ON" } else { "OFF" };
        self.status = format!(
            "Severity {}: {} ({} matching)",
            sev.label(),
            state,
            self.filtered_indices.len()
        );
    }

    pub fn isolate_severity(&mut self, sev: Severity) {
        self.severity_mask = sev.bit();
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!(
            "Severity ONLY {}: {} matching",
            sev.label(),
            self.filtered_indices.len()
        );
    }

    pub fn set_service_filter_name(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
            self.select_service_all();
            return;
        }
        self.service_filter = Some(String::from(trimmed));
        self.list_scroll = 0;
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("Service: {trimmed} ({} matching)", self.filtered_indices.len());
    }

    pub fn toggle_bookmark_selected(&mut self) -> bool {
        let Some(sel_id) = self.selected_entry_id else {
            self.status = String::from("No event selected to bookmark");
            return false;
        };
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == sel_id) else {
            return false;
        };
        entry.bookmarked = !entry.bookmarked;
        let state = if entry.bookmarked { "Bookmarked" } else { "Unbookmarked" };
        let id = entry.id;
        let svc = entry.service.clone();
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!("{state} #{id} ({svc}) · {} total marks", self.bookmark_count);
        true
    }

    pub fn jump_next_error(&mut self) -> bool {
        if self.filtered_indices.is_empty() {
            self.status = String::from("No matching events");
            return false;
        }
        let n = self.filtered_indices.len();
        let start = self
            .selected_filtered_pos()
            .map(|p| (p + 1) % n)
            .unwrap_or(0);
        for offset in 0..n {
            let fpos = (start + offset) % n;
            let entry_idx = self.filtered_indices[fpos];
            if self.entries[entry_idx].level.is_error_or_fatal() {
                let id = self.entries[entry_idx].id;
                let lvl = self.entries[entry_idx].level.label();
                let svc = self.entries[entry_idx].service.clone();
                self.selected_entry_id = Some(id);
                self.ensure_selected_visible();
                self.status = format!("Jumped to {lvl} #{id} ({svc})");
                return true;
            }
        }
        self.status = String::from("No ERROR/FATAL events in current filter");
        false
    }

    pub fn jump_prev_error(&mut self) -> bool {
        if self.filtered_indices.is_empty() {
            self.status = String::from("No matching events");
            return false;
        }
        let n = self.filtered_indices.len();
        let cur = self.selected_filtered_pos().unwrap_or(0);
        for step in 1..=n {
            let fpos = (cur + n - (step % n)) % n;
            let entry_idx = self.filtered_indices[fpos];
            if self.entries[entry_idx].level.is_error_or_fatal() {
                let id = self.entries[entry_idx].id;
                let lvl = self.entries[entry_idx].level.label();
                let svc = self.entries[entry_idx].service.clone();
                self.selected_entry_id = Some(id);
                self.ensure_selected_visible();
                self.status = format!("Jumped to {lvl} #{id} ({svc})");
                return true;
            }
        }
        self.status = String::from("No ERROR/FATAL events in current filter");
        false
    }

    pub fn jump_next_bookmark(&mut self) -> bool {
        if self.filtered_indices.is_empty() {
            self.status = String::from("No matching events");
            return false;
        }
        let n = self.filtered_indices.len();
        let start = self
            .selected_filtered_pos()
            .map(|p| (p + 1) % n)
            .unwrap_or(0);
        for offset in 0..n {
            let fpos = (start + offset) % n;
            let entry_idx = self.filtered_indices[fpos];
            if self.entries[entry_idx].bookmarked {
                let id = self.entries[entry_idx].id;
                let svc = self.entries[entry_idx].service.clone();
                self.selected_entry_id = Some(id);
                self.ensure_selected_visible();
                self.status = format!("Jumped to bookmark #{id} ({svc})");
                return true;
            }
        }
        self.status = String::from("No bookmarked events in current filter");
        false
    }

    /// Return surrounding lines (`-1`, `0`, `+1`) in the full log for the selected event.
    pub fn context_around_selected(&self) -> Vec<(isize, &LogEntry)> {
        let Some(sel_id) = self.selected_entry_id else {
            return Vec::new();
        };
        let Some(pos) = self.entries.iter().position(|e| e.id == sel_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for delta in [-1isize, 0, 1] {
            let idx = pos as isize + delta;
            if idx >= 0 && (idx as usize) < self.entries.len() {
                out.push((delta, &self.entries[idx as usize]));
            }
        }
        out
    }

    // ========================================================================
    // Real Standard Exports & `.logscope.json` Session Round-Trip
    // ========================================================================

    pub fn export_csv_string(&self) -> String {
        let mut out = String::from(
            "line,timestamp,level,service,format,latency_ms,bookmarked,message,fields\n",
        );
        for &idx in &self.filtered_indices {
            let e = &self.entries[idx];
            let lat = e
                .latency_ms
                .map(|v| format!("{v}"))
                .unwrap_or_default();
            let bm = if e.bookmarked { "true" } else { "false" };
            let mut kv_joined = String::new();
            for (fi, f) in e.fields.iter().enumerate() {
                if fi > 0 {
                    kv_joined.push(';');
                }
                kv_joined.push_str(&f.key);
                kv_joined.push('=');
                kv_joined.push_str(&f.value);
            }
            out.push_str(&format!(
                "{},{},{},{},{},{},{},{},{}\n",
                e.id,
                escape_csv_cell(&e.ts_display),
                e.level.label(),
                escape_csv_cell(&e.service),
                e.format.badge(),
                lat,
                bm,
                escape_csv_cell(&e.message),
                escape_csv_cell(&kv_joined),
            ));
        }
        out
    }

    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let csv = self.export_csv_string();
        if let Err(e) = fs.write_file(CSV_EXPORT_PATH, csv.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.csv", CSV_EXPORT_PATH, &e);
            return Err(e);
        }
        let rows = self.filtered_indices.len();
        self.status = format!("Exported {} ({} rows)", CSV_EXPORT_PATH, rows);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.csv",
            CSV_EXPORT_PATH,
            &format!("{} rows {}B", rows, csv.len()),
        );
        Ok(())
    }

    pub fn export_markdown_report(&self) -> String {
        let mut out = String::new();
        out.push_str("# LogScope Incident Postmortem Report\n\n");
        out.push_str(&format!("- **Source**: `{}`\n", self.source_name));
        out.push_str(&format!(
            "- **Scope**: `{}` filtered events out of `{}` total\n",
            self.filtered_indices.len(),
            self.entries.len()
        ));
        if let Some(ref svc) = self.service_filter {
            out.push_str(&format!("- **Service Filter**: `{svc}`\n"));
        }
        if !self.search_query.trim().is_empty() {
            out.push_str(&format!("- **Query Filter**: `{}`\n", self.search_query));
        }
        if let Some(b) = self.selected_bucket {
            out.push_str(&format!("- **Isolated Time Bucket**: `Bin {}`\n", b + 1));
        }

        out.push_str("\n## Anomaly & Latency Summary\n\n");
        out.push_str("| Metric | Value |\n");
        out.push_str("| --- | --- |\n");
        out.push_str(&format!("| Error + Fatal Count | {} ({} fatal) |\n", self.anomaly.error_count, self.anomaly.fatal_count));
        out.push_str(&format!("| Error Rate | {} |\n", self.anomaly.error_rate_str()));
        out.push_str(&format!("| Peak Error Burst | {} |\n", self.anomaly.peak_burst_str()));
        out.push_str(&format!("| Top Failing Service | {} |\n", self.anomaly.top_service_str()));
        out.push_str(&format!(
            "| p50 Latency | {} |\n",
            self.anomaly
                .p50_latency_ms
                .map(|v| format!("{v} ms"))
                .unwrap_or_else(|| String::from("n/a"))
        ));
        out.push_str(&format!(
            "| p95 Latency | {} |\n",
            self.anomaly
                .p95_latency_ms
                .map(|v| format!("{v} ms"))
                .unwrap_or_else(|| String::from("n/a"))
        ));
        out.push_str(&format!(
            "| Max Latency | {} |\n",
            self.anomaly
                .max_latency_ms
                .map(|v| format!("{v} ms"))
                .unwrap_or_else(|| String::from("n/a"))
        ));

        out.push_str("\n## Bookmarked Evidence\n\n");
        let mut any_bm = false;
        for e in &self.entries {
            if e.bookmarked {
                any_bm = true;
                let lat = e
                    .latency_ms
                    .map(|v| format!(" ({v}ms)"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- **#{}** `{}` `[{}]` `{}`{}: {}\n",
                    e.id,
                    e.ts_display,
                    e.level.label(),
                    e.service,
                    lat,
                    e.message
                ));
            }
        }
        if !any_bm {
            out.push_str("- _No bookmarked lines._\n");
        }

        out.push_str("\n## Error & Fatal Timeline\n\n");
        let mut any_err = false;
        for &idx in &self.filtered_indices {
            let e = &self.entries[idx];
            if e.level.is_error_or_fatal() {
                any_err = true;
                let lat = e
                    .latency_ms
                    .map(|v| format!(" latency={}ms", v))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- `{}` **#{}** `[{}]` `{}` ({}){} — {}\n",
                    e.ts_display,
                    e.id,
                    e.level.label(),
                    e.service,
                    e.format.badge(),
                    lat,
                    e.message
                ));
            }
        }
        if !any_err {
            out.push_str("- _No ERROR or FATAL events in current filter._\n");
        }

        out
    }

    pub fn export_markdown_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let md = self.export_markdown_report();
        if let Err(e) = fs.write_file(MD_EXPORT_PATH, md.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.md", MD_EXPORT_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} bytes)", MD_EXPORT_PATH, md.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.md",
            MD_EXPORT_PATH,
            &format!("{}B", md.len()),
        );
        Ok(())
    }

    pub fn export_jsonl_string(&self) -> String {
        let mut out = String::new();
        for &idx in &self.filtered_indices {
            let e = &self.entries[idx];
            out.push_str(&format!(
                "{{\"line\":{},\"ts\":\"{}\",\"level\":\"{}\",\"service\":\"{}\",\"format\":\"{}\"",
                e.id,
                escape_json_str(&e.ts_display),
                e.level.label(),
                escape_json_str(&e.service),
                e.format.badge(),
            ));
            if let Some(lat) = e.latency_ms {
                out.push_str(&format!(",\"latency_ms\":{lat}"));
            }
            out.push_str(&format!(
                ",\"bookmarked\":{},\"msg\":\"{}\"",
                if e.bookmarked { "true" } else { "false" },
                escape_json_str(&e.message),
            ));
            for f in &e.fields {
                if f.key.eq_ignore_ascii_case("ts")
                    || f.key.eq_ignore_ascii_case("level")
                    || f.key.eq_ignore_ascii_case("service")
                    || f.key.eq_ignore_ascii_case("msg")
                    || f.key.eq_ignore_ascii_case("latency_ms")
                {
                    continue;
                }
                out.push_str(&format!(
                    ",\"{}\":\"{}\"",
                    escape_json_str(&f.key),
                    escape_json_str(&f.value)
                ));
            }
            out.push_str("}\n");
        }
        out
    }

    pub fn export_jsonl_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let jsonl = self.export_jsonl_string();
        if let Err(e) = fs.write_file(JSONL_EXPORT_PATH, jsonl.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.jsonl", JSONL_EXPORT_PATH, &e);
            return Err(e);
        }
        let rows = self.filtered_indices.len();
        self.status = format!("Exported {} ({} lines)", JSONL_EXPORT_PATH, rows);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.jsonl",
            JSONL_EXPORT_PATH,
            &format!("{} lines {}B", rows, jsonl.len()),
        );
        Ok(())
    }

    pub fn serialize_session(&self) -> String {
        let mut out = String::new();
        out.push_str("{\n");
        out.push_str("  \"format\": \"logscope-session-v1\",\n");
        out.push_str(&format!(
            "  \"source_name\": \"{}\",\n",
            escape_json_str(&self.source_name)
        ));
        out.push_str(&format!("  \"severity_mask\": {},\n", self.severity_mask));
        let svc = self.service_filter.as_deref().unwrap_or("");
        out.push_str(&format!("  \"service_filter\": \"{}\",\n", escape_json_str(svc)));
        out.push_str(&format!(
            "  \"search_query\": \"{}\",\n",
            escape_json_str(&self.search_query)
        ));
        let bkt_str = self
            .selected_bucket
            .map(|b| format!("{b}"))
            .unwrap_or_else(|| String::from("null"));
        out.push_str(&format!("  \"selected_bucket\": {bkt_str},\n"));
        out.push_str(&format!(
            "  \"bookmarks_only\": {},\n",
            if self.bookmarks_only { "true" } else { "false" }
        ));
        let sel_str = self
            .selected_entry_id
            .map(|id| format!("{id}"))
            .unwrap_or_else(|| String::from("null"));
        out.push_str(&format!("  \"selected_entry_id\": {sel_str},\n"));

        // Bookmarked IDs
        out.push_str("  \"bookmarked_ids\": [");
        let mut first_bm = true;
        for e in &self.entries {
            if e.bookmarked {
                if !first_bm {
                    out.push_str(", ");
                }
                first_bm = false;
                out.push_str(&format!("{}", e.id));
            }
        }
        out.push_str("],\n");

        // Raw log lines for 100% lossless session reload
        out.push_str("  \"raw_lines\": [\n");
        for (i, e) in self.entries.iter().enumerate() {
            let comma = if i + 1 < self.entries.len() { "," } else { "" };
            out.push_str(&format!("    \"{}\"{comma}\n", escape_json_str(&e.raw)));
        }
        out.push_str("  ]\n");
        out.push_str("}\n");
        out
    }

    pub fn load_session_str(&mut self, json: &str) -> Result<(), String> {
        let pairs = parse_json_object(json).ok_or_else(|| String::from("Invalid session JSON"))?;
        let get = |k: &str| -> Option<&str> {
            pairs.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.as_str())
        };
        if get("format") != Some("logscope-session-v1") {
            return Err(String::from("Not a logscope-session-v1 file"));
        }
        let raw_arr_str = get("raw_lines").ok_or_else(|| String::from("Missing raw_lines"))?;
        let raw_lines = parse_json_string_array(raw_arr_str)
            .ok_or_else(|| String::from("Invalid raw_lines array"))?;
        let joined = raw_lines.join("\n");
        let mut entries = parse_log_text(&joined);

        if let Some(bm_str) = get("bookmarked_ids") {
            if let Some(bm_ids) = parse_json_usize_array(bm_str) {
                for id in bm_ids {
                    if let Some(e) = entries.iter_mut().find(|e| e.id == id) {
                        e.bookmarked = true;
                    }
                }
            }
        }

        self.entries = entries;
        self.source_name = String::from(get("source_name").unwrap_or("restored.log"));
        self.severity_mask = get("severity_mask")
            .and_then(|s| s.parse::<u8>().ok())
            .map(|m| m & Severity::ALL_MASK)
            .unwrap_or(Severity::ALL_MASK);
        self.service_filter = get("service_filter").and_then(|s| {
            if s.is_empty() {
                None
            } else {
                Some(String::from(s))
            }
        });
        self.search_query = String::from(get("search_query").unwrap_or(""));
        self.selected_bucket = get("selected_bucket")
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&b| b < HIST_BUCKETS);
        self.bookmarks_only = get("bookmarks_only") == Some("true");
        self.selected_entry_id = get("selected_entry_id").and_then(|s| s.parse::<usize>().ok());
        self.list_scroll = 0;
        self.refresh_service_slots(false);
        self.recompute();
        self.ensure_selected_visible();
        self.status = format!(
            "Restored session '{}' ({}/{} events)",
            self.source_name,
            self.filtered_indices.len(),
            self.entries.len()
        );
        Ok(())
    }

    pub fn save_session_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<(), String> {
        let target = if self.file_path.ends_with(".logscope.json") {
            self.file_path.clone()
        } else {
            self.session_path.clone()
        };
        let body = self.serialize_session();
        if let Err(e) = fs.write_file(&target, body.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "session.save", &target, &e);
            return Err(e);
        }
        self.status = format!("Saved session {} ({} bytes)", target, body.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "session.save",
            &target,
            &format!("{}B", body.len()),
        );
        Ok(())
    }

    pub fn load_file_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let mut path = String::from(self.file_path.trim());
        if path.is_empty() {
            path = String::from(DEFAULT_LOG_PATH);
        }
        let bytes = match fs.read_file(&path, 512 * 1024) {
            Ok(b) => b,
            Err(orig_err) => {
                // If default path isn't present yet, try discovering the first real log/session in /home
                if path == DEFAULT_LOG_PATH {
                    if let Ok(files) = fs.list_dir("/home") {
                        let candidate = files.iter().find(|f| {
                            !f.is_dir
                                && (f.name.ends_with(".log")
                                    || f.name.ends_with(".jsonl")
                                    || f.name.ends_with(".txt")
                                    || f.name.ends_with(".logscope.json"))
                        });
                        if let Some(found) = candidate {
                            let alt = format!("/home/{}", found.name);
                            let b = match fs.read_file(&alt, 512 * 1024) {
                                Ok(data) => data,
                                Err(e) => {
                                    self.sem_log.log_error(now_ms(), 0, "file.load", &alt, &e);
                                    return Err(e);
                                }
                            };
                            self.file_path = alt.clone();
                            path = alt;
                            b
                        } else {
                            self.sem_log.log_error(now_ms(), 0, "file.load", &path, &orig_err);
                            return Err(orig_err);
                        }
                    } else {
                        self.sem_log.log_error(now_ms(), 0, "file.load", &path, &orig_err);
                        return Err(orig_err);
                    }
                } else {
                    self.sem_log.log_error(now_ms(), 0, "file.load", &path, &orig_err);
                    return Err(orig_err);
                }
            }
        };

        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("File is not valid UTF-8 text");
                self.sem_log.log_error(now_ms(), 0, "file.load", &path, &err);
                return Err(err);
            }
        };
        let trimmed = text.trim_start();
        if path.ends_with(".logscope.json")
            || trimmed.contains("\"format\": \"logscope-session-v1\"")
            || trimmed.contains("\"format\":\"logscope-session-v1\"")
        {
            if let Err(e) = self.load_session_str(text) {
                self.sem_log.log_error(now_ms(), 0, "session.load", &path, &e);
                return Err(e);
            }
            self.sem_log.log_file(
                now_ms(),
                LogActor::App,
                "session.load",
                &path,
                &format!("{} events", self.entries.len()),
            );
            return Ok(());
        }

        let label = path.rsplit('/').next().unwrap_or(&path);
        self.load_log_text(text, label);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "file.load",
            &path,
            &format!("{} events", self.entries.len()),
        );
        Ok(())
    }
}
