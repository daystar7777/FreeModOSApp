//! Real config & launch script exporters (`no_std + alloc`):
//! - `.box.json` VM Profile JSON serializer & parser (full round-trip)
//! - Ready-to-run QEMU Launch Shell Script (`.sh`)
//! - Image & Profile Audit Report in Markdown (`.md`) and PDF 1.4 (`.pdf`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::inspector::InspectionReport;
use crate::model::{
    validate_profile, BootMode, DiskFormat, DisplayMode, NetworkMode, ValidationSeverity,
    VmProfile, VmTier,
};

// ===========================================================================
// 1. VM Profile JSON (`.box.json`) Round-Trip
// ===========================================================================

fn escape_json_str(s: &str) -> String {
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

pub fn export_profile_json(p: &VmProfile) -> String {
    let mut out = String::with_capacity(768);
    out.push_str("{\n");
    out.push_str("  \"schema\": \"boxstudio.vm-profile.v1\",\n");
    out.push_str(&format!("  \"id\": \"{}\",\n", escape_json_str(&p.id)));
    out.push_str(&format!("  \"name\": \"{}\",\n", escape_json_str(&p.name)));
    out.push_str(&format!("  \"tier\": \"{}\",\n", p.tier.as_str()));
    out.push_str(&format!("  \"vcpus\": {},\n", p.vcpus));
    out.push_str(&format!("  \"ram_mib\": {},\n", p.ram_mib));
    out.push_str(&format!("  \"disk_mib\": {},\n", p.disk_mib));
    out.push_str(&format!("  \"disk_format\": \"{}\",\n", p.disk_format.as_str()));
    out.push_str(&format!(
        "  \"kernel_profile\": \"{}\",\n",
        escape_json_str(&p.kernel_profile)
    ));
    out.push_str(&format!(
        "  \"image_path\": \"{}\",\n",
        escape_json_str(&p.image_path)
    ));
    out.push_str(&format!("  \"display\": \"{}\",\n", p.display.as_str()));
    out.push_str(&format!("  \"network\": \"{}\",\n", p.network.as_str()));
    out.push_str(&format!("  \"boot_mode\": \"{}\",\n", p.boot_mode.as_str()));
    out.push_str(&format!("  \"virtio_blk\": {},\n", p.virtio_blk));
    out.push_str(&format!(
        "  \"shared_folder_enabled\": {},\n",
        p.shared_folder_enabled
    ));
    out.push_str(&format!(
        "  \"shared_folder\": \"{}\",\n",
        escape_json_str(&p.shared_folder)
    ));
    out.push_str(&format!("  \"serial_mcp\": {},\n", p.serial_mcp));
    out.push_str(&format!("  \"notes\": \"{}\"\n", escape_json_str(&p.notes)));
    out.push_str("}\n");
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonVal {
    Str(String),
    Num(u64),
    Bool(bool),
}

struct JsonParser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            b: s.as_bytes(),
            i: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.i < self.b.len()
            && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
        {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.b.get(self.i).copied()
    }

    fn expect(&mut self, ch: u8) -> Result<(), String> {
        self.skip_ws();
        if self.b.get(self.i) == Some(&ch) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("Expected '{}' at offset {}", ch as char, self.i))
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            if c == b'"' {
                return Ok(out);
            }
            if c == b'\\' {
                if self.i >= self.b.len() {
                    return Err(String::from("Unterminated escape in JSON string"));
                }
                let esc = self.b[self.i];
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    other => out.push(other as char),
                }
            } else {
                // UTF-8 multibyte safe copy
                let start = self.i - 1;
                let width = if c < 0x80 {
                    1
                } else if (c & 0xE0) == 0xC0 {
                    2
                } else if (c & 0xF0) == 0xE0 {
                    3
                } else {
                    4
                };
                let end = (start + width).min(self.b.len());
                self.i = end;
                if let Ok(s) = core::str::from_utf8(&self.b[start..end]) {
                    out.push_str(s);
                }
            }
        }
        Err(String::from("Unterminated JSON string"))
    }

    fn parse_val(&mut self) -> Result<JsonVal, String> {
        match self.peek() {
            Some(b'"') => Ok(JsonVal::Str(self.parse_string()?)),
            Some(b't') if self.b[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(JsonVal::Bool(true))
            }
            Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(JsonVal::Bool(false))
            }
            Some(c) if c.is_ascii_digit() => {
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                let s = core::str::from_utf8(&self.b[start..self.i])
                    .map_err(|_| String::from("Invalid number UTF-8"))?;
                let v = s
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid integer: {s}"))?;
                Ok(JsonVal::Num(v))
            }
            _ => Err(format!("Unexpected JSON value at offset {}", self.i)),
        }
    }

    fn parse_flat_object(&mut self) -> Result<Vec<(String, JsonVal)>, String> {
        self.expect(b'{')?;
        let mut pairs = Vec::new();
        loop {
            if self.peek() == Some(b'}') {
                self.i += 1;
                return Ok(pairs);
            }
            let key = self.parse_string()?;
            self.expect(b':')?;
            let val = self.parse_val()?;
            pairs.push((key, val));
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(pairs);
                }
                _ => return Err(format!("Expected ',' or '}}' at offset {}", self.i)),
            }
        }
    }
}

pub fn parse_profile_json(raw: &str) -> Result<VmProfile, String> {
    let mut parser = JsonParser::new(raw);
    let pairs = parser.parse_flat_object()?;

    let mut p = VmProfile::template_for_tier(VmTier::Custom);
    let mut saw_name_or_id = false;
    let mut saw_ram = false;

    for (k, v) in pairs {
        match (k.as_str(), v) {
            ("id", JsonVal::Str(s)) => {
                p.id = s;
                saw_name_or_id = true;
            }
            ("name", JsonVal::Str(s)) => {
                p.name = s;
                saw_name_or_id = true;
            }
            ("tier", JsonVal::Str(s)) => {
                p.tier = VmTier::from_str(&s).ok_or_else(|| format!("Unknown tier '{s}'"))?;
            }
            ("vcpus", JsonVal::Num(n)) => p.vcpus = n as u32,
            ("ram_mib", JsonVal::Num(n)) => {
                p.ram_mib = n as u32;
                saw_ram = true;
            }
            ("disk_mib", JsonVal::Num(n)) => p.disk_mib = n as u32,
            ("disk_format", JsonVal::Str(s)) => {
                p.disk_format =
                    DiskFormat::from_str(&s).ok_or_else(|| format!("Unknown disk_format '{s}'"))?;
            }
            ("kernel_profile", JsonVal::Str(s)) => p.kernel_profile = s,
            ("image_path", JsonVal::Str(s)) => p.image_path = s,
            ("display", JsonVal::Str(s)) => {
                p.display =
                    DisplayMode::from_str(&s).ok_or_else(|| format!("Unknown display '{s}'"))?;
            }
            ("network", JsonVal::Str(s)) => {
                p.network =
                    NetworkMode::from_str(&s).ok_or_else(|| format!("Unknown network '{s}'"))?;
            }
            ("boot_mode", JsonVal::Str(s)) => {
                p.boot_mode =
                    BootMode::from_str(&s).ok_or_else(|| format!("Unknown boot_mode '{s}'"))?;
            }
            ("virtio_blk", JsonVal::Bool(b)) => p.virtio_blk = b,
            ("shared_folder_enabled", JsonVal::Bool(b)) => p.shared_folder_enabled = b,
            ("shared_folder", JsonVal::Str(s)) => p.shared_folder = s,
            ("serial_mcp", JsonVal::Bool(b)) => p.serial_mcp = b,
            ("notes", JsonVal::Str(s)) => p.notes = s,
            _ => {}
        }
    }

    if !saw_name_or_id && !saw_ram {
        return Err(String::from("JSON does not look like a BoxStudio VM profile"));
    }
    p.clamp_bounds();
    Ok(p)
}

// ===========================================================================
// 2. Ready-to-Run QEMU Launch Shell Script (`.sh`)
// ===========================================================================

fn shell_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out.push('\'');
    out
}

/// Build the structured list of QEMU CLI flags for preview and shell export.
pub fn qemu_command_lines(p: &VmProfile) -> Vec<String> {
    let img = if p.image_path.trim().is_empty() {
        format!("/home/images/{}.img", p.slug())
    } else {
        p.image_path.clone()
    };

    let mut lines = Vec::new();
    lines.push(String::from("qemu-system-x86_64 \\"));
    lines.push(format!("  -name {} \\", shell_quote(&p.name)));
    lines.push(String::from("  -machine q35,accel=kvm:hvf:tcg \\"));
    lines.push(String::from("  -cpu max \\"));
    lines.push(format!("  -smp {} \\", p.vcpus));
    lines.push(format!("  -m {}M \\", p.ram_mib));

    match p.boot_mode {
        BootMode::UefiOvmf => {
            lines.push(String::from(
                "  -drive if=pflash,format=raw,readonly=on,file=\"${OVMF_CODE:-/usr/share/OVMF/OVMF_CODE.fd}\" \\",
            ));
        }
        BootMode::DirectKernel => {
            lines.push(format!(
                "  -kernel \"${{FMOS_KERNEL:-/boot/freemodos-{}.elf}}\" \\",
                p.kernel_profile
            ));
            lines.push(format!(
                "  -append \"tier={} console=ttyS0\" \\",
                p.tier.as_str()
            ));
        }
    }

    let drive_if = if p.virtio_blk { "virtio" } else { "ide" };
    lines.push(format!(
        "  -drive if={},file={},format={} \\",
        drive_if,
        shell_quote(&img),
        p.disk_format.qemu_format()
    ));

    match p.network {
        NetworkMode::IsolatedNat => {
            lines.push(String::from("  -netdev user,id=net0,restrict=on \\"));
            lines.push(String::from("  -device virtio-net-pci,netdev=net0 \\"));
        }
        NetworkMode::UserSlirp => {
            lines.push(String::from("  -netdev user,id=net0 \\"));
            lines.push(String::from("  -device virtio-net-pci,netdev=net0 \\"));
        }
        NetworkMode::Offline => {
            lines.push(String::from("  -nic none \\"));
        }
    }

    if p.shared_folder_enabled && !p.shared_folder.trim().is_empty() {
        lines.push(format!(
            "  -fsdev local,id=fsdev0,path={},security_model=none \\",
            shell_quote(&p.shared_folder)
        ));
        lines.push(String::from(
            "  -device virtio-9p-pci,fsdev=fsdev0,mount_tag=hostshare \\",
        ));
    }

    match p.display {
        DisplayMode::Headless => {
            lines.push(String::from("  -display none \\"));
        }
        DisplayMode::VirtioGpu => {
            lines.push(String::from("  -device virtio-gpu-pci \\"));
            lines.push(String::from("  -display default \\"));
        }
        DisplayMode::Vga => {
            lines.push(String::from("  -vga std \\"));
            lines.push(String::from("  -display default \\"));
        }
    }

    if p.serial_mcp {
        lines.push(String::from("  -serial mon:stdio"));
    } else {
        lines.push(String::from("  -serial none"));
    }

    lines
}

pub fn export_qemu_script(p: &VmProfile) -> String {
    let report = validate_profile(p);
    let mut out = String::with_capacity(1024);
    out.push_str("#!/usr/bin/env bash\n");
    out.push_str("# Generated by BoxStudio Pro (FreeModOS Native VM Profile Manager)\n");
    out.push_str(&format!("# Profile: {} ({})\n", p.name, p.id));
    out.push_str(&format!(
        "# Tier: {} | {} vCPU | {} MiB RAM | {} MiB {} | Feasibility: {}\n",
        p.tier.label(),
        p.vcpus,
        p.ram_mib,
        p.disk_mib,
        p.disk_format.label(),
        report.badge()
    ));
    for item in &report.items {
        if item.severity != ValidationSeverity::Ok {
            out.push_str(&format!("# [{}] {}\n", item.code, item.message));
        }
    }
    out.push_str("set -euo pipefail\n\n");
    for line in qemu_command_lines(p) {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

// ===========================================================================
// 3. Markdown Audit Report (`.md`)
// ===========================================================================

pub fn export_audit_markdown(p: &VmProfile, insp: Option<&InspectionReport>) -> String {
    let report = validate_profile(p);
    let mut md = String::with_capacity(2048);

    md.push_str(&format!("# BoxStudio Pro — VM & Image Audit Report\n\n"));
    md.push_str(&format!("## 1. VM Profile Specification: {}\n\n", p.name));
    md.push_str("| Parameter | Value |\n");
    md.push_str("|---|---|\n");
    md.push_str(&format!("| Profile ID | `{}` |\n", p.id));
    md.push_str(&format!("| FreeModOS Tier | `{}` ({}) |\n", p.tier.as_str(), p.tier.label()));
    md.push_str(&format!("| vCPU Cores | `{}` |\n", p.vcpus));
    md.push_str(&format!(
        "| Guest RAM | `{} MiB` (Est. Host Footprint: `{} MiB`) |\n",
        p.ram_mib, report.host_ram_est_mib
    ));
    md.push_str(&format!(
        "| Disk Capacity | `{} MiB` ({}) |\n",
        p.disk_mib,
        p.disk_format.label()
    ));
    md.push_str(&format!("| Kernel Profile | `{}` |\n", p.kernel_profile));
    md.push_str(&format!("| Disk Image Path | `{}` |\n", p.image_path));
    md.push_str(&format!("| Display | `{}` |\n", p.display.label()));
    md.push_str(&format!("| Network | `{}` |\n", p.network.label()));
    md.push_str(&format!("| Boot Mode | `{}` |\n", p.boot_mode.label()));
    md.push_str(&format!(
        "| VirtIO-blk / 9p Share / Serial MCP | `{}` / `{}` (`{}`) / `{}` |\n",
        p.virtio_blk, p.shared_folder_enabled, p.shared_folder, p.serial_mcp
    ));
    if !p.notes.trim().is_empty() {
        md.push_str(&format!("\n> {}\n", p.notes));
    }

    md.push_str(&format!(
        "\n## 2. 3-Tier Feasibility Validation ({} — Bootable: {})\n\n",
        report.badge(),
        if report.is_bootable() { "Yes" } else { "No" }
    ));
    for item in &report.items {
        let tag = match item.severity {
            ValidationSeverity::Ok => "PASS",
            ValidationSeverity::Warning => "WARN",
            ValidationSeverity::Error => "ERROR",
        };
        md.push_str(&format!("- **[{} / {}]** {}\n", tag, item.code, item.message));
    }

    md.push_str("\n## 3. Generated QEMU Launch Command\n\n```bash\n");
    for line in qemu_command_lines(p) {
        md.push_str(&line);
        md.push('\n');
    }
    md.push_str("```\n");

    md.push_str("\n## 4. Binary Disk / Package Image Inspection\n\n");
    if let Some(ir) = insp {
        md.push_str(&format!("- **Source**: `{}`\n", ir.source_path));
        md.push_str(&format!("- **Detected Format**: `{}`\n", ir.kind.badge()));
        md.push_str(&format!("- **Summary**: {}\n", ir.headline));
        md.push_str(&format!(
            "- **File Size / Header Read**: `{} bytes` / `{} bytes`\n\n",
            ir.file_size, ir.inspected_bytes
        ));
        md.push_str("| Field | Decoded Value |\n");
        md.push_str("|---|---|\n");
        for (k, v) in &ir.kv_rows {
            md.push_str(&format!("| {} | `{}` |\n", k, v));
        }
        if !ir.hex_preview.is_empty() {
            md.push_str("\n### Header Hex Preview\n\n```text\n");
            for line in &ir.hex_preview {
                md.push_str(line);
                md.push('\n');
            }
            md.push_str("```\n");
        }
    } else {
        md.push_str("_No binary image inspected yet._\n");
    }

    md
}

// ===========================================================================
// 4. PDF 1.4 Audit Report (`.pdf`) via `studio_io::PdfDoc`
// ===========================================================================

fn trunc_ascii(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if out.len() >= max_chars {
            out.push_str("...");
            break;
        }
        if ch.is_ascii() && !ch.is_control() {
            out.push(ch);
        } else {
            out.push('?');
        }
    }
    out
}

pub fn export_audit_pdf(p: &VmProfile, insp: Option<&InspectionReport>) -> Vec<u8> {
    let report = validate_profile(p);
    let mut doc = PdfDoc::new(&format!("BoxStudio Pro Audit - {}", p.name));
    let mut page = PdfPage::a4();

    // Header banner
    let navy = PdfColor::rgb(17, 29, 53);
    let accent = PdfColor::rgb(14, 165, 233);
    let slate = PdfColor::rgb(30, 41, 59);
    let muted = PdfColor::rgb(100, 116, 139);
    let light_bg = PdfColor::rgb(241, 245, 249);
    let border = PdfColor::rgb(203, 213, 225);
    let white = PdfColor::rgb(255, 255, 255);

    page.fill_rect(36, 32, 523, 62, navy);
    page.fill_rect(36, 90, 523, 4, accent);
    page.draw_text(
        52,
        58,
        17,
        PdfFont::HelveticaBold,
        white,
        "BoxStudio Pro - VM Profile & Image Audit Report",
    );
    page.draw_text(
        52,
        78,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(186, 230, 253),
        &trunc_ascii(
            &format!("FreeModOS 3-Tier Ready | Profile: {} ({})", p.name, p.id),
            78,
        ),
    );

    // Feasibility Badge
    let (badge_bg, badge_fg) = match report.severity {
        ValidationSeverity::Ok => (PdfColor::rgb(16, 185, 129), white),
        ValidationSeverity::Warning => (PdfColor::rgb(245, 158, 11), PdfColor::rgb(15, 23, 42)),
        ValidationSeverity::Error => (PdfColor::rgb(225, 29, 72), white),
    };
    page.fill_rect(476, 46, 70, 22, badge_bg);
    page.draw_text(490, 61, 10, PdfFont::HelveticaBold, badge_fg, report.badge());

    // Section 1: VM Profile Spec Grid
    let mut y = 114;
    page.draw_text(36, y, 12, PdfFont::HelveticaBold, slate, "1. VM Profile Configuration");
    y += 10;
    page.fill_rect(36, y, 523, 122, light_bg);
    page.stroke_rect(36, y, 523, 122, border, 8);

    let spec_rows: [(&str, String); 6] = [
        ("FreeModOS Tier", format!("{} ({})", p.tier.label(), p.tier.as_str())),
        (
            "Compute & RAM",
            format!(
                "{} vCPU | {} MiB Guest (Est. {} MiB Host)",
                p.vcpus, p.ram_mib, report.host_ram_est_mib
            ),
        ),
        (
            "Storage Disk",
            format!("{} MiB {} ({})", p.disk_mib, p.disk_format.label(), p.image_path),
        ),
        (
            "Display / Network",
            format!("{}  |  {}", p.display.label(), p.network.label()),
        ),
        (
            "Boot & Kernel",
            format!("{}  |  kernel: {}", p.boot_mode.label(), p.kernel_profile),
        ),
        (
            "VirtIO Devices",
            format!(
                "virtio-blk={} | shared-9p={} ({}) | serial-mcp={}",
                p.virtio_blk, p.shared_folder_enabled, p.shared_folder, p.serial_mcp
            ),
        ),
    ];

    let mut ry = y + 18;
    for (k, v) in &spec_rows {
        page.draw_text(48, ry, 9, PdfFont::HelveticaBold, muted, k);
        page.draw_text(165, ry, 9, PdfFont::Helvetica, slate, &trunc_ascii(v, 68));
        ry += 18;
    }

    // Section 2: 3-Tier Feasibility Diagnostics
    y += 142;
    page.draw_text(36, y, 12, PdfFont::HelveticaBold, slate, "2. 3-Tier Feasibility Validation");
    y += 16;
    for item in report.items.iter().take(5) {
        let col = match item.severity {
            ValidationSeverity::Ok => PdfColor::rgb(5, 150, 105),
            ValidationSeverity::Warning => PdfColor::rgb(180, 83, 9),
            ValidationSeverity::Error => PdfColor::rgb(190, 18, 60),
        };
        page.draw_text(
            44,
            y,
            9,
            PdfFont::HelveticaBold,
            col,
            &format!("[{}]", item.code),
        );
        page.draw_text(160, y, 9, PdfFont::Helvetica, slate, &trunc_ascii(&item.message, 68));
        y += 15;
    }

    // Section 3: QEMU Launch Command
    y += 10;
    page.draw_text(36, y, 12, PdfFont::HelveticaBold, slate, "3. Generated QEMU Launch Script");
    y += 8;
    let q_lines = qemu_command_lines(p);
    let q_box_h = ((q_lines.len().min(12) as i32) * 12 + 16).max(60);
    page.fill_rect(36, y, 523, q_box_h, PdfColor::rgb(15, 23, 42));
    let mut qy = y + 14;
    for line in q_lines.iter().take(12) {
        page.draw_text(
            46,
            qy,
            8,
            PdfFont::Courier,
            PdfColor::rgb(226, 232, 240),
            &trunc_ascii(line, 86),
        );
        qy += 12;
    }

    // Section 4: Binary Image Inspector Findings
    y += q_box_h + 22;
    page.draw_text(
        36,
        y,
        12,
        PdfFont::HelveticaBold,
        slate,
        "4. Binary Disk / Package Image Inspector",
    );
    y += 16;

    if let Some(ir) = insp {
        page.draw_text(
            44,
            y,
            9,
            PdfFont::HelveticaBold,
            accent,
            &trunc_ascii(&format!("[{}] {}", ir.kind.badge(), ir.headline), 82),
        );
        y += 14;
        page.draw_text(
            44,
            y,
            8,
            PdfFont::Courier,
            muted,
            &trunc_ascii(
                &format!(
                    "Source: {}  ({} bytes total, {} bytes inspected)",
                    ir.source_path, ir.file_size, ir.inspected_bytes
                ),
                86,
            ),
        );
        y += 14;
        for (k, v) in ir.kv_rows.iter().take(10) {
            if y > 790 {
                break;
            }
            page.draw_text(44, y, 8, PdfFont::HelveticaBold, muted, &trunc_ascii(k, 22));
            page.draw_text(170, y, 8, PdfFont::Courier, slate, &trunc_ascii(v, 68));
            y += 13;
        }
    } else {
        page.draw_text(44, y, 9, PdfFont::HelveticaOblique, muted, "No binary disk image inspected.");
    }

    // Footer
    page.draw_line(36, 810, 559, 810, border, 5);
    page.draw_text(
        36,
        824,
        8,
        PdfFont::Helvetica,
        muted,
        "Generated offline by BoxStudio Pro (MIT) on FreeModOS  |  /home/.appdata/boxstudio",
    );

    doc.add_page(page);
    doc.finish()
}
