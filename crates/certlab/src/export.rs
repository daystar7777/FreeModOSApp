//! Redacted security audit exporters for CertLab via `studio-io`:
//! - Markdown Security Audit (`/home/cert_audit.md`)
//! - A4 Audit Report PDF 1.4 (`/home/cert_audit.pdf`)
//! - Redacted JSON Report (`/home/cert_report.json`)
//!
//! ZERO-LEAK GUARANTEE: Neither the JWT HMAC secret nor the audited password string
//! is ever accepted as input to or written into any exported document!
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::jwt::JwtReport;
use crate::ssh_pwd::{PasswordAudit, SshKeyInfo};
use crate::x509::{X509Cert, AUDIT_REF_DATE};

/// Strictly redacted snapshot passed to all exporters (contains NO secrets or passwords).
pub struct RedactedAuditSnapshot<'a> {
    pub cert: Option<&'a X509Cert>,
    pub cert_error: Option<&'a str>,
    pub jwt: &'a JwtReport,
    pub jwt_secret_present: bool,
    pub jwt_secret_len: usize,
    pub ssh: Option<&'a SshKeyInfo>,
    pub ssh_error: Option<&'a str>,
    pub pwd_audit: &'a PasswordAudit,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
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

/// Export a comprehensive, strictly redacted Markdown security audit report.
pub fn export_audit_markdown(snap: &RedactedAuditSnapshot<'_>) -> String {
    let mut md = String::with_capacity(2048);
    md.push_str("# CertLab Security Audit Report\n\n");
    md.push_str(&format!(
        "- **Audit Reference Date**: `{AUDIT_REF_DATE} UTC`\n- **Secret Discipline**: `ZERO-LEAK REDACTED` (all HMAC keys and passwords omitted)\n\n"
    ));

    // Section 1: X.509 Certificate
    md.push_str("## 1. X.509 / PEM Certificate Inspection\n\n");
    if let Some(c) = snap.cert {
        md.push_str("| Field | Value |\n|---|---|\n");
        md.push_str(&format!("| Version | X.509 v{} |\n", c.version));
        md.push_str(&format!("| Validity Status | **{}** |\n", c.validity_status.badge()));
        md.push_str(&format!("| Subject DN | `{}` |\n", c.subject.formatted));
        md.push_str(&format!("| Issuer DN | `{}` |\n", c.issuer.formatted));
        md.push_str(&format!("| Serial Number | `{}` |\n", c.serial_hex));
        md.push_str(&format!(
            "| Signature Algorithm | `{} ({})` |\n",
            c.sig_alg_name, c.sig_alg_oid
        ));
        md.push_str(&format!("| Not Before | `{}` |\n", c.not_before));
        md.push_str(&format!("| Not After | `{}` |\n", c.not_after));
        md.push_str(&format!(
            "| Public Key | `{} ({} bits)` |\n",
            c.pubkey_alg_name, c.pubkey_bits
        ));
        let bc = match (c.is_ca, c.path_len) {
            (true, Some(pl)) => format!("CA: TRUE (pathlen:{pl})"),
            (true, None) => String::from("CA: TRUE"),
            (false, _) => String::from("CA: FALSE (End-Entity)"),
        };
        md.push_str(&format!("| Basic Constraints | `{bc}` |\n"));
        let sans = if c.san_dns.is_empty() {
            String::from("(none)")
        } else {
            c.san_dns.join(", ")
        };
        md.push_str(&format!("| SAN DNS Entries | `{sans}` |\n"));
        md.push_str(&format!("| SHA-256 Fingerprint | `{}` |\n", c.sha256_fp));
        md.push_str(&format!("| SHA-1 Fingerprint | `{}` |\n\n", c.sha1_fp));
    } else {
        md.push_str(&format!(
            "- Certificate parse error: `{}`\n\n",
            snap.cert_error.unwrap_or("No certificate loaded")
        ));
    }

    // Section 2: JWT Decoder & HS256 Verification
    md.push_str("## 2. JWT Decoder & HS256 Verification\n\n");
    md.push_str(&format!(
        "- **Signature Status**: **{}**\n",
        snap.jwt.sig_status.badge()
    ));
    md.push_str(&format!(
        "- **Algorithm / Type**: `{}` / `{}` (`kid: {}`)\n",
        snap.jwt.alg, snap.jwt.typ, snap.jwt.kid
    ));
    md.push_str(&format!(
        "- **HMAC Secret**: `[REDACTED — {} ({} bytes)]`\n",
        if snap.jwt_secret_present {
            "configured"
        } else {
            "empty"
        },
        snap.jwt_secret_len
    ));
    md.push_str(&format!(
        "- **Subject / Issuer / Audience**: `{}` / `{}` / `{}`\n",
        snap.jwt.sub, snap.jwt.iss, snap.jwt.aud
    ));
    md.push_str(&format!(
        "- **Role / Scope**: `{}` / `{}`\n",
        snap.jwt.role, snap.jwt.scope
    ));
    md.push_str(&format!(
        "- **Issued / Expires**: `{}` -> `{}` ({})\n",
        snap.jwt.iat_utc,
        snap.jwt.exp_utc,
        if snap.jwt.is_expired {
            "EXPIRED"
        } else {
            "ACTIVE"
        }
    ));
    md.push_str(&format!(
        "- **alg:none Vulnerability**: `{}`\n",
        if snap.jwt.alg_none_vuln {
            "DETECTED (CRITICAL)"
        } else {
            "None"
        }
    ));
    for w in &snap.jwt.warnings {
        md.push_str(&format!("- Finding: {w}\n"));
    }
    md.push('\n');

    // Section 3: OpenSSH Public Key Fingerprint
    md.push_str("## 3. OpenSSH Public Key Inspection\n\n");
    if let Some(ssh) = snap.ssh {
        md.push_str(&format!(
            "- **Key Type**: `{}` ({}-bit, Grade: **{}**)\n",
            ssh.key_type, ssh.key_bits, ssh.grade
        ));
        md.push_str(&format!("- **Comment**: `{}`\n", ssh.comment));
        md.push_str(&format!("- **SHA-256 Fingerprint**: `{}`\n", ssh.sha256_fp));
        md.push_str(&format!("- **MD5 Fingerprint**: `{}`\n", ssh.md5_fp));
        md.push_str(&format!("- **Wire Blob Size**: `{} bytes`\n\n", ssh.wire_len));
    } else {
        md.push_str(&format!(
            "- SSH key parse error: `{}`\n\n",
            snap.ssh_error.unwrap_or("No SSH key loaded")
        ));
    }

    // Section 4: Password Entropy & Strength Audit (Strictly Redacted)
    md.push_str("## 4. Password Entropy & Strength Audit (Redacted)\n\n");
    let pa = snap.pwd_audit;
    md.push_str("- **Password Value**: `[REDACTED — ZERO-LEAK]`\n");
    md.push_str(&format!(
        "- **Length / Unique Chars**: `{}` / `{}`\n",
        pa.length, pa.unique_chars
    ));
    md.push_str(&format!("- **Character Pool Size**: `{}`\n", pa.pool_size));
    md.push_str(&format!(
        "- **Effective Entropy**: `{}.{} bits` (raw `{}.{} bits`, penalty `{} bits`)\n",
        pa.effective_entropy_tenths / 10,
        pa.effective_entropy_tenths % 10,
        pa.raw_entropy_tenths / 10,
        pa.raw_entropy_tenths % 10,
        pa.penalty_bits
    ));
    md.push_str(&format!(
        "- **Strength Tier**: **{}** — Crack Resistance: `{}`\n",
        pa.tier.label(),
        pa.tier.crack_resistance()
    ));
    for chk in &pa.checks {
        let mark = if chk.passed { "PASS" } else { "FAIL" };
        md.push_str(&format!("- `[{}]` {} — {}\n", mark, chk.label, chk.advice));
    }
    md
}

/// Export a strictly redacted JSON security report (`/home/cert_report.json`).
pub fn export_audit_json(snap: &RedactedAuditSnapshot<'_>) -> String {
    let mut j = String::with_capacity(2048);
    j.push_str("{\n");
    j.push_str("  \"tool\": \"CertLab\",\n");
    j.push_str(&format!("  \"audit_ref_date\": \"{AUDIT_REF_DATE}\",\n"));
    j.push_str("  \"secret_redacted\": true,\n");
    j.push_str("  \"password_redacted\": true,\n");

    // X.509
    j.push_str("  \"x509\": ");
    if let Some(c) = snap.cert {
        j.push_str("{\n");
        j.push_str(&format!("    \"version\": {},\n", c.version));
        j.push_str(&format!(
            "    \"validity_status\": \"{}\",\n",
            c.validity_status.badge()
        ));
        j.push_str(&format!(
            "    \"subject_cn\": \"{}\",\n",
            json_escape(&c.subject.cn)
        ));
        j.push_str(&format!(
            "    \"subject_dn\": \"{}\",\n",
            json_escape(&c.subject.formatted)
        ));
        j.push_str(&format!(
            "    \"issuer_cn\": \"{}\",\n",
            json_escape(&c.issuer.cn)
        ));
        j.push_str(&format!(
            "    \"issuer_dn\": \"{}\",\n",
            json_escape(&c.issuer.formatted)
        ));
        j.push_str(&format!(
            "    \"serial_hex\": \"{}\",\n",
            json_escape(&c.serial_hex)
        ));
        j.push_str(&format!(
            "    \"sig_algorithm\": \"{}\",\n",
            json_escape(&c.sig_alg_name)
        ));
        j.push_str(&format!(
            "    \"sig_algorithm_oid\": \"{}\",\n",
            json_escape(&c.sig_alg_oid)
        ));
        j.push_str(&format!(
            "    \"not_before\": \"{}\",\n",
            json_escape(&c.not_before)
        ));
        j.push_str(&format!(
            "    \"not_after\": \"{}\",\n",
            json_escape(&c.not_after)
        ));
        j.push_str(&format!(
            "    \"pubkey_algorithm\": \"{}\",\n",
            json_escape(&c.pubkey_alg_name)
        ));
        j.push_str(&format!("    \"pubkey_bits\": {},\n", c.pubkey_bits));
        j.push_str(&format!("    \"is_ca\": {},\n", c.is_ca));
        let san_items: Vec<String> = c
            .san_dns
            .iter()
            .map(|s| format!("\"{}\"", json_escape(s)))
            .collect();
        j.push_str(&format!("    \"san_dns\": [{}],\n", san_items.join(", ")));
        j.push_str(&format!(
            "    \"sha256_fingerprint\": \"{}\",\n",
            json_escape(&c.sha256_fp)
        ));
        j.push_str(&format!(
            "    \"sha1_fingerprint\": \"{}\"\n",
            json_escape(&c.sha1_fp)
        ));
        j.push_str("  },\n");
    } else {
        j.push_str("null,\n");
    }

    // JWT
    j.push_str("  \"jwt\": {\n");
    j.push_str(&format!("    \"valid_format\": {},\n", snap.jwt.valid_format));
    j.push_str(&format!(
        "    \"sig_status\": \"{}\",\n",
        snap.jwt.sig_status.badge()
    ));
    j.push_str(&format!("    \"alg\": \"{}\",\n", json_escape(&snap.jwt.alg)));
    j.push_str(&format!("    \"typ\": \"{}\",\n", json_escape(&snap.jwt.typ)));
    j.push_str(&format!("    \"iss\": \"{}\",\n", json_escape(&snap.jwt.iss)));
    j.push_str(&format!("    \"sub\": \"{}\",\n", json_escape(&snap.jwt.sub)));
    j.push_str(&format!("    \"aud\": \"{}\",\n", json_escape(&snap.jwt.aud)));
    j.push_str(&format!("    \"is_expired\": {},\n", snap.jwt.is_expired));
    j.push_str(&format!("    \"alg_none_vuln\": {},\n", snap.jwt.alg_none_vuln));
    j.push_str(&format!(
        "    \"hmac_secret_configured\": {},\n",
        snap.jwt_secret_present
    ));
    j.push_str(&format!("    \"hmac_secret_bytes\": {}\n", snap.jwt_secret_len));
    j.push_str("  },\n");

    // SSH
    j.push_str("  \"ssh\": ");
    if let Some(ssh) = snap.ssh {
        j.push_str("{\n");
        j.push_str(&format!(
            "    \"key_type\": \"{}\",\n",
            json_escape(&ssh.key_type)
        ));
        j.push_str(&format!("    \"key_bits\": {},\n", ssh.key_bits));
        j.push_str(&format!(
            "    \"comment\": \"{}\",\n",
            json_escape(&ssh.comment)
        ));
        j.push_str(&format!("    \"grade\": \"{}\",\n", ssh.grade));
        j.push_str(&format!(
            "    \"sha256_fingerprint\": \"{}\",\n",
            json_escape(&ssh.sha256_fp)
        ));
        j.push_str(&format!(
            "    \"md5_fingerprint\": \"{}\",\n",
            json_escape(&ssh.md5_fp)
        ));
        j.push_str(&format!("    \"wire_bytes\": {}\n", ssh.wire_len));
        j.push_str("  },\n");
    } else {
        j.push_str("null,\n");
    }

    // Password Audit (strictly redacted)
    let pa = snap.pwd_audit;
    j.push_str("  \"password_audit\": {\n");
    j.push_str("    \"redacted\": true,\n");
    j.push_str(&format!("    \"length\": {},\n", pa.length));
    j.push_str(&format!("    \"unique_chars\": {},\n", pa.unique_chars));
    j.push_str(&format!("    \"pool_size\": {},\n", pa.pool_size));
    j.push_str(&format!(
        "    \"effective_entropy_bits\": {},\n",
        pa.effective_entropy_bits
    ));
    j.push_str(&format!(
        "    \"effective_entropy_tenths\": {},\n",
        pa.effective_entropy_tenths
    ));
    j.push_str(&format!("    \"penalty_bits\": {},\n", pa.penalty_bits));
    j.push_str(&format!("    \"tier\": \"{}\",\n", pa.tier.label()));
    j.push_str(&format!(
        "    \"crack_resistance\": \"{}\"\n",
        pa.tier.crack_resistance()
    ));
    j.push_str("  }\n");
    j.push_str("}\n");
    j
}

fn clamp_pdf_line(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i + 3 >= max_chars && s.chars().count() > max_chars {
            out.push_str("...");
            break;
        }
        out.push(ch);
    }
    out
}

/// Export an A4 PDF 1.4 security audit report (`/home/cert_audit.pdf`) via `studio_io::PdfDoc`.
pub fn export_audit_pdf(snap: &RedactedAuditSnapshot<'_>) -> Vec<u8> {
    let mut doc = PdfDoc::new("CertLab Security Audit Report");
    doc.author = String::from("CertLab (FreeModOS Security Workbench)");
    let mut page = PdfPage::a4();

    let ink_dark = PdfColor::rgb(20, 28, 42);
    let ink_muted = PdfColor::rgb(85, 98, 118);
    let accent = PdfColor::rgb(24, 96, 178);
    let ok_green = PdfColor::rgb(16, 132, 74);
    let warn_red = PdfColor::rgb(190, 36, 48);
    let card_bg = PdfColor::rgb(245, 248, 252);
    let border = PdfColor::rgb(208, 218, 232);

    // Header banner
    page.fill_rect(36, 32, 523, 56, PdfColor::rgb(20, 32, 48));
    page.draw_text(
        52,
        58,
        18,
        PdfFont::HelveticaBold,
        PdfColor::rgb(255, 255, 255),
        "CertLab Security Audit Report",
    );
    page.draw_text(
        52,
        76,
        9,
        PdfFont::Helvetica,
        PdfColor::rgb(176, 204, 236),
        &format!(
            "FreeModOS X.509 / JWT / SSH / Password Workbench  |  Audit Ref: {AUDIT_REF_DATE} UTC  |  ZERO-LEAK REDACTED"
        ),
    );

    let mut y = 104;

    // 1. X.509 Section
    page.fill_rect(36, y, 523, 224, card_bg);
    page.stroke_rect(36, y, 523, 224, border, 8);
    page.draw_text(
        48,
        y + 20,
        12,
        PdfFont::HelveticaBold,
        accent,
        "1. X.509 / PEM Certificate Inspection",
    );
    if let Some(c) = snap.cert {
        let status_col = if c.validity_status.badge() == "VALID" {
            ok_green
        } else {
            warn_red
        };
        page.draw_text(
            458,
            y + 20,
            11,
            PdfFont::HelveticaBold,
            status_col,
            c.validity_status.badge(),
        );
        let rows = [
            format!("Subject DN:  {}", c.subject.formatted),
            format!("Issuer DN:   {}", c.issuer.formatted),
            format!("Version/SN:  X.509 v{}  |  Serial: {}", c.version, c.serial_hex),
            format!("Signature:   {} ({})", c.sig_alg_name, c.sig_alg_oid),
            format!("Validity:    {}  ->  {}", c.not_before, c.not_after),
            format!(
                "Public Key:  {}  |  Basic Constraints: CA={}",
                c.pubkey_alg_name,
                if c.is_ca { "TRUE" } else { "FALSE" }
            ),
            format!(
                "SAN DNS:     {}",
                if c.san_dns.is_empty() {
                    String::from("(none)")
                } else {
                    c.san_dns.join(", ")
                }
            ),
            format!("SHA-256 FP:  {}", &c.sha256_fp[..c.sha256_fp.len().min(47)]),
            format!(
                "             {}",
                if c.sha256_fp.len() > 47 {
                    &c.sha256_fp[47..]
                } else {
                    ""
                }
            ),
            format!("SHA-1 FP:    {}", c.sha1_fp),
        ];
        let mut ry = y + 40;
        for line in &rows {
            page.draw_text(
                48,
                ry,
                8,
                PdfFont::Courier,
                ink_dark,
                &clamp_pdf_line(line, 86),
            );
            ry += 17;
        }
    } else {
        page.draw_text(
            48,
            y + 44,
            10,
            PdfFont::Helvetica,
            warn_red,
            snap.cert_error.unwrap_or("No certificate parsed"),
        );
    }

    y += 238;

    // 2. JWT Section
    page.fill_rect(36, y, 523, 152, card_bg);
    page.stroke_rect(36, y, 523, 152, border, 8);
    page.draw_text(
        48,
        y + 20,
        12,
        PdfFont::HelveticaBold,
        accent,
        "2. JWT Decoder & HS256 Verifier (HMAC Secret Redacted)",
    );
    let jwt_col = if snap.jwt.sig_status.badge() == "VALID HS256" && !snap.jwt.is_expired {
        ok_green
    } else {
        warn_red
    };
    page.draw_text(
        444,
        y + 20,
        10,
        PdfFont::HelveticaBold,
        jwt_col,
        snap.jwt.sig_status.badge(),
    );
    let jwt_rows = [
        format!(
            "Header:   alg={}  typ={}  kid={}",
            snap.jwt.alg, snap.jwt.typ, snap.jwt.kid
        ),
        format!(
            "Claims:   sub={}  iss={}  aud={}",
            snap.jwt.sub, snap.jwt.iss, snap.jwt.aud
        ),
        format!(
            "Access:   role={}  scope={}",
            snap.jwt.role, snap.jwt.scope
        ),
        format!(
            "Window:   iat={}  exp={} ({})",
            snap.jwt.iat_utc,
            snap.jwt.exp_utc,
            if snap.jwt.is_expired { "EXPIRED" } else { "ACTIVE" }
        ),
        format!(
            "Security: alg:none={}  |  HMAC Secret: [REDACTED, {} bytes]",
            if snap.jwt.alg_none_vuln { "CRITICAL" } else { "NO" },
            snap.jwt_secret_len
        ),
        format!(
            "Finding:  {}",
            snap.jwt
                .warnings
                .first()
                .map(|s| s.as_str())
                .unwrap_or("None")
        ),
    ];
    let mut ry = y + 40;
    for line in &jwt_rows {
        page.draw_text(
            48,
            ry,
            8,
            PdfFont::Courier,
            ink_dark,
            &clamp_pdf_line(line, 86),
        );
        ry += 17;
    }

    y += 166;

    // 3. SSH Key Section
    page.fill_rect(36, y, 523, 122, card_bg);
    page.stroke_rect(36, y, 523, 122, border, 8);
    page.draw_text(
        48,
        y + 20,
        12,
        PdfFont::HelveticaBold,
        accent,
        "3. OpenSSH Public Key Fingerprint Inspector",
    );
    if let Some(ssh) = snap.ssh {
        page.draw_text(470, y + 20, 10, PdfFont::HelveticaBold, ok_green, ssh.grade);
        let ssh_rows = [
            format!(
                "Type/Bits: {} ({}-bit)  |  Wire: {} bytes",
                ssh.key_type, ssh.key_bits, ssh.wire_len
            ),
            format!("Comment:   {}", ssh.comment),
            format!("SHA-256:   {}", ssh.sha256_fp),
            format!("MD5:       {}", ssh.md5_fp),
        ];
        let mut sy = y + 40;
        for line in &ssh_rows {
            page.draw_text(
                48,
                sy,
                8,
                PdfFont::Courier,
                ink_dark,
                &clamp_pdf_line(line, 86),
            );
            sy += 18;
        }
    } else {
        page.draw_text(
            48,
            y + 44,
            10,
            PdfFont::Helvetica,
            warn_red,
            snap.ssh_error.unwrap_or("No SSH key parsed"),
        );
    }

    y += 136;

    // 4. Password Entropy Section
    page.fill_rect(36, y, 523, 152, card_bg);
    page.stroke_rect(36, y, 523, 152, border, 8);
    page.draw_text(
        48,
        y + 20,
        12,
        PdfFont::HelveticaBold,
        accent,
        "4. Password Entropy & Strength Audit (Strictly Redacted)",
    );
    let pa = snap.pwd_audit;
    let p_col = if pa.effective_entropy_bits >= 65 {
        ok_green
    } else {
        warn_red
    };
    page.draw_text(
        460,
        y + 20,
        10,
        PdfFont::HelveticaBold,
        p_col,
        pa.tier.label(),
    );
    let pwd_rows = [
        format!(
            "Input:      [REDACTED - ZERO-LEAK]  |  Length: {}  |  Unique: {}",
            pa.length, pa.unique_chars
        ),
        format!(
            "Entropy:    {}.{} bits effective (raw {}.{} bits, pool {}, penalty -{} bits)",
            pa.effective_entropy_tenths / 10,
            pa.effective_entropy_tenths % 10,
            pa.raw_entropy_tenths / 10,
            pa.raw_entropy_tenths % 10,
            pa.pool_size,
            pa.penalty_bits
        ),
        format!(
            "Resistance: {}  (Score: {}%)",
            pa.tier.crack_resistance(),
            pa.tier.score_pct()
        ),
    ];
    let mut py = y + 40;
    for line in &pwd_rows {
        page.draw_text(
            48,
            py,
            8,
            PdfFont::Courier,
            ink_dark,
            &clamp_pdf_line(line, 86),
        );
        py += 17;
    }
    let checks_summary: Vec<String> = pa
        .checks
        .iter()
        .map(|c| format!("[{}] {}", if c.passed { "OK" } else { "X" }, c.label))
        .collect();
    let row1 = checks_summary[..checks_summary.len().min(3)].join("   ");
    let row2 = if checks_summary.len() > 3 {
        checks_summary[3..].join("   ")
    } else {
        String::new()
    };
    page.draw_text(
        48,
        py + 4,
        8,
        PdfFont::Courier,
        ink_muted,
        &clamp_pdf_line(&row1, 86),
    );
    page.draw_text(
        48,
        py + 21,
        8,
        PdfFont::Courier,
        ink_muted,
        &clamp_pdf_line(&row2, 86),
    );

    // Footer
    page.draw_text(
        36,
        818,
        8,
        PdfFont::Helvetica,
        ink_muted,
        "Generated natively on FreeModOS by CertLab (MIT License) - Zero-Leak Security Workbench",
    );

    doc.add_page(page);
    doc.finish()
}
