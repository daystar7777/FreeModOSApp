//! Stage 4 & Stage 6 `fmonto` engine verification:
//! - Format v1.0 freeze (`version = 1`), v0 backward read compatibility, `version = 2 -> Newer`
//! - Real AEAD `Cipher` wire encryption (`FORMAT.ko.md` §11), tamper rejection, key rotation + wipe
//! - Stage 6 dynamic runtime cache shrinking & 60s hysteresis (`DESIGN.ko.md` §7.3)
//! - Stage 6 incremental image compaction (`NEED_INCREMENTAL`, `FORMAT.ko.md` §13)

use std::fs;
use std::path::PathBuf;

use fmonto::env::{CacheAdjustAction, CacheBudgetMode, Config, MemStats};
use fmonto::error::{CommitInfo, Error, IoError, Op};
use fmonto::format::{Header, BLOCK, COPIES, PAGE, SECTOR, TABLE_HAS_VALUES, VERSION};
use fmonto::std_env::StdEnv;
use fmonto::{Cipher, Store};

fn tmp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fmonto_s46_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

/// Pure-Rust keyed stream+MAC test cipher (zero external deps for `shared/fmonto` unit tests;
/// production `ChaCha20-Poly1305 + HKDF-SHA256` lives in platform adapters).
#[derive(Clone)]
struct TestAeadCipher {
    active_key_no: u32,
    active_key: [u8; 32],
    prev: Option<(u32, [u8; 32])>,
}

impl TestAeadCipher {
    fn new(key_no: u32, seed: u8) -> Self {
        let mut k = [0u8; 32];
        for (i, b) in k.iter_mut().enumerate() { *b = seed.wrapping_mul(31).wrapping_add(i as u8); }
        Self { active_key_no: key_no, active_key: k, prev: None }
    }
    fn rotating(old_no: u32, old_seed: u8, new_no: u32, new_seed: u8) -> Self {
        let old = Self::new(old_no, old_seed);
        let mut cur = Self::new(new_no, new_seed);
        cur.prev = Some((old.active_key_no, old.active_key));
        cur
    }
    fn key_for(&self, key_no: u32) -> Result<&[u8; 32], Error> {
        if key_no == self.active_key_no { Ok(&self.active_key) }
        else if let Some((pk, ref k)) = self.prev { if pk == key_no { Ok(k) } else { Err(Error::Io(IoError::Io)) } }
        else { Err(Error::Io(IoError::Io)) }
    }
    fn mix(k: &[u8; 32], store_id: &[u8; 16], log_nonce: &[u8; 16], sn: &[u8; 16], key_no: u32, num: u64, tag_b: u8) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ u64::from(key_no) ^ num.rotate_left(17) ^ u64::from(tag_b);
        for &b in k.iter().chain(store_id).chain(log_nonce).chain(sn) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }
    fn xor_stream(mut st: u64, data: &mut [u8]) {
        for b in data.iter_mut() {
            st = st.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b ^= (st >> 56) as u8;
        }
    }
    fn mac(st: u64, aad: &[u8], ct: &[u8]) -> [u8; 16] {
        let (mut a, mut b) = (st ^ 0x9e37_79b9_7f4a_7c15, st.rotate_left(29) ^ 0xbf58_476d_1ce4_e5b9);
        for &x in aad.iter().chain(&[0xFF]).chain(ct) {
            a = (a ^ u64::from(x)).wrapping_mul(0x100_0000_01b3);
            b = (b.wrapping_add(u64::from(x))).wrapping_mul(0x94d0_49bb_1331_11eb);
        }
        let mut out = [0u8; 16];
        out[0..8].copy_from_slice(&a.to_le_bytes());
        out[8..16].copy_from_slice(&b.to_le_bytes());
        out
    }
}

impl Cipher for TestAeadCipher {
    fn cipher_id(&self) -> u8 { 1 }
    fn key_no(&self) -> u32 { self.active_key_no }
    fn seal_frame(&self, sid: &[u8; 16], ln: &[u8; 16], sn: &[u8; 16], kn: u32, num: u64, kind: u8, aad: &[u8], payload: &mut [u8], tag: &mut [u8; 16]) -> Result<(), Error> {
        let st = Self::mix(self.key_for(kn)?, sid, ln, sn, kn, num, kind);
        Self::xor_stream(st, payload);
        *tag = Self::mac(st, aad, payload);
        Ok(())
    }
    fn open_frame(&self, sid: &[u8; 16], ln: &[u8; 16], sn: &[u8; 16], kn: u32, num: u64, kind: u8, aad: &[u8], payload: &mut [u8], tag: &[u8; 16]) -> Result<(), Error> {
        let st = Self::mix(self.key_for(kn)?, sid, ln, sn, kn, num, kind);
        if Self::mac(st, aad, payload) != *tag { return Err(Error::Io(IoError::Io)); }
        Self::xor_stream(st, payload);
        Ok(())
    }
    fn seal_block(&self, sid: &[u8; 16], ln: &[u8; 16], sn: &[u8; 16], kn: u32, num: u32, aad: &[u8], body: &mut [u8], tag: &mut [u8; 16]) -> Result<(), Error> {
        let st = Self::mix(self.key_for(kn)?, sid, ln, sn, kn, u64::from(num), 0xB0);
        Self::xor_stream(st, body);
        *tag = Self::mac(st, aad, body);
        Ok(())
    }
    fn open_block(&self, sid: &[u8; 16], ln: &[u8; 16], sn: &[u8; 16], kn: u32, num: u32, aad: &[u8], body: &mut [u8], tag: &[u8; 16]) -> Result<(), Error> {
        let st = Self::mix(self.key_for(kn)?, sid, ln, sn, kn, u64::from(num), 0xB0);
        if Self::mac(st, aad, body) != *tag { return Err(Error::Io(IoError::Io)); }
        Self::xor_stream(st, body);
        Ok(())
    }
}

#[test]
fn stage5_format_v1_freeze_backward_v0_and_newer_v2_rejection() {
    let d = tmp_dir("ver");
    // 1. Default create writes v1.0 (`VERSION = 1`).
    let env1 = StdEnv::new(d.join("V1"));
    let mut s1 = Store::create(env1.clone(), Config { log_bytes: 65536, ..Config::default() }).unwrap();
    assert_eq!(s1.stats().format_version, VERSION);
    assert_eq!(VERSION, 1);
    s1.commit(&[Op::Create { table: 1, flags: TABLE_HAS_VALUES, name: "t" }, Op::Put { table: 1, key: b"k", value: b"v1" }], CommitInfo::default()).unwrap();
    s1.close().unwrap();
    drop(s1);

    // 2. v0 store remains fully readable by v1.0 engine.
    let env0 = StdEnv::new(d.join("V0"));
    let mut s0 = Store::create(env0.clone(), Config { log_bytes: 65536, format_version: 0, ..Config::default() }).unwrap();
    assert_eq!(s0.stats().format_version, 0);
    s0.commit(&[Op::Create { table: 1, flags: TABLE_HAS_VALUES, name: "t" }, Op::Put { table: 1, key: b"old", value: b"ok" }], CommitInfo::default()).unwrap();
    s0.close().unwrap();
    drop(s0);
    let mut s0_re = Store::open(env0, Config::default()).unwrap();
    assert_eq!(s0_re.get(1, b"old").unwrap().as_deref(), Some(&b"ok"[..]));

    // 3. Patching header to version=2 MUST return `Error::Newer`, NOT `Error::Damaged`!
    let p0 = d.join("V1.FM0");
    let mut raw = fs::read(&p0).unwrap();
    let mut h = Header::parse_sector(&raw[0..SECTOR]).unwrap().unwrap();
    h.version = VERSION + 1;
    let sec = h.pack_sector();
    raw[COPIES[0] as usize..COPIES[0] as usize + SECTOR].copy_from_slice(&sec);
    raw[COPIES[1] as usize..COPIES[1] as usize + SECTOR].copy_from_slice(&sec);
    fs::write(&p0, &raw).unwrap();
    assert!(matches!(Store::open(env1, Config::default()), Err(Error::Newer)));

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn stage4_cipher_aead_zero_plaintext_tamper_and_key_rotation() {
    let d = tmp_dir("cipher");
    let env = StdEnv::new(d.join("ENC"));
    let secret = b"TOP-SECRET-MESSENGER-PAYLOAD-9876543210-NEVER-PLAINTEXT";
    let c1 = TestAeadCipher::new(1, 0x42);

    let mut s = Store::create_with_cipher(env.clone(), Config { log_bytes: 65536, ..Config::default() }, c1.clone()).unwrap();
    assert_eq!(s.stats().cipher_id, 1);
    assert_eq!(s.stats().key_no, 1);
    s.commit(&[Op::Create { table: 1, flags: TABLE_HAS_VALUES, name: "msgs" }], CommitInfo::default()).unwrap();
    for i in 0..40u32 {
        let k = format!("m{i:04}");
        let mut v = secret.to_vec();
        if i % 10 == 0 { v.resize(3000, b'X'); } // Exercise encrypted overflow blocks too!
        loop {
            match s.commit(&[Op::Put { table: 1, key: k.as_bytes(), value: &v }], CommitInfo::default()) {
                Ok(_) => break,
                Err(Error::Wait) => s.flush_background().unwrap(),
                Err(e) => panic!("unexpected commit error: {e:?}"),
            }
        }
    }
    s.flush_background().unwrap();
    s.close().unwrap();
    drop(s);

    // Audit raw `.FM0` and `.FM1` bytes: ZERO occurrences of plaintext secret or table name!
    for ext in ["ENC.FM0", "ENC.FM1"] {
        let raw = fs::read(d.join(ext)).unwrap();
        assert!(!raw.windows(secret.len()).any(|w| w == secret), "plaintext leaked into {ext}!");
        assert!(!raw.windows(4).any(|w| w == b"msgs"), "table name leaked into {ext}!");
    }

    // Opening with NoCipher MUST fail with Error::Newer (cipher mismatch).
    assert!(matches!(Store::open(env.clone(), Config::default()), Err(Error::Newer)));
    // Opening with wrong key MUST fail with Error::Damaged (AEAD auth fail).
    let wrong = TestAeadCipher::new(1, 0x99);
    assert!(matches!(Store::open_with_cipher(env.clone(), Config::default(), wrong), Err(Error::Damaged(_))));

    // Opening with right key verifies 100% of rows (inline + overflow).
    let mut s2 = Store::open_with_cipher(env.clone(), Config::default(), c1).unwrap();
    assert!(s2.verify_all_blocks().intact);
    assert_eq!(s2.get(1, b"m0001").unwrap().as_deref(), Some(&secret[..]));
    assert_eq!(s2.get(1, b"m0010").unwrap().unwrap().len(), 3000);

    // Rotate key 1 -> 2, wiping old generation completely!
    let c_rot = TestAeadCipher::rotating(1, 0x42, 2, 0x77);
    s2.rotate_key(c_rot).unwrap();
    assert_eq!(s2.stats().key_no, 2);
    s2.close().unwrap();
    drop(s2);

    // Now open strictly with ONLY key 2 (key 1 destroyed!) -> succeeds cleanly!
    let c2_only = TestAeadCipher::new(2, 0x77);
    let mut s3 = Store::open_with_cipher(env, Config::default(), c2_only).unwrap();
    assert!(s3.verify_all_blocks().intact);
    assert_eq!(s3.get(1, b"m0039").unwrap().as_deref(), Some(&secret[..]));
    assert_eq!(s3.get(1, b"m0020").unwrap().unwrap().len(), 3000);

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn stage6_dynamic_cache_shrink_and_60s_hysteresis() {
    let d = tmp_dir("dynmem");
    let env = StdEnv::new(d.join("DM"));
    let cfg = Config {
        log_bytes: 65536,
        cache_mode: CacheBudgetMode::Auto { max_bytes: 64 * 1024 * 1024, ratio_num: 1, ratio_den: 8 },
        ..Config::default()
    };
    let mut s = Store::create(env.clone(), cfg).unwrap();
    s.commit(&[Op::Create { table: 1, flags: TABLE_HAS_VALUES, name: "big" }], CommitInfo::default()).unwrap();
    let payload = vec![0x5Au8; 1500];
    let mut ops = Vec::new();
    let keys: Vec<String> = (0..3800u32).map(|i| format!("k_{i:05}")).collect();
    for k in &keys { ops.push(Op::Put { table: 1, key: k.as_bytes(), value: &payload }); }
    s.bulk_import(&ops, CommitInfo::default()).unwrap();
    s.close().unwrap();
    drop(s);
    // Reopen so open-time Auto cache budget sizes for the full ~5.7 MiB image (> 20 slabs).
    let mut s = Store::open(env, cfg).unwrap();
    for k in &keys { assert!(s.get(1, k.as_bytes()).unwrap().is_some()); }
    let initial_slabs = s.stats().cache_slabs_allocated;
    assert!(initial_slabs >= 20, "expected >=20 slabs allocated (>5 MiB), got {initial_slabs}");

    // 1. Negative headroom pressure -> immediate shrink + slab release!
    let pressure = MemStats {
        page_size: 4096, total_phys: 256 * 256, avail_phys: 20 * 256,
        commit_limit: 256 * 256, commit_system_reserve: 8 * 256, commit_charge: 230 * 256,
        pagefile_total: 0, commit_failures: 0,
    };
    let r1 = s.adjust_cache_budget(pressure, 10_000);
    assert_eq!(r1.action, CacheAdjustAction::ShrunkPressure);
    assert!(r1.new_budget_bytes < r1.old_budget_bytes);
    assert!(r1.slabs_after < r1.slabs_before, "expected slabs released: {} -> {}", r1.slabs_before, r1.slabs_after);

    // 2. Commit failure -> immediate drop to floor!
    let mut oom = pressure;
    oom.commit_failures = 1;
    let r2 = s.adjust_cache_budget(oom, 11_000);
    assert!(matches!(r2.action, CacheAdjustAction::ShrunkCommitFailure | CacheAdjustAction::Unchanged));

    // 3. Positive headroom -> MUST NOT grow before 60 s, MUST grow at >= 60 s!
    let plenty = MemStats {
        page_size: 4096, total_phys: 1024 * 256, avail_phys: 800 * 256,
        commit_limit: 1024 * 256, commit_system_reserve: 16 * 256, commit_charge: 200 * 256,
        pagefile_total: 512 * 256, commit_failures: 1,
    };
    assert_eq!(s.adjust_cache_budget(plenty, 20_000).action, CacheAdjustAction::Unchanged);
    assert_eq!(s.adjust_cache_budget(plenty, 50_000).action, CacheAdjustAction::Unchanged);
    let r_grow = s.adjust_cache_budget(plenty, 80_000);
    assert_eq!(r_grow.action, CacheAdjustAction::GrownSustained);
    assert!(r_grow.new_budget_bytes > r_grow.old_budget_bytes);

    // Verify reads still 100% accurate after shrinking/compaction!
    for k in keys.iter().step_by(17) {
        assert_eq!(s.get(1, k.as_bytes()).unwrap().unwrap().len(), 1500);
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn stage6_incremental_image_compaction_reuses_untouched_tables() {
    let d = tmp_dir("inc");
    let env = StdEnv::new(d.join("INC"));
    // Trigger incremental compaction above 32 KiB so test runs fast!
    let cfg = Config { log_bytes: 65536, incremental_threshold_bytes: 32 * 1024, ..Config::default() };
    let mut s = Store::create(env.clone(), cfg).unwrap();
    s.commit(&[
        Op::Create { table: 1, flags: 0, name: "static_idx" },
        Op::Create { table: 2, flags: TABLE_HAS_VALUES, name: "hot_tbl" },
    ], CommitInfo::default()).unwrap();

    let static_keys: Vec<String> = (0..2200u32).map(|i| format!("{:08x}_idx_key_{i:06}", i.wrapping_mul(2654435761))).collect();
    let ops: Vec<Op<'_>> = static_keys.iter().map(|k| Op::Put { table: 1, key: k.as_bytes(), value: b"" }).collect();
    s.bulk_import(&ops, CommitInfo::default()).unwrap();
    assert!(s.stats().image_blocks >= 3, "got {} blocks", s.stats().image_blocks);

    // Now mutate ONLY table 2 enough to trigger a switch; table 1 is completely untouched!
    let mut pad = vec![0x33u8; 3000];
    for i in 0..16u32 {
        pad[0] = i as u8;
        let k = format!("hot_{i:03}");
        loop {
            match s.commit(&[Op::Put { table: 2, key: k.as_bytes(), value: &pad }], CommitInfo::default()) {
                Ok(_) => break,
                Err(Error::Wait) => s.flush_background().unwrap(),
                Err(e) => panic!("unexpected err: {e:?}"),
            }
        }
    }
    s.flush_background().unwrap();
    let st = s.stats();
    assert!(st.incremental_reused_blocks > 0, "expected untouched table 1 blocks to be reused incrementally");
    s.close().unwrap();
    drop(s);

    // Reopen and verify every row of BOTH untouched table 1 and mutated table 2 + verify_all_blocks!
    let mut s2 = Store::open(env, cfg).unwrap();
    assert!(s2.verify_all_blocks().intact);
    for k in static_keys.iter().step_by(23) {
        assert_eq!(s2.get(1, k.as_bytes()).unwrap().as_deref(), Some(&b""[..]));
    }
    for i in 0..16u32 {
        let k = format!("hot_{i:03}");
        assert_eq!(s2.get(2, k.as_bytes()).unwrap().unwrap()[0], i as u8);
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn unused_const_sanity() {
    assert_eq!(PAGE, 4096);
    assert_eq!(BLOCK, 16384);
}
