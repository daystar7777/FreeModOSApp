//! CiteVault — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! academic reference manager & BibTeX/RIS citation workstation (Zotero / JabRef style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod bib;
mod citation;
mod engine;
mod export;
mod layout;
mod model;
mod ris;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::{format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use gui_core::Rect;
    use studio_io::{FsBackend, MemoryFs};

    use crate::bib::{parse_bibtex, serialize_bibtex};
    use crate::citation::{
        format_apa7, format_chicago, format_citation, format_ieee, format_latex_cite, format_mla9,
        format_nature,
    };
    use crate::engine::{CiteDocument, MAX_UNDO};
    use crate::export::{
        render_bibliography_markdown, render_bibliography_pdf, DEFAULT_BIB_PATH, DEFAULT_MD_PATH,
        DEFAULT_PDF_PATH, DEFAULT_RIS_PATH,
    };
    use crate::layout::{self, TITLEBAR_H, WIN_H, WIN_W};
    use crate::model::{
        CitationStyle, Collection, EntryType, FocusField, InspectorTab, ReadStatus, SortOrder,
        SourceFormat,
    };
    use crate::ris::{parse_ris, serialize_ris};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, merge_semantic_log, schema_json, COMMANDS,
        NID_ADD_ENTRY, NID_APP_CTL, NID_AUTO_CITEKEY, NID_CLEAR_FILTERS, NID_CLEAR_NOTES,
        NID_CLEAR_SEARCH, NID_COL_BASE, NID_COPY_BIB, NID_COPY_CITE, NID_COPY_LATEX, NID_COPY_RIS,
        NID_CYCLE_COL, NID_CYCLE_STATUS, NID_CYCLE_TYPE, NID_DEL_ENTRY, NID_DUP_ENTRY,
        NID_EDIT_DOI, NID_EDIT_NOTES, NID_EDIT_TAGS, NID_EDIT_TITLE, NID_EDIT_YEAR, NID_EXPORT_BIB,
        NID_EXPORT_MD, NID_EXPORT_PDF, NID_EXPORT_RIS, NID_IMPORT_FILE, NID_PAPER_LIST,
        NID_PAPER_ROW_BASE, NID_PATH_INPUT, NID_REDO, NID_RELOAD_DEMO, NID_SEARCH_INPUT,
        NID_SORT_BASE, NID_SOURCE_BIB, NID_SOURCE_RIS, NID_STATUS_FILTER_BASE, NID_STYLE_BASE,
        NID_TAB_CITE, NID_TAB_EDIT, NID_TAB_NOTES, NID_TAG_SLOT_BASE, NID_TOGGLE_STAR, NID_UNDO,
    };

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
    }

    fn assert_tree_strict_invariants(doc: &CiteDocument) -> (usize, usize) {
        let tree = build_semantic_tree(doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(
            tree.len() <= app_semantic::MAX_NODES,
            "tree length {} exceeds MAX_NODES {}",
            tree.len(),
            app_semantic::MAX_NODES
        );
        assert_eq!(tree.find(NID_APP_CTL).unwrap().label, "CiteVault Control");
        assert_eq!(tree.find(NID_PAPER_LIST).unwrap().role, Role::ScrollArea);
        let mut ids = BTreeSet::new();
        let mut interactive = 0usize;
        let nodes = tree.nodes();
        for n in nodes {
            assert!(ids.insert(n.id), "duplicate id {}", n.id);
            if n.id == NID_APP_CTL {
                assert_eq!(n.rect, layout::APP_CONTROL_RECT);
            } else {
                assert!(
                    n.rect.top >= TITLEBAR_H,
                    "node {} ('{}') overlaps titlebar: {:?}",
                    n.id,
                    n.label,
                    n.rect
                );
            }
            if (n.states & ST_INTERACTIVE) != 0 {
                interactive += 1;
            }
        }
        // Strict O(N^2) pairwise non-overlap proof across ALL nodes
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                assert!(
                    !rects_overlap(nodes[i].rect, nodes[j].rect),
                    "overlap between node {} ('{}', {:?}) and node {} ('{}', {:?})",
                    nodes[i].id,
                    nodes[i].label,
                    nodes[i].rect,
                    nodes[j].id,
                    nodes[j].label,
                    nodes[j].rect
                );
            }
        }
        (tree.len(), interactive)
    }

    #[test]
    fn showcase_initializes_8_landmark_cs_ai_papers_with_rich_metadata() {
        let doc = CiteDocument::new();
        assert_eq!(doc.entries.len(), 8);
        assert_eq!(doc.filtered_indices.len(), 8);
        assert_eq!(doc.citation_style, CitationStyle::Apa7);
        assert_eq!(doc.inspector_tab, InspectorTab::Citation);

        // Selected paper on startup is Attention Is All You Need
        let sel = doc.selected_entry().expect("selected entry");
        assert_eq!(sel.citekey, "vaswani2017attention");
        assert_eq!(sel.year, 2017);
        assert!(sel.starred);

        // Verify all 8 landmark citekeys exist
        let keys: BTreeSet<&str> = doc.entries.iter().map(|e| e.citekey.as_str()).collect();
        for expected in [
            "vaswani2017attention",
            "klein2009sel4",
            "jung2018rustbelt",
            "nist2024mldsa",
            "jumper2021alphafold",
            "hipp2020sqlite",
            "ongaro2014raft",
            "bayer1972btree",
        ] {
            assert!(keys.contains(expected), "missing landmark paper {expected}");
        }

        // All 4 BibTeX/RIS entry types are represented in the default library
        let types: BTreeSet<&str> = doc
            .entries
            .iter()
            .map(|e| e.entry_type.bib_type())
            .collect();
        assert_eq!(types.len(), 4);

        // Popular tags populated
        assert!(!doc.popular_tags.is_empty());
    }

    #[test]
    fn bibtex_parser_and_serializer_roundtrip_nested_braces_quotes_and_all_types() {
        let raw_bib = r#"
% Leading comment line
@string{neurips = "Advances in {NeurIPS} Systems"}
@comment{This block should be ignored completely.}

@inproceedings{vaswani2017attention,
  author = "Vaswani, Ashish and Shazeer, Noam and Parmar, Niki",
  title = {{Attention} Is All You {Need}: A {Self-Attention} Study},
  booktitle = neurips # " (Main Track)",
  year = 2017,
  volume = {30},
  pages = {5998--6008},
  doi = "10.48550/arXiv.1706.03762",
  url = {https://arxiv.org/abs/1706.03762},
  keywords = {transformers, attention, nlp},
  abstract = {Multiline
    abstract with {nested {braces}} preserved cleanly.}
}

@article{jung2018rustbelt,
  author = {Jung, Ralf and Dreyer, Derek},
  title = {{RustBelt}: Securing the Foundations of {Rust}},
  journal = {Proc. ACM Program. Lang.},
  year = {2018},
  volume = {2},
  pages = {66:1-66:34},
  doi = {10.1145/3158154}
}

@book{knuth1997taocp,
  author = {Knuth, Donald E.},
  title = {The Art of Computer Programming},
  publisher = {Addison-Wesley},
  year = {1997},
  volume = {1},
  pages = {1-650}
}

@misc{nist2024mldsa,
  author = {{NIST} and Ducas, Leo},
  title = {Module-Lattice-Based Digital Signature Standard ({ML-DSA})},
  howpublished = {NIST FIPS 204},
  year = 2024,
  doi = {10.6028/NIST.FIPS.204}
}
"#;
        let parsed = parse_bibtex(raw_bib, 1);
        assert_eq!(parsed.len(), 4);

        assert_eq!(parsed[0].entry_type, EntryType::InProceedings);
        assert_eq!(parsed[0].citekey, "vaswani2017attention");
        assert_eq!(
            parsed[0].title,
            "{Attention} Is All You {Need}: A {Self-Attention} Study"
        );
        assert_eq!(
            parsed[0].display_title(),
            "Attention Is All You Need: A Self-Attention Study"
        );
        assert_eq!(parsed[0].venue, "Advances in {NeurIPS} Systems (Main Track)");
        assert_eq!(parsed[0].year, 2017);
        assert_eq!(parsed[0].pages, "5998-6008");
        assert!(parsed[0].abstract_text.contains("{nested {braces}}"));
        assert_eq!(parsed[0].tags, vec!["transformers", "attention", "nlp"]);

        assert_eq!(parsed[1].entry_type, EntryType::Article);
        assert_eq!(parsed[2].entry_type, EntryType::Book);
        assert_eq!(parsed[3].entry_type, EntryType::Misc);

        // Full showcase library round-trip
        let doc = CiteDocument::new();
        let bib_text = serialize_bibtex(&doc.entries);
        let reparsed = parse_bibtex(&bib_text, 100);
        assert_eq!(reparsed.len(), doc.entries.len());
        for (orig, back) in doc.entries.iter().zip(reparsed.iter()) {
            assert_eq!(orig.entry_type, back.entry_type);
            assert_eq!(orig.citekey, back.citekey);
            assert_eq!(orig.title, back.title);
            assert_eq!(orig.authors, back.authors);
            assert_eq!(orig.venue, back.venue);
            assert_eq!(orig.year, back.year);
            assert_eq!(orig.volume, back.volume);
            assert_eq!(orig.pages, back.pages);
            assert_eq!(orig.doi, back.doi);
            assert_eq!(orig.url, back.url);
            assert_eq!(orig.abstract_text, back.abstract_text);
            assert_eq!(orig.tags, back.tags);
            assert_eq!(orig.notes, back.notes);
        }
    }

    #[test]
    fn ris_parser_and_serializer_roundtrip_all_fields_and_types() {
        let raw_ris = "\
TY  - CONF
ID  - vaswani2017attention
AU  - Vaswani, Ashish
AU  - Shazeer, Noam
TI  - Attention Is All You Need
JO  - NeurIPS
PY  - 2017///
VL  - 30
SP  - 5998
EP  - 6008
DO  - 10.48550/arXiv.1706.03762
UR  - https://arxiv.org/abs/1706.03762
KW  - transformers
KW  - attention
AB  - Self-attention sequence transduction.
N1  - Landmark architecture.
ER  -

TY  - BOOK
ID  - hipp2020sqlite
AU  - Hipp, D. Richard
TI  - SQLite Architecture
JO  - SQLite Monograph
PY  - 2020
SP  - 1
EP  - 42
ER  -
";
        let parsed = parse_ris(raw_ris, 1);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].entry_type, EntryType::InProceedings);
        assert_eq!(parsed[0].citekey, "vaswani2017attention");
        assert_eq!(parsed[0].authors, "Vaswani, Ashish and Shazeer, Noam");
        assert_eq!(parsed[0].year, 2017);
        assert_eq!(parsed[0].volume, "30");
        assert_eq!(parsed[0].pages, "5998-6008");
        assert_eq!(parsed[0].doi, "10.48550/arXiv.1706.03762");
        assert_eq!(parsed[0].tags, vec!["transformers", "attention"]);
        assert_eq!(parsed[0].notes, "Landmark architecture.");
        assert_eq!(parsed[1].entry_type, EntryType::Book);
        assert_eq!(parsed[1].pages, "1-42");

        // Full 8-paper showcase RIS round-trip
        let doc = CiteDocument::new();
        let ris_text = serialize_ris(&doc.entries);
        assert!(ris_text.contains("TY  - CONF"));
        assert!(ris_text.contains("TY  - JOUR"));
        assert!(ris_text.contains("TY  - BOOK"));
        assert!(ris_text.contains("TY  - GEN"));
        assert!(ris_text.contains("ER  -"));

        let reparsed = parse_ris(&ris_text, 200);
        assert_eq!(reparsed.len(), doc.entries.len());
        for (orig, back) in doc.entries.iter().zip(reparsed.iter()) {
            assert_eq!(orig.entry_type, back.entry_type);
            assert_eq!(orig.citekey, back.citekey);
            assert_eq!(orig.display_title(), back.title);
            assert_eq!(orig.display_venue(), back.venue);
            assert_eq!(orig.year, back.year);
            assert_eq!(orig.volume, back.volume);
            assert_eq!(orig.pages, back.pages);
            assert_eq!(orig.doi, back.doi);
            assert_eq!(orig.url, back.url);
            assert_eq!(orig.tags, back.tags);
            assert_eq!(orig.abstract_text, back.abstract_text);
            assert_eq!(orig.notes, back.notes);
        }
    }

    #[test]
    fn all_five_academic_citation_formatters_and_latex_cite() {
        let doc = CiteDocument::new();
        let vaswani = &doc.entries[0]; // multi-author inproceedings
        let raft = &doc.entries[6]; // two-author inproceedings
        let sqlite = &doc.entries[5]; // single-author book
        let nature_paper = &doc.entries[4]; // multi-author journal article

        // 1. APA 7th
        let apa = format_apa7(vaswani);
        assert_eq!(
            apa,
            "Vaswani, A., et al. (2017). Attention Is All You Need. NeurIPS, 30, 5998-6008. https://doi.org/10.48550/arXiv.1706.03762"
        );
        let apa_two = format_apa7(raft);
        assert!(apa_two.starts_with("Ongaro, D., & Ousterhout, J. (2014)."));
        assert!(!apa_two.contains('{'), "TeX braces must be stripped in formatted citations");

        // 2. IEEE
        let ieee = format_ieee(vaswani, 1);
        assert!(ieee.starts_with(
            "[1] A. Vaswani et al., \"Attention Is All You Need,\" in NeurIPS, vol. 30, pp. 5998-6008, 2017."
        ));
        assert!(ieee.contains("doi: 10.48550/arXiv.1706.03762."));
        let ieee_book = format_ieee(sqlite, 3);
        assert!(ieee_book.starts_with("[3] D. R. Hipp, SQLite:"));

        // 3. MLA 9th
        let mla = format_mla9(vaswani);
        assert!(mla.starts_with("Vaswani, Ashish, et al. \"Attention Is All You Need.\" NeurIPS, vol. 30, 2017, pp. 5998-6008."));
        assert!(mla.contains("https://doi.org/10.48550/arXiv.1706.03762."));

        // 4. Chicago
        let chi = format_chicago(vaswani);
        assert!(chi.starts_with("Vaswani, Ashish, et al. 2017. \"Attention Is All You Need.\" NeurIPS 30: 5998-6008."));

        // 5. Nature
        let nat = format_nature(nature_paper);
        assert!(nat.starts_with(
            "Jumper, J. et al. Highly Accurate Protein Structure Prediction with AlphaFold. Nature 596, 583-589 (2021)."
        ));

        // Dispatch covers all 5 enum variants distinctly
        let mut distinct = BTreeSet::new();
        for style in CitationStyle::ALL {
            let s = format_citation(vaswani, style, 1);
            assert!(!s.is_empty());
            distinct.insert(s);
        }
        assert_eq!(distinct.len(), 5);

        // LaTeX \cite{key}
        assert_eq!(format_latex_cite(vaswani), "\\cite{vaswani2017attention}");
    }

    #[test]
    fn search_collections_status_tags_sorting_and_crud_with_24_level_undo_redo() {
        let mut doc = CiteDocument::new();

        // Collections
        doc.set_collection(Collection::AiLlms);
        assert_eq!(doc.filtered_indices.len(), 2);
        doc.set_collection(Collection::Security);
        assert_eq!(doc.filtered_indices.len(), 2);
        doc.set_collection(Collection::OsSystems);
        assert_eq!(doc.filtered_indices.len(), 4);
        doc.set_collection(Collection::Starred);
        assert_eq!(doc.filtered_indices.len(), 5);
        doc.clear_all_filters();
        assert_eq!(doc.filtered_indices.len(), 8);

        // Reading status filter
        doc.set_status_filter(Some(ReadStatus::Unread));
        assert_eq!(doc.filtered_indices.len(), 2);
        doc.set_status_filter(Some(ReadStatus::Reading));
        assert_eq!(doc.filtered_indices.len(), 2);
        doc.set_status_filter(Some(ReadStatus::Done));
        assert_eq!(doc.filtered_indices.len(), 4);
        doc.set_status_filter(None);

        // Search by DOI, year, author, tag
        doc.set_search_query("10.1038/s41586");
        assert_eq!(doc.filtered_indices.len(), 1);
        assert_eq!(doc.selected_entry().unwrap().citekey, "jumper2021alphafold");

        doc.set_search_query("1972 bayer");
        assert_eq!(doc.filtered_indices.len(), 1);
        assert_eq!(doc.selected_entry().unwrap().citekey, "bayer1972btree");

        doc.set_search_query("");
        assert_eq!(doc.filtered_indices.len(), 8);

        // Sorting
        doc.set_sort_order(SortOrder::YearDesc);
        assert_eq!(doc.visible_entry_at(0).unwrap().year, 2024);
        assert_eq!(doc.visible_entry_at(7).unwrap().year, 1972);

        doc.set_sort_order(SortOrder::AuthorAsc);
        assert_eq!(doc.visible_entry_at(0).unwrap().citekey, "bayer1972btree");
        assert_eq!(doc.visible_entry_at(7).unwrap().citekey, "vaswani2017attention");

        doc.set_sort_order(SortOrder::TitleAsc);
        assert_eq!(doc.visible_entry_at(0).unwrap().citekey, "vaswani2017attention");

        // CRUD: Add, Edit, Star, Status, Notes, Duplicate, Delete
        let added_id = doc.add_new_entry();
        assert_eq!(doc.entries.len(), 9);
        assert_eq!(doc.selected_id, Some(added_id));
        assert!(doc.update_selected_field(FocusField::EditTitle, "Zero-Copy Microkernel IPC"));
        assert!(doc.update_selected_field(FocusField::EditNotes, "Check ring buffer lock-free proof."));
        assert!(doc.toggle_star_selected());
        assert!(doc.cycle_status_selected());
        assert_eq!(doc.selected_entry().unwrap().status, ReadStatus::Reading);
        assert!(doc.selected_entry().unwrap().starred);

        assert!(doc.duplicate_selected());
        assert_eq!(doc.entries.len(), 10);
        assert!(doc.delete_selected());
        assert_eq!(doc.entries.len(), 9);

        // Undo / Redo restores deleted entry
        assert!(doc.undo());
        assert_eq!(doc.entries.len(), 10);
        assert!(doc.redo());
        assert_eq!(doc.entries.len(), 9);

        // 24-level Undo stack cap verification
        for i in 0..(MAX_UNDO + 6) {
            doc.update_selected_field(FocusField::EditNotes, &format!("Revision {i}"));
        }
        assert_eq!(doc.undo_depth(), MAX_UNDO);
        let mut undone = 0usize;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert_eq!(doc.redo_depth(), MAX_UNDO);
    }

    #[test]
    fn memory_fs_exports_bib_ris_markdown_and_multipage_a4_pdf_plus_imports() {
        let mut doc = CiteDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Export BibTeX -> /home/references.bib
        let bib_bytes = doc.export_bibtex_to_fs(&mut fs).expect("export bib");
        assert!(bib_bytes > 800);
        let bib_raw = fs.read_file(DEFAULT_BIB_PATH, 1024 * 1024).unwrap();
        let bib_str = core::str::from_utf8(&bib_raw).unwrap();
        assert!(bib_str.contains("@inproceedings{vaswani2017attention,"));
        assert!(bib_str.contains("@article{jung2018rustbelt,"));
        assert!(bib_str.contains("@book{hipp2020sqlite,"));
        assert!(bib_str.contains("@misc{nist2024mldsa,"));

        // 2. Export RIS -> /home/references.ris
        let ris_bytes = doc.export_ris_to_fs(&mut fs).expect("export ris");
        assert!(ris_bytes > 800);
        let ris_raw = fs.read_file(DEFAULT_RIS_PATH, 1024 * 1024).unwrap();
        let ris_str = core::str::from_utf8(&ris_raw).unwrap();
        assert!(ris_str.contains("TY  - CONF"));
        assert!(ris_str.contains("DO  - 10.48550/arXiv.1706.03762"));
        assert!(ris_str.contains("ER  -"));

        // 3. Export Formatted Bibliography Markdown -> /home/bibliography.md
        doc.set_citation_style(CitationStyle::Ieee);
        let md_bytes = doc.export_markdown_to_fs(&mut fs).expect("export md");
        assert!(md_bytes > 500);
        let md_raw = fs.read_file(DEFAULT_MD_PATH, 1024 * 1024).unwrap();
        let md_str = core::str::from_utf8(&md_raw).unwrap();
        assert!(md_str.contains("# CiteVault Academic Bibliography"));
        assert!(md_str.contains("**Citation Style**: IEEE"));
        assert!(md_str.contains("[1] "));
        assert!(md_str.contains("\\cite{vaswani2017attention}"));

        // 4. Export Printable A4 Bibliography PDF 1.4 -> /home/bibliography.pdf
        let pdf_bytes = doc.export_pdf_to_fs(&mut fs).expect("export pdf");
        assert!(pdf_bytes > 1000);
        let pdf_raw = fs.read_file(DEFAULT_PDF_PATH, 1024 * 1024).unwrap();
        assert!(pdf_raw.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_raw.ends_with(b"%%EOF\n"));
        let pdf_lossy = String::from_utf8_lossy(&pdf_raw);
        assert!(pdf_lossy.contains("/MediaBox [0 0 595 842]"), "must be A4 page size");
        assert!(pdf_lossy.contains("xref"));

        // Multi-page PDF stress test (18 entries should produce >= 2 pages)
        let mut many_entries = doc.entries.clone();
        for k in 0..10 {
            let mut c = doc.entries[k % 8].clone();
            c.id = 100 + k as u32;
            c.citekey = format!("extra{k}");
            many_entries.push(c);
        }
        let refs: Vec<&crate::model::PaperEntry> = many_entries.iter().collect();
        let multi_pdf = render_bibliography_pdf(&refs, CitationStyle::Apa7, Collection::All);
        assert!(multi_pdf.starts_with(b"%PDF-1.4\n"));
        assert!(multi_pdf.ends_with(b"%%EOF\n"));
        let multi_str = String::from_utf8_lossy(&multi_pdf);
        assert!(multi_str.contains("/Count 2") || multi_str.contains("/Count 3"));

        // Markdown renderer smoke test
        let md_apa = render_bibliography_markdown(&refs[..2], CitationStyle::Apa7, Collection::All);
        assert!(md_apa.contains("1. "));

        // 5. Import .bib and .ris from /home
        fs.insert_file(
            "/home/incoming.bib",
            b"@article{lamport1978time,\n  author = {Lamport, Leslie},\n  title = {Time, Clocks, and the Ordering of Events in a Distributed System},\n  journal = {Communications of the ACM},\n  year = {1978},\n  volume = {21},\n  pages = {558-565},\n  doi = {10.1145/359545.359563}\n}\n",
        );
        doc.file_path = String::from("/home/incoming.bib");
        let n_bib = doc.import_from_fs(&fs).expect("import bib");
        assert_eq!(n_bib, 1);
        assert_eq!(doc.entries.len(), 9);
        assert!(doc.entries.iter().any(|e| e.citekey == "lamport1978time"));

        fs.insert_file(
            "/home/incoming.ris",
            b"TY  - CONF\nID  - dean2004mapreduce\nAU  - Dean, Jeffrey\nAU  - Ghemawat, Sanjay\nTI  - MapReduce: Simplified Data Processing on Large Clusters\nJO  - OSDI\nPY  - 2004\nSP  - 137\nEP  - 150\nER  -\n",
        );
        doc.file_path = String::from("/home/incoming.ris");
        let n_ris = doc.import_from_fs(&fs).expect("import ris");
        assert_eq!(n_ris, 1);
        assert_eq!(doc.entries.len(), 10);
        assert!(doc.entries.iter().any(|e| e.citekey == "dean2004mapreduce"));
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_end_to_end_actions() {
        let mut doc = CiteDocument::new();
        let mut fs = MemoryFs::new();

        // Check all 3 tabs for strict bounds, node count <= 96, interactive 35..=80, ZERO overlap
        for tab in [InspectorTab::Citation, InspectorTab::Edit, InspectorTab::Notes] {
            doc.inspector_tab = tab;
            let (total, interactive) = assert_tree_strict_invariants(&doc);
            assert!(
                (35..=80).contains(&interactive),
                "tab {:?}: interactive count {} outside 35..=80",
                tab,
                interactive
            );
            assert!(total <= 96);
        }

        // Back to Citation tab and verify every major semantic action mutates visible state
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_CITE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Citation);

        // Switch citation style through all 5 styles
        for i in 0..5u32 {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_STYLE_BASE + i, SemanticAction::Invoke),
                SemanticOutcome::Ok
            );
            assert_eq!(doc.citation_style, CitationStyle::from_index(i as usize));
        }

        // Toggle source preview BibTeX <-> RIS
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SOURCE_RIS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.source_format, SourceFormat::Ris);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SOURCE_BIB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.source_format, SourceFormat::BibTex);

        // Copy citation and \cite{key}
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COPY_CITE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(!doc.last_copied.is_empty());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COPY_LATEX, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.last_copied, "\\cite{vaswani2017attention}");

        // Sidebar filters, search, sort, row select
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COL_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.collection, Collection::AiLlms);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STATUS_FILTER_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.status_filter, Some(ReadStatus::Done));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAG_SLOT_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(doc.tag_filter.is_some());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_FILTERS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 8);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SEARCH_INPUT, SemanticAction::SetValue("sel4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_SEARCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 8);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SORT_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sort_order, SortOrder::AuthorAsc);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAPER_ROW_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );

        // Star, status, type, collection toggles
        let before_star = doc.selected_entry().unwrap().starred;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_STAR, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.selected_entry().unwrap().starred, before_star);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_TYPE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CYCLE_COL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Edit tab & Notes tab semantic actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_EDIT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_TITLE, SemanticAction::SetValue("Updated Paper Title")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_YEAR, SemanticAction::SetValue("2025")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_DOI, SemanticAction::SetValue("10.1000/test.doi")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_TAGS, SemanticAction::SetValue("kernel, rust")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_AUTO_CITEKEY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COPY_BIB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.last_copied.contains("Updated Paper Title"));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TAB_NOTES, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_NOTES, SemanticAction::SetValue("Important finding.")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().notes, "Important finding.");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_COPY_RIS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.last_copied.contains("TY  - "));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_NOTES, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.selected_entry().unwrap().notes.is_empty());

        // Add, Duplicate, Delete, Undo, Redo, Export all 4 formats, Import
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ADD_ENTRY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 9);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DUP_ENTRY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 10);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_DEL_ENTRY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 9);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 10);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 9);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PATH_INPUT, SemanticAction::SetValue(DEFAULT_BIB_PATH)),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_BIB, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_RIS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_MD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_IMPORT_FILE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 8);

        // Verify hit_ui matches button centers cleanly across all tabs
        for tab in [InspectorTab::Citation, InspectorTab::Edit, InspectorTab::Notes] {
            doc.inspector_tab = tab;
            assert!(layout::hit_ui(12, 42, 8, 6, tab).is_some());
            assert!(layout::hit_ui(20, 104, 8, 6, tab).is_some());
            assert!(layout::hit_ui(240, 160, 8, 6, tab).is_some());
            assert!(layout::hit_ui(600, 86, 8, 6, tab).is_some());
            assert_tree_strict_invariants(&doc);
        }

        // Empty search result tree still valid and zero-overlap
        doc.set_search_query("nonexistent_xyz_paper_9999");
        assert_eq!(doc.filtered_indices.len(), 0);
        assert_tree_strict_invariants(&doc);
    }

    #[test]
    fn bibtex_unbalanced_braces_and_parenthesized_entries_are_handled_safely() {
        let paren_bib = "@article(shannon1948math,\n  author = {Shannon, Claude E.},\n  title = {A Mathematical Theory of Communication},\n  journal = {Bell System Technical Journal},\n  year = 1948,\n  volume = 27,\n  pages = {379--423}\n)\n";
        let mut entries = parse_bibtex(paren_bib, 1);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].citekey, "shannon1948math");
        assert_eq!(entries[0].year, 1948);
        assert_eq!(entries[0].pages, "379-423");

        // Introduce an unbalanced brace in notes and verify serialized output still parses cleanly
        entries[0].notes = String::from("Formula {a + b without closing brace");
        let serialized = serialize_bibtex(&entries);
        let reparsed = parse_bibtex(&serialized, 10);
        assert_eq!(reparsed.len(), 1);
        assert_eq!(reparsed[0].citekey, "shannon1948math");
        assert_eq!(reparsed[0].title, "A Mathematical Theory of Communication");
    }

    #[test]
    fn ris_single_page_missing_er_and_author_name_edge_cases() {
        let ris_eof = "TY  - JOUR\nAU  - Turing, Alan Mathison\nTI  - On Computable Numbers\nJO  - Proc. LMS\nPY  - 1936\nSP  - 230\n";
        let parsed = parse_ris(ris_eof, 1);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].entry_type, EntryType::Article);
        assert_eq!(parsed[0].pages, "230");
        assert_eq!(parsed[0].citekey, "turing1936computable");

        let apa = format_apa7(&parsed[0]);
        assert!(apa.starts_with("Turing, A. M. (1936). On Computable Numbers. Proc. LMS, 230."));
        let ieee = format_ieee(&parsed[0], 2);
        assert!(ieee.starts_with("[2] A. M. Turing, \"On Computable Numbers,\" Proc. LMS, pp. 230, 1936."));
    }

    #[test]
    fn author_splitting_respects_braced_org_names_and_scroll_bounds() {
        let parts = crate::model::split_authors(
            "{National Institute of Standards and Technology} and Ducas, Leo",
        );
        assert_eq!(parts.len(), 2);
        let org = crate::model::parse_author_name(&parts[0]);
        assert!(org.is_org);
        assert_eq!(org.family, "National Institute of Standards and Technology");

        let mut doc = CiteDocument::new();
        for _ in 0..6 {
            doc.add_new_entry();
        }
        assert_eq!(doc.entries.len(), 14);
        assert!(doc.scroll_list(100));
        assert_eq!(doc.list_scroll, 14 - layout::VISIBLE_PAPER_ROWS);
        assert!(doc.scroll_list(-100));
        assert_eq!(doc.list_scroll, 0);
        assert!(!doc.scroll_list(-1));
    }

    #[test]
    fn clipboard_copy_populates_pending_clipboard_and_reports_exact_semantic_counts() {
        let mut doc = CiteDocument::new();
        let (cite_total, cite_interactive) = assert_tree_strict_invariants(&doc);
        assert_eq!(cite_total, 66);
        assert_eq!(cite_interactive, 61);

        doc.inspector_tab = InspectorTab::Edit;
        let (edit_total, edit_interactive) = assert_tree_strict_invariants(&doc);
        assert_eq!(edit_total, 69);
        assert_eq!(edit_interactive, 67);

        doc.inspector_tab = InspectorTab::Notes;
        let (notes_total, notes_interactive) = assert_tree_strict_invariants(&doc);
        assert_eq!(notes_total, 62);
        assert_eq!(notes_interactive, 58);

        let copied_cite = doc.copy_formatted_citation().expect("copy citation");
        assert!(copied_cite.contains("Vaswani"));
        assert_eq!(doc.pending_clipboard.as_deref(), Some(copied_cite.as_str()));

        let copied_tex = doc.copy_latex_cite().expect("copy latex");
        assert_eq!(copied_tex, "\\cite{vaswani2017attention}");
        assert_eq!(doc.pending_clipboard.as_deref(), Some("\\cite{vaswani2017attention}"));
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => return Err(format!("control byte {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = CiteDocument::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("style ieee")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.citation_style, CitationStyle::Ieee);

        // Adjust on Style button & Year textbox & Paper List ScrollArea
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STYLE_BASE, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.citation_style, CitationStyle::Chicago);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAPER_LIST, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        let after_inc = doc.selected_id;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAPER_LIST, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_ne!(doc.selected_id, after_inc);

        // Add extra entries to exercise Scroll on NID_PAPER_LIST
        for i in 0..4 {
            assert_eq!(
                handle_semantic_act(
                    &mut doc,
                    &mut fs,
                    NID_APP_CTL,
                    SemanticAction::Command(&format!("add title=\"Kernel Study {i}\" authors=\"Ada Lovelace\" year=2025"))
                ),
                SemanticOutcome::Ok
            );
        }
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAPER_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAPER_LIST, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert!(doc.list_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("scroll top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 0);

        // Adjust year field directly
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EDIT_YEAR, SemanticAction::Adjust("-3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().year, 2022);

        // Full command surface: search, collection, filter.*, sort, select, tab, source, edit,
        // star, status.set, type.set, assign, citekey.auto, notes.clear, copy, duplicate, delete,
        // undo, redo, path, export, import, import.bib, reload, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("collection ai")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.collection, Collection::AiLlms);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("filter.status done")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.status_filter, Some(ReadStatus::Done));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("filter.tag transformers")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tag_filter.as_deref(), Some("transformers"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("filter.clear")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("search vaswani")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices.len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("search")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("sort author")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.sort_order, SortOrder::AuthorAsc);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("select vaswani2017attention")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().citekey, "vaswani2017attention");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("tab edit")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.inspector_tab, InspectorTab::Edit);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("source ris")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.source_format, SourceFormat::Ris);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("edit notes \"Reviewed theorem 1\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().notes, "Reviewed theorem 1");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("notes.clear")),
            SemanticOutcome::Ok
        );
        assert!(doc.selected_entry().unwrap().notes.is_empty());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("star off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.selected_entry().unwrap().starred);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status.set reading")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().status, ReadStatus::Reading);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("type.set article")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().entry_type, EntryType::Article);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("assign security")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_entry().unwrap().collection, Collection::Security);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("citekey.auto")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("copy latex")),
            SemanticOutcome::Ok
        );
        assert!(doc.last_copied.starts_with("\\cite{"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("duplicate")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("delete")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("undo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("redo")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("path /home/v3_refs.bib")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export bib")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export ris")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export md")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("export pdf")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("import /home/v3_refs.bib")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("import.bib @article{turing1950mind, author={Turing, Alan}, title={Computing Machinery and Intelligence}, journal={Mind}, year={1950}}")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.entries.iter().any(|e| e.citekey == "turing1950mind"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("reload")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.entries.len(), 8);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Cmds:"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        for bad in ["", "unknown", "collection mars", "sort random", "tab bogus", "style vancouver", "source yaml", "export docx"] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        assert_tree_strict_invariants(&doc);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = CiteDocument::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        let mut log = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("citevault"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            15,
            Some(SemanticAction::SetValue("style nature")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        let domain = core::mem::replace(&mut doc.sem_log, log);
        merge_semantic_log(&mut doc.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.citation_style, CitationStyle::Nature);
        assert!(doc.sem_log.entries().iter().any(|e| e.kind == LogKind::Cmd));
        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = CiteDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"citevault\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&CiteDocument::new())"
        );
    }
}
