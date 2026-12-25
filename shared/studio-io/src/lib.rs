//! Shared MIT-licensed `no_std + alloc` foundation library for FreeModOS Creative & Office Studio apps.
//!
//! All compressors, parsers, and encoders are strictly **heap-allocated** (<1 KiB stack frame)
//! so they run safely inside FreeModOS's 64 KiB bare-metal user stack while producing
//! standards-compliant ZIP, OOXML, XML, PNG, BMP, PPM, and PDF 1.4 outputs verified against
//! Photoshop, Microsoft Office, LibreOffice, browsers, and Python industry parsers.
#![cfg_attr(target_os = "none", no_std)]

extern crate alloc;

pub mod deflate;
pub mod fs;
pub mod img;
pub mod pdf;
pub mod xml;
pub mod zip;

pub use deflate::{adler32, crc32, deflate_raw_heap, inflate_raw, zlib_compress_heap, zlib_decompress};
pub use fs::{parent_dir, DiskFile, FsBackend};
#[cfg(target_os = "none")]
pub use fs::NativeFs;
#[cfg(not(target_os = "none"))]
pub use fs::MemoryFs;
pub use img::{decode_bmp, decode_image, decode_jpeg, decode_png, decode_ppm, encode_bmp, encode_png, encode_ppm, RgbaImage};
pub use pdf::{PdfColor, PdfDoc, PdfFont, PdfPage};
pub use xml::{escape_xml, local_name, parse_xml, XmlElem, XmlNode, XmlWriter};
pub use zip::{parse_zip, write_zip, zip_find, ZipEntry, ZipMethod};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflate_zlib_zip_roundtrip_and_crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);

        let payload = b"FreeModOS Studio OOXML test payload! ".repeat(80);
        let z = zlib_compress_heap(&payload);
        let back = zlib_decompress(&z, 1024 * 1024).unwrap();
        assert_eq!(back, payload);

        let zip_bytes = write_zip(&[
            ("[Content_Types].xml", b"<Types/>", ZipMethod::Deflate),
            ("word/document.xml", &payload, ZipMethod::Auto),
            ("tiny.txt", b"hi", ZipMethod::Store),
        ]);
        let entries = parse_zip(&zip_bytes).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(zip_find(&entries, "word/document.xml").unwrap(), payload.as_slice());
        assert_eq!(zip_find(&entries, "/TINY.TXT").unwrap(), b"hi");
    }

    #[test]
    fn xml_parser_and_writer_handle_ooxml_namespaces_entities_and_korean() {
        let mut w = XmlWriter::with_decl();
        w.open("w:document", &[("xmlns:w", "http://schemas.openxmlformats.org/wordprocessingml/2006/main")]);
        w.open("w:body", &[]);
        w.open("w:p", &[]);
        w.open("w:r", &[]);
        w.elem_text("w:t", &[("xml:space", "preserve")], "Hello & <한글> \"OOXML\"");
        w.close("w:r");
        w.close("w:p");
        w.close("w:body");
        w.close("w:document");
        let xml_str = w.finish();

        let root = parse_xml(&xml_str).unwrap();
        assert_eq!(root.local(), "document");
        let body = root.child("body").unwrap();
        let p = body.child("p").unwrap();
        let t = p.child("r").unwrap().child("t").unwrap();
        assert_eq!(t.attr("space"), Some("preserve"));
        assert_eq!(t.text_content(), "Hello & <한글> \"OOXML\"");
    }

    #[test]
    fn png_bmp_ppm_roundtrip_and_pdf_generation() {
        let mut img = RgbaImage::new(24, 16, RgbaImage::pack(20, 40, 80, 255)).unwrap();
        img.set(3, 5, RgbaImage::pack(250, 120, 30, 180));
        img.set(23, 15, RgbaImage::pack(10, 220, 140, 255));

        let png = encode_png(&img);
        let dec_png = decode_image(&png).unwrap();
        assert_eq!(dec_png, img);

        let bmp = encode_bmp(&img);
        let dec_bmp = decode_image(&bmp).unwrap();
        assert_eq!(dec_bmp.width, 24);
        assert_eq!(dec_bmp.height, 16);
        assert_eq!(dec_bmp.get(23, 15), RgbaImage::pack(10, 220, 140, 255));

        let ppm = encode_ppm(&img);
        let dec_ppm = decode_image(&ppm).unwrap();
        assert_eq!(dec_ppm.get(23, 15), RgbaImage::pack(10, 220, 140, 255));

        let mut doc = PdfDoc::new("Studio PDF Test");
        let mut p1 = PdfPage::a4();
        p1.fill_rect(40, 40, 515, 48, PdfColor::rgb(30, 64, 175));
        p1.draw_text(56, 70, 18, PdfFont::HelveticaBold, PdfColor::rgb(255, 255, 255), "FreeModOS Studio");
        p1.draw_bezier(40, 120, 120, 100, 200, 160, 280, 120, PdfColor::rgb(16, 185, 129), 20);
        p1.draw_image(40, 180, 120, 80, &img);
        doc.add_page(p1);
        let pdf_bytes = doc.finish();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
    }
}
