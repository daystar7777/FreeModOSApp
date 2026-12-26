//! PeriodicLab — Standard Real Exporters via `studio-io`:
//! - 118-Element Reference CSV (`/home/periodic_table.csv`)
//! - Stoichiometry Report Markdown (`/home/chemistry_calc.md`)
//! - A4 Chemistry Study Sheet PDF 1.4 (`/home/periodic_sheet.pdf`)

use alloc::{format, string::String, vec::Vec};
use studio_io::{PdfColor, PdfDoc, PdfFont, PdfPage, RgbaImage};

use crate::elements::{
    by_z, cos_milli, fmt_hundredths, fmt_milli, fmt_pct_bp, sin_milli, ColorMode, Element, ELEMENTS,
};
use crate::engine::PeriodicDoc;

pub const CSV_PATH: &str = "/home/periodic_table.csv";
pub const MD_PATH: &str = "/home/chemistry_calc.md";
pub const PDF_PATH: &str = "/home/periodic_sheet.pdf";

/// Render all 118 elements as RFC 4180 CSV with phase evaluated at `temp_k` Kelvin.
pub fn render_periodic_csv(temp_k: i32) -> String {
    let mut out = String::with_capacity(12_288);
    out.push_str(
        "Z,Symbol,Name_EN,Name_KO,AtomicMass_u,Category,Period,Group,Block,Electronegativity,Radius_pm,Melting_K,Boiling_K,Phase_At_Temp,Shells,ElectronConfig\n",
    );
    for el in &ELEMENTS {
        let eneg = if el.eneg_x100 > 0 {
            fmt_hundredths(el.eneg_x100 as u32)
        } else {
            String::new()
        };
        let rad = if el.radius_pm > 0 {
            format!("{}", el.radius_pm)
        } else {
            String::new()
        };
        let melt = if el.melt_k > 0 {
            format!("{}", el.melt_k)
        } else {
            String::new()
        };
        let boil = if el.boil_k > 0 {
            format!("{}", el.boil_k)
        } else {
            String::new()
        };
        let phase = el.phase_at(temp_k).name();
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},\"{}\",{}\n",
            el.z,
            el.symbol,
            el.name_en,
            el.name_ko,
            fmt_milli(el.mass_milli as u64),
            el.category.name(),
            el.period,
            el.group,
            el.block(),
            eneg,
            rad,
            melt,
            boil,
            phase,
            el.shells_csv(),
            el.config,
        ));
    }
    out
}

/// Render a detailed Stoichiometry & Element Reference Markdown report.
pub fn render_stoichiometry_md(doc: &PeriodicDoc) -> String {
    let el = doc.selected();
    let mut md = String::with_capacity(2048);
    md.push_str("# PeriodicLab Stoichiometry & Element Report\n\n");

    md.push_str("## Selected Element\n\n");
    md.push_str(&format!(
        "- **Element**: `#{} {}` — **{} ({})**\n",
        el.z, el.symbol, el.name_en, el.name_ko
    ));
    md.push_str(&format!(
        "- **Atomic Mass**: `{} u` (IUPAC standard)\n",
        fmt_milli(el.mass_milli as u64)
    ));
    md.push_str(&format!(
        "- **Family / Position**: {} (Period {}, Group {}, {}-block)\n",
        el.category.name(),
        el.period,
        el.group,
        el.block()
    ));
    md.push_str(&format!(
        "- **Electron Shells**: `{}` (Valence: `{}`)\n",
        el.shells_string(),
        el.valence_electrons()
    ));
    md.push_str(&format!("- **Electron Configuration**: `{}`\n", el.config));
    let eneg = if el.eneg_x100 > 0 {
        fmt_hundredths(el.eneg_x100 as u32)
    } else {
        String::from("N/A")
    };
    let rad = if el.radius_pm > 0 {
        format!("{} pm", el.radius_pm)
    } else {
        String::from("N/A")
    };
    let melt = if el.melt_k > 0 {
        format!("{} K", el.melt_k)
    } else {
        String::from("N/A")
    };
    let boil = if el.boil_k > 0 {
        format!("{} K", el.boil_k)
    } else {
        String::from("N/A")
    };
    md.push_str(&format!(
        "- **Electronegativity**: `{}` · **Atomic Radius**: `{}`\n",
        eneg, rad
    ));
    md.push_str(&format!(
        "- **Thermal Properties**: Melting `{}`, Boiling `{}`, Phase at `{} K`: **{}**\n\n",
        melt,
        boil,
        doc.temp_k,
        el.phase_at(doc.temp_k).name()
    ));

    md.push_str("## Molar Mass & Mass Composition Calculator\n\n");
    match &doc.formula_result {
        Ok(res) => {
            md.push_str(&format!("- **Formula**: `{}`\n", res.formula));
            md.push_str(&format!("- **Total Molar Mass**: **{}**\n", res.molar_mass_str()));
            md.push_str(&format!("- **Total Atoms**: `{}`\n", res.total_atoms));
            md.push_str(&format!(
                "- **Composition**: {}\n\n",
                res.composition_summary()
            ));
            md.push_str("| Z | Element | Atoms | Atomic Mass (u) | Subtotal (g/mol) | Mass % |\n");
            md.push_str("|---:|---|---:|---:|---:|---:|\n");
            for comp in &res.components {
                if let Some(ce) = by_z(comp.z) {
                    md.push_str(&format!(
                        "| {} | {} ({} / {}) | {} | {} | {} | {} |\n",
                        ce.z,
                        ce.symbol,
                        ce.name_en,
                        ce.name_ko,
                        comp.count,
                        fmt_milli(ce.mass_milli as u64),
                        fmt_milli(comp.subtotal_milli),
                        fmt_pct_bp(comp.pct_bp),
                    ));
                }
            }
        }
        Err(err) => {
            md.push_str(&format!(
                "- **Formula Input**: `{}`\n- **Status**: Error — {}\n",
                doc.formula_input, err
            ));
        }
    }

    md.push_str("\n---\n*Generated by PeriodicLab for FreeModOS (MIT License)*\n");
    md
}

/// Pure-integer rasterized 2D Bohr electron shell diagram for PDF embedding.
fn render_bohr_image(el: &Element) -> RgbaImage {
    let dim = 160u32;
    let bg = RgbaImage::pack(14, 22, 38, 255);
    let mut img = RgbaImage::new(dim, dim, bg).unwrap_or(RgbaImage {
        width: 1,
        height: 1,
        pixels: alloc::vec![bg],
    });
    if img.width < 16 {
        return img;
    }

    let cx = (dim / 2) as i32;
    let cy = (dim / 2) as i32;
    let accent = el.category.accent_rgb();
    let ar = ((accent >> 16) & 0xFF) as u8;
    let ag = ((accent >> 8) & 0xFF) as u8;
    let ab = (accent & 0xFF) as u8;

    let shell_n = el.shell_count().max(1);
    let min_r = 22i32;
    let max_r = 68i32;

    // Draw concentric rings (pure integer ring distance test)
    let ring_col = RgbaImage::pack(
        ((ar as u16 + 90) / 2) as u8,
        ((ag as u16 + 130) / 2) as u8,
        ((ab as u16 + 170) / 2) as u8,
        255,
    );
    let elec_col = RgbaImage::pack(56, 232, 255, 255);
    let elec_core = RgbaImage::pack(240, 252, 255, 255);

    for s in 0..shell_n {
        let r = if shell_n == 1 {
            42
        } else {
            min_r + ((max_r - min_r) * s as i32) / (shell_n as i32 - 1)
        };
        // Ring pixels
        let r_in_sq = (r - 1) * (r - 1);
        let r_out_sq = (r + 1) * (r + 1);
        for dy in -r - 1..=r + 1 {
            for dx in -r - 1..=r + 1 {
                let d2 = dx * dx + dy * dy;
                if d2 >= r_in_sq && d2 <= r_out_sq {
                    let px = cx + dx;
                    let py = cy + dy;
                    if px >= 0 && py >= 0 && px < dim as i32 && py < dim as i32 {
                        img.set(px as u32, py as u32, ring_col);
                    }
                }
            }
        }
    }

    // Glowing nucleus
    let nuc_outer = RgbaImage::pack(ar / 2, ag / 2, ab / 2, 255);
    let nuc_inner = RgbaImage::pack(ar, ag, ab, 255);
    draw_disk(&mut img, cx, cy, 14, nuc_outer);
    draw_disk(&mut img, cx, cy, 10, nuc_inner);

    // Electron dots on each occupied shell
    for s in 0..shell_n {
        let cnt = el.shells[s] as i32;
        if cnt <= 0 {
            continue;
        }
        let r = if shell_n == 1 {
            42
        } else {
            min_r + ((max_r - min_r) * s as i32) / (shell_n as i32 - 1)
        };
        let dot_r = if cnt <= 8 { 4 } else if cnt <= 18 { 3 } else { 2 };
        for k in 0..cnt {
            let deg = -90 + (k * 360) / cnt + (s as i32 * 17);
            let ex = cx + (r * cos_milli(deg)) / 1000;
            let ey = cy + (r * sin_milli(deg)) / 1000;
            draw_disk(&mut img, ex, ey, dot_r, elec_col);
            draw_disk(&mut img, ex, ey, (dot_r - 1).max(1), elec_core);
        }
    }

    img
}

fn draw_disk(img: &mut RgbaImage, cx: i32, cy: i32, r: i32, col: u32) {
    let r2 = r * r;
    for dy in -r..=r {
        for dx in -r..=r {
            if dx * dx + dy * dy <= r2 {
                let x = cx + dx;
                let y = cy + dy;
                if x >= 0 && y >= 0 && x < img.width as i32 && y < img.height as i32 {
                    img.set(x as u32, y as u32, col);
                }
            }
        }
    }
}

/// Render an A4 (595 x 842 pt) Chemistry Study Sheet PDF 1.4 via `studio_io::PdfDoc`.
/// All PDF strings are pure ASCII so Base-14 Helvetica/Courier render cleanly without `?`.
pub fn render_study_sheet_pdf(doc: &PeriodicDoc) -> Vec<u8> {
    let mut pdf = PdfDoc::new("PeriodicLab - Chemistry Study Sheet");
    pdf.author = String::from("PeriodicLab (FreeModOS)");
    let mut page = PdfPage::a4();

    let el = doc.selected();

    // Header Banner
    page.fill_rect(24, 24, 547, 56, PdfColor::rgb(17, 29, 49));
    page.fill_rect(24, 78, 547, 2, PdfColor::from_xrgb(el.category.accent_rgb()));
    page.draw_text(
        38,
        50,
        18,
        PdfFont::HelveticaBold,
        PdfColor::rgb(240, 246, 252),
        "PeriodicLab - 118-Element Chemistry Study Sheet",
    );
    page.draw_text(
        38,
        68,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(167, 186, 204),
        &format!(
            "Selected: #{} {} ({})  |  Color Map: {}  |  Temp: {} K",
            el.z,
            el.symbol,
            el.name_en,
            doc.color_mode.name(),
            doc.temp_k
        ),
    );

    // Mini 18-Column Color-Coded Periodic Table (y = 94..352)
    page.draw_text(
        28,
        104,
        11,
        PdfFont::HelveticaBold,
        PdfColor::rgb(24, 38, 60),
        "1. Periodic Table of the Elements (118 IUPAC Elements)",
    );

    let cell_w = 29;
    let cell_h = 22;
    let gap = 1;
    let ox = 28;
    let oy = 114;

    for item in &ELEMENTS {
        let (row, col) = item.grid_pos();
        let x = ox + col as i32 * (cell_w + gap);
        let y = if row < 7 {
            oy + row as i32 * (cell_h + gap)
        } else {
            oy + 7 * (cell_h + gap) + 10 + (row as i32 - 7) * (cell_h + gap)
        };
        let (bg_rgb, acc_rgb) = item.tile_colors(ColorMode::Family, doc.temp_k);
        let fill = if item.z == el.z {
            PdfColor::from_xrgb(acc_rgb)
        } else {
            PdfColor::from_xrgb(bg_rgb)
        };
        let border = if item.z == el.z {
            PdfColor::rgb(255, 215, 0)
        } else {
            PdfColor::from_xrgb(acc_rgb)
        };
        page.fill_rect(x, y, cell_w, cell_h, fill);
        page.stroke_rect(x, y, cell_w, cell_h, border, if item.z == el.z { 16 } else { 5 });
        let num_col = if item.z == el.z {
            PdfColor::rgb(15, 23, 42)
        } else {
            PdfColor::rgb(190, 210, 230)
        };
        let sym_col = if item.z == el.z {
            PdfColor::rgb(10, 16, 28)
        } else {
            PdfColor::rgb(245, 250, 255)
        };
        page.draw_text(x + 2, y + 7, 6, PdfFont::Helvetica, num_col, &format!("{}", item.z));
        page.draw_text(x + 6, y + 18, 9, PdfFont::HelveticaBold, sym_col, item.symbol);
    }

    // f-block labels on the left of rows 7 & 8
    let f_y = oy + 7 * (cell_h + gap) + 10;
    page.draw_text(
        ox + 4,
        f_y + 15,
        8,
        PdfFont::HelveticaBold,
        PdfColor::rgb(79, 70, 229),
        "57-71 Lanthanides",
    );
    page.draw_text(
        ox + 4,
        f_y + (cell_h + gap) + 15,
        8,
        PdfFont::HelveticaBold,
        PdfColor::rgb(217, 119, 6),
        "89-103 Actinides",
    );

    // Section 2: Selected Element Dossier + 2D Bohr Shell Diagram (y = 356..540)
    let sec2_y = 358;
    page.draw_text(
        28,
        sec2_y,
        11,
        PdfFont::HelveticaBold,
        PdfColor::rgb(24, 38, 60),
        &format!("2. Selected Element Dossier & 2D Bohr Model - #{} {} ({})", el.z, el.symbol, el.name_en),
    );
    page.fill_rect(28, sec2_y + 8, 539, 174, PdfColor::rgb(244, 247, 252));
    page.stroke_rect(28, sec2_y + 8, 539, 174, PdfColor::rgb(195, 208, 224), 8);

    // Embed crisp Bohr diagram image on the right of the card
    let bohr_img = render_bohr_image(el);
    page.draw_image(400, sec2_y + 16, 156, 156, &bohr_img);
    page.stroke_rect(400, sec2_y + 16, 156, 156, PdfColor::from_xrgb(el.category.accent_rgb()), 10);

    // Element tile badge
    page.fill_rect(42, sec2_y + 20, 68, 68, PdfColor::from_xrgb(el.category.tile_bg_rgb()));
    page.stroke_rect(42, sec2_y + 20, 68, 68, PdfColor::from_xrgb(el.category.accent_rgb()), 15);
    page.draw_text(48, sec2_y + 34, 10, PdfFont::Helvetica, PdfColor::rgb(200, 220, 240), &format!("{}", el.z));
    page.draw_text(52, sec2_y + 62, 24, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), el.symbol);
    page.draw_text(
        48,
        sec2_y + 80,
        8,
        PdfFont::Helvetica,
        PdfColor::rgb(180, 210, 240),
        &fmt_milli(el.mass_milli as u64),
    );

    // Properties text rows
    let info_x = 124;
    let eneg = if el.eneg_x100 > 0 {
        fmt_hundredths(el.eneg_x100 as u32)
    } else {
        String::from("N/A")
    };
    let rad = if el.radius_pm > 0 {
        format!("{} pm", el.radius_pm)
    } else {
        String::from("N/A")
    };
    let melt = if el.melt_k > 0 {
        format!("{} K", el.melt_k)
    } else {
        String::from("N/A")
    };
    let boil = if el.boil_k > 0 {
        format!("{} K", el.boil_k)
    } else {
        String::from("N/A")
    };
    let rows = [
        format!("Name: {} (Z = {})", el.name_en, el.z),
        format!("Atomic Mass: {} u", fmt_milli(el.mass_milli as u64)),
        format!("Family: {} (Period {}, Group {}, {}-block)", el.category.name(), el.period, el.group, el.block()),
        format!("Electron Shells: {} (Valence: {})", el.shells_string(), el.valence_electrons()),
        format!("Config: {}", el.config),
        format!("Electronegativity: {}   |   Radius: {}", eneg, rad),
        format!("Melting: {}   |   Boiling: {}   |   Phase @ {} K: {}", melt, boil, doc.temp_k, el.phase_at(doc.temp_k).name()),
    ];
    for (i, line) in rows.iter().enumerate() {
        let font = if i == 0 { PdfFont::HelveticaBold } else { PdfFont::Helvetica };
        let col = if i == 0 { PdfColor::rgb(15, 23, 42) } else { PdfColor::rgb(40, 56, 78) };
        page.draw_text(info_x, sec2_y + 32 + i as i32 * 20, 10, font, col, line);
    }

    // Section 3: Stoichiometry Molar Mass & Composition Calculator (y = 562..795)
    let sec3_y = 562;
    page.draw_text(
        28,
        sec3_y,
        11,
        PdfFont::HelveticaBold,
        PdfColor::rgb(24, 38, 60),
        "3. Stoichiometry Molar Mass & Composition Analysis",
    );
    page.fill_rect(28, sec3_y + 8, 539, 218, PdfColor::rgb(248, 250, 252));
    page.stroke_rect(28, sec3_y + 8, 539, 218, PdfColor::rgb(195, 208, 224), 8);

    match &doc.formula_result {
        Ok(res) => {
            page.draw_text(
                42,
                sec3_y + 30,
                14,
                PdfFont::HelveticaBold,
                PdfColor::rgb(15, 23, 42),
                &format!("Formula: {}   =   {}   ({} atoms)", res.formula, res.molar_mass_str(), res.total_atoms),
            );
            page.draw_text(
                42,
                sec3_y + 46,
                9,
                PdfFont::Courier,
                PdfColor::rgb(51, 65, 85),
                &res.composition_ascii(),
            );

            // Vector stacked mass-% bar
            let bar_x = 42;
            let bar_y = sec3_y + 56;
            let bar_w = 511;
            let bar_h = 16;
            let mut cur_x = bar_x;
            for (idx, comp) in res.components.iter().enumerate() {
                let seg_w = if idx + 1 == res.components.len() {
                    (bar_x + bar_w - cur_x).max(0)
                } else {
                    ((bar_w as u64 * comp.pct_bp as u64) / 10_000) as i32
                };
                if seg_w > 0 {
                    let col = by_z(comp.z)
                        .map(|e| PdfColor::from_xrgb(e.category.accent_rgb()))
                        .unwrap_or(PdfColor::rgb(59, 130, 246));
                    page.fill_rect(cur_x, bar_y, seg_w, bar_h, col);
                    cur_x += seg_w;
                }
            }
            page.stroke_rect(bar_x, bar_y, bar_w, bar_h, PdfColor::rgb(30, 41, 59), 6);

            // Table header
            let th_y = sec3_y + 92;
            page.fill_rect(42, th_y - 12, 511, 18, PdfColor::rgb(226, 232, 240));
            page.draw_text(48, th_y, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Element");
            page.draw_text(180, th_y, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Atoms");
            page.draw_text(250, th_y, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Atomic Mass (u)");
            page.draw_text(365, th_y, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Subtotal (g/mol)");
            page.draw_text(485, th_y, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), "Mass %");

            for (i, comp) in res.components.iter().take(6).enumerate() {
                let ry = th_y + 18 + i as i32 * 18;
                if let Some(ce) = by_z(comp.z) {
                    page.draw_text(
                        48,
                        ry,
                        9,
                        PdfFont::Helvetica,
                        PdfColor::rgb(30, 41, 59),
                        &format!("#{} {} - {}", ce.z, ce.symbol, ce.name_en),
                    );
                    page.draw_text(180, ry, 9, PdfFont::Courier, PdfColor::rgb(30, 41, 59), &format!("{}", comp.count));
                    page.draw_text(250, ry, 9, PdfFont::Courier, PdfColor::rgb(30, 41, 59), &fmt_milli(ce.mass_milli as u64));
                    page.draw_text(365, ry, 9, PdfFont::Courier, PdfColor::rgb(30, 41, 59), &fmt_milli(comp.subtotal_milli));
                    page.draw_text(485, ry, 9, PdfFont::HelveticaBold, PdfColor::rgb(15, 23, 42), &fmt_pct_bp(comp.pct_bp));
                }
            }
        }
        Err(err) => {
            page.draw_text(
                42,
                sec3_y + 36,
                11,
                PdfFont::Helvetica,
                PdfColor::rgb(185, 28, 28),
                &format!("Formula '{}' error: {}", doc.formula_input, err),
            );
        }
    }

    // Footer
    page.draw_line(28, 804, 567, 804, PdfColor::rgb(203, 213, 225), 6);
    page.draw_text(
        28,
        820,
        8,
        PdfFont::Helvetica,
        PdfColor::rgb(100, 116, 139),
        "Generated by PeriodicLab for FreeModOS (MIT License) | Pure-Integer IUPAC Chemistry Engine",
    );

    pdf.add_page(page);
    pdf.finish()
}
