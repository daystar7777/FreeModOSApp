//! Pure-Rust `no_std + alloc` PDF 1.4 multi-page generator (vector shapes, Bezier paths,
//! standard Base-14 typography, and zlib FlateDecode RGB raster images).
//!
//! All coordinates use PDF points (`1 pt = 1/72 inch`), with helper conversion from
//! top-down coordinates (`y_top`) to PDF bottom-up coordinates (`page_h - y_top`).

use alloc::{format, string::String, vec::Vec};

use crate::deflate::zlib_compress_heap;
use crate::img::RgbaImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFont {
    Helvetica,
    HelveticaBold,
    HelveticaOblique,
    Courier,
}

impl PdfFont {
    const fn pdf_name(self) -> &'static str {
        match self {
            Self::Helvetica => "/F1",
            Self::HelveticaBold => "/F2",
            Self::HelveticaOblique => "/F3",
            Self::Courier => "/F4",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl PdfColor {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
    pub const fn from_xrgb(px: u32) -> Self {
        Self {
            r: ((px >> 16) & 0xFF) as u8,
            g: ((px >> 8) & 0xFF) as u8,
            b: (px & 0xFF) as u8,
        }
    }
    fn fmt_rgb(self) -> String {
        let f = |v: u8| -> String {
            let milli = (v as u32 * 1000 + 127) / 255;
            format!("{}.{:03}", milli / 1000, milli % 1000)
        };
        format!("{} {} {}", f(self.r), f(self.g), f(self.b))
    }
}

fn fmt_tenth(val_tenths: i32) -> String {
    let neg = val_tenths < 0;
    let a = val_tenths.unsigned_abs();
    if neg {
        format!("-{}.{}", a / 10, a % 10)
    } else {
        format!("{}.{}", a / 10, a % 10)
    }
}

fn escape_pdf_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\n' | '\r' | '\t' => out.push(' '),
            c if (c as u32) >= 0x20 && (c as u32) <= 0x7E => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

struct PdfImageObj {
    name: String,
    width: u32,
    height: u32,
    zlib_rgb: Vec<u8>,
}

#[derive(Default)]
pub struct PdfPage {
    pub width_pt: i32,
    pub height_pt: i32,
    stream: String,
    images: Vec<PdfImageObj>,
}

impl PdfPage {
    /// Create a page with dimensions in points (e.g. A4 = `595 x 842`, 16:9 Slide = `960 x 540`).
    pub fn new(width_pt: i32, height_pt: i32) -> Self {
        Self {
            width_pt: width_pt.max(72),
            height_pt: height_pt.max(72),
            stream: String::with_capacity(1024),
            images: Vec::new(),
        }
    }

    pub fn a4() -> Self {
        Self::new(595, 842)
    }

    pub fn slide_16x9() -> Self {
        Self::new(960, 540)
    }

    /// Fill rectangle given top-down coordinates `(x, y_top, w, h)` in points.
    pub fn fill_rect(&mut self, x: i32, y_top: i32, w: i32, h: i32, color: PdfColor) {
        let y_bot = self.height_pt - y_top - h;
        self.stream.push_str(&format!(
            "{} rg {} {} {} {} re f\n",
            color.fmt_rgb(),
            x,
            y_bot,
            w,
            h
        ));
    }

    /// Stroke rectangle given top-down coordinates `(x, y_top, w, h)` in points.
    pub fn stroke_rect(
        &mut self,
        x: i32,
        y_top: i32,
        w: i32,
        h: i32,
        color: PdfColor,
        line_w_tenths: i32,
    ) {
        let y_bot = self.height_pt - y_top - h;
        self.stream.push_str(&format!(
            "{} RG {} w {} {} {} {} re S\n",
            color.fmt_rgb(),
            fmt_tenth(line_w_tenths.max(1)),
            x,
            y_bot,
            w,
            h
        ));
    }

    /// Draw a straight line segment in top-down coordinates.
    pub fn draw_line(
        &mut self,
        x1: i32,
        y1_top: i32,
        x2: i32,
        y2_top: i32,
        color: PdfColor,
        line_w_tenths: i32,
    ) {
        let y1 = self.height_pt - y1_top;
        let y2 = self.height_pt - y2_top;
        self.stream.push_str(&format!(
            "{} RG {} w {} {} m {} {} l S\n",
            color.fmt_rgb(),
            fmt_tenth(line_w_tenths.max(1)),
            x1,
            y1,
            x2,
            y2
        ));
    }

    /// Draw a cubic Bezier curve in top-down coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_bezier(
        &mut self,
        x0: i32,
        y0_top: i32,
        cx1: i32,
        cy1_top: i32,
        cx2: i32,
        cy2_top: i32,
        x3: i32,
        y3_top: i32,
        color: PdfColor,
        line_w_tenths: i32,
    ) {
        let h = self.height_pt;
        self.stream.push_str(&format!(
            "{} RG {} w {} {} m {} {} {} {} {} {} c S\n",
            color.fmt_rgb(),
            fmt_tenth(line_w_tenths.max(1)),
            x0,
            h - y0_top,
            cx1,
            h - cy1_top,
            cx2,
            h - cy2_top,
            x3,
            h - y3_top
        ));
    }

    /// Draw single-line text at top-down baseline `(x, y_top)` with Base-14 PDF font.
    pub fn draw_text(&mut self, x: i32, y_top: i32, size_pt: i32, font: PdfFont, color: PdfColor, text: &str) {
        let y = self.height_pt - y_top;
        self.stream.push_str(&format!(
            "BT {} {} Tf {} rg {} {} Td ({}) Tj ET\n",
            font.pdf_name(),
            size_pt.max(6),
            color.fmt_rgb(),
            x,
            y,
            escape_pdf_str(text)
        ));
    }

    /// Embed and draw an RGB raster image at top-down `(x, y_top, w, h)` using `/FlateDecode`.
    pub fn draw_image(&mut self, x: i32, y_top: i32, w: i32, h: i32, img: &RgbaImage) {
        let mut rgb = Vec::with_capacity(img.pixels.len() * 3);
        for &px in &img.pixels {
            let (r, g, b, a) = RgbaImage::unpack(px);
            // Composite transparent pixels over white paper background
            let alpha = a as u16;
            let inv = 255 - alpha;
            rgb.push(((r as u16 * alpha + 255 * inv) / 255) as u8);
            rgb.push(((g as u16 * alpha + 255 * inv) / 255) as u8);
            rgb.push(((b as u16 * alpha + 255 * inv) / 255) as u8);
        }
        let zlib_rgb = zlib_compress_heap(&rgb);
        let idx = self.images.len() + 1;
        let name = format!("Im{idx}");
        let y_bot = self.height_pt - y_top - h;
        self.stream.push_str(&format!(
            "q {} 0 0 {} {} {} cm /{} Do Q\n",
            w, h, x, y_bot, name
        ));
        self.images.push(PdfImageObj {
            name,
            width: img.width,
            height: img.height,
            zlib_rgb,
        });
    }
}

pub struct PdfDoc {
    pub title: String,
    pub author: String,
    pub pages: Vec<PdfPage>,
}

impl PdfDoc {
    pub fn new(title: &str) -> Self {
        Self {
            title: String::from(title),
            author: String::from("FreeModOS Studio"),
            pages: Vec::new(),
        }
    }

    pub fn add_page(&mut self, page: PdfPage) {
        self.pages.push(page);
    }

    /// Serialize to a valid PDF 1.4 byte stream with exact `xref` table & trailer.
    pub fn finish(self) -> Vec<u8> {
        let pages = if self.pages.is_empty() {
            alloc::vec![PdfPage::a4()]
        } else {
            self.pages
        };
        let mut out: Vec<u8> = Vec::with_capacity(4096);
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        // Fixed object IDs:
        // 1 = Catalog, 2 = Pages, 3..6 = 4 Base-14 Fonts, 7 = Info
        let mut objects: Vec<Vec<u8>> = Vec::new();
        objects.push(Vec::new()); // 1: placeholder Catalog
        objects.push(Vec::new()); // 2: placeholder Pages
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()); // 3
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec()); // 4
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique >>".to_vec()); // 5
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_vec()); // 6
        objects.push(
            format!(
                "<< /Title ({}) /Author ({}) /Producer (FreeModOS Studio PDF 1.4) >>",
                escape_pdf_str(&self.title),
                escape_pdf_str(&self.author)
            )
            .into_bytes(),
        ); // 7

        let mut page_ids: Vec<usize> = Vec::with_capacity(pages.len());
        for page in &pages {
            let mut xobj_entries = String::new();
            for im in &page.images {
                let im_id = objects.len() + 1;
                let mut obj = format!(
                    "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
                    im.width, im.height, im.zlib_rgb.len()
                )
                .into_bytes();
                obj.extend_from_slice(&im.zlib_rgb);
                obj.extend_from_slice(b"\nendstream");
                objects.push(obj);
                xobj_entries.push_str(&format!("/{} {} 0 R ", im.name, im_id));
            }

            let content_id = objects.len() + 1;
            let zstream = zlib_compress_heap(page.stream.as_bytes());
            let mut c_obj = format!(
                "<< /Filter /FlateDecode /Length {} >>\nstream\n",
                zstream.len()
            )
            .into_bytes();
            c_obj.extend_from_slice(&zstream);
            c_obj.extend_from_slice(b"\nendstream");
            objects.push(c_obj);

            let page_id = objects.len() + 1;
            let xobj_dict = if xobj_entries.is_empty() {
                String::new()
            } else {
                format!(" /XObject << {}>>", xobj_entries)
            };
            let p_obj = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >>{} >> /Contents {} 0 R >>",
                page.width_pt, page.height_pt, xobj_dict, content_id
            );
            objects.push(p_obj.into_bytes());
            page_ids.push(page_id);
        }

        objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        let kids: Vec<String> = page_ids.iter().map(|id| format!("{id} 0 R")).collect();
        objects[1] = format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            page_ids.len()
        )
        .into_bytes();

        let mut offsets: Vec<usize> = Vec::with_capacity(objects.len() + 1);
        offsets.push(0);
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_off = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for &off in &offsets[1..] {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{}\n%%EOF\n",
                objects.len() + 1,
                xref_off
            )
            .as_bytes(),
        );
        out
    }
}
