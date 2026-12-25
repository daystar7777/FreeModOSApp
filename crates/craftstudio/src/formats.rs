//! Open-format compilers, blueprint inspectors, scaffold generators, and PDF 1.4 / JSON / MD / RS exporters.
//!
//! ZERO-LEAK SECURITY GUARANTEE:
//! None of the compilation, export, persistence, or preview functions in this module EVER
//! emit raw `ByokProfile::api_key` bytes. API keys are strictly represented as boolean presence
//! flags or the constant mask `••••`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use studio_io::{FsBackend, PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::json::{parse_json, serialize_pretty, JsonVal};
use crate::model::{
    AspectRatio, BlueprintModule, ByokKind, ByokProfile, CreativeMedium, CreativePipeline,
    SemanticControlSpec, SoftwareBlueprint, MASK_LITERAL,
};

pub const APPDATA_DIR: &str = "/home/.appdata/craftstudio";
pub const WORKSPACE_PACK_PATH: &str = "/home/.appdata/craftstudio/pipeline.craft.json";
pub const PROFILES_META_PATH: &str = "/home/.appdata/craftstudio/providers.json";
pub const EXPORT_PACK_PATH: &str = "/home/craftstudio_pipeline.craft.json";
pub const EXPORT_MD_PATH: &str = "/home/craftstudio_blueprint.md";
pub const EXPORT_RS_PATH: &str = "/home/craftstudio_semantic.rs";
pub const EXPORT_CARGO_PATH: &str = "/home/craftstudio_Cargo.toml";
pub const EXPORT_PDF_PATH: &str = "/home/craftstudio_spec.pdf";

/// Deterministic integer-only token count heuristic (~4 chars/token + punctuation weighting).
pub fn estimate_tokens(text: &str) -> usize {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let chars = trimmed.chars().count();
    let words = trimmed.split_whitespace().count();
    let by_chars = (chars + 3) / 4;
    let by_words = (words * 13 + 9) / 10;
    by_chars.max(by_words).max(1)
}

/// Compiles the 5-stage Creative Pipeline into a deterministic structured prompt brief.
pub fn compile_structured_prompt(pipe: &CreativePipeline, prov: &ByokProfile) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("# CRAFTSTUDIO PIPELINE BRIEF\n");
    out.push_str(&format!(
        "[TITLE] {} ({})\n",
        pipe.title.trim(),
        pipe.medium.label()
    ));
    out.push_str(&format!("[STAGE 1: PROMPT SPEC]\n{}\n", pipe.prompt_spec.trim()));
    out.push_str(&format!(
        "[STAGE 2: STYLE & LIGHTING]\n{}\n",
        pipe.style_modifiers.trim()
    ));
    out.push_str(&format!(
        "[STAGE 2B: NEGATIVE / AVOID]\n{}\n",
        pipe.negative_prompt.trim()
    ));
    out.push_str(&format!(
        "[STAGE 3-4: MEDIUM & PARAMS] medium={} | aspect={} ({}) | seed={} | steps={} | cfg={}\n",
        pipe.medium.id_str(),
        pipe.aspect.label(),
        pipe.aspect.dimensions_hint(),
        pipe.seed,
        pipe.steps,
        pipe.cfg_display()
    ));
    out.push_str(&format!(
        "[STAGE 5: OUTPUT ASSET] {}\n",
        pipe.output_asset.trim()
    ));
    out.push_str(&format!(
        "[TARGET PROFILE] {} / {} (auth: {})\n",
        prov.kind.short_name(),
        prov.model,
        if prov.has_api_key() {
            MASK_LITERAL
        } else {
            "offline"
        }
    ));
    out
}

/// Builds a strictly redacted HTTP/JSON envelope preview for Tab 3 (NEVER contains raw key).
pub fn build_redacted_envelope_preview(pipe: &CreativePipeline, prov: &ByokProfile) -> String {
    let compiled = compile_structured_prompt(pipe, prov);
    let tok = estimate_tokens(&compiled);
    let tls_str = if prov.verify_tls { "strict" } else { "local-skip" };
    format!(
        "POST {}\n\
         Content-Type: application/json\n\
         {}\n\
         X-CraftStudio-TLS: {} | Timeout: {}s | MaxTokens: {}\n\
         ---\n\
         {{\n\
           \"provider\": \"{}\",\n\
           \"model\": \"{}\",\n\
           \"max_tokens\": {},\n\
           \"pipeline_title\": \"{}\",\n\
           \"medium\": \"{}\",\n\
           \"aspect\": \"{}\",\n\
           \"seed\": {},\n\
           \"steps\": {},\n\
           \"cfg_tenths\": {},\n\
           \"prompt_tokens_est\": {},\n\
           \"api_key_masked\": \"{}\"\n\
         }}",
        prov.endpoint_url,
        prov.redacted_auth_header(),
        tls_str,
        prov.timeout_secs,
        prov.max_tokens,
        prov.kind.id_str(),
        prov.model,
        prov.max_tokens,
        sanitize_inline(&pipe.title),
        pipe.medium.id_str(),
        pipe.aspect.label(),
        pipe.seed,
        pipe.steps,
        pipe.cfg_tenths,
        tok,
        if prov.has_api_key() {
            MASK_LITERAL
        } else {
            "none"
        }
    )
}

fn sanitize_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' | '\\' => out.push('\''),
            '\n' | '\r' | '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Pipeline Pack JSON (.craft.json) round-trip
// ---------------------------------------------------------------------------

/// Exports a standards-compliant `.craft.json` Pipeline Pack.
/// SECURITY: Never writes raw API keys — only non-secret provider metadata if opted in.
pub fn export_craft_json(pipe: &CreativePipeline, prov: &ByokProfile) -> String {
    let compiled = compile_structured_prompt(pipe, prov);
    let tokens = estimate_tokens(&compiled) as i64;

    let mut root = vec![
        (String::from("schema"), JsonVal::Str(String::from("craftstudio.pipeline.v1"))),
        (String::from("generator"), JsonVal::Str(String::from("CraftStudio Pro 0.1.0 (MIT)"))),
        (
            String::from("pipeline"),
            JsonVal::Obj(vec![
                (String::from("title"), JsonVal::Str(pipe.title.clone())),
                (String::from("recipe_tag"), JsonVal::Str(pipe.recipe_tag.clone())),
                (String::from("prompt_spec"), JsonVal::Str(pipe.prompt_spec.clone())),
                (String::from("style_modifiers"), JsonVal::Str(pipe.style_modifiers.clone())),
                (String::from("negative_prompt"), JsonVal::Str(pipe.negative_prompt.clone())),
                (String::from("medium"), JsonVal::Str(String::from(pipe.medium.id_str()))),
                (String::from("aspect"), JsonVal::Str(String::from(pipe.aspect.label()))),
                (String::from("dimensions_hint"), JsonVal::Str(String::from(pipe.aspect.dimensions_hint()))),
                (String::from("seed"), JsonVal::Int(pipe.seed as i64)),
                (String::from("steps"), JsonVal::Int(pipe.steps as i64)),
                (String::from("cfg_tenths"), JsonVal::Int(pipe.cfg_tenths as i64)),
                (String::from("output_asset"), JsonVal::Str(pipe.output_asset.clone())),
            ]),
        ),
        (
            String::from("stages"),
            JsonVal::Arr(vec![
                JsonVal::Str(String::from("prompt_spec")),
                JsonVal::Str(String::from("style_negative")),
                JsonVal::Str(String::from("target_medium")),
                JsonVal::Str(String::from("parameters")),
                JsonVal::Str(String::from("output_asset")),
            ]),
        ),
        (
            String::from("compiled"),
            JsonVal::Obj(vec![
                (String::from("estimated_tokens"), JsonVal::Int(tokens)),
                (String::from("prompt_text"), JsonVal::Str(compiled)),
            ]),
        ),
    ];

    if prov.include_meta_in_pack {
        root.push((
            String::from("provider_profile"),
            JsonVal::Obj(vec![
                (String::from("kind"), JsonVal::Str(String::from(prov.kind.id_str()))),
                (String::from("endpoint_url"), JsonVal::Str(prov.endpoint_url.clone())),
                (String::from("model"), JsonVal::Str(prov.model.clone())),
                (String::from("timeout_secs"), JsonVal::Int(prov.timeout_secs as i64)),
                (String::from("max_tokens"), JsonVal::Int(prov.max_tokens as i64)),
                (String::from("verify_tls"), JsonVal::Bool(prov.verify_tls)),
                // SECURITY: boolean presence + redacted token ONLY — NEVER raw api_key!
                (String::from("api_key_configured"), JsonVal::Bool(prov.has_api_key())),
                (
                    String::from("api_key_redacted"),
                    JsonVal::Str(String::from(if prov.has_api_key() {
                        MASK_LITERAL
                    } else {
                        ""
                    })),
                ),
            ]),
        ));
    }

    serialize_pretty(&JsonVal::Obj(root))
}

/// Parses a `.craft.json` Pipeline Pack back into a `CreativePipeline`.
pub fn parse_craft_json(raw: &str) -> Result<CreativePipeline, &'static str> {
    let root = parse_json(raw)?;
    let schema = root
        .get("schema")
        .and_then(JsonVal::as_str)
        .ok_or("missing schema field")?;
    if !schema.starts_with("craftstudio.pipeline") {
        return Err("unsupported craftstudio schema");
    }
    let p = root.get("pipeline").ok_or("missing pipeline object")?;

    let title = p
        .get("title")
        .and_then(JsonVal::as_str)
        .ok_or("missing pipeline.title")?;
    let prompt_spec = p
        .get("prompt_spec")
        .and_then(JsonVal::as_str)
        .ok_or("missing pipeline.prompt_spec")?;
    let recipe_tag = p
        .get("recipe_tag")
        .and_then(JsonVal::as_str)
        .unwrap_or("Imported");
    let style_modifiers = p
        .get("style_modifiers")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    let negative_prompt = p
        .get("negative_prompt")
        .and_then(JsonVal::as_str)
        .unwrap_or("");
    let medium = CreativeMedium::from_id(
        p.get("medium").and_then(JsonVal::as_str).unwrap_or("photo"),
    );
    let aspect = AspectRatio::from_label(
        p.get("aspect").and_then(JsonVal::as_str).unwrap_or("16:9"),
    );
    let seed = p.get("seed").and_then(JsonVal::as_u64).unwrap_or(420_108);
    let steps = p
        .get("steps")
        .and_then(JsonVal::as_u64)
        .unwrap_or(28)
        .clamp(4, 150) as u16;
    let cfg_tenths = p
        .get("cfg_tenths")
        .and_then(JsonVal::as_u64)
        .unwrap_or(70)
        .clamp(10, 200) as u16;
    let output_asset = p
        .get("output_asset")
        .and_then(JsonVal::as_str)
        .unwrap_or(medium.default_output());

    Ok(CreativePipeline {
        title: String::from(title),
        recipe_tag: String::from(recipe_tag),
        prompt_spec: String::from(prompt_spec),
        style_modifiers: String::from(style_modifiers),
        negative_prompt: String::from(negative_prompt),
        medium,
        aspect,
        seed,
        steps,
        cfg_tenths,
        output_asset: String::from(output_asset),
    })
}

/// Serializes all 4 BYOK profiles' NON-SECRET metadata (NEVER raw API keys!) for local persistence.
pub fn export_profiles_metadata_json(profiles: &[ByokProfile; 4], active: ByokKind) -> String {
    let mut arr = Vec::with_capacity(4);
    for p in profiles {
        arr.push(JsonVal::Obj(vec![
            (String::from("kind"), JsonVal::Str(String::from(p.kind.id_str()))),
            (String::from("endpoint_url"), JsonVal::Str(p.endpoint_url.clone())),
            (String::from("model"), JsonVal::Str(p.model.clone())),
            (String::from("timeout_secs"), JsonVal::Int(p.timeout_secs as i64)),
            (String::from("max_tokens"), JsonVal::Int(p.max_tokens as i64)),
            (String::from("verify_tls"), JsonVal::Bool(p.verify_tls)),
            (String::from("include_meta_in_pack"), JsonVal::Bool(p.include_meta_in_pack)),
            (String::from("api_key_configured"), JsonVal::Bool(p.has_api_key())),
        ]));
    }
    serialize_pretty(&JsonVal::Obj(vec![
        (String::from("schema"), JsonVal::Str(String::from("craftstudio.providers.v1"))),
        (String::from("active_provider"), JsonVal::Str(String::from(active.id_str()))),
        (String::from("profiles"), JsonVal::Arr(arr)),
    ]))
}

pub fn load_profiles_metadata_json(
    raw: &str,
    profiles: &mut [ByokProfile; 4],
) -> Result<ByokKind, &'static str> {
    let root = parse_json(raw)?;
    let active_str = root
        .get("active_provider")
        .and_then(JsonVal::as_str)
        .unwrap_or("openai");
    let active = match active_str {
        "gemini" => ByokKind::Gemini,
        "anthropic" => ByokKind::Anthropic,
        "local_ollama" => ByokKind::LocalOllama,
        _ => ByokKind::OpenAi,
    };
    if let Some(items) = root.get("profiles").and_then(JsonVal::as_arr) {
        for item in items {
            let kind = match item.get("kind").and_then(JsonVal::as_str).unwrap_or("") {
                "openai" => ByokKind::OpenAi,
                "gemini" => ByokKind::Gemini,
                "anthropic" => ByokKind::Anthropic,
                "local_ollama" => ByokKind::LocalOllama,
                _ => continue,
            };
            let dst = &mut profiles[kind.index()];
            if let Some(url) = item.get("endpoint_url").and_then(JsonVal::as_str) {
                if !url.trim().is_empty() {
                    dst.endpoint_url = String::from(url);
                }
            }
            if let Some(model) = item.get("model").and_then(JsonVal::as_str) {
                if !model.trim().is_empty() {
                    dst.model = String::from(model);
                }
            }
            if let Some(t) = item.get("timeout_secs").and_then(JsonVal::as_u64) {
                dst.timeout_secs = t.clamp(5, 300) as u16;
            }
            if let Some(m) = item.get("max_tokens").and_then(JsonVal::as_u64) {
                dst.max_tokens = m.clamp(128, 32768) as u16;
            }
            if let Some(v) = item.get("verify_tls").and_then(JsonVal::as_bool) {
                dst.verify_tls = v;
            }
            if let Some(inc) = item.get("include_meta_in_pack").and_then(JsonVal::as_bool) {
                dst.include_meta_in_pack = inc;
            }
        }
    }
    Ok(active)
}

// ---------------------------------------------------------------------------
// Tab 2: Local Folder Inspector & Software Blueprint / Rust Scaffold Generators
// ---------------------------------------------------------------------------

/// Inspects a local directory under `/home` (via `FsBackend`) and enriches `bp` with
/// detected modules, data formats, UI regions, and semantic controls.
pub fn inspect_directory_into_blueprint<F: FsBackend>(
    bp: &mut SoftwareBlueprint,
    fs: &F,
) -> Result<usize, String> {
    let path = if bp.inspect_path.trim().is_empty() {
        "/home"
    } else {
        bp.inspect_path.trim()
    };
    let entries = fs.list_dir(path)?;
    bp.discovered_entries.clear();

    let mut has_rust = false;
    let mut has_json = false;
    let mut has_md = false;
    let mut has_media = false;
    let mut has_pdf = false;
    let mut has_csv = false;
    let mut subdirs = 0usize;

    for ent in &entries {
        if ent.name.starts_with('.') {
            continue;
        }
        let kind_tag = if ent.is_dir { "dir" } else { "file" };
        bp.discovered_entries
            .push(format!("[{kind_tag}] {} ({} B)", ent.name, ent.size));
        if ent.is_dir {
            subdirs += 1;
            continue;
        }
        let lower = ent.name.to_ascii_lowercase();
        if lower.ends_with(".rs") || lower.ends_with(".toml") {
            has_rust = true;
        }
        if lower.ends_with(".json") || lower.ends_with(".craft.json") {
            has_json = true;
        }
        if lower.ends_with(".md") || lower.ends_with(".txt") {
            has_md = true;
        }
        if lower.ends_with(".png")
            || lower.ends_with(".svg")
            || lower.ends_with(".bmp")
            || lower.ends_with(".wav")
        {
            has_media = true;
        }
        if lower.ends_with(".pdf") {
            has_pdf = true;
        }
        if lower.ends_with(".csv") || lower.ends_with(".tsv") {
            has_csv = true;
        }
    }

    // Update blueprint decomposition based on discovered local workspace assets
    let mut formats = Vec::new();
    if has_json {
        formats.push(String::from("JSON Project / Pipeline Config (.json)"));
    }
    if has_md {
        formats.push(String::from("Markdown Specification & Notes (.md)"));
    }
    if has_media {
        formats.push(String::from("Raster/Vector/Audio Media Assets (studio-io)"));
    }
    if has_pdf {
        formats.push(String::from("Portable Document Format PDF 1.4 (.pdf)"));
    }
    if has_csv {
        formats.push(String::from("Delimited Data Tables (.csv / .tsv)"));
    }
    if has_rust {
        formats.push(String::from("Rust Crate Sources (Cargo.toml + src/*.rs)"));
    }
    if formats.is_empty() {
        formats.push(String::from(bp.primary_format()));
    }
    bp.data_formats = formats;

    // Ensure crate modules reflect inspected artifacts
    if !bp.modules.iter().any(|m| m.file == "src/inspector.rs") && !bp.discovered_entries.is_empty()
    {
        bp.modules.push(BlueprintModule {
            file: String::from("src/inspector.rs"),
            responsibility: format!(
                "FsBackend scanner for {path} ({} entries, {subdirs} folders)",
                bp.discovered_entries.len()
            ),
            stack_budget: String::from("Heap Vec"),
        });
    }

    if !bp
        .semantic_controls
        .iter()
        .any(|c| c.node_id == 60)
    {
        bp.semantic_controls.push(SemanticControlSpec {
            node_id: 60,
            role: String::from("Button"),
            label: format!("Rescan {path}"),
            actions: String::from("Invoke"),
        });
    }

    Ok(bp.discovered_entries.len())
}

pub fn sanitize_crate_id(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == '_' || ch == '-' || ch == ' ' {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        format!("fmos_{out}")
    } else {
        out
    }
}

/// Generates a structured Architecture Blueprint Markdown document (`.md`).
pub fn generate_blueprint_markdown(bp: &SoftwareBlueprint) -> String {
    let crate_id = sanitize_crate_id(&bp.crate_id);
    let caps = bp.caps.caps_list().join(", ");
    let mut md = String::with_capacity(2048);

    md.push_str(&format!("# {} — Software Architecture Blueprint\n\n", bp.app_name));
    md.push_str(&format!("- **Crate ID**: `{crate_id}`\n"));
    md.push_str(&format!("- **Target Platform**: FreeModOS Native `uitk` Rust (`x86_64-unknown-none`, `no_std + alloc`, 64 KiB stack safe)\n"));
    md.push_str(&format!("- **Primary Format Stack**: {}\n", bp.primary_format()));
    md.push_str(&format!("- **Capabilities**: `{caps}`\n"));
    md.push_str(&format!("- **Summary**: {}\n\n", bp.summary));

    md.push_str("## 1. Crate Module Decomposition\n");
    for m in &bp.modules {
        md.push_str(&format!(
            "- `{}` — {} *(Stack: {})*\n",
            m.file, m.responsibility, m.stack_budget
        ));
    }

    md.push_str("\n## 2. Open Data Formats & Persistence\n");
    for f in &bp.data_formats {
        md.push_str(&format!("- {f}\n"));
    }
    md.push_str(&format!(
        "- Local persistence directory: `/home/.appdata/{crate_id}/`\n"
    ));

    md.push_str("\n## 3. UI Layout Regions (860x580 Dark-Glass `uitk`)\n");
    for r in &bp.ui_regions {
        md.push_str(&format!("- {r}\n"));
    }

    md.push_str("\n## 4. OS-Native Semantic Controls (`fmos-bus`)\n");
    md.push_str("| Node ID | Role | Label | Supported Actions |\n");
    md.push_str("|---:|---|---|---|\n");
    for c in &bp.semantic_controls {
        md.push_str(&format!(
            "| `{}` | `{}` | {} | {} |\n",
            c.node_id, c.role, c.label, c.actions
        ));
    }

    if !bp.discovered_entries.is_empty() {
        md.push_str(&format!(
            "\n## 5. Inspected Local Files (`{}`)\n",
            bp.inspect_path
        ));
        for ent in bp.discovered_entries.iter().take(24) {
            md.push_str(&format!("- `{ent}`\n"));
        }
    }

    md.push_str("\n## 6. Bare-Metal Build & Verification\n");
    md.push_str("```bash\n");
    md.push_str("cargo test\n");
    md.push_str("cargo build --release --target x86_64-unknown-none\n");
    md.push_str(&format!(
        "python3 tools/build_fmp.py --id {crate_id} --version 0.1.0 --elf target/x86_64-unknown-none/release/{crate_id}\n"
    ));
    md.push_str("```\n");
    md
}

/// Generates a clean FreeModOS native `uitk` `Cargo.toml` scaffold.
pub fn generate_cargo_toml(bp: &SoftwareBlueprint) -> String {
    let crate_id = sanitize_crate_id(&bp.crate_id);
    let mut out = String::with_capacity(768);
    out.push_str("[package]\n");
    out.push_str(&format!("name = \"{crate_id}\"\n"));
    out.push_str("version = \"0.1.0\"\n");
    out.push_str("edition = \"2021\"\n");
    out.push_str("license = \"MIT\"\n");
    out.push_str(&format!(
        "description = \"{} — native FreeModOS uitk Rust app\"\n\n",
        sanitize_inline(&bp.app_name)
    ));
    out.push_str("[dependencies]\n");
    out.push_str("gui-core = { path = \"../../../appstore-sdk/user/gui-core\" }\n");
    out.push_str("app-semantic = { path = \"../../shared/app-semantic\" }\n");
    out.push_str("studio-io = { path = \"../../shared/studio-io\" }\n\n");
    out.push_str("[target.'cfg(target_os = \"none\")'.dependencies]\n");
    out.push_str("abi = { path = \"../../../appstore-sdk/shared/abi\" }\n");
    if bp.caps.network {
        out.push_str("fetch = { path = \"../../../appstore-sdk/user/fetch\" }\n");
    }
    out.push_str("winproto = { path = \"../../../appstore-sdk/shared/winproto\" }\n");
    out.push_str("uitk = { path = \"../../../appstore-sdk/user/uitk\" }\n");
    out.push_str("userlib = { path = \"../../../appstore-sdk/user/userlib\", features = [\"alloc\", \"verbose-panic\"] }\n\n");
    out.push_str("[profile.release]\n");
    out.push_str("opt-level = \"s\"\n");
    out.push_str("lto = true\n");
    out.push_str("codegen-units = 1\n");
    out.push_str("panic = \"abort\"\n");
    out.push_str("strip = \"symbols\"\n");
    out
}

/// Generates a clean, idiomatic `semantic.rs` skeleton matching FreeModOS `app-semantic` conventions.
pub fn generate_semantic_rs(bp: &SoftwareBlueprint) -> String {
    let crate_id = sanitize_crate_id(&bp.crate_id);
    let mut out = String::with_capacity(2048);
    out.push_str(&format!(
        "//! Generated OS-Native Semantic UI skeleton for {} (`{crate_id}`).\n",
        bp.app_name
    ));
    out.push_str("//! Compiles on BOTH host (`cargo test`) and `x86_64-unknown-none` (`no_std + alloc`).\n\n");
    out.push_str("use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};\n");
    out.push_str("use gui_core::Rect;\n\n");

    out.push_str("pub const NODE_TAB_MAIN: u32 = 10;\n");
    out.push_str("pub const NODE_TAB_INSPECTOR: u32 = 11;\n");
    out.push_str("pub const NODE_BTN_SAVE: u32 = 20;\n");
    out.push_str("pub const NODE_BTN_EXPORT_PDF: u32 = 21;\n");
    out.push_str("pub const NODE_INPUT_TITLE: u32 = 30;\n");
    out.push_str("pub const NODE_DOC_PREVIEW: u32 = 40;\n");
    out.push_str("pub const NODE_INPUT_SECRET: u32 = 50; // Role::Password + ST_SECRET (zero-leak)\n");
    out.push_str("pub const NODE_STATUS: u32 = 90;\n\n");

    out.push_str("pub struct ScaffoldState {\n");
    out.push_str("    pub active_tab: u8,\n");
    out.push_str("    pub title: alloc::string::String,\n");
    out.push_str("    pub secret_token: alloc::string::String,\n");
    out.push_str("    pub status: alloc::string::String,\n");
    out.push_str("}\n\n");

    out.push_str("pub fn build_semantic_tree(state: &ScaffoldState) -> SemanticTree {\n");
    out.push_str("    let mut tree = SemanticTree::new();\n");
    out.push_str(&format!(
        "    tree.tab(NODE_TAB_MAIN, Rect::from_xywh(16, 36, 120, 26), \"{} Main\", state.active_tab == 0, false);\n",
        sanitize_inline(&bp.app_name)
    ));
    out.push_str("    tree.tab(NODE_TAB_INSPECTOR, Rect::from_xywh(144, 36, 120, 26), \"Inspector\", state.active_tab == 1, false);\n");
    out.push_str("    tree.button(NODE_BTN_SAVE, Rect::from_xywh(640, 36, 92, 26), \"Save\", true, false);\n");
    out.push_str("    tree.button(NODE_BTN_EXPORT_PDF, Rect::from_xywh(740, 36, 100, 26), \"Export PDF\", true, false);\n");
    out.push_str("    tree.textbox(NODE_INPUT_TITLE, Rect::from_xywh(24, 92, 420, 28), \"Project Title\", &state.title, false);\n");
    out.push_str("    // ZERO-LEAK INVARIANT: never expose secret_token value in semantic tree\n");
    out.push_str("    tree.password(NODE_INPUT_SECRET, Rect::from_xywh(24, 132, 420, 28), \"API Key (Masked)\", false);\n");
    out.push_str("    tree.document(NODE_DOC_PREVIEW, Rect::from_xywh(24, 176, 812, 340), \"Output Preview\", &state.title, false);\n");
    out.push_str("    tree.label_val(NODE_STATUS, Rect::from_xywh(12, 554, 836, 22), \"Status\", &state.status);\n");
    out.push_str("    tree\n");
    out.push_str("}\n\n");

    out.push_str("pub fn handle_semantic_act(\n");
    out.push_str("    state: &mut ScaffoldState,\n");
    out.push_str("    node_id: u32,\n");
    out.push_str("    action: SemanticAction<'_>,\n");
    out.push_str(") -> SemanticOutcome {\n");
    out.push_str("    match (node_id, action) {\n");
    out.push_str("        (NODE_TAB_MAIN, SemanticAction::Invoke | SemanticAction::Select) => {\n");
    out.push_str("            state.active_tab = 0;\n");
    out.push_str("            SemanticOutcome::Ok\n");
    out.push_str("        }\n");
    out.push_str("        (NODE_TAB_INSPECTOR, SemanticAction::Invoke | SemanticAction::Select) => {\n");
    out.push_str("            state.active_tab = 1;\n");
    out.push_str("            SemanticOutcome::Ok\n");
    out.push_str("        }\n");
    out.push_str("        (NODE_INPUT_TITLE, SemanticAction::SetValue(val)) => {\n");
    out.push_str("            state.title = alloc::string::String::from(val);\n");
    out.push_str("            SemanticOutcome::Ok\n");
    out.push_str("        }\n");
    out.push_str("        (NODE_INPUT_SECRET, SemanticAction::SetValue(val)) => {\n");
    out.push_str("            state.secret_token = alloc::string::String::from(val);\n");
    out.push_str("            state.status = alloc::string::String::from(\"Secret updated (masked)\");\n");
    out.push_str("            SemanticOutcome::Ok\n");
    out.push_str("        }\n");
    out.push_str("        (NODE_BTN_SAVE | NODE_BTN_EXPORT_PDF, SemanticAction::Invoke) => SemanticOutcome::Ok,\n");
    out.push_str("        _ => SemanticOutcome::NotFound,\n");
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

/// Builds a human-readable overview text of the blueprint decomposition for Tab 2 Overview sub-view.
pub fn format_blueprint_overview(bp: &SoftwareBlueprint) -> String {
    let mut out = String::with_capacity(1024);
    out.push_str(&format!(
        "BLUEPRINT: {} (crate: {})\n",
        bp.app_name,
        sanitize_crate_id(&bp.crate_id)
    ));
    out.push_str(&format!("SUMMARY: {}\n", bp.summary));
    out.push_str(&format!(
        "CAPABILITIES: {} | FORMAT: {}\n\n",
        bp.caps.caps_list().join(", "),
        bp.primary_format()
    ));

    out.push_str("== MODULES ==\n");
    for m in &bp.modules {
        out.push_str(&format!("  * {} [{}] — {}\n", m.file, m.stack_budget, m.responsibility));
    }

    out.push_str("\n== DATA FORMATS ==\n");
    for f in &bp.data_formats {
        out.push_str(&format!("  * {f}\n"));
    }

    out.push_str("\n== UI LAYOUT REGIONS ==\n");
    for r in &bp.ui_regions {
        out.push_str(&format!("  * {r}\n"));
    }

    out.push_str("\n== SEMANTIC CONTROLS (fmos-bus) ==\n");
    for c in &bp.semantic_controls {
        out.push_str(&format!(
            "  * #{} [{}] \"{}\" -> {}\n",
            c.node_id, c.role, c.label, c.actions
        ));
    }

    if !bp.discovered_entries.is_empty() {
        out.push_str(&format!("\n== SCANNED {} ({} entries) ==\n", bp.inspect_path, bp.discovered_entries.len()));
        for ent in bp.discovered_entries.iter().take(12) {
            out.push_str(&format!("  * {ent}\n"));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Spec Sheet PDF 1.4 Export (via studio-io::PdfDoc)
// ---------------------------------------------------------------------------

fn wrap_ascii_lines(text: &str, max_cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        if raw_line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                if word.len() <= max_cols {
                    cur.push_str(word);
                } else {
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        chunk.push(ch);
                        if chunk.len() >= max_cols {
                            lines.push(chunk);
                            chunk = String::new();
                        }
                    }
                    cur = chunk;
                }
            } else if cur.len() + 1 + word.len() <= max_cols {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(cur);
                cur = String::from(word);
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines
}

/// Generates a 2-page A4 Spec Sheet PDF 1.4 combining the Creative Pipeline Spec,
/// Software Architecture Blueprint, and redacted BYOK Provider profile metadata.
/// SECURITY: Never embeds raw API key bytes!
pub fn export_spec_pdf(
    pipe: &CreativePipeline,
    bp: &SoftwareBlueprint,
    prov: &ByokProfile,
) -> Vec<u8> {
    let mut doc = PdfDoc::new(&format!("CraftStudio Pro Spec - {}", pipe.title));
    doc.author = String::from("CraftStudio Pro (FreeModOS)");

    let navy = PdfColor::rgb(18, 28, 48);
    let slate = PdfColor::rgb(34, 48, 74);
    let cyan = PdfColor::rgb(14, 165, 233);
    let emerald = PdfColor::rgb(16, 185, 129);
    let ink = PdfColor::rgb(24, 32, 46);
    let muted = PdfColor::rgb(96, 112, 136);
    let light_bg = PdfColor::rgb(241, 245, 249);
    let white = PdfColor::rgb(255, 255, 255);

    // ---- Page 1: Creative Pipeline Spec Sheet ----
    let mut p1 = PdfPage::a4();
    p1.fill_rect(36, 32, 523, 62, navy);
    p1.fill_rect(36, 90, 523, 4, cyan);
    p1.draw_text(
        52,
        62,
        18,
        PdfFont::HelveticaBold,
        white,
        "CraftStudio Pro - Creative Pipeline Spec Sheet",
    );
    p1.draw_text(
        52,
        80,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(186, 230, 253),
        &format!(
            "Pipeline: {}  |  Medium: {}  |  Recipe: {}",
            pipe.title,
            pipe.medium.label(),
            pipe.recipe_tag
        ),
    );

    // Visual 5-stage pipeline bar
    let stages = ["1. Prompt Spec", "2. Style / Neg", "3. Medium", "4. Params", "5. Output"];
    for (i, st) in stages.iter().enumerate() {
        let bx = 36 + (i as i32) * 106;
        p1.fill_rect(bx, 110, 96, 26, slate);
        p1.stroke_rect(bx, 110, 96, 26, cyan, 8);
        p1.draw_text(bx + 8, 127, 9, PdfFont::HelveticaBold, white, st);
        if i + 1 < stages.len() {
            p1.draw_line(bx + 96, 123, bx + 106, 123, cyan, 12);
        }
    }

    // Parameters summary box
    let compiled = compile_structured_prompt(pipe, prov);
    let tokens = estimate_tokens(&compiled);
    p1.fill_rect(36, 150, 523, 52, light_bg);
    p1.stroke_rect(36, 150, 523, 52, PdfColor::rgb(203, 213, 225), 6);
    p1.draw_text(
        48,
        170,
        10,
        PdfFont::HelveticaBold,
        ink,
        &format!(
            "Aspect: {} ({})   |   Seed: {}   |   Steps: {}   |   CFG: {}",
            pipe.aspect.label(),
            pipe.aspect.dimensions_hint(),
            pipe.seed,
            pipe.steps,
            pipe.cfg_display()
        ),
    );
    p1.draw_text(
        48,
        190,
        10,
        PdfFont::Helvetica,
        muted,
        &format!(
            "Output Asset: {}   |   Est. Tokens: ~{}   |   Provider: {} ({})",
            pipe.output_asset,
            tokens,
            prov.kind.short_name(),
            prov.model
        ),
    );

    // Prompt sections
    let mut y = 228;
    for (heading, body) in [
        ("Stage 1: Prompt Spec", pipe.prompt_spec.as_str()),
        ("Stage 2: Style & Lighting Modifiers", pipe.style_modifiers.as_str()),
        ("Stage 2B: Negative Prompt / Exclusions", pipe.negative_prompt.as_str()),
    ] {
        p1.draw_text(36, y, 12, PdfFont::HelveticaBold, navy, heading);
        y += 18;
        for line in wrap_ascii_lines(body, 82).into_iter().take(5) {
            p1.draw_text(44, y, 10, PdfFont::Helvetica, ink, &line);
            y += 14;
        }
        y += 12;
    }

    // Compiled structured prompt box
    p1.draw_text(36, y, 12, PdfFont::HelveticaBold, navy, "Compiled Pipeline Brief");
    y += 12;
    let box_h = (780 - y).clamp(120, 280);
    p1.fill_rect(36, y, 523, box_h, PdfColor::rgb(248, 250, 252));
    p1.stroke_rect(36, y, 523, box_h, cyan, 6);
    let mut cy = y + 18;
    let compiled_pdf = compiled.replace(MASK_LITERAL, "****");
    for line in wrap_ascii_lines(&compiled_pdf, 78) {
        if cy > y + box_h - 10 {
            break;
        }
        p1.draw_text(46, cy, 8, PdfFont::Courier, ink, &line);
        cy += 11;
    }

    p1.draw_text(
        36,
        812,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Generated offline by CraftStudio Pro (FreeModOS MIT) - Zero-Leak BYOK Masking Active",
    );
    doc.add_page(p1);

    // ---- Page 2: Software Architecture Blueprint & BYOK Security ----
    let mut p2 = PdfPage::a4();
    p2.fill_rect(36, 32, 523, 56, slate);
    p2.fill_rect(36, 84, 523, 4, emerald);
    p2.draw_text(
        52,
        60,
        16,
        PdfFont::HelveticaBold,
        white,
        &format!("Software Blueprint: {} ({})", bp.app_name, sanitize_crate_id(&bp.crate_id)),
    );
    p2.draw_text(
        52,
        76,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(167, 243, 208),
        &format!(
            "Capabilities: {}  |  Primary Formats: {}",
            bp.caps.caps_list().join(", "),
            bp.primary_format()
        ),
    );

    let mut y2 = 112;
    p2.draw_text(36, y2, 12, PdfFont::HelveticaBold, navy, "1. Crate Modules (64 KiB Stack Safe)");
    y2 += 16;
    for m in bp.modules.iter().take(8) {
        p2.draw_text(
            44,
            y2,
            9,
            PdfFont::Courier,
            ink,
            &format!("{} [{}] - {}", m.file, m.stack_budget, m.responsibility),
        );
        y2 += 14;
    }

    y2 += 10;
    p2.draw_text(36, y2, 12, PdfFont::HelveticaBold, navy, "2. Open Data Formats & UI Regions");
    y2 += 16;
    for f in bp.data_formats.iter().take(6) {
        p2.draw_text(44, y2, 9, PdfFont::Helvetica, ink, &format!("- Format: {f}"));
        y2 += 13;
    }
    for r in bp.ui_regions.iter().take(5) {
        p2.draw_text(44, y2, 9, PdfFont::Helvetica, muted, &format!("- Region: {r}"));
        y2 += 13;
    }

    y2 += 12;
    p2.draw_text(36, y2, 12, PdfFont::HelveticaBold, navy, "3. Semantic UI Controls (fmos-bus)");
    y2 += 16;
    for c in bp.semantic_controls.iter().take(8) {
        p2.draw_text(
            44,
            y2,
            9,
            PdfFont::Courier,
            ink,
            &format!("#{:02} [{}] {} ({})", c.node_id, c.role, c.label, c.actions),
        );
        y2 += 13;
    }

    // Redacted BYOK security card
    let sec_y = (y2 + 16).min(680);
    p2.fill_rect(36, sec_y, 523, 86, light_bg);
    p2.stroke_rect(36, sec_y, 523, 86, emerald, 8);
    p2.draw_text(
        48,
        sec_y + 18,
        11,
        PdfFont::HelveticaBold,
        navy,
        "4. BYOK Provider Profile (Zero-Leak Redacted)",
    );
    p2.draw_text(
        48,
        sec_y + 36,
        9,
        PdfFont::Courier,
        ink,
        &format!("Provider: {} | Model: {}", prov.kind.title(), prov.model),
    );
    p2.draw_text(
        48,
        sec_y + 52,
        9,
        PdfFont::Courier,
        ink,
        &format!("Endpoint: {}", prov.endpoint_url),
    );
    p2.draw_text(
        48,
        sec_y + 68,
        9,
        PdfFont::Courier,
        emerald,
        &format!(
            "Auth: {} (API key strictly masked; never exported)",
            if prov.has_api_key() {
                "Configured (masked)"
            } else {
                "Offline / Not Set"
            }
        ),
    );

    p2.draw_text(
        36,
        812,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Page 2 / 2 - CraftStudio Pro Blueprint & Zero-Leak Security Spec",
    );
    doc.add_page(p2);

    doc.finish()
}
