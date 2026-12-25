//! Industry-compatible Adobe XMP Sidecar (`.xmp`) XML serializer & parser using `studio_io::xml`.
//!
//! Produces standards-compliant `<x:xmpmeta><rdf:RDF><rdf:Description .../></rdf:RDF></x:xmpmeta>`
//! sidecars carrying Adobe Camera Raw (`crs:*`) develop settings, `xmp:Rating`, `xmp:Label`,
//! 3-point parametric curve, and 6-channel HSL hue/saturation adjustments.
//! Zero floating-point arithmetic — parses & formats fixed-point decimals (`+0.75`, `-1.20`) cleanly.

use alloc::format;
use alloc::string::String;

use studio_io::{parse_xml, XmlElem, XmlWriter};

use crate::catalog::{ColorLabel, Flag, PhotoItem};
use crate::develop::DevelopSettings;

const NS_X: &str = "adobe:ns:meta/";
const NS_RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const NS_CRS: &str = "http://ns.adobe.com/camera-raw-settings/1.0/";
const NS_XMP: &str = "http://ns.adobe.com/xap/1.0/";
const NS_LS: &str = "https://freemodos.org/ns/lightstudio/1.0/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmpSidecar {
    pub settings: DevelopSettings,
    pub rating: u8,
    pub flag: Flag,
    pub color_label: ColorLabel,
    pub preset_label: Option<String>,
}

/// Format an EV*100 integer (`-200..=200`) as standard Adobe `crs:Exposure2012` (`"+0.75"`, `"-1.20"`, `"0.00"`).
pub fn fmt_ev_hundredths(ev_x100: i16) -> String {
    let abs = ev_x100.unsigned_abs();
    let whole = abs / 100;
    let frac = abs % 100;
    if ev_x100 > 0 {
        format!("+{}.{:02}", whole, frac)
    } else if ev_x100 < 0 {
        format!("-{}.{:02}", whole, frac)
    } else {
        String::from("0.00")
    }
}

/// Parse a decimal string (`"+0.75"`, `"-1.2"`, `"2"`, `"-0.50"`) into hundredths (`i16`) without floats.
pub fn parse_ev_hundredths(raw: &str) -> Option<i16> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (neg, body) = if let Some(rest) = s.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        (false, rest)
    } else {
        (false, s)
    };
    let (whole_s, frac_s) = match body.split_once('.') {
        Some((w, f)) => (w, f),
        None => (body, ""),
    };
    let whole: i32 = if whole_s.is_empty() {
        0
    } else {
        whole_s.parse().ok()?
    };
    let mut frac: i32 = 0;
    let bytes = frac_s.as_bytes();
    if !bytes.is_empty() {
        let d0 = (bytes[0] as char).to_digit(10)? as i32;
        let d1 = if bytes.len() >= 2 {
            (bytes[1] as char).to_digit(10).unwrap_or(0) as i32
        } else {
            0
        };
        frac = d0 * 10 + d1;
    }
    let total = whole * 100 + frac;
    let signed = if neg { -total } else { total };
    Some(signed.clamp(-200, 200) as i16)
}

fn fmt_signed(v: i16) -> String {
    if v > 0 {
        format!("+{}", v)
    } else {
        format!("{}", v)
    }
}

fn parse_i32_attr(raw: &str) -> Option<i32> {
    let s = raw.trim();
    let s = s.strip_prefix('+').unwrap_or(s);
    s.parse::<i32>().ok()
}

/// Serialize a photo's develop settings, rating, flag, and color label as an Adobe XMP `.xmp` sidecar.
pub fn write_xmp(photo: &PhotoItem) -> String {
    let s = &photo.settings;
    let temp_k = format!("{}", s.kelvin());
    let tint_s = fmt_signed(s.tint);
    let exp_s = fmt_ev_hundredths(s.exposure);
    let contr_s = fmt_signed(s.contrast);
    let hi_s = fmt_signed(s.highlights);
    let sh_s = fmt_signed(s.shadows);
    let wh_s = fmt_signed(s.whites);
    let bl_s = fmt_signed(s.blacks);
    let clar_s = fmt_signed(s.clarity);
    let vib_s = fmt_signed(s.vibrance);
    let sat_s = fmt_signed(s.saturation);
    let vig_s = fmt_signed(s.vignette);
    let cs_s = fmt_signed(s.curve_shadows);
    let cm_s = fmt_signed(s.curve_midtones);
    let ch_s = fmt_signed(s.curve_highlights);

    let hr = fmt_signed(s.hsl_hue[0]);
    let hy = fmt_signed(s.hsl_hue[1]);
    let hg = fmt_signed(s.hsl_hue[2]);
    let hc = fmt_signed(s.hsl_hue[3]);
    let hb = fmt_signed(s.hsl_hue[4]);
    let hm = fmt_signed(s.hsl_hue[5]);

    let sr = fmt_signed(s.hsl_sat[0]);
    let sy = fmt_signed(s.hsl_sat[1]);
    let sg = fmt_signed(s.hsl_sat[2]);
    let sc = fmt_signed(s.hsl_sat[3]);
    let sb = fmt_signed(s.hsl_sat[4]);
    let sm = fmt_signed(s.hsl_sat[5]);

    let rating_s = format!("{}", photo.rating.min(5));
    let id_s = format!("{}", photo.id);
    let label_s = if photo.color_label == ColorLabel::None {
        ""
    } else {
        photo.color_label.label()
    };
    let has_settings = if s.is_identity() { "False" } else { "True" };

    let mut w = XmlWriter::with_decl();
    w.open("x:xmpmeta", &[("xmlns:x", NS_X), ("x:xmptk", "LightStudio Pro 0.1.0")]);
    w.raw("\n  ");
    w.open("rdf:RDF", &[("xmlns:rdf", NS_RDF)]);
    w.raw("\n    ");
    w.empty(
        "rdf:Description",
        &[
            ("rdf:about", ""),
            ("xmlns:crs", NS_CRS),
            ("xmlns:xmp", NS_XMP),
            ("xmlns:ls", NS_LS),
            ("xmp:CreatorTool", "LightStudio Pro 0.1.0"),
            ("xmp:Rating", &rating_s),
            ("xmp:Label", label_s),
            ("ls:CatalogId", &id_s),
            ("ls:Title", &photo.title),
            ("ls:PickFlag", photo.flag.label()),
            ("ls:Preset", &photo.preset_label),
            ("crs:Version", "15.0"),
            ("crs:ProcessVersion", "11.0"),
            ("crs:WhiteBalance", if s.temperature == 0 && s.tint == 0 { "As Shot" } else { "Custom" }),
            ("crs:Temperature", &temp_k),
            ("crs:Tint", &tint_s),
            ("crs:Exposure2012", &exp_s),
            ("crs:Contrast2012", &contr_s),
            ("crs:Highlights2012", &hi_s),
            ("crs:Shadows2012", &sh_s),
            ("crs:Whites2012", &wh_s),
            ("crs:Blacks2012", &bl_s),
            ("crs:Clarity2012", &clar_s),
            ("crs:Vibrance", &vib_s),
            ("crs:Saturation", &sat_s),
            ("crs:PostCropVignetteAmount", &vig_s),
            ("crs:ParametricShadows", &cs_s),
            ("crs:ParametricMidtones", &cm_s),
            ("crs:ParametricHighlights", &ch_s),
            ("crs:HueAdjustmentRed", &hr),
            ("crs:HueAdjustmentYellow", &hy),
            ("crs:HueAdjustmentGreen", &hg),
            ("crs:HueAdjustmentAqua", &hc),
            ("crs:HueAdjustmentBlue", &hb),
            ("crs:HueAdjustmentMagenta", &hm),
            ("crs:SaturationAdjustmentRed", &sr),
            ("crs:SaturationAdjustmentYellow", &sy),
            ("crs:SaturationAdjustmentGreen", &sg),
            ("crs:SaturationAdjustmentAqua", &sc),
            ("crs:SaturationAdjustmentBlue", &sb),
            ("crs:SaturationAdjustmentMagenta", &sm),
            ("crs:HasSettings", has_settings),
        ],
    );
    w.raw("\n  ");
    w.close("rdf:RDF");
    w.raw("\n");
    w.close("x:xmpmeta");
    w.raw("\n");
    w.finish()
}

/// Look up an XMP property either as an attribute on `rdf:Description` or as a direct child element text.
fn get_xmp_prop<'a>(desc: &'a XmlElem, key: &str) -> Option<String> {
    if let Some(v) = desc.attr(key) {
        return Some(String::from(v));
    }
    desc.child(key).map(|c| c.text_content())
}

/// Parse an Adobe XMP `.xmp` sidecar XML document into `XmpSidecar`.
pub fn read_xmp(xml_text: &str) -> Result<XmpSidecar, String> {
    let root = parse_xml(xml_text)?;
    let desc = if root.local() == "Description" {
        &root
    } else {
        let all = root.find_all("Description");
        *all.first().ok_or_else(|| String::from("XMP missing rdf:Description"))?
    };

    let mut settings = DevelopSettings::default();

    if let Some(v) = get_xmp_prop(desc, "crs:Temperature") {
        if let Some(n) = parse_i32_attr(&v) {
            // Support both Kelvin (2000..12000) and relative (-100..100)
            if n >= 1500 {
                settings.set_kelvin(n);
            } else {
                settings.temperature = n.clamp(-100, 100) as i16;
            }
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Tint") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.tint = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Exposure2012").or_else(|| get_xmp_prop(desc, "crs:Exposure")) {
        if let Some(ev) = parse_ev_hundredths(&v) {
            settings.exposure = ev;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Contrast2012").or_else(|| get_xmp_prop(desc, "crs:Contrast")) {
        if let Some(n) = parse_i32_attr(&v) {
            settings.contrast = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Highlights2012") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.highlights = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Shadows2012") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.shadows = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Whites2012") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.whites = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Blacks2012") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.blacks = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Clarity2012").or_else(|| get_xmp_prop(desc, "crs:Clarity")) {
        if let Some(n) = parse_i32_attr(&v) {
            settings.clarity = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Vibrance") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.vibrance = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:Saturation") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.saturation = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:PostCropVignetteAmount") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.vignette = n.clamp(-100, 100) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:ParametricShadows") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.curve_shadows = n.clamp(-50, 50) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:ParametricMidtones") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.curve_midtones = n.clamp(-50, 50) as i16;
        }
    }
    if let Some(v) = get_xmp_prop(desc, "crs:ParametricHighlights") {
        if let Some(n) = parse_i32_attr(&v) {
            settings.curve_highlights = n.clamp(-50, 50) as i16;
        }
    }

    const HUE_KEYS: [&str; 6] = [
        "crs:HueAdjustmentRed",
        "crs:HueAdjustmentYellow",
        "crs:HueAdjustmentGreen",
        "crs:HueAdjustmentAqua",
        "crs:HueAdjustmentBlue",
        "crs:HueAdjustmentMagenta",
    ];
    const SAT_KEYS: [&str; 6] = [
        "crs:SaturationAdjustmentRed",
        "crs:SaturationAdjustmentYellow",
        "crs:SaturationAdjustmentGreen",
        "crs:SaturationAdjustmentAqua",
        "crs:SaturationAdjustmentBlue",
        "crs:SaturationAdjustmentMagenta",
    ];
    for i in 0..6 {
        if let Some(v) = get_xmp_prop(desc, HUE_KEYS[i]) {
            if let Some(n) = parse_i32_attr(&v) {
                settings.hsl_hue[i] = n.clamp(-60, 60) as i16;
            }
        }
        if let Some(v) = get_xmp_prop(desc, SAT_KEYS[i]) {
            if let Some(n) = parse_i32_attr(&v) {
                settings.hsl_sat[i] = n.clamp(-100, 100) as i16;
            }
        }
    }
    settings.clamp_all();

    let rating = get_xmp_prop(desc, "xmp:Rating")
        .and_then(|v| parse_i32_attr(&v))
        .unwrap_or(0)
        .clamp(0, 5) as u8;

    let color_label = get_xmp_prop(desc, "xmp:Label")
        .map(|v| ColorLabel::from_xmp(&v))
        .unwrap_or(ColorLabel::None);

    let flag = match get_xmp_prop(desc, "ls:PickFlag")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "picked" | "pick" | "1" => Flag::Picked,
        "rejected" | "reject" | "-1" => Flag::Rejected,
        _ => Flag::Unflagged,
    };

    let preset_label = get_xmp_prop(desc, "ls:Preset").filter(|s| !s.trim().is_empty());

    Ok(XmpSidecar {
        settings,
        rating,
        flag,
        color_label,
        preset_label,
    })
}
