//! LogScope — Preloaded 48-Event Mixed Production Incident Log Showcase.
//! Combines JSONL + Syslog/Common Log + FreeModOS Kernel/COM2 events across
//! `store-api`, `pkgd`, `netsrv`, `peldr`, and `authd` spanning an 80-second
//! production rollout incident (`11:42:00Z`–`11:43:19Z`, 16 × 5s histogram buckets).

/// Default selected 1-based line ID on startup (an iconic `store-api` JSONL ERROR event
/// with rich structured fields and 482ms latency right inside the Error Burst).
pub const SHOWCASE_DEFAULT_SELECTED_ID: usize = 23;

/// Default pre-bookmarked 1-based line IDs highlighting key root-cause & fatal events.
pub const SHOWCASE_INITIAL_BOOKMARKS: [usize; 3] = [23, 28, 31];

/// Exactly 48 mixed-format incident events:
/// - 21 JSONL events
/// - 16 Syslog/Common Log events
/// - 11 FreeModOS Kernel/COM2 events
/// Distribution: 2 FATAL, 12 ERROR, 10 WARN, 17 INFO, 7 DEBUG = 48 total.
pub const INCIDENT_LOG_48: &str = r#"{"ts":"2026-12-26T11:42:00.110Z","level":"INFO","service":"store-api","latency_ms":18,"req_id":"req-901","endpoint":"/v2/catalog","status":200,"node":"edge-01","msg":"Catalog bootstrap warm cache ready"}
[12.408] peldr: loaded /bin/store-api segs=4 base=0x400000 dur_ms=14 abi=v3
2026-12-26T11:42:02.300Z [DEBUG] netsrv: socket pool initialized slots=256 keepalive_s=30 rtt_ms=4
{"ts":"2026-12-26T11:42:04.220Z","level":"INFO","service":"authd","latency_ms":12,"req_id":"req-902","grant":"ed25519","cache":"hit","msg":"Session token verified for pkg-mirror"}
2026-12-26T11:42:06.150Z [INFO] pkgd: sync catalog manifest release=v0.8.0 pkgs=96 dur_ms=42
[19.210] peldr: verified signature /bin/pkgd key_id=fmos-root-2026 dur_ms=9 rc=0
{"ts":"2026-12-26T11:42:09.840Z","level":"DEBUG","service":"store-api","latency_ms":9,"req_id":"req-903","endpoint":"/healthz","status":200,"msg":"Health probe passed"}
2026-12-26T11:42:11.610Z [INFO] netsrv: TLS 1.3 session ticket rotated cipher=chacha20 host=cdn-kr-01 rtt_ms=21
{"ts":"2026-12-26T11:42:13.450Z","level":"INFO","service":"pkgd","latency_ms":64,"pkg":"store-api-2.4.fmp","sha256":"9f81c2e4","msg":"Staged package bundle for hot reload"}
[27.600] peldr: mmap code section /bin/authd pages=48 flags=RX dur_ms=11
{"ts":"2026-12-26T11:42:17.200Z","level":"DEBUG","service":"authd","latency_ms":7,"req_id":"req-904","cache":"hit","ttl_s":295,"msg":"JWKS keyring cache hit"}
2026-12-26T11:42:19.050Z [INFO] store-api: HTTP listener accepting traffic port=8443 workers=8 dur_ms=16
{"ts":"2026-12-26T11:42:21.330Z","level":"DEBUG","service":"pkgd","latency_ms":15,"pkg":"netsrv-1.9.fmp","msg":"Checked dependency graph hash"}
2026-12-26T11:42:23.780Z [WARN] netsrv: TLS handshake retry host=cdn-kr-01 attempt=1 rtt_ms=184
[37.900] peldr: reloc table scan /bin/store-api syms=312 dur_ms=28
{"ts":"2026-12-26T11:42:26.410Z","level":"WARN","service":"store-api","latency_ms":215,"req_id":"req-905","endpoint":"/v2/packages","status":200,"upstream":"cdn-kr-01","msg":"Slow upstream response above 200ms SLO"}
2026-12-26T11:42:28.120Z [WARN] netsrv: TLS handshake retry host=cdn-kr-01 attempt=2 rtt_ms=296
{"ts":"2026-12-26T11:42:29.900Z","level":"WARN","service":"authd","latency_ms":162,"req_id":"req-906","cache":"miss","upstream":"id-primary","msg":"Token introspection cache miss under burst"}
[43.840] [WARN] peldr: page fault latency spike pid=412 vaddr=0x7f04000 dur_ms=145
2026-12-26T11:42:33.100Z [WARN] pkgd: manifest mirror slow host=cdn-kr-01 retry=2 dur_ms=310
{"ts":"2026-12-26T11:42:35.240Z","level":"ERROR","service":"store-api","latency_ms":410,"req_id":"req-907","endpoint":"/v2/download","status":502,"upstream":"cdn-kr-01","retry":1,"msg":"Upstream TLS handshake reset during package stream"}
2026-12-26T11:42:36.890Z [ERROR] netsrv: TLS session pool exhausted active=256 max=256 host=cdn-kr-01 rtt_ms=520
{"ts":"2026-12-26T11:42:38.412Z","level":"ERROR","service":"store-api","latency_ms":482,"req_id":"req-908","endpoint":"/v2/install","status":503,"upstream":"cdn-kr-01","retry":2,"err_code":"E_TLS_POOL","node":"edge-01","msg":"Circuit half-open: upstream TLS pool exhausted"}
[51.720] [ERROR] peldr: verify_sig failed pkg=store-api-2.4.fmp rc=-13 dur_ms=64
{"ts":"2026-12-26T11:42:40.650Z","level":"ERROR","service":"store-api","latency_ms":615,"req_id":"req-909","endpoint":"/v2/install","status":503,"upstream":"cdn-kr-01","retry":3,"err_code":"E_TIMEOUT","msg":"Install request timed out waiting for pkgd lock"}
2026-12-26T11:42:41.800Z [ERROR] pkgd: signature verification rejected pkg=store-api-2.4.fmp err=EACCES dur_ms=78
{"ts":"2026-12-26T11:42:42.510Z","level":"ERROR","service":"authd","latency_ms":540,"req_id":"req-910","grant":"ed25519","err_code":"E_UPSTREAM","msg":"Upstream identity store timeout during token refresh"}
{"ts":"2026-12-26T11:42:43.420Z","level":"FATAL","service":"store-api","latency_ms":1240,"req_id":"req-911","endpoint":"/v2/install","status":503,"upstream":"cdn-kr-01","err_code":"E_CIRCUIT_OPEN","msg":"Circuit breaker tripped: 6 consecutive upstream failures"}
[56.810] [ERROR] peldr: elf rollback triggered target=/bin/store-api prev=2.3.9 dur_ms=92
2026-12-26T11:42:45.730Z [ERROR] netsrv: connect ETIMEDOUT host=cdn-kr-01 port=443 rtt_ms=910
{"ts":"2026-12-26T11:42:46.980Z","level":"FATAL","service":"netsrv","latency_ms":1120,"host":"cdn-kr-01","pool":"tls-main","err_code":"E_POOL_DEADLOCK","msg":"Primary TLS worker pool stalled; initiating failover"}
{"ts":"2026-12-26T11:42:48.200Z","level":"ERROR","service":"store-api","latency_ms":890,"req_id":"req-912","endpoint":"/v2/catalog","status":503,"upstream":"cdn-kr-01","msg":"Rejecting request while circuit breaker open"}
2026-12-26T11:42:49.640Z [WARN] pkgd: aborting rollout pkg=store-api-2.4.fmp reason=sig_mismatch dur_ms=44
[63.200] [ERROR] peldr: revoked untrusted mapping /bin/store-api-2.4 pid=412 dur_ms=36
{"ts":"2026-12-26T11:42:52.100Z","level":"ERROR","service":"store-api","latency_ms":740,"req_id":"req-913","endpoint":"/v2/packages","status":502,"upstream":"cdn-kr-02","msg":"Cold failover connection reset on secondary edge"}
2026-12-26T11:42:53.950Z [WARN] authd: fallback to cached JWKS keyring age_s=410 dur_ms=88
{"ts":"2026-12-26T11:42:56.300Z","level":"WARN","service":"netsrv","latency_ms":245,"host":"cdn-kr-02","pool":"tls-backup","msg":"Draining stale sockets after failover switch"}
[70.450] peldr: restored stable binary /bin/store-api-2.3.9 segs=4 dur_ms=19
2026-12-26T11:43:00.120Z [WARN] store-api: circuit half-open probe sent upstream=cdn-kr-02 rtt_ms=142
{"ts":"2026-12-26T11:43:02.480Z","level":"INFO","service":"netsrv","latency_ms":68,"host":"cdn-kr-02","pool":"tls-backup","msg":"Secondary TLS pool healthy active=64 max=256"}
2026-12-26T11:43:04.800Z [INFO] pkgd: rollback complete active_pkg=store-api-2.3.9 dur_ms=31
{"ts":"2026-12-26T11:43:06.920Z","level":"INFO","service":"authd","latency_ms":24,"req_id":"req-914","cache":"warm","msg":"Token cache synchronized with primary keyring"}
[81.100] peldr: kernel watchdog cleared pid=412 faults=0 dur_ms=6
{"ts":"2026-12-26T11:43:10.500Z","level":"INFO","service":"store-api","latency_ms":42,"req_id":"req-915","endpoint":"/v2/install","status":200,"upstream":"cdn-kr-02","msg":"Circuit closed; install throughput recovered"}
2026-12-26T11:43:12.880Z [DEBUG] netsrv: idle socket reaper freed=192 active=48 rtt_ms=11
[87.420] peldr: memory arena compacted free_pages=1840 dur_ms=8
{"ts":"2026-12-26T11:43:16.210Z","level":"DEBUG","service":"store-api","latency_ms":14,"req_id":"req-916","endpoint":"/healthz","status":200,"msg":"Post-incident health probe nominal"}
2026-12-26T11:43:19.040Z [DEBUG] pkgd: post-rollback checksum audit ok pkgs=96 dur_ms=22"#;
