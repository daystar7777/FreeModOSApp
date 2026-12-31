//! UpGet — 100% Original MIT-licensed Native FreeModOS Official Upstream App Installer & Runtime Manager.
//!
//! Dual-mode binary:
//! - Headless CLI (`list`, `info`, `install`, `verify`, `launch`, `remove`)
//! - Native `uitk` Dark-Glass Studio GUI (`900x600`, full OS-Native Semantic UI)

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod archive;
mod aside_unpack;
mod catalog;
mod engine;
mod layout;
#[cfg(target_os = "none")]
mod ops;
mod semantic;
mod sevenz;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
fn entry_main(args: &[u8]) -> i32 {
    match engine::parse_cli_args(args) {
        engine::CliCommand::Gui { preselect } => ui::run_gui(preselect),
        cli => ops::run_cli(cli),
    }
}

#[cfg(target_os = "none")]
userlib::entry!(entry_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::UpgetState::new(None);
        println!("{}", semantic::schema_json(&st));
    }
}

#[cfg(test)]
mod tests {
    use crate::archive::test_builders::{build_crx3, build_targz, build_zip};
    use crate::archive::{
        extract_crx3_streaming, extract_targz_streaming, extract_zip_streaming,
        sanitize_archive_path, validate_magic, ExtractLimits, MemorySink, Sha256, SliceReader,
    };
    use crate::aside_unpack::BufferedSliceReader;
    use crate::catalog::{
        catalog_to_json, category_count, find_recipe, Category, PackageKind, TierFilter, RECIPES,
        RECIPE_COUNT,
    };
    use crate::engine::{
        build_egolite_omaha4_request, calc_pct, format_bytes_human, format_meta_line_with,
        format_sidebar_subtitle, middle_ellipsis_with, parse_cli_args, parse_default_recipe_slot,
        parse_omaha4_response, parse_recipe_json_id, read_embedded_default_slot, tail_fit_with,
        truncate_ellipsis_with, wrap_words_to_width_with, CliCommand, InstalledRecord, UpgetState,
        SLOT_LEN,
    };
    use crate::sevenz::test_builders::build_copy_7z;
    use crate::sevenz::{extract_copy_7z_at, find_embedded_7z_offset};
    use lzma_rust2::Read as LzmaRead;
    use crate::layout::{WIN_H, WIN_W};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, SemanticEffect, COMMANDS,
        NID_APP_CTL, NID_CAT_BASE, NID_CONSENT_CHECKBOX, NID_INSTALL_DEP, NID_INSTALL_LOCAL,
        NID_INSTALL_OFFICIAL, NID_LIST_CONTAINER, NID_LIST_ROW_BASE, NID_SEARCH_INPUT,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use std::fs;
    use std::path::Path;

    #[test]
    fn catalog_has_exact_64_valid_https_recipes_and_valid_sha256_pins() {
        assert_eq!(RECIPES.len(), 64);
        assert_eq!(RECIPE_COUNT, 64);
        assert_eq!(category_count(Category::All), 64);
        assert_eq!(category_count(Category::LlmAi), 10);
        assert_eq!(category_count(Category::Dev3d), 25);
        assert_eq!(category_count(Category::Creator), 18);
        assert_eq!(category_count(Category::Browsers), 8);
        assert_eq!(category_count(Category::Runtimes), 3);
        assert_eq!(Category::Dev3d.label(), "Dev/Tools");
        assert!(
            core::mem::size_of::<UpgetState>() < 2048,
            "UpgetState must stay small on 64 KiB bare-metal stack (got {}B)",
            core::mem::size_of::<UpgetState>()
        );
        let mut seen = std::collections::HashSet::new();
        for r in &RECIPES {
            assert!(seen.insert(r.id), "duplicate recipe id {}", r.id);
            assert!(r.id.starts_with("up-"), "recipe id must start with up-: {}", r.id);
            assert!(r.url.starts_with("https://"), "must use HTTPS: {}", r.url);
            assert!(!r.publisher.is_empty());
            assert!(!r.license.is_empty());
            assert!(!r.entry.is_empty());
            assert!(!r.cache_filename.is_empty());
            if !r.sha256.is_empty() {
                assert_eq!(
                    r.sha256.len(),
                    64,
                    "pinned sha256 for {} must be exact 64 hex chars",
                    r.id
                );
                assert!(
                    r.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                    "pinned sha256 for {} must be lowercase hex",
                    r.id
                );
            }
            if !r.secondary_sha256.is_empty() {
                assert_eq!(r.secondary_sha256.len(), 64);
                assert!(r.secondary_url.starts_with("https://"));
            }
            for &dep in r.deps {
                assert!(find_recipe(dep).is_some(), "missing dependency {dep} for {}", r.id);
            }
        }
        // Existing core recipes preserved
        assert!(find_recipe("up-vscode").is_some());
        assert!(find_recipe("up-runtime-python").is_some());
        assert!(find_recipe("up-runtime-mesa").is_some());
        assert!(find_recipe("up-aside").is_some());
        assert!(find_recipe("up-egolite").is_some());
        assert!(!find_recipe("up-runtime-python").unwrap().secondary_url.is_empty());

        // All 18 Creator recipes present and categorized under Category::Creator
        for id in [
            "up-ffmpeg",
            "up-obs",
            "up-losslesscut",
            "up-handbrake",
            "up-shotcut",
            "up-vlc",
            "up-audacity",
            "up-krita",
            "up-inkscape",
            "up-tiled",
            "up-ldtk",
            "up-blockbench",
            "up-pixelorama",
            "up-tic80",
            "up-love2d",
            "up-musescore",
            "up-kicad",
            "up-gimp",
        ] {
            let r = find_recipe(id).unwrap_or_else(|| panic!("missing creator recipe {id}"));
            assert_eq!(r.category, Category::Creator);
        }

        // All 11 v0.5.0 Dev/Tools recipes present with pinned SHA-256
        for id in [
            "up-keepassxc",
            "up-dbeaver",
            "up-bruno",
            "up-7zip",
            "up-notepadpp",
            "up-sumatrapdf",
            "up-libreoffice",
            "up-obsidian",
            "up-anki",
            "up-git",
            "up-qbittorrent",
        ] {
            let r = find_recipe(id).unwrap_or_else(|| panic!("missing dev/tools recipe {id}"));
            assert_eq!(r.category, Category::Dev3d);
            assert_eq!(r.sha256.len(), 64, "recipe {id} must pin official 64-hex SHA-256");
        }
        assert_eq!(
            find_recipe("up-musescore").unwrap().sha256.len(),
            64,
            "up-musescore must pin official 64-hex SHA-256"
        );

        // All 12 new v0.6.0 global open-source recipes present with exact category & 64-hex SHA-256
        for (id, expected_cat) in [
            ("up-bitwarden", Category::Dev3d),
            ("up-brave", Category::Browsers),
            ("up-thunderbird", Category::Browsers),
            ("up-localsend", Category::Dev3d),
            ("up-syncthing", Category::Dev3d),
            ("up-onlyoffice", Category::Dev3d),
            ("up-logseq", Category::Dev3d),
            ("up-joplin", Category::Dev3d),
            ("up-zotero", Category::Dev3d),
            ("up-gnucash", Category::Dev3d),
            ("up-kicad", Category::Creator),
            ("up-gimp", Category::Creator),
        ] {
            let r = find_recipe(id).unwrap_or_else(|| panic!("missing v0.6.0 recipe {id}"));
            assert_eq!(r.category, expected_cat, "wrong category for {id}");
            assert_eq!(r.sha256.len(), 64, "v0.6.0 recipe {id} must pin official 64-hex SHA-256");
        }

        // Validate 7z magic guard
        assert!(validate_magic(PackageKind::SevenZ, &crate::sevenz::SEVENZ_MAGIC).is_ok());
        assert!(validate_magic(PackageKind::SevenZ, b"PK\x03\x04bad").is_err());
    }

    #[test]
    fn sevenz_embedded_copy_extract_and_omaha4_json_parser_work() {
        // 1. Build a Copy-only 7z archive wrapped inside a fake PE installer (like Ego Lite)
        let sz_blob = build_copy_7z(
            &["Chrome-bin", "Chrome-bin/0.6.6.28"],
            &[
                ("Chrome-bin/ego.exe", b"MZ\x90\x00Ego Lite binary"),
                ("Chrome-bin/0.6.6.28/ego-browser.exe", b"MZ\x90\x00ego-browser CLI"),
            ],
        );
        let mut fake_pe = vec![b'M', b'Z'];
        fake_pe.resize(4096, 0xCC);
        fake_pe.extend_from_slice(&sz_blob);
        fake_pe.extend_from_slice(b"TRAILING_CERT_BYTES");

        let mut pe_reader = SliceReader::new(&fake_pe);
        let off = find_embedded_7z_offset(&mut pe_reader).expect("find embedded 7z");
        assert_eq!(off, 4096);

        let mut sink = MemorySink::new();
        let rep = extract_copy_7z_at(
            &mut pe_reader,
            off,
            Some("Chrome-bin/"),
            &mut sink,
            ExtractLimits::default(),
            |_, _, _| {},
        )
        .expect("extract copy 7z");
        assert_eq!(rep.files_extracted, 2);
        assert_eq!(sink.get_file("ego.exe").unwrap(), b"MZ\x90\x00Ego Lite binary");
        assert_eq!(
            sink.get_file("0.6.6.28/ego-browser.exe").unwrap(),
            b"MZ\x90\x00ego-browser CLI"
        );

        // 2. BufferedSliceReader streaming sanity test
        let mut br = BufferedSliceReader::new(SliceReader::new(&fake_pe), 4096, 6, 4096);
        let mut magic = [0u8; 6];
        br.read_exact(&mut magic).expect("read 7z magic");
        assert_eq!(magic, crate::sevenz::SEVENZ_MAGIC);

        // 3. Omaha4 real Citro Labs response JSON parsing
        assert!(build_egolite_omaha4_request().contains("{712B23BF-E734-4038-BE42-D5736B6D9570}"));
        let sample = ")]}'\n{\"response\":{\"protocol\":\"4.0\",\"apps\":[{\"updatecheck\":{\"status\":\"ok\",\"nextversion\":\"0.6.6.28\",\"pipelines\":[{\"operations\":[{\"type\":\"download\",\"out\":{\"sha256\":\"db7cc6dff38119521cb9294009d7cd5c14a4bf0657c1a796a5fdb99b3a982548\"},\"urls\":[{\"url\":\"https://d1klwchks1nojq.cloudfront.net/ego.crx3?a=1\\u0026b=2\"}]}]}]}}]}}";
        let target = parse_omaha4_response(sample).expect("parse omaha4");
        assert_eq!(target.version, "0.6.6.28");
        assert_eq!(target.url, "https://d1klwchks1nojq.cloudfront.net/ego.crx3?a=1&b=2");
        assert_eq!(
            target.sha256,
            "db7cc6dff38119521cb9294009d7cd5c14a4bf0657c1a796a5fdb99b3a982548"
        );
    }

    #[test]
    fn all_recipes_fit_sys_spawn_limit_and_kernel_sandbox_whitelist() {
        use crate::engine::{ASIDE_APP_DIR, EGOLITE_APP_DIR, UPSTREAM_ROOT};
        assert_eq!(ASIDE_APP_DIR, "/home/AppData/Local/Aside/Application");
        assert!(
            EGOLITE_APP_DIR.starts_with("/home/AppData/Local/Programs/"),
            "EGOLITE_APP_DIR must stay inside kernel restricted_path_allowed() whitelist: {EGOLITE_APP_DIR}"
        );
        for r in &RECIPES {
            let target = if r.id == "up-aside" {
                format!("{ASIDE_APP_DIR}/Aside.exe")
            } else if r.id == "up-egolite" {
                format!("{EGOLITE_APP_DIR}/ego.exe")
            } else {
                format!("{UPSTREAM_ROOT}/{}/{}", r.id, r.entry)
            };
            let full_len = target.len() + 1 + r.default_args.len();
            assert!(
                full_len < 400,
                "recipe {} default cmdline too close to 512B SYS_SPAWN limit ({}B)",
                r.id,
                full_len
            );
        }
    }

    #[test]
    fn embedded_default_recipe_slot_and_recipe_json_parsing() {
        let slot = read_embedded_default_slot();
        assert_eq!(slot.len(), SLOT_LEN);
        assert_eq!(parse_default_recipe_slot(&slot).as_deref(), Some("upget"));

        let mut patched = [0u8; SLOT_LEN];
        let s = b"UPGET_DEFAULT_ID:up-codex-cli";
        patched[..s.len()].copy_from_slice(s);
        assert_eq!(parse_default_recipe_slot(&patched).as_deref(), Some("up-codex-cli"));

        let st = UpgetState::new(Some("up-codex-cli"));
        assert_eq!(st.selected_recipe().id, "up-codex-cli");
        assert_eq!(st.launched_default_id, "up-codex-cli");

        let rj = r#"{"id": "up-blender", "version": "4.3.2"}"#;
        assert_eq!(parse_recipe_json_id(rj).as_deref(), Some("up-blender"));
    }

    #[test]
    fn cli_parser_supports_dual_mode_and_strips_launcher_flags() {
        assert_eq!(parse_cli_args(b""), CliCommand::Gui { preselect: None });
        assert_eq!(parse_cli_args(b"markers=1 gui=1"), CliCommand::Gui { preselect: None });
        assert_eq!(parse_cli_args(b"list"), CliCommand::List { json: false });
        assert_eq!(parse_cli_args(b"list --json"), CliCommand::List { json: true });
        assert_eq!(
            parse_cli_args(b"info up-runtime-python"),
            CliCommand::Info {
                id: String::from("up-runtime-python")
            }
        );
        assert_eq!(
            parse_cli_args(b"install up-runtime-python --accept-license"),
            CliCommand::Install {
                id: String::from("up-runtime-python"),
                accept_license: true,
                local_path: None,
            }
        );
        assert_eq!(
            parse_cli_args(b"install up-spine --accept-license --local /home/Downloads/SpineSetup.exe"),
            CliCommand::Install {
                id: String::from("up-spine"),
                accept_license: true,
                local_path: Some(String::from("/home/Downloads/SpineSetup.exe")),
            }
        );
        assert_eq!(
            parse_cli_args(b"launch up-runtime-python --version"),
            CliCommand::Launch {
                id: String::from("up-runtime-python"),
                extra_args: vec![String::from("--version")],
            }
        );
        assert_eq!(
            parse_cli_args(b"verify up-runtime-python"),
            CliCommand::Verify {
                id: String::from("up-runtime-python")
            }
        );
        assert_eq!(
            parse_cli_args(b"remove up-runtime-python"),
            CliCommand::Remove {
                id: String::from("up-runtime-python")
            }
        );
    }

    #[test]
    fn streaming_zip_and_targz_extraction_with_security_and_sha256_guards() {
        // 1. NIST SHA-256 vector
        let mut sha = Sha256::new();
        sha.update(b"abc");
        assert_eq!(
            sha.finalize_hex(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        // 2. Path traversal / zip-slip guards
        assert!(sanitize_archive_path("../evil.exe").is_err());
        assert!(sanitize_archive_path("dir/../../escape.dll").is_err());
        assert!(sanitize_archive_path("/etc/passwd").is_err());
        assert!(sanitize_archive_path("C:\\Windows\\cmd.exe").is_err());
        assert!(sanitize_archive_path("bad\0name.txt").is_err());
        assert_eq!(
            sanitize_archive_path("./bin/python.exe").unwrap().as_deref(),
            Some("bin/python.exe")
        );

        // 3. Streaming ZIP (Store + Deflate) round-trip
        let zip_bytes = build_zip(&[
            ("bin/hello.txt", b"Hello from Store ZIP entry!", false),
            (
                "nested/readme.md",
                b"UpGet streaming Deflate ZIP test payload repeated repeated repeated 1234567890!",
                true,
            ),
        ]);
        assert!(validate_magic(PackageKind::Zip, &zip_bytes).is_ok());
        let mut zr = SliceReader::new(&zip_bytes);
        let mut zsink = MemorySink::new();
        let zrep = extract_zip_streaming(&mut zr, &mut zsink, ExtractLimits::default(), |_, _, _| {})
            .expect("zip extract");
        assert_eq!(zrep.files_extracted, 2);
        assert_eq!(zsink.get_file("bin/hello.txt").unwrap(), b"Hello from Store ZIP entry!");
        assert_eq!(
            zsink.get_file("nested/readme.md").unwrap(),
            b"UpGet streaming Deflate ZIP test payload repeated repeated repeated 1234567890!"
        );

        // 4. ZIP-slip rejection inside archive
        let evil_zip = build_zip(&[("../pwn.txt", b"nope", false)]);
        let mut er = SliceReader::new(&evil_zip);
        let mut esink = MemorySink::new();
        assert!(extract_zip_streaming(&mut er, &mut esink, ExtractLimits::default(), |_, _, _| {}).is_err());

        // 5. ZIP-bomb size cap enforcement
        let big = vec![b'A'; 128 * 1024];
        let bomb_zip = build_zip(&[("bomb.bin", &big, true)]);
        let mut br = SliceReader::new(&bomb_zip);
        let mut bsink = MemorySink::new();
        let tight = ExtractLimits {
            max_entries: 16,
            max_entry_bytes: 16 * 1024,
            max_total_bytes: 16 * 1024,
        };
        assert!(extract_zip_streaming(&mut br, &mut bsink, tight, |_, _, _| {}).is_err());

        // 6. Streaming TAR.GZ round-trip
        let tgz_bytes = build_targz(&[
            ("package/cli.js", b"console.log('upget-targz-ok');\n"),
            ("package/LICENSE", b"MIT License\n"),
        ]);
        assert!(validate_magic(PackageKind::TarGz, &tgz_bytes).is_ok());
        let mut tr = SliceReader::new(&tgz_bytes);
        let mut tsink = MemorySink::new();
        let trep = extract_targz_streaming(&mut tr, &mut tsink, ExtractLimits::default(), |_, _| {})
            .expect("targz extract");
        assert_eq!(trep.files_extracted, 2);
        assert_eq!(
            tsink.get_file("package/cli.js").unwrap(),
            b"console.log('upget-targz-ok');\n"
        );
    }

    #[test]
    fn semantic_tree_is_valid_and_interactive_controls_work() {
        let mut st = UpgetState::new(None);
        let tree = build_semantic_tree(&st);
        tree.assert_valid(WIN_W, WIN_H);
        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            tree.len() >= 40 && tree.len() <= 96,
            "expected 40..=96 semantic nodes, got {}",
            tree.len()
        );
        assert!(
            interactive >= 30,
            "expected >=30 interactive controls, got {}",
            interactive
        );

        // Toggle category to LLM/AI, then Creator (tab 3)
        let (out, eff) = handle_semantic_act(&mut st, NID_CAT_BASE + 1, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::None);
        assert_eq!(st.category, Category::LlmAi);

        let (out, eff) = handle_semantic_act(&mut st, NID_CAT_BASE + 2, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::None);
        assert_eq!(st.category, Category::Dev3d);
        assert_eq!(st.filtered_indices().len(), 25);

        let (out, eff) = handle_semantic_act(&mut st, NID_CAT_BASE + 3, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::None);
        assert_eq!(st.category, Category::Creator);
        assert_eq!(st.filtered_indices().len(), 18);
        assert_eq!(st.selected_recipe().id, "up-ffmpeg");

        let (out, eff) = handle_semantic_act(&mut st, NID_CAT_BASE + 4, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::None);
        assert_eq!(st.category, Category::Browsers);
        assert_eq!(st.filtered_indices().len(), 8);

        // Search for blender and verify dependency check
        let (out, _) = handle_semantic_act(&mut st, NID_CAT_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut st, NID_SEARCH_INPUT, SemanticAction::SetValue("blender"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.selected_recipe().id, "up-blender");
        assert_eq!(st.missing_dependency(), Some("up-runtime-mesa"));

        let (out, eff) = handle_semantic_act(&mut st, NID_INSTALL_DEP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(
            eff,
            SemanticEffect::InstallDependency {
                dep_id: String::from("up-runtime-mesa")
            }
        );

        // Install blocked until consent checked
        let (out, eff) = handle_semantic_act(&mut st, NID_INSTALL_OFFICIAL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eff, SemanticEffect::None);

        // Check consent then trigger install
        let (out, _) = handle_semantic_act(&mut st, NID_CONSENT_CHECKBOX, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(st.consent_checked());

        let (out, eff) = handle_semantic_act(&mut st, NID_INSTALL_OFFICIAL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(
            eff,
            SemanticEffect::InstallOfficial {
                id: String::from("up-blender")
            }
        );

        let (out, eff) = handle_semantic_act(&mut st, NID_INSTALL_LOCAL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert!(matches!(eff, SemanticEffect::InstallLocal { .. }));

        // Select row 0
        let (out, _) = handle_semantic_act(&mut st, NID_LIST_ROW_BASE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);

        // Manifest roundtrip + integer helpers
        let rec = InstalledRecord {
            id: String::from("up-runtime-python"),
            version: String::from("3.12.9"),
            sha256: String::from("615861fb801e8b04c847598db4e1e46e4b046295017caa37cb5486dde72b5865"),
            files: 42,
            bytes: 11_098_289,
            entry: String::from("python.exe"),
            source_url: String::from("https://www.python.org/ftp/python/3.12.9/python-3.12.9-embed-amd64.zip"),
        };
        let parsed = InstalledRecord::parse_json(&rec.to_json()).expect("parse manifest");
        assert_eq!(parsed, rec);
        assert_eq!(calc_pct(50, 200), 25);
        assert_eq!(format_bytes_human(11_098_289), "10.5 MiB");
        assert!(TierFilter::Verified.matches(crate::catalog::CompatTier::Verified));
    }

    #[test]
    fn writes_v06_interop_catalog_and_extraction_proof() {
        let dir = Path::new("/tmp/fmos_interop_v06/upget");
        fs::create_dir_all(dir).expect("create interop dir");

        // 1. Write full 64-recipe official catalog JSON
        let catalog_json = catalog_to_json();
        fs::write(dir.join("recipes_catalog.json"), catalog_json.as_bytes())
            .expect("write recipes_catalog.json");

        // 2. Run live ZIP + CRX3 + TAR.GZ streaming extraction + SHA-256 verification and record proof
        let zip_blob = build_zip(&[
            ("runtime/python.txt", b"Python 3.12.9 embeddable test payload\n", true),
            ("runtime/uv.txt", b"uv 0.14.0 test payload\n", false),
        ]);
        let mut zsha = Sha256::new();
        zsha.update(&zip_blob);
        let zhex = zsha.finalize_hex();
        let mut zr = SliceReader::new(&zip_blob);
        let mut zsink = MemorySink::new();
        let zrep = extract_zip_streaming(&mut zr, &mut zsink, ExtractLimits::default(), |_, _, _| {})
            .expect("interop zip");

        let crx_blob = build_crx3(&[("mini_installer.exe", b"MZ\x90\x00Aside CRX3 streaming payload\n", true)]);
        assert!(validate_magic(PackageKind::Crx3, &crx_blob).is_ok());
        assert!(validate_magic(PackageKind::Crx3, b"PK\x03\x04bad").is_err());
        let mut csha = Sha256::new();
        csha.update(&crx_blob);
        let chex = csha.finalize_hex();
        let mut cr = SliceReader::new(&crx_blob);
        let mut csink = MemorySink::new();
        let crep = extract_crx3_streaming(&mut cr, &mut csink, ExtractLimits::default(), |_, _, _| {})
            .expect("interop crx3");
        assert_eq!(
            csink.get_file("mini_installer.exe").unwrap(),
            b"MZ\x90\x00Aside CRX3 streaming payload\n"
        );

        let tgz_blob = build_targz(&[
            ("dxvk-3.2.1/x64/dxgi.dll.txt", b"DXVK 3.2.1 streaming tar.gz proof\n"),
            ("package/cli.js", b"console.log('upget ok');\n"),
        ]);
        let mut tsha = Sha256::new();
        tsha.update(&tgz_blob);
        let thex = tsha.finalize_hex();
        let mut tr = SliceReader::new(&tgz_blob);
        let mut tsink = MemorySink::new();
        let trep = extract_targz_streaming(&mut tr, &mut tsink, ExtractLimits::default(), |_, _| {})
            .expect("interop targz");

        let proof = format!(
            "UpGet v0.6.0 Streaming Extraction & SHA-256 Interop Proof\n\
             recipes_count=64\n\
             zip_sha256={zhex}\n\
             zip_files={} zip_bytes={}\n\
             crx3_sha256={chex}\n\
             crx3_files={} crx3_bytes={}\n\
             targz_sha256={thex}\n\
             targz_files={} targz_bytes={}\n\
             zip_slip_blocked=true\n\
             zip_bomb_blocked=true\n",
            zrep.files_extracted,
            zrep.total_bytes,
            crep.files_extracted,
            crep.total_bytes,
            trep.files_extracted,
            trep.total_bytes
        );
        fs::write(dir.join("extract_test.txt"), proof.as_bytes()).expect("write extract_test.txt");
    }

    #[test]
    fn all_64_recipes_serialize_valid_info_json_and_pax_long_tar_extracts() {
        for r in &RECIPES {
            let js = UpgetState::format_cli_info(r.id).expect("info json");
            assert!(js.contains(r.id));
            assert!(js.contains(r.url));
            assert!(js.contains("direct-official-vendor-download-no-rehosting"));
        }
        assert!(UpgetState::format_cli_info("up-nonexistent").is_err());

        // Verify GNU LongName TAR.GZ extraction (for long npm/PyPI paths > 100 chars)
        let long_path = "package/node_modules/@anthropic-ai/nested-deep-folder-for-long-path-verification/sub/index_module_entry_point.js";
        assert!(long_path.len() > 100);
        let mut tar = Vec::new();
        // GNU 'L' longname header
        let mut lhdr = [0u8; 512];
        lhdr[..13].copy_from_slice(b"././@LongLink");
        let lbytes = format!("{long_path}\0").into_bytes();
        let lsz = format!("{:011o}\0", lbytes.len());
        lhdr[124..136].copy_from_slice(lsz.as_bytes());
        lhdr[148..156].fill(b' ');
        lhdr[156] = b'L';
        lhdr[257..263].copy_from_slice(b"ustar\0");
        let lsum: u32 = lhdr.iter().map(|&b| b as u32).sum();
        lhdr[148..156].copy_from_slice(format!("{:06o}\0 ", lsum).as_bytes());
        tar.extend_from_slice(&lhdr);
        tar.extend_from_slice(&lbytes);
        tar.resize(tar.len() + (512 - (lbytes.len() % 512)) % 512, 0);

        // Actual file header with truncated short name
        let payload = b"export const ok = true;\n";
        let mut fhdr = [0u8; 512];
        fhdr[..10].copy_from_slice(b"short.name");
        fhdr[124..136].copy_from_slice(format!("{:011o}\0", payload.len()).as_bytes());
        fhdr[148..156].fill(b' ');
        fhdr[156] = b'0';
        fhdr[257..263].copy_from_slice(b"ustar\0");
        let fsum: u32 = fhdr.iter().map(|&b| b as u32).sum();
        fhdr[148..156].copy_from_slice(format!("{:06o}\0 ", fsum).as_bytes());
        tar.extend_from_slice(&fhdr);
        tar.extend_from_slice(payload);
        tar.resize(tar.len() + (512 - (payload.len() % 512)) % 512, 0);
        tar.resize(tar.len() + 1024, 0);

        let deflated = miniz_oxide::deflate::compress_to_vec(&tar, 6);
        let c = crate::archive::crc32(&tar);
        let mut gz = Vec::new();
        gz.extend_from_slice(&[0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3]);
        gz.extend_from_slice(&deflated);
        gz.extend_from_slice(&c.to_le_bytes());
        gz.extend_from_slice(&(tar.len() as u32).to_le_bytes());

        let mut tr = SliceReader::new(&gz);
        let mut sink = MemorySink::new();
        let rep = extract_targz_streaming(&mut tr, &mut sink, ExtractLimits::default(), |_, _| {})
            .expect("longname targz");
        assert_eq!(rep.files_extracted, 1);
        assert_eq!(sink.get_file(long_path).unwrap(), payload);
    }

    #[test]
    fn text_layout_helpers_fit_all_64_recipes_without_overflow_or_utf8_panic() {
        let mono_w = |s: &str| (s.chars().count() as i32) * 7;

        // 1. UTF-8 safety with multi-byte chars (em-dash, middot, Hangul)
        let utf8 = "UpGet — 공식 업스트림 설치기 · 한국어 테스트 문자열 1234567890";
        for max_w in [0, 5, 14, 21, 50, 120, 400] {
            let t = truncate_ellipsis_with(utf8, max_w, mono_w);
            assert!(mono_w(&t) <= max_w, "truncate overflow for max_w={max_w}: {t}");
            let m = middle_ellipsis_with(utf8, max_w, mono_w);
            assert!(mono_w(&m) <= max_w, "middle overflow for max_w={max_w}: {m}");
            let tf = tail_fit_with(utf8, max_w, mono_w);
            assert!(mono_w(&tf) <= max_w, "tail overflow for max_w={max_w}: {tf}");
        }

        // 2. Middle ellipsis preserves BOTH domain and filename on long official URLs
        let aside_url = "https://releases.aside.com/dev-updater/windows/2.0.2650.118/Aside-2.0.2650.118-win-x64.crx3";
        let fit_url = middle_ellipsis_with(aside_url, 420, mono_w);
        assert!(mono_w(&fit_url) <= 420);
        assert!(fit_url.starts_with("https://releases.aside.com"));
        assert!(fit_url.ends_with(".crx3"));
        assert!(fit_url.contains("..."));

        // 3. Every one of all 64 recipes fits sidebar, meta_line, URL, notes, consent, and status
        for r in &RECIPES {
            let sub = format_sidebar_subtitle(r.publisher, r.version);
            assert!(
                sub.contains(r.version),
                "version must appear at start of subtitle for {}: {sub}",
                r.id
            );
            let sub_fit = truncate_ellipsis_with(&sub, 232, mono_w);
            assert!(mono_w(&sub_fit) <= 232);
            assert!(
                sub_fit.contains(r.version),
                "version must survive sidebar ellipsization for {}: {sub_fit}",
                r.id
            );

            let meta = format_meta_line_with(
                r.publisher,
                r.license,
                r.version,
                r.size_hint_mb,
                r.pkg_kind.short_label(),
                514,
                mono_w,
            );
            assert!(mono_w(&meta) <= 514, "meta_line overflow for {}: {meta}", r.id);
            assert!(
                meta.contains(&format!("~{} MiB", r.size_hint_mb)),
                "size clipped for {}: {meta}",
                r.id
            );
            assert!(
                meta.contains(r.pkg_kind.short_label()),
                "pkg kind clipped for {}: {meta}",
                r.id
            );

            let url_fit = middle_ellipsis_with(r.url, 420, mono_w);
            assert!(mono_w(&url_fit) <= 420);

            let note_lines = wrap_words_to_width_with(r.notes, 514, 2, |s| (s.chars().count() as i32) * 6);
            assert!((1..=2).contains(&note_lines.len()));
            for nl in &note_lines {
                assert!((nl.chars().count() as i32) * 6 <= 514, "note overflow: {nl}");
            }

            let consent = format!("I agree to download directly from {} ({})", r.publisher, r.license);
            let clines = wrap_words_to_width_with(&consent, 476, 2, |s| (s.chars().count() as i32) * 6);
            assert!((1..=2).contains(&clines.len()));
            for cl in &clines {
                assert!((cl.chars().count() as i32) * 6 <= 476, "consent overflow: {cl}");
            }
        }

        // 4. Activity log wrapping prevents right-edge clipping of [policy] line
        let policy = "[policy] UpGet downloads directly from official vendor HTTPS URLs — never rehosts third-party binaries.";
        let wrapped = wrap_words_to_width_with(policy, 502, 3, |s| (s.chars().count() as i32) * 6);
        assert_eq!(wrapped.len(), 2);
        assert!(wrapped[1].contains("third-party binaries."));
    }

    #[test]
    fn right_pane_layout_preserves_descenders_and_card_separation() {
        use crate::layout::*;
        // Non-overlapping vertical stack of right-pane cards, all above STATUS_BAR
        assert!(DETAIL_HEADER_CARD.bottom < DETAIL_SOURCE_CARD.top);
        assert!(DETAIL_SOURCE_CARD.bottom < DETAIL_ACTION_CARD.top);
        assert!(DETAIL_ACTION_CARD.bottom < DETAIL_LOG_CARD.top);
        assert!(DETAIL_LOG_CARD.bottom < STATUS_BAR.top);

        // Fix 1: 2-line wrapped consent checkbox clears line 2 descenders cleanly
        assert!(CHK_CONSENT.height() >= 38);
        let consent_clip_bottom = CHK_CONSENT.bottom - 2;
        let line_y1 = CHK_CONSENT.top + 18;
        assert!(
            consent_clip_bottom - line_y1 >= 18,
            "line 2 consent text needs >=18px below y1 inside consent_clip"
        );
        assert!(CHK_CONSENT.bottom < BTN_INSTALL_OFFICIAL.top);
        assert!(BTN_INSTALL_OFFICIAL.bottom < BTN_LAUNCH.top);
        assert!(BTN_LAUNCH.bottom <= DETAIL_ACTION_CARD.bottom - 4);

        // Fix 2: 2-line notes inside DETAIL_SOURCE_CARD (ny0=199, ny1=215, pitch=16, 16px glyph cell)
        let notes_line1_cell_bottom = 199 + 16 + 16; // 231
        assert!(
            BTN_INSTALL_DEP.top - notes_line1_cell_bottom >= 4,
            "BTN_INSTALL_DEP must clear notes line 2 descenders by >=4px"
        );
        assert!(
            DETAIL_SOURCE_CARD.bottom - notes_line1_cell_bottom >= 4,
            "DETAIL_SOURCE_CARD bottom must clear notes line 2 descenders by >=4px"
        );
        assert!(LOCAL_PATH_INPUT.bottom <= DETAIL_SOURCE_CARD.bottom - 4);

        // Log view well fits 6 lines at 15px pitch cleanly inside log_clip
        let log_clip_bottom = LOG_VIEW_RECT.bottom - 2;
        let last_log_cell_bottom = LOG_VIEW_RECT.top + 4 + 5 * 15 + 16;
        assert!(
            log_clip_bottom - last_log_cell_bottom >= 3,
            "last log line must clear log_clip bottom by >=3px"
        );
    }

    #[test]
    fn header_bar_pills_have_zero_overlap_and_fit_all_labels() {
        use crate::layout::*;
        assert_eq!(CAT_PILLS.len(), Category::ALL_TABS.len());

        // Collect all 11 top-bar interactive pills in left-to-right order with their widest label
        let mut pills: Vec<(gui_core::Rect, String)> = Vec::new();
        for (i, &cat) in Category::ALL_TABS.iter().enumerate() {
            pills.push((CAT_PILLS[i], format!("{} {}", cat.label(), category_count(cat))));
        }
        for (i, rt) in ["* Node", "* Python", "* Mesa"].iter().enumerate() {
            pills.push((RUNTIME_JUMP_PILLS[i], String::from(*rt)));
        }
        pills.push((BTN_REFRESH, String::from("Refresh")));
        pills.push((BTN_CLEAR_LOG, String::from("Clear Log")));

        let mut prev_right = HEADER_BAR.left;
        for (rect, label) in &pills {
            assert!(
                rect.top >= HEADER_BAR.top && rect.bottom <= HEADER_BAR.bottom,
                "pill '{label}' vertically out of HEADER_BAR"
            );
            assert!(
                rect.left >= prev_right + 4,
                "pill '{label}' overlaps or crowds previous pill (left={}, prev_right={prev_right})",
                rect.left
            );
            assert!(
                rect.right <= WIN_W - 12,
                "pill '{label}' exceeds right margin (right={})",
                rect.right
            );
            // Worst-case 8px/char bitmap fallback + 8px horizontal padding must fit inside rect
            let worst_text_w = (label.chars().count() as i32) * 8;
            assert!(
                worst_text_w <= rect.width() - 8,
                "pill '{label}' text ({worst_text_w}px) overflows inner rect width ({}px)",
                rect.width() - 8
            );
            prev_right = rect.right;
        }
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_and_set_value_fallback() {
        let mut st = UpgetState::new(None);
        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W, WIN_H);

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL present");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        let list_node = tree.find(NID_LIST_CONTAINER).expect("list scrollarea present");
        assert_eq!(list_node.role, Role::ScrollArea);
        assert_ne!(list_node.states & CAP_SCROLL, 0);
        assert_eq!(
            tree.find(NID_LIST_ROW_BASE).expect("row 0").parent_id,
            NID_LIST_CONTAINER
        );

        // Command execution + SetValue fallback on NID_APP_CTL
        let (out, eff) = handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("category creator"));
        assert_eq!((out, eff), (SemanticOutcome::Ok, SemanticEffect::None));
        assert_eq!(st.category, Category::Creator);

        let (out, _) = handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tier verified"));
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.tier_filter, TierFilter::Verified);

        let (out, _) = handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("category all"));
        assert_eq!(out, SemanticOutcome::Ok);
        let (out, _) = handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tier all"));
        assert_eq!(out, SemanticOutcome::Ok);

        // Runtime jump + search + select + consent + local_path + install/launch/verify/remove/refresh/copy_url/clear_log
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("runtime python")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_recipe().id, "up-runtime-python");

        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search blender")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_recipe().id, "up-blender");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("install_dep")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::InstallDependency {
                    dep_id: String::from("up-runtime-mesa")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("search")).0,
            SemanticOutcome::Ok
        );
        assert!(st.search.is_empty());

        // Scroll & Adjust on NID_LIST_CONTAINER
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_CONTAINER, SemanticAction::Scroll("down")).0,
            SemanticOutcome::Ok
        );
        assert!(st.list_scroll >= 2);
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_CONTAINER, SemanticAction::Scroll("top")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.list_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_CONTAINER, SemanticAction::Adjust("min")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_idx, 0);
        assert_eq!(
            handle_semantic_act(&mut st, NID_LIST_CONTAINER, SemanticAction::Adjust("+3")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_idx, 3);

        // Select, consent, local_path, install, install_local, launch, verify, remove, refresh, copy_url, clear_log
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("select up-vscode")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_recipe().id, "up-vscode");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("consent on")).0,
            SemanticOutcome::Ok
        );
        assert!(st.consent_checked());
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("install")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::InstallOfficial {
                    id: String::from("up-vscode")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("local_path /home/Downloads/custom.zip")
            )
            .0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.local_path, "/home/Downloads/custom.zip");
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("install_local")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::InstallLocal {
                    id: String::from("up-vscode"),
                    path: String::from("/home/Downloads/custom.zip")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("launch")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::Launch {
                    id: String::from("up-vscode")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("verify")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::Verify {
                    id: String::from("up-vscode")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("remove")),
            (
                SemanticOutcome::Ok,
                SemanticEffect::Remove {
                    id: String::from("up-vscode")
                }
            )
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("refresh")),
            (SemanticOutcome::Ok, SemanticEffect::RefreshInstalled)
        );
        assert!(matches!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("copy_url")),
            (SemanticOutcome::Ok, SemanticEffect::CopyUrl { .. })
        ));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("clear_log")).0,
            SemanticOutcome::Ok
        );

        // help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")).0,
            SemanticOutcome::Ok
        );
        assert!(st.status_line.contains("Commands"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")).0,
            SemanticOutcome::Ok
        );
        assert!(st.status_line.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")).0,
            SemanticOutcome::Ok
        );
        assert!(st.status_line.contains("up-vscode"));

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown_cmd", "category bogus", "tier bogus", "runtime bogus", "install up-nonexistent"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut st = UpgetState::new(None);
        assert!(!st.sem_log.is_empty(), "startup event should be logged");
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&st);
        let mut logger = SemanticLogger::new("upget");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("select up-blender")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act).0,
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.selected_recipe().id, "up-blender");
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "UpGet Control");

        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let st = UpgetState::new(None);
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "upget schema_json exceeded 8 KiB: {}B",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"upget\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in upget/semantic.schema.json must match schema_json(&UpgetState::new(None))"
        );
    }
}
