//! FileCrypt data models, enums, audit log records, and preloaded 4-item security showcase.

use alloc::{format, string::String, vec, vec::Vec};
use studio_io::crc32;

use crate::crypto::{
    encrypt_fmcrypt, is_fmcrypt_blob, parse_fmcrypt_header, sha256, sha512_256, to_hex,
    FmcryptHeader, KDF_ITER_FAST, KDF_ITER_HIGH,
};

/// Built-in demo passphrase used ONLY for the showcase `vault_demo.fmcrypt` and the
/// one-click `Demo Key` button. NEVER printed in UI, status bar, semantic tree, or logs.
pub const DEMO_SHOWCASE_KEY: &str = "FreeModOS-Demo-Key!26";
pub const DEMO_HMAC_KEY: &str = "FreeModOS-HMAC-Sign!26";

pub const DEFAULT_MANIFEST_PATH: &str = "/home/checksums.sha256";
pub const DEFAULT_AUDIT_PATH: &str = "/home/filecrypt_audit.md";
pub const DEFAULT_SHRED_STAGE_PATH: &str = "/home/shred_target.tmp";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    EncryptDecrypt = 0,
    HashSign = 1,
    ShredAudit = 2,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::EncryptDecrypt, Self::HashSign, Self::ShredAudit];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::HashSign,
            2 => Self::ShredAudit,
            _ => Self::EncryptDecrypt,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::EncryptDecrypt => "1. Encrypt / Decrypt",
            Self::HashSign => "2. Hash & Sign",
            Self::ShredAudit => "3. Secure Shred & Audit",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::EncryptDecrypt => "Encrypt/Decrypt",
            Self::HashSign => "Hash & Sign",
            Self::ShredAudit => "Shred & Audit",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileScope {
    All = 0,
    Demo = 1,
    HomeDisk = 2,
    Encrypted = 3,
}

impl FileScope {
    pub const ALL: [Self; 4] = [Self::All, Self::Demo, Self::HomeDisk, Self::Encrypted];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Demo,
            2 => Self::HomeDisk,
            3 => Self::Encrypted,
            _ => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Demo => "Demo",
            Self::HomeDisk => "/home",
            Self::Encrypted => "AEAD",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KdfPreset {
    Fast1024,
    High4096,
}

impl KdfPreset {
    pub fn iterations(self) -> u32 {
        match self {
            Self::Fast1024 => KDF_ITER_FAST,
            Self::High4096 => KDF_ITER_HIGH,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast1024 => "KDF: 1024",
            Self::High4096 => "KDF: 4096",
        }
    }

    pub fn short_badge(self) -> &'static str {
        match self {
            Self::Fast1024 => "PBKDF2-1024",
            Self::High4096 => "PBKDF2-4096",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashAlgo {
    Sha256 = 0,
    Sha512_256 = 1,
    Crc32 = 2,
    HmacSha256 = 3,
}

impl HashAlgo {
    pub const ALL: [Self; 4] = [
        Self::Sha256,
        Self::Sha512_256,
        Self::Crc32,
        Self::HmacSha256,
    ];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Sha512_256,
            2 => Self::Crc32,
            3 => Self::HmacSha256,
            _ => Self::Sha256,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Sha256 => "SHA-256",
            Self::Sha512_256 => "SHA-512/256",
            Self::Crc32 => "CRC-32",
            Self::HmacSha256 => "HMAC-SHA256",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareStatus {
    Idle,
    Match,
    Mismatch,
}

impl CompareStatus {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Match => "MATCH",
            Self::Mismatch => "MISMATCH",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacStatus {
    Unsigned,
    Signed,
    VerifiedOk,
    InvalidMac,
}

impl MacStatus {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Unsigned => "UNSIGNED",
            Self::Signed => "SIGNED .mac",
            Self::VerifiedOk => "VERIFIED OK",
            Self::InvalidMac => "INVALID MAC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AeadVerifyState {
    Plaintext,
    SealedUnchecked,
    AuthenticatedOk,
    TamperOrWrongKey,
}

impl AeadVerifyState {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Plaintext => "RAW READY",
            Self::SealedUnchecked => "FMCR1 SEALED",
            Self::AuthenticatedOk => "AEAD OK",
            Self::TamperOrWrongKey => "AUTH FAIL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditCategory {
    Aead,
    HashMac,
    Shred,
    Security,
}

impl AuditCategory {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Aead => "AEAD",
            Self::HashMac => "HASH",
            Self::Shred => "SHRED",
            Self::Security => "SEC",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditFilter {
    All = 0,
    Aead = 1,
    HashMac = 2,
    Shred = 3,
}

impl AuditFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Aead, Self::HashMac, Self::Shred];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Aead,
            2 => Self::HashMac,
            3 => Self::Shred,
            _ => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Aead => "AEAD",
            Self::HashMac => "Hash/MAC",
            Self::Shred => "Shred",
        }
    }

    pub fn matches(self, cat: AuditCategory) -> bool {
        match self {
            Self::All => true,
            Self::Aead => cat == AuditCategory::Aead || cat == AuditCategory::Security,
            Self::HashMac => cat == AuditCategory::HashMac,
            Self::Shred => cat == AuditCategory::Shred,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FileFilter,
    TargetPath,
    Passphrase,
    ConfirmPassphrase,
    ExpectedHash,
    HmacKey,
    AuditPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemSource {
    Demo,
    HomeDisk,
    Generated,
}

#[derive(Debug, Clone)]
pub struct WorkspaceItem {
    pub id: u32,
    pub name: String,
    pub path: String,
    pub source: ItemSource,
    pub on_disk: bool,
    pub data: Vec<u8>,
    pub sha256_hex: String,
    pub sha512_256_hex: String,
    pub crc32_hex: String,
    pub fmcrypt_header: Option<FmcryptHeader>,
    pub aead_state: AeadVerifyState,
    pub shredded: bool,
}

impl WorkspaceItem {
    pub fn from_bytes(
        id: u32,
        name: String,
        path: String,
        source: ItemSource,
        on_disk: bool,
        data: Vec<u8>,
    ) -> Self {
        let mut item = Self {
            id,
            name,
            path,
            source,
            on_disk,
            data,
            sha256_hex: String::new(),
            sha512_256_hex: String::new(),
            crc32_hex: String::new(),
            fmcrypt_header: None,
            aead_state: AeadVerifyState::Plaintext,
            shredded: false,
        };
        item.recompute_metadata();
        item
    }

    pub fn recompute_metadata(&mut self) {
        let d256 = sha256(&self.data);
        let d512 = sha512_256(&self.data);
        let c32 = crc32(&self.data);
        self.sha256_hex = to_hex(&d256);
        self.sha512_256_hex = to_hex(&d512);
        self.crc32_hex = format!("{c32:08x}");
        if is_fmcrypt_blob(&self.data) {
            self.fmcrypt_header = parse_fmcrypt_header(&self.data).ok();
            if self.aead_state == AeadVerifyState::Plaintext {
                self.aead_state = AeadVerifyState::SealedUnchecked;
            }
        } else {
            self.fmcrypt_header = None;
            if self.aead_state == AeadVerifyState::SealedUnchecked {
                self.aead_state = AeadVerifyState::Plaintext;
            }
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.fmcrypt_header.is_some()
    }

    pub fn badge_tag(&self) -> &'static str {
        if self.shredded {
            "WIP"
        } else if self.is_encrypted() {
            "ENC"
        } else if self.name.ends_with(".mac") {
            "MAC"
        } else if self.name.ends_with(".dec") {
            "DEC"
        } else {
            "RAW"
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub seq: u32,
    pub category: AuditCategory,
    pub ok: bool,
    pub target: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct ShredReceipt {
    pub target_path: String,
    pub bytes_wiped: usize,
    pub pass1_zeros_ok: bool,
    pub pass2_ones_ok: bool,
    pub pass3_prng_ok: bool,
    pub pass3_sha256_prefix: String,
    pub unlinked: bool,
}

/// Sanitize a file preview slice into safe single-line printable ASCII (never leaks secrets).
pub fn safe_preview_snippet(bytes: &[u8], max_chars: usize) -> String {
    if bytes.is_empty() {
        return String::from("<empty 0 B>");
    }
    if is_fmcrypt_blob(bytes) {
        return format!("<FMCR1 binary ciphertext, {} B>", bytes.len());
    }
    let mut out = String::new();
    let mut printable = 0usize;
    let check_n = bytes.len().min(96);
    for &b in &bytes[..check_n] {
        if b.is_ascii_graphic() || b == b' ' || b == b'\n' || b == b'\r' || b == b'\t' {
            printable += 1;
        }
    }
    if printable * 4 < check_n * 3 {
        let hex_n = bytes.len().min(16);
        return format!("<binary {} B: {}...>", bytes.len(), to_hex(&bytes[..hex_n]));
    }
    for &b in bytes.iter().take(max_chars * 2) {
        if out.len() >= max_chars {
            break;
        }
        match b {
            b'\n' | b'\r' | b'\t' => out.push(' '),
            0x20..=0x7E => out.push(b as char),
            _ => out.push('.'),
        }
    }
    out
}

/// Build a tiny valid 512-byte POSIX ustar tar archive for `ssh_backup.tar` showcase item.
fn build_demo_tar_bytes() -> Vec<u8> {
    let payload = b"# FreeModOS SSH Public Key Inventory (Non-Secret Demo)\n\
ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFreeModOSDemoPublicKeyOnly0001 ops@freemodos.local\n\
Host prod-gateway\n  User deploy\n  Port 2222\n  IdentitiesOnly yes\n";

    let mut hdr = [0u8; 512];
    let fname = b"ssh_config_pub.txt";
    hdr[0..fname.len()].copy_from_slice(fname);
    hdr[100..108].copy_from_slice(b"0000644\0");
    hdr[108..116].copy_from_slice(b"0001750\0");
    hdr[116..124].copy_from_slice(b"0001750\0");
    let size_oct = format!("{:011o}\0", payload.len());
    hdr[124..136].copy_from_slice(&size_oct.as_bytes()[..12]);
    hdr[136..148].copy_from_slice(b"15145210000\0");
    for b in &mut hdr[148..156] {
        *b = b' ';
    }
    hdr[156] = b'0';
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let cksum: u32 = hdr.iter().map(|&b| b as u32).sum();
    let ck_str = format!("{cksum:06o}\0 ");
    hdr[148..156].copy_from_slice(&ck_str.as_bytes()[..8]);

    let mut out = Vec::with_capacity(1024);
    out.extend_from_slice(&hdr);
    let mut data_blk = [0u8; 512];
    data_blk[..payload.len()].copy_from_slice(payload);
    out.extend_from_slice(&data_blk);
    out
}

/// Build the 4 preloaded showcase items (`quarterly_budget.csv`, `ssh_backup.tar`,
/// `release_notes.md`, `vault_demo.fmcrypt`).
pub fn build_showcase_items() -> Vec<WorkspaceItem> {
    let budget_csv = b"Quarter,Department,Allocated_USD,Spent_USD,Variance_USD,Status\n\
2026-Q1,Kernel_Security,48000,45200,+2800,Audited\n\
2026-Q1,Crypto_Subsystems,62000,59850,+2150,Verified\n\
2026-Q1,Storage_Engine,41000,40120,+880,Approved\n\
2026-Q2,Formal_Testing,54000,49300,+4700,Active\n\
2026-Q2,Release_Ops,35000,32900,+2100,OnTrack\n";

    let tar_bytes = build_demo_tar_bytes();

    let release_md = b"# FreeModOS v0.8 Security Release Notes\n\n\
## Cryptographic Primitives\n\
- RFC 8439 ChaCha20-Poly1305 AEAD file containers (FMCR1 format)\n\
- PBKDF2-HMAC-SHA256 key derivation (1024 fast / 4096 high)\n\
- FIPS 180-4 SHA-256 & SHA-512/256 + CRC-32 checksum suite\n\
- Detached HMAC-SHA256 (.mac) file authentication\n\
- 3-pass overwrite shredder (0x00 -> 0xFF -> ChaCha20 PRNG)\n";

    let demo_secret_doc = b"FreeModOS FileCrypt Authenticated Vault Payload\n\
Container: FMCR1 (RFC 8439 ChaCha20-Poly1305)\n\
Verification Token: FMOS-2026-AEAD-VERIFIED\n\
Integrity: 40-byte header bound as Poly1305 AAD.\n";

    let demo_salt: [u8; 16] = [
        0x46, 0x4d, 0x4f, 0x53, 0x20, 0x26, 0x84, 0x39,
        0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6, 0x17, 0x28,
    ];
    let demo_nonce: [u8; 12] = [
        0x07, 0x00, 0x00, 0x00, 0x40, 0x41, 0x42, 0x43,
        0x44, 0x45, 0x46, 0x47,
    ];
    let (vault_blob, _) = encrypt_fmcrypt(
        demo_secret_doc,
        DEMO_SHOWCASE_KEY.as_bytes(),
        KDF_ITER_FAST,
        demo_salt,
        demo_nonce,
        true,
    )
    .unwrap_or_else(|_| (vec![], FmcryptHeader {
        alg: 1,
        flags: 1,
        iterations: KDF_ITER_FAST,
        salt: demo_salt,
        nonce: demo_nonce,
        ciphertext_len: 0,
        tag: [0u8; 16],
    }));

    vec![
        WorkspaceItem::from_bytes(
            1,
            String::from("quarterly_budget.csv"),
            String::from("/home/quarterly_budget.csv"),
            ItemSource::Demo,
            false,
            budget_csv.to_vec(),
        ),
        WorkspaceItem::from_bytes(
            2,
            String::from("ssh_backup.tar"),
            String::from("/home/ssh_backup.tar"),
            ItemSource::Demo,
            false,
            tar_bytes,
        ),
        WorkspaceItem::from_bytes(
            3,
            String::from("release_notes.md"),
            String::from("/home/release_notes.md"),
            ItemSource::Demo,
            false,
            release_md.to_vec(),
        ),
        WorkspaceItem::from_bytes(
            4,
            String::from("vault_demo.fmcrypt"),
            String::from("/home/vault_demo.fmcrypt"),
            ItemSource::Demo,
            false,
            vault_blob,
        ),
    ]
}

pub fn basename_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(idx) if idx + 1 < trimmed.len() => String::from(&trimmed[idx + 1..]),
        _ => String::from(trimmed),
    }
}
