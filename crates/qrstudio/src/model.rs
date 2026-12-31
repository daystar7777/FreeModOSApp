//! QRStudio core data model: modes, smart payload templates, high-contrast color themes,
//! pure-integer WCAG 2.1 contrast calculation, and editable field focus types.

use alloc::format;
use alloc::string::String;

use crate::qr::QrEcc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeMode {
    QrCode,
    Code128,
    Ean13,
}

impl CodeMode {
    pub const ALL: [Self; 3] = [Self::QrCode, Self::Code128, Self::Ean13];

    pub const fn label(self) -> &'static str {
        match self {
            Self::QrCode => "QR Code",
            Self::Code128 => "Code 128",
            Self::Ean13 => "EAN-13",
        }
    }

    pub const fn iso_name(self) -> &'static str {
        match self {
            Self::QrCode => "ISO/IEC 18004",
            Self::Code128 => "ISO/IEC 15417",
            Self::Ean13 => "ISO/IEC 15420",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::QrCode => "qr",
            Self::Code128 => "code128",
            Self::Ean13 => "ean13",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "code128" => Self::Code128,
            "ean13" => Self::Ean13,
            _ => Self::QrCode,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayloadTemplate {
    Url,
    Wifi,
    VCard,
    EmailText,
    Ean13Product,
}

impl PayloadTemplate {
    pub const ALL: [Self; 5] = [
        Self::Url,
        Self::Wifi,
        Self::VCard,
        Self::EmailText,
        Self::Ean13Product,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Url => "URL / Link",
            Self::Wifi => "Wi-Fi (WPA)",
            Self::VCard => "vCard Contact",
            Self::EmailText => "Email / Text",
            Self::Ean13Product => "EAN-13 Product",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Url => "URL / Link",
            Self::Wifi => "Wi-Fi",
            Self::VCard => "vCard",
            Self::EmailText => "Email / Text",
            Self::Ean13Product => "EAN-13 Product",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Url => "url",
            Self::Wifi => "wifi",
            Self::VCard => "vcard",
            Self::EmailText => "email_text",
            Self::Ean13Product => "ean13_product",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "wifi" => Self::Wifi,
            "vcard" => Self::VCard,
            "email_text" => Self::EmailText,
            "ean13_product" => Self::Ean13Product,
            _ => Self::Url,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiSecurity {
    Wpa,
    Wep,
    Open,
}

impl WifiSecurity {
    pub const ALL: [Self; 3] = [Self::Wpa, Self::Wep, Self::Open];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Wpa => "WPA",
            Self::Wep => "WEP",
            Self::Open => "Open",
        }
    }

    pub const fn qr_token(self) -> &'static str {
        match self {
            Self::Wpa => "WPA",
            Self::Wep => "WEP",
            Self::Open => "nopass",
        }
    }

    pub fn from_token(s: &str) -> Self {
        match s {
            "WEP" => Self::Wep,
            "nopass" | "Open" => Self::Open,
            _ => Self::Wpa,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTheme {
    ClassicInk,
    DeepNavy,
    EmeraldStudio,
    CrimsonBrand,
    InvertedDark,
}

impl ColorTheme {
    pub const ALL: [Self; 5] = [
        Self::ClassicInk,
        Self::DeepNavy,
        Self::EmeraldStudio,
        Self::CrimsonBrand,
        Self::InvertedDark,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::ClassicInk => "Classic Ink",
            Self::DeepNavy => "Deep Navy",
            Self::EmeraldStudio => "Emerald Studio",
            Self::CrimsonBrand => "Crimson Brand",
            Self::InvertedDark => "Inverted Dark",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::ClassicInk => "Classic Ink",
            Self::DeepNavy => "Deep Navy",
            Self::EmeraldStudio => "Emerald",
            Self::CrimsonBrand => "Crimson",
            Self::InvertedDark => "Inverted Dark",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::ClassicInk => "classic",
            Self::DeepNavy => "navy",
            Self::EmeraldStudio => "emerald",
            Self::CrimsonBrand => "crimson",
            Self::InvertedDark => "inverted",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        match s {
            "navy" => Self::DeepNavy,
            "emerald" => Self::EmeraldStudio,
            "crimson" => Self::CrimsonBrand,
            "inverted" => Self::InvertedDark,
            _ => Self::ClassicInk,
        }
    }

    /// `(fg_rgb, bg_rgb)` as `0xRRGGBB` integers.
    pub const fn colors(self) -> (u32, u32) {
        match self {
            Self::ClassicInk => (0x00_0000, 0xFF_FFFF),
            Self::DeepNavy => (0x0F_172A, 0xF8_FAFC),
            Self::EmeraldStudio => (0x06_4E3B, 0xEC_FDF5),
            Self::CrimsonBrand => (0x7F_1D1D, 0xFE_F2F2),
            Self::InvertedDark => (0xF8_FAFC, 0x0F_172A),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleStyle {
    Square,
    Rounded,
}

impl ModuleStyle {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Rounded => "Rounded",
        }
    }

    pub const fn id_str(self) -> &'static str {
        match self {
            Self::Square => "square",
            Self::Rounded => "rounded",
        }
    }

    pub fn from_id_str(s: &str) -> Self {
        if s == "rounded" {
            Self::Rounded
        } else {
            Self::Square
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Slot(usize), // 0..=3 active template textbox
    Caption,
    ProjectPath,
}

/// Complete serializable state of a QRStudio project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSnapshot {
    pub mode: CodeMode,
    pub template: PayloadTemplate,
    pub ecc: QrEcc,
    pub theme: ColorTheme,
    pub module_style: ModuleStyle,
    pub quiet_modules: u8, // 2 or 4
    pub show_caption: bool,
    pub caption: String,

    // URL template fields
    pub url_value: String,
    pub url_ref: String,

    // Wi-Fi template fields
    pub wifi_ssid: String,
    pub wifi_password: String,
    pub wifi_security: WifiSecurity,
    pub wifi_hidden: bool,

    // vCard template fields
    pub vcard_name: String,
    pub vcard_org: String,
    pub vcard_phone: String,
    pub vcard_email: String,

    // Email / Text template fields
    pub email_to: String,
    pub email_subject: String,
    pub email_body: String,
    pub plain_text_mode: bool,

    // EAN-13 Product template fields
    pub ean_digits: String,
    pub ean_product: String,
}

impl ProjectSnapshot {
    pub fn default_showcase() -> Self {
        Self {
            mode: CodeMode::QrCode,
            template: PayloadTemplate::Url,
            ecc: QrEcc::M,
            theme: ColorTheme::ClassicInk,
            module_style: ModuleStyle::Square,
            quiet_modules: 4,
            show_caption: true,
            caption: String::from("https://store.freemodos.com"),

            url_value: String::from("https://store.freemodos.com"),
            url_ref: String::new(),

            wifi_ssid: String::from("FreeModOS-Studio"),
            wifi_password: String::from("Studio2026!"),
            wifi_security: WifiSecurity::Wpa,
            wifi_hidden: false,

            vcard_name: String::from("Minjun Kim"),
            vcard_org: String::from("FreeModOS Labs"),
            vcard_phone: String::from("+82-10-1234-5678"),
            vcard_email: String::from("minjun@freemodos.com"),

            email_to: String::from("hello@freemodos.com"),
            email_subject: String::from("QRStudio Inquiry"),
            email_body: String::from("Generated with FreeModOS QRStudio"),
            plain_text_mode: false,

            ean_digits: String::from("880123456789"),
            ean_product: String::from("FreeModOS Studio Kit"),
        }
    }

    /// Assemble the standards-compliant raw payload string for the active template.
    pub fn build_payload(&self) -> String {
        self.build_payload_inner(false)
    }

    /// Assemble the payload string with Wi-Fi passphrases redacted for semantic trees and logs.
    pub fn build_redacted_payload(&self) -> String {
        self.build_payload_inner(true)
    }

    fn build_payload_inner(&self, redact_secrets: bool) -> String {
        match self.template {
            PayloadTemplate::Url => {
                let base = self.url_value.trim();
                let tag = self.url_ref.trim();
                if tag.is_empty() {
                    String::from(base)
                } else if base.contains('?') {
                    format!("{base}&ref={tag}")
                } else {
                    format!("{base}?ref={tag}")
                }
            }
            PayloadTemplate::Wifi => {
                let ssid = escape_wifi_field(&self.wifi_ssid);
                let sec = self.wifi_security.qr_token();
                let hidden = if self.wifi_hidden { "true" } else { "false" };
                if self.wifi_security == WifiSecurity::Open {
                    format!("WIFI:T:nopass;S:{ssid};H:{hidden};;")
                } else if redact_secrets && !self.wifi_password.is_empty() {
                    format!("WIFI:T:{sec};S:{ssid};P:[REDACTED];H:{hidden};;")
                } else {
                    let pass = escape_wifi_field(&self.wifi_password);
                    format!("WIFI:T:{sec};S:{ssid};P:{pass};H:{hidden};;")
                }
            }
            PayloadTemplate::VCard => {
                let mut out = String::from("BEGIN:VCARD\nVERSION:3.0\n");
                if !self.vcard_name.trim().is_empty() {
                    out.push_str("FN:");
                    out.push_str(self.vcard_name.trim());
                    out.push('\n');
                }
                if !self.vcard_org.trim().is_empty() {
                    out.push_str("ORG:");
                    out.push_str(self.vcard_org.trim());
                    out.push('\n');
                }
                if !self.vcard_phone.trim().is_empty() {
                    out.push_str("TEL:");
                    out.push_str(self.vcard_phone.trim());
                    out.push('\n');
                }
                if !self.vcard_email.trim().is_empty() {
                    out.push_str("EMAIL:");
                    out.push_str(self.vcard_email.trim());
                    out.push('\n');
                }
                out.push_str("END:VCARD");
                out
            }
            PayloadTemplate::EmailText => {
                if self.plain_text_mode || self.email_to.trim().is_empty() {
                    self.email_body.clone()
                } else {
                    let to = self.email_to.trim();
                    let subj = percent_encode_query(self.email_subject.trim());
                    let body = percent_encode_query(self.email_body.trim());
                    match (subj.is_empty(), body.is_empty()) {
                        (true, true) => format!("mailto:{to}"),
                        (false, true) => format!("mailto:{to}?subject={subj}"),
                        (true, false) => format!("mailto:{to}?body={body}"),
                        (false, false) => format!("mailto:{to}?subject={subj}&body={body}"),
                    }
                }
            }
            PayloadTemplate::Ean13Product => self.ean_digits.clone(),
        }
    }
}

/// Escape special delimiters in ZXing / standard Wi-Fi QR payload fields (`\`, `;`, `,`, `:`, `"`).
pub fn escape_wifi_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn percent_encode_query(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Exact precomputed WCAG 2.1 sRGB-to-linear LUT scaled by `1_000_000` (pure integer, zero floats).
const SRGB_LINEAR_LUT: [u32; 256] = [
          0,     304,     607,     911,    1214,    1518,    1821,    2125,
       2428,    2732,    3035,    3347,    3677,    4025,    4391,    4777,
       5182,    5605,    6049,    6512,    6995,    7499,    8023,    8568,
       9134,    9721,   10330,   10960,   11612,   12286,   12983,   13702,
      14444,   15209,   15996,   16807,   17642,   18500,   19382,   20289,
      21219,   22174,   23153,   24158,   25187,   26241,   27321,   28426,
      29557,   30713,   31896,   33105,   34340,   35601,   36889,   38204,
      39546,   40915,   42311,   43735,   45186,   46665,   48172,   49707,
      51269,   52861,   54480,   56128,   57805,   59511,   61246,   63010,
      64803,   66626,   68478,   70360,   72272,   74214,   76185,   78187,
      80220,   82283,   84376,   86500,   88656,   90842,   93059,   95307,
      97587,   99899,  102242,  104616,  107023,  109462,  111932,  114435,
     116971,  119538,  122139,  124772,  127438,  130136,  132868,  135633,
     138432,  141263,  144128,  147027,  149960,  152926,  155926,  158961,
     162029,  165132,  168269,  171441,  174647,  177888,  181164,  184475,
     187821,  191202,  194618,  198069,  201556,  205079,  208637,  212231,
     215861,  219526,  223228,  226966,  230740,  234551,  238398,  242281,
     246201,  250158,  254152,  258183,  262251,  266356,  270498,  274677,
     278894,  283149,  287441,  291771,  296138,  300544,  304987,  309469,
     313989,  318547,  323143,  327778,  332452,  337164,  341914,  346704,
     351533,  356400,  361307,  366253,  371238,  376262,  381326,  386429,
     391572,  396755,  401978,  407240,  412543,  417885,  423268,  428690,
     434154,  439657,  445201,  450786,  456411,  462077,  467784,  473531,
     479320,  485150,  491021,  496933,  502886,  508881,  514918,  520996,
     527115,  533276,  539479,  545724,  552011,  558340,  564712,  571125,
     577580,  584078,  590619,  597202,  603827,  610496,  617207,  623960,
     630757,  637597,  644480,  651406,  658375,  665387,  672443,  679542,
     686685,  693872,  701102,  708376,  715694,  723055,  730461,  737910,
     745404,  752942,  760525,  768151,  775822,  783538,  791298,  799103,
     806952,  814847,  822786,  830770,  838799,  846873,  854993,  863157,
     871367,  879622,  887923,  896269,  904661,  913099,  921582,  930111,
     938686,  947307,  955973,  964686,  973445,  982251,  991102, 1000000,
];

/// Relative WCAG 2.1 luminance in `0..=10_000_000_000` (pure integer).
pub const fn relative_luminance_1e10(rgb: u32) -> u64 {
    let r = ((rgb >> 16) & 0xFF) as usize;
    let g = ((rgb >> 8) & 0xFF) as usize;
    let b = (rgb & 0xFF) as usize;
    2126 * (SRGB_LINEAR_LUT[r] as u64)
        + 7152 * (SRGB_LINEAR_LUT[g] as u64)
        + 722 * (SRGB_LINEAR_LUT[b] as u64)
}

/// Pure-integer WCAG 2.1 contrast ratio in tenths (`210` == `21.0:1`, `45` == `4.5:1`).
pub const fn contrast_ratio_x10(fg_rgb: u32, bg_rgb: u32) -> u32 {
    let l1 = relative_luminance_1e10(fg_rgb);
    let l2 = relative_luminance_1e10(bg_rgb);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    let num = (hi + 500_000_000) * 10;
    let den = lo + 500_000_000;
    ((num + den / 2) / den) as u32
}

/// Format WCAG contrast check badge text (e.g. `PASS 21:1`, `PASS 17.2:1`, `WARN 3.8:1`).
pub fn contrast_badge_text(fg_rgb: u32, bg_rgb: u32) -> String {
    let r10 = contrast_ratio_x10(fg_rgb, bg_rgb);
    let verdict = if r10 >= 45 {
        "PASS"
    } else if r10 >= 30 {
        "WARN"
    } else {
        "FAIL"
    };
    if r10 % 10 == 0 {
        format!("{verdict} {}:1", r10 / 10)
    } else {
        format!("{verdict} {}.{}:1", r10 / 10, r10 % 10)
    }
}

pub fn hex_color_str(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}
