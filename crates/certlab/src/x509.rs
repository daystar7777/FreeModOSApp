//! Real RFC 5280 ASN.1 DER TLV recursive parser, PEM decoder, and X.509 v3 certificate
//! builder/inspector for CertLab. Pure integer Rust (`#![deny(clippy::float_arithmetic)]`).
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec, vec::Vec};

use crate::crypto::{
    base64_decode, base64_encode, sha1, sha256, to_hex_colon_upper, ymd_hms_to_unix,
};

/// Reference audit date (`2026-12-26 00:00:00 UTC`) used for deterministic certificate
/// validity checks on bare-metal systems without an RTC wall clock.
pub const AUDIT_REF_UNIX: i64 = 1_798_243_200; // 2026-12-26T00:00:00Z
pub const AUDIT_REF_DATE: &str = "2026-12-26";

// ASN.1 Universal Tags
pub const TAG_BOOLEAN: u8 = 0x01;
pub const TAG_INTEGER: u8 = 0x02;
pub const TAG_BIT_STRING: u8 = 0x03;
pub const TAG_OCTET_STRING: u8 = 0x04;
pub const TAG_NULL: u8 = 0x05;
pub const TAG_OID: u8 = 0x06;
pub const TAG_UTF8_STRING: u8 = 0x0C;
pub const TAG_PRINTABLE_STRING: u8 = 0x13;
pub const TAG_T61_STRING: u8 = 0x14;
pub const TAG_IA5_STRING: u8 = 0x16;
pub const TAG_UTC_TIME: u8 = 0x17;
pub const TAG_GENERALIZED_TIME: u8 = 0x18;
pub const TAG_BMP_STRING: u8 = 0x1E;
pub const TAG_SEQUENCE: u8 = 0x30;
pub const TAG_SET: u8 = 0x31;

const MAX_DER_DEPTH: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerNode<'a> {
    pub tag: u8,
    pub offset: usize,
    pub header_len: usize,
    pub value: &'a [u8],
    pub children: Vec<DerNode<'a>>,
}

impl<'a> DerNode<'a> {
    pub fn is_constructed(&self) -> bool {
        (self.tag & 0x20) != 0
    }
}

/// Compact owned summary row of an ASN.1 DER TLV element for visual inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asn1TreeRow {
    pub offset: usize,
    pub depth: usize,
    pub tag: u8,
    pub tag_name: String,
    pub length: usize,
    pub preview: String,
}

pub fn tag_display_name(tag: u8) -> String {
    match tag {
        TAG_BOOLEAN => String::from("BOOLEAN"),
        TAG_INTEGER => String::from("INTEGER"),
        TAG_BIT_STRING => String::from("BIT STRING"),
        TAG_OCTET_STRING => String::from("OCTET STRING"),
        TAG_NULL => String::from("NULL"),
        TAG_OID => String::from("OID"),
        TAG_UTF8_STRING => String::from("UTF8String"),
        TAG_PRINTABLE_STRING => String::from("PrintableString"),
        TAG_T61_STRING => String::from("TeletexString"),
        TAG_IA5_STRING => String::from("IA5String"),
        TAG_UTC_TIME => String::from("UTCTime"),
        TAG_GENERALIZED_TIME => String::from("GeneralizedTime"),
        TAG_BMP_STRING => String::from("BMPString"),
        TAG_SEQUENCE => String::from("SEQUENCE"),
        TAG_SET => String::from("SET"),
        t if (t & 0xC0) == 0x80 => {
            let num = t & 0x1F;
            if (t & 0x20) != 0 {
                format!("CONTEXT [{num}] EXPLICIT")
            } else {
                format!("CONTEXT [{num}] IMPLICIT")
            }
        }
        t => format!("TAG 0x{t:02X}"),
    }
}

/// Parse one ASN.1 DER TLV element at `base_offset`, recursively descending into constructed nodes.
pub fn parse_der_tlv<'a>(
    input: &'a [u8],
    base_offset: usize,
    depth: usize,
) -> Result<(DerNode<'a>, usize), String> {
    if depth > MAX_DER_DEPTH {
        return Err(String::from("ASN.1 DER nesting depth limit exceeded"));
    }
    if input.len() < 2 {
        return Err(String::from("Truncated ASN.1 DER header"));
    }
    let tag = input[0];
    if (tag & 0x1F) == 0x1F {
        return Err(String::from("High-tag-number ASN.1 form unsupported"));
    }
    let len_byte = input[1];
    let (header_len, value_len) = if (len_byte & 0x80) == 0 {
        (2usize, len_byte as usize)
    } else {
        let count = (len_byte & 0x7F) as usize;
        if count == 0 || count > 4 {
            return Err(String::from("Invalid or indefinite ASN.1 DER length"));
        }
        if input.len() < 2 + count {
            return Err(String::from("Truncated ASN.1 DER long length"));
        }
        let mut l: usize = 0;
        for &b in &input[2..2 + count] {
            l = (l << 8) | (b as usize);
        }
        (2 + count, l)
    };
    let total = header_len
        .checked_add(value_len)
        .ok_or_else(|| String::from("ASN.1 DER length overflow"))?;
    if total > input.len() {
        return Err(format!(
            "ASN.1 DER value exceeds buffer ({total} > {})",
            input.len()
        ));
    }
    let value = &input[header_len..total];
    let mut children = Vec::new();
    if (tag & 0x20) != 0 {
        let mut pos = 0usize;
        while pos < value.len() {
            let (child, consumed) =
                parse_der_tlv(&value[pos..], base_offset + header_len + pos, depth + 1)?;
            children.push(child);
            pos += consumed;
        }
    }
    Ok((
        DerNode {
            tag,
            offset: base_offset,
            header_len,
            value,
            children,
        },
        total,
    ))
}

/// Decode DER Object Identifier value bytes into dotted string (e.g. `1.2.840.113549.1.1.11`).
pub fn decode_oid(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err(String::from("Empty OID"));
    }
    let first = bytes[0];
    let (arc0, arc1) = if first < 40 {
        (0u32, first as u32)
    } else if first < 80 {
        (1u32, (first - 40) as u32)
    } else {
        (2u32, (first - 80) as u32)
    };
    let mut out = format!("{arc0}.{arc1}");
    let mut cur: u64 = 0;
    let mut in_arc = false;
    for &b in &bytes[1..] {
        cur = (cur << 7) | ((b & 0x7F) as u64);
        in_arc = true;
        if (b & 0x80) == 0 {
            out.push('.');
            out.push_str(&format!("{cur}"));
            cur = 0;
            in_arc = false;
        }
    }
    if in_arc {
        return Err(String::from("Truncated OID arc"));
    }
    Ok(out)
}

pub fn oid_friendly_name(oid: &str) -> &'static str {
    match oid {
        "1.2.840.113549.1.1.1" => "rsaEncryption",
        "1.2.840.113549.1.1.5" => "sha1WithRSAEncryption",
        "1.2.840.113549.1.1.11" => "sha256WithRSAEncryption",
        "1.2.840.113549.1.1.12" => "sha384WithRSAEncryption",
        "1.2.840.113549.1.1.13" => "sha512WithRSAEncryption",
        "1.2.840.10045.2.1" => "id-ecPublicKey",
        "1.2.840.10045.3.1.7" => "P-256 (prime256v1)",
        "1.3.132.0.34" => "P-384 (secp384r1)",
        "1.3.132.0.35" => "P-521 (secp521r1)",
        "1.3.132.0.10" => "secp256k1",
        "1.2.840.10045.4.3.2" => "ecdsa-with-SHA256",
        "1.2.840.10045.4.3.3" => "ecdsa-with-SHA384",
        "1.2.840.10045.4.3.4" => "ecdsa-with-SHA512",
        "1.3.101.112" => "Ed25519",
        "1.3.101.113" => "Ed448",
        "2.5.4.3" => "CN",
        "2.5.4.6" => "C",
        "2.5.4.7" => "L",
        "2.5.4.8" => "ST",
        "2.5.4.10" => "O",
        "2.5.4.11" => "OU",
        "2.5.29.15" => "keyUsage",
        "2.5.29.17" => "subjectAltName",
        "2.5.29.19" => "basicConstraints",
        "2.5.29.37" => "extKeyUsage",
        _ => "",
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DistinguishedName {
    pub cn: String,
    pub o: String,
    pub ou: String,
    pub c: String,
    pub l: String,
    pub st: String,
    pub formatted: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertValidityStatus {
    Valid,
    NotYetValid,
    Expired,
}

impl CertValidityStatus {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Valid => "VALID",
            Self::NotYetValid => "FUTURE",
            Self::Expired => "EXPIRED",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct X509Cert {
    pub version: u8,
    pub serial_hex: String,
    pub sig_alg_oid: String,
    pub sig_alg_name: String,
    pub issuer: DistinguishedName,
    pub subject: DistinguishedName,
    pub not_before: String,
    pub not_after: String,
    pub not_before_unix: i64,
    pub not_after_unix: i64,
    pub validity_status: CertValidityStatus,
    pub pubkey_alg_oid: String,
    pub pubkey_alg_name: String,
    pub pubkey_bits: u32,
    pub is_ca: bool,
    pub path_len: Option<u32>,
    pub san_dns: Vec<String>,
    pub key_usage: Vec<String>,
    pub sha256_fp: String,
    pub sha1_fp: String,
    pub der_len: usize,
    pub self_signed: bool,
    pub pem_text: String,
    pub der_tree: Vec<Asn1TreeRow>,
}

fn decode_asn1_string(node: &DerNode<'_>) -> String {
    if node.tag == TAG_BMP_STRING && node.value.len() % 2 == 0 {
        let mut units = Vec::with_capacity(node.value.len() / 2);
        for chunk in node.value.chunks_exact(2) {
            units.push(u16::from_be_bytes([chunk[0], chunk[1]]));
        }
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(node.value).into_owned()
}

fn parse_dn(seq: &DerNode<'_>) -> DistinguishedName {
    let mut dn = DistinguishedName::default();
    let mut parts: Vec<String> = Vec::new();
    for rdn in &seq.children {
        if rdn.tag != TAG_SET {
            continue;
        }
        for atv in &rdn.children {
            if atv.tag != TAG_SEQUENCE || atv.children.len() < 2 {
                continue;
            }
            if atv.children[0].tag != TAG_OID {
                continue;
            }
            let Ok(oid) = decode_oid(atv.children[0].value) else {
                continue;
            };
            let val = decode_asn1_string(&atv.children[1]);
            let key = match oid.as_str() {
                "2.5.4.3" => {
                    dn.cn = val.clone();
                    "CN"
                }
                "2.5.4.10" => {
                    dn.o = val.clone();
                    "O"
                }
                "2.5.4.11" => {
                    dn.ou = val.clone();
                    "OU"
                }
                "2.5.4.6" => {
                    dn.c = val.clone();
                    "C"
                }
                "2.5.4.7" => {
                    dn.l = val.clone();
                    "L"
                }
                "2.5.4.8" => {
                    dn.st = val.clone();
                    "ST"
                }
                other => other,
            };
            parts.push(format!("{key}={val}"));
        }
    }
    dn.formatted = parts.join(", ");
    dn
}

fn parse_2digits(b: &[u8]) -> Option<i64> {
    if b.len() < 2 || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() {
        return None;
    }
    Some(((b[0] - b'0') as i64) * 10 + ((b[1] - b'0') as i64))
}

fn parse_asn1_time(node: &DerNode<'_>) -> Result<(String, i64), String> {
    let raw = node.value;
    if node.tag == TAG_UTC_TIME && raw.len() >= 13 {
        let yy = parse_2digits(&raw[0..2]).ok_or_else(|| String::from("Invalid UTCTime year"))?;
        let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
        let mo = parse_2digits(&raw[2..4]).ok_or_else(|| String::from("Invalid UTCTime month"))?;
        let da = parse_2digits(&raw[4..6]).ok_or_else(|| String::from("Invalid UTCTime day"))?;
        let hr = parse_2digits(&raw[6..8]).ok_or_else(|| String::from("Invalid UTCTime hour"))?;
        let mi = parse_2digits(&raw[8..10]).ok_or_else(|| String::from("Invalid UTCTime min"))?;
        let sc = parse_2digits(&raw[10..12]).ok_or_else(|| String::from("Invalid UTCTime sec"))?;
        let unix = ymd_hms_to_unix(year, mo, da, hr, mi, sc);
        let text = format!("{year:04}-{mo:02}-{da:02} {hr:02}:{mi:02}:{sc:02} UTC");
        Ok((text, unix))
    } else if node.tag == TAG_GENERALIZED_TIME && raw.len() >= 15 {
        let y_hi = parse_2digits(&raw[0..2]).ok_or_else(|| String::from("Invalid GenTime year"))?;
        let y_lo = parse_2digits(&raw[2..4]).ok_or_else(|| String::from("Invalid GenTime year"))?;
        let year = y_hi * 100 + y_lo;
        let mo = parse_2digits(&raw[4..6]).ok_or_else(|| String::from("Invalid GenTime month"))?;
        let da = parse_2digits(&raw[6..8]).ok_or_else(|| String::from("Invalid GenTime day"))?;
        let hr = parse_2digits(&raw[8..10]).ok_or_else(|| String::from("Invalid GenTime hour"))?;
        let mi = parse_2digits(&raw[10..12]).ok_or_else(|| String::from("Invalid GenTime min"))?;
        let sc = parse_2digits(&raw[12..14]).ok_or_else(|| String::from("Invalid GenTime sec"))?;
        let unix = ymd_hms_to_unix(year, mo, da, hr, mi, sc);
        let text = format!("{year:04}-{mo:02}-{da:02} {hr:02}:{mi:02}:{sc:02} UTC");
        Ok((text, unix))
    } else {
        Err(String::from("Unsupported ASN.1 time encoding"))
    }
}

fn parse_alg_id(node: &DerNode<'_>) -> Result<(String, String, Option<String>), String> {
    if node.tag != TAG_SEQUENCE || node.children.is_empty() || node.children[0].tag != TAG_OID {
        return Err(String::from("Invalid AlgorithmIdentifier"));
    }
    let oid = decode_oid(node.children[0].value)?;
    let friendly = oid_friendly_name(&oid);
    let name = if friendly.is_empty() {
        oid.clone()
    } else {
        String::from(friendly)
    };
    let param_oid = node
        .children
        .get(1)
        .filter(|c| c.tag == TAG_OID)
        .and_then(|c| decode_oid(c.value).ok());
    Ok((oid, name, param_oid))
}

fn parse_spki(node: &DerNode<'_>) -> Result<(String, String, u32), String> {
    if node.tag != TAG_SEQUENCE || node.children.len() < 2 {
        return Err(String::from("Invalid SubjectPublicKeyInfo"));
    }
    let (oid, name, param_oid) = parse_alg_id(&node.children[0])?;
    let bit_str = &node.children[1];
    if bit_str.tag != TAG_BIT_STRING || bit_str.value.is_empty() {
        return Err(String::from("Invalid public key BIT STRING"));
    }
    let key_bytes = &bit_str.value[1..]; // skip unused-bits byte

    match oid.as_str() {
        "1.2.840.113549.1.1.1" => {
            // RSAPublicKey ::= SEQUENCE { modulus INTEGER, publicExponent INTEGER }
            let bits = if let Ok((rsa_seq, _)) = parse_der_tlv(key_bytes, 0, 0) {
                if rsa_seq.tag == TAG_SEQUENCE
                    && !rsa_seq.children.is_empty()
                    && rsa_seq.children[0].tag == TAG_INTEGER
                {
                    integer_bit_len(rsa_seq.children[0].value)
                } else {
                    (key_bytes.len() as u32) * 8
                }
            } else {
                (key_bytes.len() as u32) * 8
            };
            Ok((oid, format!("RSA ({bits}-bit)"), bits))
        }
        "1.2.840.10045.2.1" => {
            let (curve, bits) = match param_oid.as_deref() {
                Some("1.2.840.10045.3.1.7") => ("P-256", 256u32),
                Some("1.3.132.0.34") => ("P-384", 384u32),
                Some("1.3.132.0.35") => ("P-521", 521u32),
                Some("1.3.132.0.10") => ("secp256k1", 256u32),
                _ => {
                    let est = if key_bytes.len() > 1 {
                        ((key_bytes.len() - 1) / 2) as u32 * 8
                    } else {
                        256
                    };
                    ("EC", est)
                }
            };
            Ok((oid, format!("ECDSA {curve} ({bits}-bit)"), bits))
        }
        "1.3.101.112" => Ok((oid, String::from("Ed25519 (256-bit)"), 256)),
        "1.3.101.113" => Ok((oid, String::from("Ed448 (448-bit)"), 448)),
        _ => {
            let bits = (key_bytes.len() as u32) * 8;
            Ok((oid, format!("{name} ({bits}-bit)"), bits))
        }
    }
}

pub fn integer_bit_len(raw: &[u8]) -> u32 {
    let mut s = raw;
    while s.len() > 1 && s[0] == 0 {
        s = &s[1..];
    }
    if s.is_empty() || (s.len() == 1 && s[0] == 0) {
        return 0;
    }
    let lead = s[0].leading_zeros();
    ((s.len() as u32) - 1) * 8 + (8 - lead)
}

fn parse_extensions(
    ext_wrapper: &DerNode<'_>,
    is_ca: &mut bool,
    path_len: &mut Option<u32>,
    san_dns: &mut Vec<String>,
    key_usage: &mut Vec<String>,
) {
    let Some(ext_seq) = ext_wrapper.children.first() else {
        return;
    };
    if ext_seq.tag != TAG_SEQUENCE {
        return;
    }
    for ext in &ext_seq.children {
        if ext.tag != TAG_SEQUENCE || ext.children.len() < 2 {
            continue;
        }
        if ext.children[0].tag != TAG_OID {
            continue;
        }
        let Ok(oid) = decode_oid(ext.children[0].value) else {
            continue;
        };
        let value_node = if ext.children.len() >= 3 && ext.children[1].tag == TAG_BOOLEAN {
            &ext.children[2]
        } else {
            &ext.children[1]
        };
        if value_node.tag != TAG_OCTET_STRING {
            continue;
        }
        match oid.as_str() {
            "2.5.29.19" => {
                // BasicConstraints ::= SEQUENCE { cA BOOLEAN DEFAULT FALSE, pathLenConstraint INTEGER OPTIONAL }
                if let Ok((bc_seq, _)) = parse_der_tlv(value_node.value, 0, 0) {
                    if bc_seq.tag == TAG_SEQUENCE {
                        for child in &bc_seq.children {
                            if child.tag == TAG_BOOLEAN && !child.value.is_empty() {
                                *is_ca = child.value[0] != 0;
                            } else if child.tag == TAG_INTEGER && !child.value.is_empty() {
                                let mut v = 0u32;
                                for &b in child.value {
                                    v = (v << 8) | (b as u32);
                                }
                                *path_len = Some(v);
                            }
                        }
                    }
                }
            }
            "2.5.29.17" => {
                // SubjectAltName ::= GeneralNames (SEQUENCE OF GeneralName)
                if let Ok((san_seq, _)) = parse_der_tlv(value_node.value, 0, 0) {
                    if san_seq.tag == TAG_SEQUENCE {
                        for gn in &san_seq.children {
                            match gn.tag {
                                0x82 => {
                                    // dNSName
                                    san_dns.push(String::from_utf8_lossy(gn.value).into_owned());
                                }
                                0x86 => {
                                    // URI
                                    san_dns.push(format!(
                                        "URI:{}",
                                        String::from_utf8_lossy(gn.value)
                                    ));
                                }
                                0x87 => {
                                    // iPAddress
                                    if gn.value.len() == 4 {
                                        san_dns.push(format!(
                                            "IP:{}.{}.{}.{}",
                                            gn.value[0], gn.value[1], gn.value[2], gn.value[3]
                                        ));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            "2.5.29.15" => {
                // KeyUsage ::= BIT STRING
                if let Ok((ku, _)) = parse_der_tlv(value_node.value, 0, 0) {
                    if ku.tag == TAG_BIT_STRING && ku.value.len() >= 2 {
                        let b0 = ku.value[1];
                        let names = [
                            (0x80, "digitalSignature"),
                            (0x40, "contentCommitment"),
                            (0x20, "keyEncipherment"),
                            (0x10, "dataEncipherment"),
                            (0x08, "keyAgreement"),
                            (0x04, "keyCertSign"),
                            (0x02, "cRLSign"),
                        ];
                        for &(mask, lbl) in &names {
                            if (b0 & mask) != 0 {
                                key_usage.push(String::from(lbl));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_asn1_tree(node: &DerNode<'_>, depth: usize, out: &mut Vec<Asn1TreeRow>) {
    if out.len() >= 64 {
        return;
    }
    let preview = match node.tag {
        TAG_OID => {
            if let Ok(oid) = decode_oid(node.value) {
                let f = oid_friendly_name(&oid);
                if f.is_empty() {
                    oid
                } else {
                    format!("{oid} ({f})")
                }
            } else {
                String::from("<invalid oid>")
            }
        }
        TAG_UTF8_STRING | TAG_PRINTABLE_STRING | TAG_IA5_STRING | TAG_UTC_TIME
        | TAG_GENERALIZED_TIME => String::from_utf8_lossy(node.value).into_owned(),
        TAG_INTEGER => {
            let take = node.value.len().min(8);
            let hex = to_hex_colon_upper(&node.value[..take]);
            if node.value.len() > 8 {
                format!("{hex}.. ({}B)", node.value.len())
            } else {
                hex
            }
        }
        TAG_BOOLEAN => {
            if node.value.first().copied().unwrap_or(0) != 0 {
                String::from("TRUE")
            } else {
                String::from("FALSE")
            }
        }
        TAG_NULL => String::from("NULL"),
        _ if node.is_constructed() => format!("{} child(ren)", node.children.len()),
        _ => format!("{} byte(s)", node.value.len()),
    };
    out.push(Asn1TreeRow {
        offset: node.offset,
        depth,
        tag: node.tag,
        tag_name: tag_display_name(node.tag),
        length: node.value.len(),
        preview,
    });
    for child in &node.children {
        collect_asn1_tree(child, depth + 1, out);
    }
}

/// Extract DER bytes from PEM (`-----BEGIN CERTIFICATE-----`) or accept raw DER binary directly.
pub fn decode_pem_or_der(input: &[u8]) -> Result<Vec<u8>, String> {
    if input.is_empty() {
        return Err(String::from("Empty certificate input"));
    }
    // Check for PEM header
    if let Ok(text) = core::str::from_utf8(input) {
        if let Some(begin_pos) = text.find("-----BEGIN CERTIFICATE-----") {
            let after_begin = &text[begin_pos + "-----BEGIN CERTIFICATE-----".len()..];
            let end_pos = after_begin
                .find("-----END CERTIFICATE-----")
                .ok_or_else(|| String::from("Missing -----END CERTIFICATE----- footer"))?;
            let b64_body = &after_begin[..end_pos];
            return base64_decode(b64_body);
        }
    }
    // Otherwise expect raw DER SEQUENCE (0x30)
    if input[0] == TAG_SEQUENCE {
        Ok(input.to_vec())
    } else {
        Err(String::from(
            "Input is neither a PEM CERTIFICATE block nor raw ASN.1 DER",
        ))
    }
}

pub fn der_to_pem(der: &[u8]) -> String {
    let b64 = base64_encode(der);
    let mut out = String::with_capacity(b64.len() + 80);
    out.push_str("-----BEGIN CERTIFICATE-----\n");
    let bytes = b64.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        let end = (pos + 64).min(bytes.len());
        if let Ok(line) = core::str::from_utf8(&bytes[pos..end]) {
            out.push_str(line);
            out.push('\n');
        }
        pos = end;
    }
    out.push_str("-----END CERTIFICATE-----\n");
    out
}

/// Parse a PEM or DER X.509 certificate into structured fields.
pub fn parse_x509(input: &[u8]) -> Result<X509Cert, String> {
    let der = decode_pem_or_der(input)?;
    let (root, _consumed) = parse_der_tlv(&der, 0, 0)?;
    if root.tag != TAG_SEQUENCE || root.children.len() < 3 {
        return Err(String::from("Invalid X.509 Certificate outer SEQUENCE"));
    }
    let tbs = &root.children[0];
    if tbs.tag != TAG_SEQUENCE || tbs.children.len() < 6 {
        return Err(String::from("Invalid X.509 TBSCertificate SEQUENCE"));
    }

    let mut idx = 0usize;
    let version = if tbs.children[0].tag == 0xA0 {
        idx = 1;
        let v_node = tbs.children[0]
            .children
            .first()
            .ok_or_else(|| String::from("Missing version INTEGER"))?;
        if v_node.tag != TAG_INTEGER || v_node.value.is_empty() {
            return Err(String::from("Invalid X.509 version INTEGER"));
        }
        v_node.value[v_node.value.len() - 1].saturating_add(1)
    } else {
        1u8
    };

    if tbs.children.len() < idx + 6 {
        return Err(String::from("Incomplete TBSCertificate fields"));
    }

    // Serial Number
    let serial_node = &tbs.children[idx];
    if serial_node.tag != TAG_INTEGER {
        return Err(String::from("Missing serialNumber INTEGER"));
    }
    let mut serial_bytes = serial_node.value;
    while serial_bytes.len() > 1 && serial_bytes[0] == 0 {
        serial_bytes = &serial_bytes[1..];
    }
    let serial_hex = to_hex_colon_upper(serial_bytes);

    // Signature Algorithm
    let (sig_alg_oid, sig_alg_name, _) = parse_alg_id(&tbs.children[idx + 1])?;

    // Issuer DN
    let issuer = parse_dn(&tbs.children[idx + 2]);

    // Validity
    let val_node = &tbs.children[idx + 3];
    if val_node.tag != TAG_SEQUENCE || val_node.children.len() < 2 {
        return Err(String::from("Invalid X.509 Validity SEQUENCE"));
    }
    let (not_before, not_before_unix) = parse_asn1_time(&val_node.children[0])?;
    let (not_after, not_after_unix) = parse_asn1_time(&val_node.children[1])?;
    let validity_status = if AUDIT_REF_UNIX < not_before_unix {
        CertValidityStatus::NotYetValid
    } else if AUDIT_REF_UNIX > not_after_unix {
        CertValidityStatus::Expired
    } else {
        CertValidityStatus::Valid
    };

    // Subject DN
    let subject = parse_dn(&tbs.children[idx + 4]);

    // SubjectPublicKeyInfo
    let (pubkey_alg_oid, pubkey_alg_name, pubkey_bits) = parse_spki(&tbs.children[idx + 5])?;

    // Optional extensions [3] EXPLICIT (0xA3)
    let mut is_ca = false;
    let mut path_len = None;
    let mut san_dns = Vec::new();
    let mut key_usage = Vec::new();
    for extra in &tbs.children[idx + 6..] {
        if extra.tag == 0xA3 {
            parse_extensions(extra, &mut is_ca, &mut path_len, &mut san_dns, &mut key_usage);
        }
    }

    let sha256_fp = to_hex_colon_upper(&sha256(&der));
    let sha1_fp = to_hex_colon_upper(&sha1(&der));
    let self_signed = !subject.formatted.is_empty() && subject.formatted == issuer.formatted;
    let pem_text = der_to_pem(&der);

    let mut der_tree = Vec::new();
    collect_asn1_tree(&root, 0, &mut der_tree);

    Ok(X509Cert {
        version,
        serial_hex,
        sig_alg_oid,
        sig_alg_name,
        issuer,
        subject,
        not_before,
        not_after,
        not_before_unix,
        not_after_unix,
        validity_status,
        pubkey_alg_oid,
        pubkey_alg_name,
        pubkey_bits,
        is_ca,
        path_len,
        san_dns,
        key_usage,
        sha256_fp,
        sha1_fp,
        der_len: der.len(),
        self_signed,
        pem_text,
        der_tree,
    })
}

// ============================================================================
// Pure-Rust RFC 5280 ASN.1 DER X.509 v3 Certificate Builder (for built-in demos & tests)
// ============================================================================

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let len = content.len();
    let mut out = Vec::with_capacity(len + 6);
    out.push(tag);
    if len < 128 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    } else {
        out.push(0x83);
        out.push((len >> 16) as u8);
        out.push(((len >> 8) & 0xFF) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(content);
    out
}

fn der_concat(parts: &[Vec<u8>]) -> Vec<u8> {
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = Vec::with_capacity(total);
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}

fn der_seq(parts: &[Vec<u8>]) -> Vec<u8> {
    der_tlv(TAG_SEQUENCE, &der_concat(parts))
}

fn der_set(parts: &[Vec<u8>]) -> Vec<u8> {
    der_tlv(TAG_SET, &der_concat(parts))
}

fn der_int_positive(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(bytes.len() + 1);
    if bytes.is_empty() {
        v.push(0);
    } else {
        if (bytes[0] & 0x80) != 0 {
            v.push(0x00);
        }
        v.extend_from_slice(bytes);
    }
    der_tlv(TAG_INTEGER, &v)
}

fn der_oid(arcs: &[u32]) -> Vec<u8> {
    let mut body = Vec::new();
    if arcs.len() >= 2 {
        body.push((arcs[0] * 40 + arcs[1]) as u8);
        for &arc in &arcs[2..] {
            let mut stack = [0u8; 6];
            let mut n = 0usize;
            let mut x = arc;
            stack[0] = (x & 0x7F) as u8;
            n += 1;
            x >>= 7;
            while x > 0 {
                stack[n] = ((x & 0x7F) as u8) | 0x80;
                n += 1;
                x >>= 7;
            }
            for i in (0..n).rev() {
                body.push(stack[i]);
            }
        }
    }
    der_tlv(TAG_OID, &body)
}

fn der_bit_string(bytes: &[u8], unused_bits: u8) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 1);
    body.push(unused_bits);
    body.extend_from_slice(bytes);
    der_tlv(TAG_BIT_STRING, &body)
}

fn der_dn(cn: &str, org: &str, country: &str) -> Vec<u8> {
    let mk_rdn = |oid_arcs: &[u32], tag: u8, val: &str| {
        der_set(&[der_seq(&[der_oid(oid_arcs), der_tlv(tag, val.as_bytes())])])
    };
    der_seq(&[
        mk_rdn(&[2, 5, 4, 6], TAG_PRINTABLE_STRING, country),
        mk_rdn(&[2, 5, 4, 10], TAG_UTF8_STRING, org),
        mk_rdn(&[2, 5, 4, 3], TAG_UTF8_STRING, cn),
    ])
}

#[derive(Debug, Clone, Copy)]
pub enum SampleKeySpec {
    Rsa2048,
    EcdsaP384,
}

pub struct CertTemplate<'a> {
    pub serial: &'a [u8],
    pub subject_cn: &'a str,
    pub subject_o: &'a str,
    pub subject_c: &'a str,
    pub issuer_cn: &'a str,
    pub issuer_o: &'a str,
    pub issuer_c: &'a str,
    pub not_before_utc: &'a str, // YYMMDDHHMMSSZ
    pub not_after_utc: &'a str,  // YYMMDDHHMMSSZ
    pub key_spec: SampleKeySpec,
    pub is_ca: bool,
    pub path_len: Option<u8>,
    pub san_dns: &'a [&'a str],
    pub seed: u8,
}

/// Generate a genuine RFC 5280 ASN.1 DER X.509 v3 certificate from a template.
pub fn build_x509_v3_der(tpl: &CertTemplate<'_>) -> Vec<u8> {
    let version = der_tlv(0xA0, &der_tlv(TAG_INTEGER, &[2])); // v3
    let serial = der_int_positive(tpl.serial);

    let sig_alg = match tpl.key_spec {
        SampleKeySpec::Rsa2048 => der_seq(&[
            der_oid(&[1, 2, 840, 113549, 1, 1, 11]), // sha256WithRSAEncryption
            der_tlv(TAG_NULL, &[]),
        ]),
        SampleKeySpec::EcdsaP384 => der_seq(&[
            der_oid(&[1, 2, 840, 10045, 4, 3, 3]), // ecdsa-with-SHA384
        ]),
    };

    let issuer = der_dn(tpl.issuer_cn, tpl.issuer_o, tpl.issuer_c);
    let validity = der_seq(&[
        der_tlv(TAG_UTC_TIME, tpl.not_before_utc.as_bytes()),
        der_tlv(TAG_UTC_TIME, tpl.not_after_utc.as_bytes()),
    ]);
    let subject = der_dn(tpl.subject_cn, tpl.subject_o, tpl.subject_c);

    // Build realistic SubjectPublicKeyInfo with deterministic pseudo-random modulus / EC point
    let spki = match tpl.key_spec {
        SampleKeySpec::Rsa2048 => {
            let mut modulus = [0u8; 256];
            for chunk_i in 0..8 {
                let mut msg = [0u8; 3];
                msg[0] = tpl.seed;
                msg[1] = chunk_i as u8;
                msg[2] = 0xA5;
                let h = sha256(&msg);
                modulus[chunk_i * 32..(chunk_i + 1) * 32].copy_from_slice(&h);
            }
            modulus[0] |= 0xC0; // Ensure full 2048-bit modulus
            modulus[255] |= 0x01; // Odd RSA modulus
            let rsa_pk = der_seq(&[
                der_int_positive(&modulus),
                der_int_positive(&[0x01, 0x00, 0x01]), // e = 65537
            ]);
            let rsa_alg = der_seq(&[
                der_oid(&[1, 2, 840, 113549, 1, 1, 1]),
                der_tlv(TAG_NULL, &[]),
            ]);
            der_seq(&[rsa_alg, der_bit_string(&rsa_pk, 0)])
        }
        SampleKeySpec::EcdsaP384 => {
            // Uncompressed P-384 point: 0x04 || X (48 bytes) || Y (48 bytes) = 97 bytes
            let mut pt = [0u8; 97];
            pt[0] = 0x04;
            let h1 = sha256(&[tpl.seed, 1, 0xEC]);
            let h2 = sha256(&[tpl.seed, 2, 0xEC]);
            let h3 = sha256(&[tpl.seed, 3, 0xEC]);
            pt[1..33].copy_from_slice(&h1);
            pt[33..65].copy_from_slice(&h2);
            pt[65..97].copy_from_slice(&h3);
            let ec_alg = der_seq(&[
                der_oid(&[1, 2, 840, 10045, 2, 1]),   // id-ecPublicKey
                der_oid(&[1, 3, 132, 0, 34]),         // secp384r1 (P-384)
            ]);
            der_seq(&[ec_alg, der_bit_string(&pt, 0)])
        }
    };

    // Extensions: Basic Constraints (2.5.29.19), Key Usage (2.5.29.15), SAN (2.5.29.17)
    let mut ext_list: Vec<Vec<u8>> = Vec::new();

    let bc_inner = if tpl.is_ca {
        if let Some(pl) = tpl.path_len {
            der_seq(&[
                der_tlv(TAG_BOOLEAN, &[0xFF]),
                der_tlv(TAG_INTEGER, &[pl]),
            ])
        } else {
            der_seq(&[der_tlv(TAG_BOOLEAN, &[0xFF])])
        }
    } else {
        der_seq(&[])
    };
    ext_list.push(der_seq(&[
        der_oid(&[2, 5, 29, 19]),
        der_tlv(TAG_BOOLEAN, &[0xFF]),
        der_tlv(TAG_OCTET_STRING, &bc_inner),
    ]));

    let ku_bits = if tpl.is_ca {
        der_bit_string(&[0x86], 1) // digitalSignature + keyCertSign + cRLSign
    } else {
        der_bit_string(&[0xA0], 5) // digitalSignature + keyEncipherment
    };
    ext_list.push(der_seq(&[
        der_oid(&[2, 5, 29, 15]),
        der_tlv(TAG_BOOLEAN, &[0xFF]),
        der_tlv(TAG_OCTET_STRING, &ku_bits),
    ]));

    if !tpl.san_dns.is_empty() {
        let mut gns = Vec::with_capacity(tpl.san_dns.len());
        for &dns in tpl.san_dns {
            gns.push(der_tlv(0x82, dns.as_bytes()));
        }
        let san_inner = der_seq(&gns);
        ext_list.push(der_seq(&[
            der_oid(&[2, 5, 29, 17]),
            der_tlv(TAG_OCTET_STRING, &san_inner),
        ]));
    }

    let extensions = der_tlv(0xA3, &der_seq(&ext_list));

    let tbs = der_seq(&[
        version,
        serial,
        sig_alg.clone(),
        issuer,
        validity,
        subject,
        spki,
        extensions,
    ]);

    // Deterministic signature bytes derived from SHA-256 of TBSCertificate
    let tbs_hash = sha256(&tbs);
    let sig_val = match tpl.key_spec {
        SampleKeySpec::Rsa2048 => {
            let mut sig = vec![0u8; 256];
            for i in 0..8 {
                let mut m = [0u8; 33];
                m[..32].copy_from_slice(&tbs_hash);
                m[32] = i as u8;
                let h = sha256(&m);
                sig[i * 32..(i + 1) * 32].copy_from_slice(&h);
            }
            der_bit_string(&sig, 0)
        }
        SampleKeySpec::EcdsaP384 => {
            let mut r = [0u8; 48];
            let mut s = [0u8; 48];
            r[..32].copy_from_slice(&tbs_hash);
            let h2 = sha256(&[tpl.seed, 0x52, 0x53]);
            r[32..48].copy_from_slice(&h2[..16]);
            s[..32].copy_from_slice(&h2);
            s[32..48].copy_from_slice(&tbs_hash[..16]);
            let ec_sig = der_seq(&[der_int_positive(&r), der_int_positive(&s)]);
            der_bit_string(&ec_sig, 0)
        }
    };

    der_seq(&[tbs, sig_alg, sig_val])
}

#[derive(Debug, Clone)]
pub struct SampleCertPreset {
    pub short_name: &'static str,
    pub badge: &'static str,
    pub pem: String,
}

/// Build the 3 real preloaded RFC 5280 ASN.1 DER-encoded PEM certificates.
pub fn builtin_sample_certs() -> Vec<SampleCertPreset> {
    let leaf_der = build_x509_v3_der(&CertTemplate {
        serial: &[0x4A, 0x91, 0x0C, 0x3E, 0x7F, 0x12, 0xB8, 0x04, 0xD2, 0x19],
        subject_cn: "store.freemodos.com",
        subject_o: "FreeModOS Foundation",
        subject_c: "KR",
        issuer_cn: "FreeModOS Official Root CA",
        issuer_o: "FreeModOS Trust Services",
        issuer_c: "KR",
        not_before_utc: "260101000000Z",
        not_after_utc: "271231235959Z",
        key_spec: SampleKeySpec::Rsa2048,
        is_ca: false,
        path_len: None,
        san_dns: &[
            "store.freemodos.com",
            "api.freemodos.com",
            "cdn.freemodos.com",
            "*.freemodos.com",
        ],
        seed: 0x11,
    });

    let root_der = build_x509_v3_der(&CertTemplate {
        serial: &[0x01, 0x00, 0xF0, 0xAA, 0x55, 0xCC, 0x00, 0x01],
        subject_cn: "FreeModOS Official Root CA",
        subject_o: "FreeModOS Trust Services",
        subject_c: "KR",
        issuer_cn: "FreeModOS Official Root CA",
        issuer_o: "FreeModOS Trust Services",
        issuer_c: "KR",
        not_before_utc: "250101000000Z",
        not_after_utc: "351231235959Z",
        key_spec: SampleKeySpec::EcdsaP384,
        is_ca: true,
        path_len: Some(1),
        san_dns: &["ca.freemodos.com", "pki.freemodos.com"],
        seed: 0x22,
    });

    let expired_der = build_x509_v3_der(&CertTemplate {
        serial: &[0xDE, 0xAD, 0x20, 0x24, 0x09, 0x01, 0x77, 0x03],
        subject_cn: "staging-expired.local",
        subject_o: "Staging Lab Ops",
        subject_c: "US",
        issuer_cn: "Staging Internal Dev CA",
        issuer_o: "Staging Lab Ops",
        issuer_c: "US",
        not_before_utc: "230301000000Z",
        not_after_utc: "240901235959Z",
        key_spec: SampleKeySpec::Rsa2048,
        is_ca: false,
        path_len: None,
        san_dns: &["staging-expired.local", "dev.staging.local"],
        seed: 0x33,
    });

    vec![
        SampleCertPreset {
            short_name: "store.freemodos.com",
            badge: "TLS",
            pem: der_to_pem(&leaf_der),
        },
        SampleCertPreset {
            short_name: "FreeModOS Root CA",
            badge: "CA",
            pem: der_to_pem(&root_der),
        },
        SampleCertPreset {
            short_name: "staging-expired.local",
            badge: "EXP",
            pem: der_to_pem(&expired_der),
        },
    ]
}
