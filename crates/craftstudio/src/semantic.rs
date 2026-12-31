//! Cross-target OS-Native Semantic Control v3 tree builder, declarative `COMMANDS` schema,
//! and `OP_SEMANTIC_ACT` router for CraftStudio Pro.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER publish ANY raw `ByokProfile::api_key` characters in ANY `SemanticNode.label` or
//!   `SemanticNode.value` across all 3 tabs!
//! - `NODE_INPUT_PROV_API_KEY` MUST ALWAYS use `tree.password(...)` (`Role::Password` + `ST_SECRET`,
//!   empty value `""`).
//! - Redacted preview documents, `NID_APP_CTL` summaries, and status readouts ONLY emit constant
//!   masks (`••••`) or boolean configuration states.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec,
    SemanticAction, SemanticOutcome, SemanticTree,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{truncate_ellipsis, AppTab, CraftState, FocusField, Layout};
use crate::formats::{build_redacted_envelope_preview, sanitize_crate_id};
use crate::model::{
    AspectRatio, BlueprintSubView, ByokKind, CreativeMedium, PipelineStage, BLUEPRINT_FORMATS,
    BLUEPRINT_PRESET_NAMES, CURATED_RECIPES, OUTPUT_PRESETS,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ---------------------------------------------------------------------------

// Toolbar & Global Actions (10..19)
pub const NODE_TAB_PIPELINE: u32 = 10;
pub const NODE_TAB_BLUEPRINT: u32 = 11;
pub const NODE_TAB_PROVIDERS: u32 = 12;
pub const NODE_BTN_SAVE_ALL: u32 = 13;
pub const NODE_BTN_EXPORT_JSON: u32 = 14;
pub const NODE_BTN_EXPORT_MD: u32 = 15;
pub const NODE_BTN_EXPORT_RS: u32 = 16;
pub const NODE_BTN_EXPORT_PDF: u32 = 17;

// Tab 1: Creative Pipeline Composer (20..59)
pub const NODE_RECIPE_BASE: u32 = 20; // 20..=25 (6 curated recipes)
pub const NODE_BTN_NEW_PIPELINE: u32 = 26;
pub const NODE_BTN_DUP_PIPELINE: u32 = 27;
pub const NODE_BTN_RESET_RECIPE: u32 = 28;

pub const NODE_STAGE_BASE: u32 = 30; // 30..=34 (5 pipeline stages)
pub const NODE_INPUT_PIPE_TITLE: u32 = 35;
pub const NODE_INPUT_PROMPT_SPEC: u32 = 36;
pub const NODE_INPUT_STYLE_MOD: u32 = 37;
pub const NODE_INPUT_NEGATIVE: u32 = 38;

pub const NODE_MEDIUM_BASE: u32 = 40; // 40..=45 (6 mediums)
pub const NODE_BTN_ASPECT_CYCLE: u32 = 46;
pub const NODE_BTN_SEED_DEC: u32 = 47;
pub const NODE_BTN_SEED_INC: u32 = 48;
pub const NODE_BTN_SEED_RAND: u32 = 49;
pub const NODE_BTN_STEPS_DEC: u32 = 50;
pub const NODE_BTN_STEPS_INC: u32 = 51;
pub const NODE_BTN_CFG_DEC: u32 = 52;
pub const NODE_BTN_CFG_INC: u32 = 53;
pub const NODE_BTN_OUTPUT_CYCLE: u32 = 54;
pub const NODE_BTN_COMPILE_PROMPT: u32 = 55;
pub const NODE_BTN_COPY_PROMPT: u32 = 56;
pub const NODE_DOC_COMPILED_PREVIEW: u32 = 57;

// Tab 2: Software Blueprint Crafter (60..81)
pub const NODE_BP_PRESET_BASE: u32 = 60; // 60..=63 (4 built-in blueprints)
pub const NODE_BTN_SCAN_HOME: u32 = 64;
pub const NODE_BTN_GEN_SCAFFOLD: u32 = 65;
pub const NODE_INPUT_BP_NAME: u32 = 66;
pub const NODE_INPUT_BP_CRATE: u32 = 67;
pub const NODE_INPUT_BP_PATH: u32 = 68;
pub const NODE_CHK_CAP_HOME: u32 = 69;
pub const NODE_CHK_CAP_NET: u32 = 70;
pub const NODE_CHK_CAP_AUDIO: u32 = 71;
pub const NODE_CHK_CAP_CLIP: u32 = 72;
pub const NODE_BTN_BP_FORMAT_CYCLE: u32 = 73;
pub const NODE_BP_SUB_BASE: u32 = 74; // 74..=77 (4 sub-views)
pub const NODE_BTN_BP_SCROLL_UP: u32 = 78;
pub const NODE_BTN_BP_SCROLL_DOWN: u32 = 79;
pub const NODE_DOC_BP_PREVIEW: u32 = 80;
pub const NODE_BTN_BP_COPY: u32 = 81;

// Tab 3: BYOK Provider Profiles — Zero-Leak (82..98)
pub const NODE_PROV_ITEM_BASE: u32 = 82; // 82..=85 (4 providers)
pub const NODE_INPUT_PROV_URL: u32 = 86;
pub const NODE_INPUT_PROV_MODEL: u32 = 87;
pub const NODE_INPUT_PROV_API_KEY: u32 = 88; // Role::Password + ST_SECRET, ALWAYS value=""
pub const NODE_BTN_CLEAR_KEY: u32 = 89;
pub const NODE_BTN_TIMEOUT_DEC: u32 = 90;
pub const NODE_BTN_TIMEOUT_INC: u32 = 91;
pub const NODE_BTN_MAXTOK_DEC: u32 = 92;
pub const NODE_BTN_MAXTOK_INC: u32 = 93;
pub const NODE_CHK_VERIFY_TLS: u32 = 94;
pub const NODE_CHK_PACK_META: u32 = 95;
pub const NODE_BTN_VALIDATE_PROV: u32 = 96;
pub const NODE_BTN_RESET_PROV: u32 = 97;
pub const NODE_DOC_AUTH_PREVIEW: u32 = 98;

// Readouts, Sliders & Scroll Containers (100..139)
pub const NODE_BRAND_STATUS: u32 = 100;
pub const NODE_STATUS_BAR: u32 = 101;
pub const NODE_LIST_RECIPES: u32 = 105;
pub const NODE_LIST_BP_PRESETS: u32 = 106;
pub const NODE_LIST_PROVIDERS: u32 = 107;

pub const NODE_LBL_TOKEN_EST: u32 = 110;
pub const NODE_LBL_SEED_VAL: u32 = 111; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_LBL_STEPS_VAL: u32 = 112; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_LBL_CFG_VAL: u32 = 113; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_LBL_STAGE_HINT: u32 = 114;

pub const NODE_LBL_SCAN_SUMMARY: u32 = 120;
pub const NODE_LBL_BP_MODULES: u32 = 121;
pub const NODE_LBL_BP_SEMANTIC: u32 = 122;
pub const NODE_LBL_BP_EXPORTS: u32 = 123;

pub const NODE_LBL_SEC_GUARD: u32 = 130;
pub const NODE_LBL_KEY_STATUS: u32 = 131;
pub const NODE_LBL_TIMEOUT_VAL: u32 = 132; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const NODE_LBL_MAXTOK_VAL: u32 = 133; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<pipeline|blueprint|providers>",
        summary: "Switch active studio tab",
    },
    CommandSpec {
        verb: "recipe",
        args: "<0..5|new|dup|reset>",
        summary: "Load curated recipe or create/dup/reset",
    },
    CommandSpec {
        verb: "stage",
        args: "<1..5|spec|style|medium|params|output>",
        summary: "Select active pipeline stage",
    },
    CommandSpec {
        verb: "title",
        args: "<TEXT>",
        summary: "Set creative pipeline title",
    },
    CommandSpec {
        verb: "prompt",
        args: "<TEXT>",
        summary: "Set Stage 1 prompt specification",
    },
    CommandSpec {
        verb: "style",
        args: "<TEXT>",
        summary: "Set Stage 2 style & lighting modifiers",
    },
    CommandSpec {
        verb: "negative",
        args: "<TEXT>",
        summary: "Set Stage 2 negative prompt exclusions",
    },
    CommandSpec {
        verb: "medium",
        args: "<photo|vector|video|3d|audio|office>",
        summary: "Select target creative medium",
    },
    CommandSpec {
        verb: "aspect",
        args: "<next|1:1|16:9|4:3|9:16|21:9|a4>",
        summary: "Set or cycle aspect ratio",
    },
    CommandSpec {
        verb: "seed",
        args: "<+N|-N|=N|rand>",
        summary: "Adjust, set, or randomize seed",
    },
    CommandSpec {
        verb: "steps",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust diffusion steps (8..100)",
    },
    CommandSpec {
        verb: "cfg",
        args: "<+N|-N|=N|X.Y|inc|dec>",
        summary: "Adjust CFG guidance scale (1.0..15.0)",
    },
    CommandSpec {
        verb: "output",
        args: "<next|TEXT>",
        summary: "Cycle or set output asset target",
    },
    CommandSpec {
        verb: "compile",
        args: "",
        summary: "Recompile structured prompt & tokens",
    },
    CommandSpec {
        verb: "copy",
        args: "<prompt|blueprint>",
        summary: "Copy compiled prompt or blueprint output",
    },
    CommandSpec {
        verb: "bp.preset",
        args: "<0..3>",
        summary: "Load built-in software blueprint preset",
    },
    CommandSpec {
        verb: "bp.name",
        args: "<TEXT>",
        summary: "Set blueprint app display name",
    },
    CommandSpec {
        verb: "bp.crate",
        args: "<ID>",
        summary: "Set blueprint Rust crate identifier",
    },
    CommandSpec {
        verb: "bp.path",
        args: "<PATH>",
        summary: "Set local inspection folder path",
    },
    CommandSpec {
        verb: "bp.scan",
        args: "",
        summary: "Scan local folder into blueprint",
    },
    CommandSpec {
        verb: "bp.format",
        args: "<next|0..4>",
        summary: "Cycle or set primary blueprint format",
    },
    CommandSpec {
        verb: "bp.cap",
        args: "<home|net|audio|clip> [on|off|toggle]",
        summary: "Toggle blueprint capability flag",
    },
    CommandSpec {
        verb: "bp.view",
        args: "<overview|markdown|cargo|semantic>",
        summary: "Switch blueprint output preview tab",
    },
    CommandSpec {
        verb: "bp.generate",
        args: "",
        summary: "Regenerate Markdown/Cargo/semantic scaffold",
    },
    CommandSpec {
        verb: "bp.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll blueprint output preview",
    },
    CommandSpec {
        verb: "prov.select",
        args: "<openai|gemini|anthropic|ollama|0..3>",
        summary: "Select active BYOK provider profile",
    },
    CommandSpec {
        verb: "prov.url",
        args: "<URL>",
        summary: "Set active provider endpoint URL",
    },
    CommandSpec {
        verb: "prov.model",
        args: "<MODEL>",
        summary: "Set active provider model ID",
    },
    CommandSpec {
        verb: "prov.clear_key",
        args: "",
        summary: "Zeroize & clear active provider API key",
    },
    CommandSpec {
        verb: "prov.timeout",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust provider timeout seconds (5..180)",
    },
    CommandSpec {
        verb: "prov.max_tokens",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust provider max tokens (256..16384)",
    },
    CommandSpec {
        verb: "prov.tls",
        args: "<on|off|toggle>",
        summary: "Toggle TLS certificate verification",
    },
    CommandSpec {
        verb: "prov.meta",
        args: "<on|off|toggle>",
        summary: "Toggle non-secret pack metadata export",
    },
    CommandSpec {
        verb: "prov.validate",
        args: "",
        summary: "Validate active BYOK provider profile",
    },
    CommandSpec {
        verb: "prov.reset",
        args: "",
        summary: "Reset active provider profile defaults",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save workspace & redacted profiles",
    },
    CommandSpec {
        verb: "export",
        args: "<json|md|rs|pdf>",
        summary: "Export pack, blueprint, scaffold, or PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active workspace status readout",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticSideEffect {
    None,
    SaveWorkspace,
    ExportJson,
    ExportMd,
    ExportRs,
    ExportPdf,
    ScanHome,
    CopyCompiledPrompt,
    CopyBlueprintOutput,
}

fn tab_slug(tab: AppTab) -> &'static str {
    match tab {
        AppTab::Pipeline => "pipeline",
        AppTab::Blueprint => "blueprint",
        AppTab::Providers => "providers",
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CraftStudio Pro.
pub fn schema_json(state: &CraftState, lay: &Layout) -> String {
    let tree = build_semantic_tree(state, lay);
    format_schema_json("craftstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(state: &CraftState, lay: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, zero secret chars!)
    let prof = state.active_profile();
    let ctl_summary = format!(
        "tab={} | {} | {} {} ~{}tok | bp={} | prov={}",
        tab_slug(state.tab),
        truncate_ellipsis(&state.pipeline.title, 20),
        state.pipeline.medium.label(),
        state.pipeline.aspect.label(),
        state.estimated_tokens,
        sanitize_crate_id(&state.blueprint.crate_id),
        prof.kind.short_name(),
    );
    tree.app_control(lay.app_control, "CraftStudio Control", &ctl_summary);

    // 1. Always-visible top toolbar
    let brand_val = format!("{} | {}", prof.kind.short_name(), prof.model);
    tree.label_val(NODE_BRAND_STATUS, lay.brand_readout, "Active Profile", &brand_val);

    tree.tab(
        NODE_TAB_PIPELINE,
        lay.tabs[0],
        "Creative Pipeline Tab",
        state.tab == AppTab::Pipeline,
        false,
    );
    tree.tab(
        NODE_TAB_BLUEPRINT,
        lay.tabs[1],
        "Blueprint Crafter Tab",
        state.tab == AppTab::Blueprint,
        false,
    );
    tree.tab(
        NODE_TAB_PROVIDERS,
        lay.tabs[2],
        "BYOK Providers Tab",
        state.tab == AppTab::Providers,
        false,
    );

    tree.button(NODE_BTN_SAVE_ALL, lay.btn_save, "Save Workspace", true, false);
    tree.button(
        NODE_BTN_EXPORT_JSON,
        lay.btn_exp_json,
        "Export .craft.json",
        true,
        false,
    );
    tree.button(
        NODE_BTN_EXPORT_MD,
        lay.btn_exp_md,
        "Export Blueprint .md",
        true,
        false,
    );
    tree.button(
        NODE_BTN_EXPORT_RS,
        lay.btn_exp_rs,
        "Export Scaffold .rs",
        true,
        false,
    );
    tree.button(
        NODE_BTN_EXPORT_PDF,
        lay.btn_exp_pdf,
        "Export Spec PDF",
        true,
        false,
    );

    // 2. Active tab nodes
    match state.tab {
        AppTab::Pipeline => build_pipeline_nodes(state, lay, &mut tree),
        AppTab::Blueprint => build_blueprint_nodes(state, lay, &mut tree),
        AppTab::Providers => build_providers_nodes(state, lay, &mut tree),
    }

    // 3. Status bar readout
    tree.label_val(NODE_STATUS_BAR, lay.status_left, "Status", &state.status_text);

    tree
}

fn build_pipeline_nodes(state: &CraftState, lay: &Layout, tree: &mut SemanticTree) {
    let rec_pos = format!("{}/{}", state.active_recipe + 1, CURATED_RECIPES.len());
    tree.scrollarea(
        NODE_LIST_RECIPES,
        lay.sidebar_list_hdr,
        "Curated Recipes List",
        &rec_pos,
    );
    for (i, rec) in CURATED_RECIPES.iter().enumerate() {
        let label = format!("Recipe: {}", rec.name);
        let val = format!("{} | {}", rec.badge, rec.aspect.label());
        tree.list_item_in(
            NODE_RECIPE_BASE + i as u32,
            NODE_LIST_RECIPES,
            lay.recipe_cards[i],
            &label,
            &val,
            state.active_recipe == i,
        );
    }

    tree.button(NODE_BTN_NEW_PIPELINE, lay.btn_new_pipe, "New Blank Pipeline", true, false);
    tree.button(NODE_BTN_DUP_PIPELINE, lay.btn_dup_pipe, "Duplicate Pipeline", true, false);
    tree.button(
        NODE_BTN_RESET_RECIPE,
        lay.btn_reset_recipe,
        "Reset Curated Recipe",
        true,
        false,
    );

    for (i, stage) in PipelineStage::ALL.iter().enumerate() {
        tree.button(
            NODE_STAGE_BASE + i as u32,
            lay.stage_pills[i],
            stage.full_label(),
            true,
            state.active_stage == *stage,
        );
    }

    tree.textbox(
        NODE_INPUT_PIPE_TITLE,
        lay.in_pipe_title,
        "Pipeline Title",
        &state.pipeline.title,
        state.focus == Some(FocusField::PipeTitle),
    );
    tree.label_val(
        NODE_LBL_STAGE_HINT,
        lay.lbl_stage_hint,
        "Active Stage",
        state.active_stage.hint(),
    );
    tree.textbox(
        NODE_INPUT_PROMPT_SPEC,
        lay.in_prompt_spec,
        "Prompt Spec",
        &state.pipeline.prompt_spec,
        state.focus == Some(FocusField::PromptSpec),
    );
    tree.textbox(
        NODE_INPUT_STYLE_MOD,
        lay.in_style_mod,
        "Style & Lighting",
        &state.pipeline.style_modifiers,
        state.focus == Some(FocusField::StyleModifiers),
    );
    tree.textbox(
        NODE_INPUT_NEGATIVE,
        lay.in_negative,
        "Negative Prompt",
        &state.pipeline.negative_prompt,
        state.focus == Some(FocusField::NegativePrompt),
    );

    for (i, m) in CreativeMedium::ALL.iter().enumerate() {
        let lbl = format!("Medium: {}", m.label());
        tree.button(
            NODE_MEDIUM_BASE + i as u32,
            lay.medium_btns[i],
            &lbl,
            true,
            state.pipeline.medium == *m,
        );
    }

    let aspect_lbl = format!("Aspect Ratio: {}", state.pipeline.aspect.label());
    tree.button(NODE_BTN_ASPECT_CYCLE, lay.btn_aspect, &aspect_lbl, true, false);

    tree.button(
        NODE_BTN_SEED_DEC,
        lay.btn_seed_dec,
        "Decrease Seed",
        state.pipeline.seed > 0,
        false,
    );
    let seed_val = format!("{}", state.pipeline.seed);
    tree.slider(
        NODE_LBL_SEED_VAL,
        lay.lbl_seed_val,
        "Seed",
        &seed_val,
        true,
        false,
    );
    tree.button(NODE_BTN_SEED_INC, lay.btn_seed_inc, "Increase Seed", true, false);
    tree.button(NODE_BTN_SEED_RAND, lay.btn_seed_rand, "Randomize Seed", true, false);

    let out_lbl = format!(
        "Output Asset: {}",
        truncate_ellipsis(&state.pipeline.output_asset, 32)
    );
    tree.button(NODE_BTN_OUTPUT_CYCLE, lay.btn_output, &out_lbl, true, false);

    tree.button(
        NODE_BTN_STEPS_DEC,
        lay.btn_steps_dec,
        "Decrease Steps",
        state.pipeline.steps > 8,
        false,
    );
    let steps_val = format!("{} steps", state.pipeline.steps);
    tree.slider(
        NODE_LBL_STEPS_VAL,
        lay.lbl_steps_val,
        "Steps",
        &steps_val,
        true,
        false,
    );
    tree.button(
        NODE_BTN_STEPS_INC,
        lay.btn_steps_inc,
        "Increase Steps",
        state.pipeline.steps < 100,
        false,
    );

    tree.button(
        NODE_BTN_CFG_DEC,
        lay.btn_cfg_dec,
        "Decrease CFG",
        state.pipeline.cfg_tenths > 10,
        false,
    );
    let cfg_val = state.pipeline.cfg_display();
    tree.slider(
        NODE_LBL_CFG_VAL,
        lay.lbl_cfg_val,
        "CFG Scale",
        &cfg_val,
        true,
        false,
    );
    tree.button(
        NODE_BTN_CFG_INC,
        lay.btn_cfg_inc,
        "Increase CFG",
        state.pipeline.cfg_tenths < 150,
        false,
    );

    let tok_val = format!("~{} tokens", state.estimated_tokens);
    tree.label_val(NODE_LBL_TOKEN_EST, lay.lbl_token_est, "Token Estimate", &tok_val);
    tree.button(NODE_BTN_COMPILE_PROMPT, lay.btn_compile, "Compile Pipeline", true, false);
    tree.button(NODE_BTN_COPY_PROMPT, lay.btn_copy_prompt, "Copy Compiled Prompt", true, false);

    tree.document(
        NODE_DOC_COMPILED_PREVIEW,
        lay.doc_prompt_preview,
        "Compiled Prompt Preview",
        &state.compiled_prompt,
        false,
    );
}

fn build_blueprint_nodes(state: &CraftState, lay: &Layout, tree: &mut SemanticTree) {
    let bp = &state.blueprint;

    let bp_pos = format!("{}/{}", bp.preset_idx + 1, BLUEPRINT_PRESET_NAMES.len());
    tree.scrollarea(
        NODE_LIST_BP_PRESETS,
        lay.sidebar_list_hdr,
        "Blueprint Presets List",
        &bp_pos,
    );
    for (i, (name, sub)) in BLUEPRINT_PRESET_NAMES.iter().enumerate() {
        let lbl = format!("Blueprint: {name}");
        tree.list_item_in(
            NODE_BP_PRESET_BASE + i as u32,
            NODE_LIST_BP_PRESETS,
            lay.bp_preset_cards[i],
            &lbl,
            sub,
            bp.preset_idx == i,
        );
    }

    tree.textbox(
        NODE_INPUT_BP_PATH,
        lay.in_bp_path,
        "Inspect Folder Path",
        &bp.inspect_path,
        state.focus == Some(FocusField::BpInspectPath),
    );
    tree.button(NODE_BTN_SCAN_HOME, lay.btn_scan_home, "Scan /home Folder", true, false);

    let scan_val = if bp.discovered_entries.is_empty() {
        String::from("Using built-in architecture preset")
    } else {
        format!("{} local item(s) inspected", bp.discovered_entries.len())
    };
    tree.label_val(
        NODE_LBL_SCAN_SUMMARY,
        lay.lbl_scan_summary,
        "Workspace Scan",
        &scan_val,
    );
    tree.button(
        NODE_BTN_GEN_SCAFFOLD,
        lay.btn_gen_scaffold,
        "Generate Rust Scaffold",
        true,
        false,
    );

    tree.textbox(
        NODE_INPUT_BP_NAME,
        lay.in_bp_name,
        "Blueprint App Name",
        &bp.app_name,
        state.focus == Some(FocusField::BpAppName),
    );
    tree.textbox(
        NODE_INPUT_BP_CRATE,
        lay.in_bp_crate,
        "Crate Identifier",
        &bp.crate_id,
        state.focus == Some(FocusField::BpCrateId),
    );
    let fmt_lbl = format!("Data Format: {}", bp.primary_format());
    tree.button(NODE_BTN_BP_FORMAT_CYCLE, lay.btn_bp_format, &fmt_lbl, true, false);

    tree.checkbox(NODE_CHK_CAP_HOME, lay.chk_cap_home, "Cap: home-files", bp.caps.home_files, true);
    tree.checkbox(NODE_CHK_CAP_NET, lay.chk_cap_net, "Cap: network", bp.caps.network, true);
    tree.checkbox(NODE_CHK_CAP_AUDIO, lay.chk_cap_audio, "Cap: audio", bp.caps.audio, true);
    tree.checkbox(NODE_CHK_CAP_CLIP, lay.chk_cap_clip, "Cap: clipboard", bp.caps.clipboard, true);

    let mod_val = format!("{} modules | {} regions", bp.modules.len(), bp.ui_regions.len());
    tree.label_val(NODE_LBL_BP_MODULES, lay.lbl_bp_modules, "Architecture", &mod_val);

    for (i, sub) in BlueprintSubView::ALL.iter().enumerate() {
        tree.tab(
            NODE_BP_SUB_BASE + i as u32,
            lay.bp_sub_tabs[i],
            sub.label(),
            state.bp_sub == *sub,
            false,
        );
    }

    tree.button(NODE_BTN_BP_COPY, lay.btn_bp_copy, "Copy Blueprint Output", true, false);
    tree.button(
        NODE_BTN_BP_SCROLL_UP,
        lay.btn_bp_up,
        "Scroll Blueprint Up",
        state.bp_scroll > 0,
        false,
    );
    tree.button(NODE_BTN_BP_SCROLL_DOWN, lay.btn_bp_down, "Scroll Blueprint Down", true, false);

    let preview = state.blueprint_view_text();
    let snippet: String = preview
        .lines()
        .skip(state.bp_scroll)
        .take(4)
        .collect::<Vec<_>>()
        .join(" | ");
    tree.document(
        NODE_DOC_BP_PREVIEW,
        lay.doc_bp_preview,
        "Blueprint Output Preview",
        &snippet,
        false,
    );

    let sem_val = format!("{} fmos-bus controls planned", bp.semantic_controls.len());
    tree.label_val(NODE_LBL_BP_SEMANTIC, lay.lbl_bp_semantic, "Semantic Plan", &sem_val);
    let exp_val = format!("{}.md + Cargo.toml + semantic.rs", sanitize_crate_id(&bp.crate_id));
    tree.label_val(NODE_LBL_BP_EXPORTS, lay.lbl_bp_exports, "Scaffold Outputs", &exp_val);
}

fn build_providers_nodes(state: &CraftState, lay: &Layout, tree: &mut SemanticTree) {
    let prov_pos = format!("{}/{}", state.active_provider.index() + 1, ByokKind::ALL.len());
    tree.scrollarea(
        NODE_LIST_PROVIDERS,
        lay.sidebar_list_hdr,
        "BYOK Providers List",
        &prov_pos,
    );
    for (i, kind) in ByokKind::ALL.iter().enumerate() {
        let p = &state.profiles[i];
        let lbl = format!("Provider: {}", kind.title());
        // SECURITY: Only emit model + boolean key status (never raw api_key!)
        let val = format!("{} | {}", p.model, p.key_status_label());
        tree.list_item_in(
            NODE_PROV_ITEM_BASE + i as u32,
            NODE_LIST_PROVIDERS,
            lay.prov_cards[i],
            &lbl,
            &val,
            state.active_provider == *kind,
        );
    }

    tree.label_val(
        NODE_LBL_SEC_GUARD,
        lay.lbl_sec_guard,
        "Zero-Leak Security",
        "API keys ALWAYS masked (••••) in UI, semantic tree (ST_SECRET) & exports",
    );

    let prof = state.active_profile();
    tree.label_val(
        NODE_LBL_KEY_STATUS,
        lay.lbl_key_status,
        "API Key Status",
        prof.key_status_label(),
    );

    tree.textbox(
        NODE_INPUT_PROV_URL,
        lay.in_prov_url,
        "Provider Endpoint URL",
        &prof.endpoint_url,
        state.focus == Some(FocusField::ProvUrl),
    );
    tree.textbox(
        NODE_INPUT_PROV_MODEL,
        lay.in_prov_model,
        "Provider Model ID",
        &prof.model,
        state.focus == Some(FocusField::ProvModel),
    );

    // CRITICAL SECURITY INVARIANT: ALWAYS Role::Password + ST_SECRET + empty value ""!
    tree.password(
        NODE_INPUT_PROV_API_KEY,
        lay.in_prov_api_key,
        "API Key (Always Masked)",
        state.focus == Some(FocusField::ProvApiKey),
    );
    tree.button(
        NODE_BTN_CLEAR_KEY,
        lay.btn_clear_key,
        "Clear API Key",
        prof.has_api_key(),
        false,
    );

    tree.button(
        NODE_BTN_TIMEOUT_DEC,
        lay.btn_timeout_dec,
        "Decrease Timeout",
        prof.timeout_secs > 5,
        false,
    );
    let to_val = format!("{}s", prof.timeout_secs);
    tree.slider(
        NODE_LBL_TIMEOUT_VAL,
        lay.lbl_timeout_val,
        "Timeout",
        &to_val,
        true,
        false,
    );
    tree.button(
        NODE_BTN_TIMEOUT_INC,
        lay.btn_timeout_inc,
        "Increase Timeout",
        prof.timeout_secs < 180,
        false,
    );

    tree.button(
        NODE_BTN_MAXTOK_DEC,
        lay.btn_maxtok_dec,
        "Decrease Max Tokens",
        prof.max_tokens > 256,
        false,
    );
    let mt_val = format!("{}", prof.max_tokens);
    tree.slider(
        NODE_LBL_MAXTOK_VAL,
        lay.lbl_maxtok_val,
        "Max Tokens",
        &mt_val,
        true,
        false,
    );
    tree.button(
        NODE_BTN_MAXTOK_INC,
        lay.btn_maxtok_inc,
        "Increase Max Tokens",
        prof.max_tokens < 16384,
        false,
    );

    tree.checkbox(
        NODE_CHK_VERIFY_TLS,
        lay.chk_verify_tls,
        "Verify TLS Certificates",
        prof.verify_tls,
        true,
    );
    tree.checkbox(
        NODE_CHK_PACK_META,
        lay.chk_pack_meta,
        "Include Endpoint Metadata in Pack",
        prof.include_meta_in_pack,
        true,
    );
    tree.button(
        NODE_BTN_VALIDATE_PROV,
        lay.btn_validate_prov,
        "Validate Provider Profile",
        true,
        false,
    );
    tree.button(
        NODE_BTN_RESET_PROV,
        lay.btn_reset_prov,
        "Reset Provider Defaults",
        true,
        false,
    );

    // Strictly redacted auth preview (uses MASK_LITERAL `••••` ONLY)
    let auth_preview = build_redacted_envelope_preview(&state.pipeline, prof);
    let summary: String = auth_preview
        .lines()
        .take(3)
        .collect::<Vec<_>>()
        .join(" | ");
    tree.document(
        NODE_DOC_AUTH_PREVIEW,
        lay.doc_auth_preview,
        "Redacted Auth Envelope Preview",
        &summary,
        false,
    );
}

// ---------------------------------------------------------------------------
// Parsing & Adjustment Helpers (zero-float)
// ---------------------------------------------------------------------------

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(!cur)
    } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
        Some(true)
    } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

/// Parse decimal tenths like `"7.5"` -> `75` without any float arithmetic.
fn parse_cfg_decimal_tenths(s: &str) -> Option<i32> {
    let t = s.trim().strip_prefix('=').unwrap_or(s.trim()).trim();
    let (whole_s, frac_s) = t.split_once('.')?;
    if whole_s.is_empty() || frac_s.is_empty() || !whole_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let first_frac = frac_s.bytes().next()?;
    if !first_frac.is_ascii_digit() || !frac_s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = whole_s.parse::<i32>().ok()?;
    let tenths = (first_frac - b'0') as i32;
    Some((whole * 10 + tenths).clamp(10, 150))
}

fn adjust_seed(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let a = arg.trim();
    if a.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(a, "rand") || verb_eq(a, "random") {
        state.randomize_seed();
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(a, state.pipeline.seed as i32, 100, 0, 9_999_999) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_seed(next.max(0) as u64);
    state.set_status(format!("Seed set to {}", state.pipeline.seed), false);
    SemanticOutcome::Ok
}

fn adjust_steps(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let a = arg
        .trim()
        .strip_suffix("steps")
        .or_else(|| arg.trim().strip_suffix("stp"))
        .unwrap_or(arg.trim())
        .trim();
    let Some(next) = parse_adjust_delta(a, state.pipeline.steps as i32, 4, 8, 100) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_steps(next as u16);
    state.set_status(format!("Steps set to {}", state.pipeline.steps), false);
    SemanticOutcome::Ok
}

fn adjust_cfg(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let a = arg.trim();
    if a.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if let Some(tenths) = parse_cfg_decimal_tenths(a) {
        state.set_cfg_tenths(tenths as u16);
        state.set_status(format!("CFG scale set to {}", state.pipeline.cfg_display()), false);
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(a, state.pipeline.cfg_tenths as i32, 5, 10, 150) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_cfg_tenths(next as u16);
    state.set_status(format!("CFG scale set to {}", state.pipeline.cfg_display()), false);
    SemanticOutcome::Ok
}

fn adjust_timeout(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let a = arg.trim().strip_suffix('s').unwrap_or(arg.trim()).trim();
    let cur = state.active_profile().timeout_secs as i32;
    let Some(next) = parse_adjust_delta(a, cur, 5, 5, 180) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_timeout(next as u16);
    state.set_status(
        format!("Provider timeout set to {}s", state.active_profile().timeout_secs),
        false,
    );
    SemanticOutcome::Ok
}

fn adjust_max_tokens(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let a = arg.trim();
    if a.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(a, "inc") {
        state.step_max_tokens(true);
        state.set_status(
            format!("Max tokens set to {}", state.active_profile().max_tokens),
            false,
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(a, "dec") {
        state.step_max_tokens(false);
        state.set_status(
            format!("Max tokens set to {}", state.active_profile().max_tokens),
            false,
        );
        return SemanticOutcome::Ok;
    }
    let cur = state.active_profile().max_tokens as i32;
    let Some(next) = parse_adjust_delta(a, cur, 512, 256, 16384) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_max_tokens(next as u16);
    state.set_status(
        format!("Max tokens set to {}", state.active_profile().max_tokens),
        false,
    );
    SemanticOutcome::Ok
}

fn handle_bp_scroll(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.bp_max_scroll();
    if verb_eq(s, "up") {
        state.bp_scroll = state.bp_scroll.saturating_sub(4);
    } else if verb_eq(s, "down") {
        state.bp_scroll = state.bp_scroll.saturating_add(4).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.bp_scroll = state.bp_scroll.saturating_sub(12);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.bp_scroll = state.bp_scroll.saturating_add(12).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.bp_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.bp_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, state.bp_scroll as i32, 4, 0, max_s as i32) {
        state.bp_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Blueprint scroll line {}", state.bp_scroll + 1), false);
    SemanticOutcome::Ok
}

fn handle_sidebar_scroll(state: &mut CraftState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    let step: isize = if verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "page_up") {
        -1
    } else if verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "page_down") {
        1
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        -99
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        99
    } else {
        return SemanticOutcome::Unsupported;
    };

    match state.tab {
        AppTab::Pipeline => {
            let max_i = CURATED_RECIPES.len() - 1;
            let next = (state.active_recipe as isize + step).clamp(0, max_i as isize) as usize;
            state.apply_recipe(next);
        }
        AppTab::Blueprint => {
            let max_i = BLUEPRINT_PRESET_NAMES.len() - 1;
            let next = (state.blueprint.preset_idx as isize + step).clamp(0, max_i as isize) as usize;
            state.apply_blueprint_preset(next);
        }
        AppTab::Providers => {
            let max_i = ByokKind::ALL.len() - 1;
            let next =
                (state.active_provider.index() as isize + step).clamp(0, max_i as isize) as usize;
            state.select_provider(ByokKind::ALL[next]);
        }
    }
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `CraftState`.
pub fn execute_command(
    state: &mut CraftState,
    raw: &str,
) -> (SemanticOutcome, SemanticSideEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let target = if verb_eq(a, "pipeline") || a == "0" || a == "1" {
            AppTab::Pipeline
        } else if verb_eq(a, "blueprint") || verb_eq(a, "bp") || a == "2" {
            AppTab::Blueprint
        } else if verb_eq(a, "providers") || verb_eq(a, "provider") || verb_eq(a, "byok") || a == "3" {
            AppTab::Providers
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.switch_tab(target);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "recipe") {
        let a = args.trim();
        if verb_eq(a, "new") || verb_eq(a, "blank") {
            state.new_blank_pipeline();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if verb_eq(a, "dup") || verb_eq(a, "duplicate") {
            state.duplicate_pipeline();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if verb_eq(a, "reset") {
            state.reset_active_recipe();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if let Ok(idx) = a.parse::<usize>() {
            if idx < CURATED_RECIPES.len() {
                state.apply_recipe(idx);
                return (SemanticOutcome::Ok, SemanticSideEffect::None);
            }
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        if let Some((idx, _)) = CURATED_RECIPES
            .iter()
            .enumerate()
            .find(|(_, r)| r.name.eq_ignore_ascii_case(a) || r.badge.eq_ignore_ascii_case(a))
        {
            state.apply_recipe(idx);
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    if verb_eq(verb, "stage") {
        let a = args.trim();
        let st = if a == "1" || verb_eq(a, "spec") || verb_eq(a, "prompt") {
            PipelineStage::PromptSpec
        } else if a == "2" || verb_eq(a, "style") || verb_eq(a, "negative") {
            PipelineStage::StyleNegative
        } else if a == "3" || verb_eq(a, "medium") {
            PipelineStage::TargetMedium
        } else if a == "4" || verb_eq(a, "params") || verb_eq(a, "parameters") {
            PipelineStage::Parameters
        } else if a == "5" || verb_eq(a, "output") {
            PipelineStage::OutputAsset
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.select_stage(st);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "title") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.pipeline.title = String::from(txt);
        state.recompile();
        state.set_status(format!("Pipeline title: {}", truncate_ellipsis(txt, 36)), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prompt") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.pipeline.prompt_spec = String::from(txt);
        state.active_stage = PipelineStage::PromptSpec;
        state.recompile();
        state.set_status(format!("Prompt spec updated (~{} tok)", state.estimated_tokens), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "style") {
        let txt = unquote_if_wrapped(args);
        state.pipeline.style_modifiers = String::from(txt);
        state.active_stage = PipelineStage::StyleNegative;
        state.recompile();
        state.set_status(String::from("Style modifiers updated"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "negative") {
        let txt = unquote_if_wrapped(args);
        state.pipeline.negative_prompt = String::from(txt);
        state.active_stage = PipelineStage::StyleNegative;
        state.recompile();
        state.set_status(String::from("Negative prompt updated"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "medium") {
        let a = args.trim();
        let m = if verb_eq(a, "photo") || a == "0" {
            CreativeMedium::Photo
        } else if verb_eq(a, "vector") || a == "1" {
            CreativeMedium::Vector
        } else if verb_eq(a, "video") || a == "2" {
            CreativeMedium::Video
        } else if verb_eq(a, "3d") || verb_eq(a, "threed") || a == "3" {
            CreativeMedium::ThreeD
        } else if verb_eq(a, "audio") || a == "4" {
            CreativeMedium::Audio
        } else if verb_eq(a, "office") || a == "5" {
            CreativeMedium::Office
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.set_medium(m);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "aspect") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_aspect();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        let ratio = if a == "1:1" || verb_eq(a, "square") {
            AspectRatio::Square1x1
        } else if a == "16:9" || verb_eq(a, "wide") {
            AspectRatio::Wide16x9
        } else if a == "4:3" || verb_eq(a, "classic") {
            AspectRatio::Classic4x3
        } else if a == "9:16" || verb_eq(a, "portrait") {
            AspectRatio::Portrait9x16
        } else if a == "21:9" || verb_eq(a, "cinema") {
            AspectRatio::Cinema21x9
        } else if verb_eq(a, "a4") || verb_eq(a, "print") {
            AspectRatio::PrintA4
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.pipeline.aspect = ratio;
        state.active_stage = PipelineStage::Parameters;
        state.recompile();
        state.set_status(
            format!("Aspect ratio: {} ({})", ratio.label(), ratio.dimensions_hint()),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "seed") {
        return (adjust_seed(state, args), SemanticSideEffect::None);
    }

    if verb_eq(verb, "steps") {
        return (adjust_steps(state, args), SemanticSideEffect::None);
    }

    if verb_eq(verb, "cfg") {
        return (adjust_cfg(state, args), SemanticSideEffect::None);
    }

    if verb_eq(verb, "output") {
        let a = unquote_if_wrapped(args);
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_output_asset();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        if let Ok(idx) = a.parse::<usize>() {
            if idx < OUTPUT_PRESETS.len() {
                state.output_preset_idx = idx;
                state.pipeline.output_asset = String::from(OUTPUT_PRESETS[idx]);
                state.active_stage = PipelineStage::OutputAsset;
                state.recompile();
                state.set_status(format!("Output target: {}", state.pipeline.output_asset), false);
                return (SemanticOutcome::Ok, SemanticSideEffect::None);
            }
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.pipeline.output_asset = String::from(a);
        state.active_stage = PipelineStage::OutputAsset;
        state.recompile();
        state.set_status(format!("Output target: {}", state.pipeline.output_asset), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "compile") {
        state.active_stage = PipelineStage::OutputAsset;
        state.recompile();
        state.set_status(
            format!("Compiled structured prompt (~{} tok)", state.estimated_tokens),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "copy") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "prompt") {
            return (SemanticOutcome::Ok, SemanticSideEffect::CopyCompiledPrompt);
        }
        if verb_eq(a, "blueprint") || verb_eq(a, "bp") {
            return (SemanticOutcome::Ok, SemanticSideEffect::CopyBlueprintOutput);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    // Tab 2: Blueprint Crafter commands
    if verb_eq(verb, "bp.preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if idx >= BLUEPRINT_PRESET_NAMES.len() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.apply_blueprint_preset(idx);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.name") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.blueprint.app_name = String::from(txt);
        state.set_status(format!("Blueprint app name: {txt}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.crate") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.blueprint.crate_id = String::from(txt);
        state.set_status(
            format!("Blueprint crate id: {}", sanitize_crate_id(txt)),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.path") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.blueprint.inspect_path = String::from(txt);
        state.set_status(format!("Inspect path: {txt}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.scan") {
        return (SemanticOutcome::Ok, SemanticSideEffect::ScanHome);
    }

    if verb_eq(verb, "bp.format") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_blueprint_format();
            return (SemanticOutcome::Ok, SemanticSideEffect::None);
        }
        let Ok(idx) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if idx >= BLUEPRINT_FORMATS.len() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.blueprint.primary_format_idx = idx;
        let fmt_name = state.blueprint.primary_format();
        if state.blueprint.data_formats.is_empty() {
            state.blueprint.data_formats.push(String::from(fmt_name));
        } else {
            state.blueprint.data_formats[0] = String::from(fmt_name);
        }
        state.set_status(format!("Blueprint primary format: {fmt_name}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.cap") {
        let (cap_tok, val_tok) = parse_command_line(args);
        let cur = if verb_eq(cap_tok, "home") || verb_eq(cap_tok, "home-files") {
            state.blueprint.caps.home_files
        } else if verb_eq(cap_tok, "net") || verb_eq(cap_tok, "network") {
            state.blueprint.caps.network
        } else if verb_eq(cap_tok, "audio") {
            state.blueprint.caps.audio
        } else if verb_eq(cap_tok, "clip") || verb_eq(cap_tok, "clipboard") {
            state.blueprint.caps.clipboard
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        let Some(next) = parse_bool_toggle(val_tok, cur) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        if verb_eq(cap_tok, "home") || verb_eq(cap_tok, "home-files") {
            state.blueprint.caps.home_files = next;
        } else if verb_eq(cap_tok, "net") || verb_eq(cap_tok, "network") {
            state.blueprint.caps.network = next;
        } else if verb_eq(cap_tok, "audio") {
            state.blueprint.caps.audio = next;
        } else {
            state.blueprint.caps.clipboard = next;
        }
        let caps = state.blueprint.caps.caps_list().join(", ");
        state.set_status(format!("Blueprint capabilities: {caps}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.view") {
        let a = args.trim();
        let sub = if verb_eq(a, "overview") || a == "0" {
            BlueprintSubView::Overview
        } else if verb_eq(a, "markdown") || verb_eq(a, "md") || a == "1" {
            BlueprintSubView::Markdown
        } else if verb_eq(a, "cargo") || verb_eq(a, "toml") || a == "2" {
            BlueprintSubView::CargoToml
        } else if verb_eq(a, "semantic") || verb_eq(a, "rs") || a == "3" {
            BlueprintSubView::SemanticRs
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.bp_sub = sub;
        state.bp_scroll = 0;
        state.set_status(format!("Blueprint view: {}", sub.label()), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.generate") {
        state.regenerate_scaffold();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "bp.scroll") {
        return (handle_bp_scroll(state, args), SemanticSideEffect::None);
    }

    // Tab 3: BYOK Providers (Zero-Leak — raw API keys only accepted on masked Password node #88)
    if verb_eq(verb, "prov.select") {
        let a = args.trim();
        let kind = if verb_eq(a, "openai") || a == "0" {
            ByokKind::OpenAi
        } else if verb_eq(a, "gemini") || a == "1" {
            ByokKind::Gemini
        } else if verb_eq(a, "anthropic") || verb_eq(a, "claude") || a == "2" {
            ByokKind::Anthropic
        } else if verb_eq(a, "ollama") || verb_eq(a, "local") || verb_eq(a, "local_ollama") || a == "3" {
            ByokKind::LocalOllama
        } else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.select_provider(kind);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.url") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.active_profile_mut().endpoint_url = String::from(txt);
        state.set_status(format!("Provider URL updated ({})", state.active_provider.short_name()), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.model") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        state.active_profile_mut().model = String::from(txt);
        state.recompile();
        state.set_status(format!("Provider model: {txt}"), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.clear_key") {
        state.clear_active_api_key();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.timeout") {
        return (adjust_timeout(state, args), SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.max_tokens") {
        return (adjust_max_tokens(state, args), SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.tls") {
        let cur = state.active_profile().verify_tls;
        let Some(next) = parse_bool_toggle(args, cur) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.active_profile_mut().verify_tls = next;
        state.set_status(
            format!("TLS certificate verification: {}", if next { "ON" } else { "OFF" }),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.meta") {
        let cur = state.active_profile().include_meta_in_pack;
        let Some(next) = parse_bool_toggle(args, cur) else {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        };
        state.active_profile_mut().include_meta_in_pack = next;
        state.set_status(
            format!("Include endpoint metadata in pack: {}", if next { "ON" } else { "OFF" }),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.validate") {
        state.validate_active_provider();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "prov.reset") {
        state.reset_active_provider();
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    // Global persistence & exports
    if verb_eq(verb, "save") {
        state.set_status(String::from("Saving workspace & redacted profiles..."), false);
        return (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace);
    }

    if verb_eq(verb, "export") {
        let a = args.trim();
        if verb_eq(a, "json") || verb_eq(a, "craft") || verb_eq(a, "pack") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportJson);
        }
        if verb_eq(a, "md") || verb_eq(a, "markdown") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportMd);
        }
        if verb_eq(a, "rs") || verb_eq(a, "rust") || verb_eq(a, "scaffold") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportRs);
        }
        if verb_eq(a, "pdf") {
            return (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf);
        }
        return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
    }

    // Introspection commands (NEVER emit secrets)
    if verb_eq(verb, "help") {
        state.set_status(
            String::from("Cmds: tab recipe stage title prompt style negative medium aspect seed steps cfg output compile copy bp.* prov.* save export"),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let lay = Layout::compute();
        let js = schema_json(state, &lay);
        state.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    if verb_eq(verb, "status") {
        let p = state.active_profile();
        state.set_status(
            format!(
                "tab={} | {} ({} {} ~{}tok) | bp={} | prov={} ({})",
                tab_slug(state.tab),
                truncate_ellipsis(&state.pipeline.title, 22),
                state.pipeline.medium.label(),
                state.pipeline.aspect.label(),
                state.estimated_tokens,
                sanitize_crate_id(&state.blueprint.crate_id),
                p.kind.short_name(),
                p.key_status_label(),
            ),
            false,
        );
        return (SemanticOutcome::Ok, SemanticSideEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticSideEffect::None)
}

#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

pub fn handle_semantic_act_with_effect(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        };
    }

    // Global toolbar controls
    match node_id {
        NODE_TAB_PIPELINE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(AppTab::Pipeline);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_BLUEPRINT => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(AppTab::Blueprint);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_TAB_PROVIDERS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.switch_tab(AppTab::Providers);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_SAVE_ALL => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::SaveWorkspace),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_JSON => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportJson),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_MD => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportMd),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_RS => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportRs),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BTN_EXPORT_PDF => {
            return match action {
                SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ExportPdf),
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            };
        }
        NODE_BRAND_STATUS | NODE_STATUS_BAR => {
            return (SemanticOutcome::Unsupported, SemanticSideEffect::None);
        }
        _ => {}
    }

    match state.tab {
        AppTab::Pipeline => handle_pipeline_act(state, node_id, action),
        AppTab::Blueprint => handle_blueprint_act(state, node_id, action),
        AppTab::Providers => handle_providers_act(state, node_id, action),
    }
}

fn handle_pipeline_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        NODE_LIST_RECIPES => match action {
            SemanticAction::Scroll(arg) => {
                (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_RECIPE_BASE..NODE_RECIPE_BASE + CURATED_RECIPES.len() as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.apply_recipe((id - NODE_RECIPE_BASE) as usize);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_BTN_NEW_PIPELINE => match action {
            SemanticAction::Invoke => {
                state.new_blank_pipeline();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_DUP_PIPELINE => match action {
            SemanticAction::Invoke => {
                state.duplicate_pipeline();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_RESET_RECIPE => match action {
            SemanticAction::Invoke => {
                state.reset_active_recipe();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_STAGE_BASE..NODE_STAGE_BASE + PipelineStage::ALL.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.select_stage(PipelineStage::ALL[(id - NODE_STAGE_BASE) as usize]);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_INPUT_PIPE_TITLE => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::PipeTitle);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.pipeline.title = String::from(val);
                state.focus_field(FocusField::PipeTitle);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_PROMPT_SPEC => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::PromptSpec);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.pipeline.prompt_spec = String::from(val);
                state.focus_field(FocusField::PromptSpec);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_STYLE_MOD => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::StyleModifiers);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.pipeline.style_modifiers = String::from(val);
                state.focus_field(FocusField::StyleModifiers);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_NEGATIVE => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::NegativePrompt);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.pipeline.negative_prompt = String::from(val);
                state.focus_field(FocusField::NegativePrompt);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_MEDIUM_BASE..NODE_MEDIUM_BASE + CreativeMedium::ALL.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.set_medium(CreativeMedium::ALL[(id - NODE_MEDIUM_BASE) as usize]);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_BTN_ASPECT_CYCLE => match action {
            SemanticAction::Invoke => {
                state.cycle_aspect();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_SEED_DEC => match action {
            SemanticAction::Invoke => {
                state.step_seed(-100);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_seed(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_SEED_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_seed(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_SEED_INC => match action {
            SemanticAction::Invoke => {
                state.step_seed(100);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_seed(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_SEED_RAND => match action {
            SemanticAction::Invoke => {
                state.randomize_seed();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_STEPS_DEC => match action {
            SemanticAction::Invoke => {
                state.step_steps(-4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_steps(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_STEPS_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_steps(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_STEPS_INC => match action {
            SemanticAction::Invoke => {
                state.step_steps(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_steps(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CFG_DEC => match action {
            SemanticAction::Invoke => {
                state.step_cfg(-5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_cfg(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_CFG_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_cfg(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CFG_INC => match action {
            SemanticAction::Invoke => {
                state.step_cfg(5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_cfg(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_OUTPUT_CYCLE => match action {
            SemanticAction::Invoke => {
                state.cycle_output_asset();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_COMPILE_PROMPT => match action {
            SemanticAction::Invoke => {
                state.active_stage = PipelineStage::OutputAsset;
                state.recompile();
                state.set_status(
                    format!("Compiled structured prompt (~{} tok)", state.estimated_tokens),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_COPY_PROMPT => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyCompiledPrompt),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_DOC_COMPILED_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Scroll(_) => {
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.pipeline.prompt_spec = String::from(val);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_STAGE_HINT | NODE_LBL_TOKEN_EST => {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        }
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_blueprint_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        NODE_LIST_BP_PRESETS => match action {
            SemanticAction::Scroll(arg) => {
                (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_BP_PRESET_BASE..NODE_BP_PRESET_BASE + BLUEPRINT_PRESET_NAMES.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.apply_blueprint_preset((id - NODE_BP_PRESET_BASE) as usize);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_BTN_SCAN_HOME => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::ScanHome),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_GEN_SCAFFOLD => match action {
            SemanticAction::Invoke => {
                state.regenerate_scaffold();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_BP_NAME => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::BpAppName);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.blueprint.app_name = String::from(val);
                state.focus_field(FocusField::BpAppName);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_BP_CRATE => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::BpCrateId);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.blueprint.crate_id = String::from(val);
                state.focus_field(FocusField::BpCrateId);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_BP_PATH => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::BpInspectPath);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.blueprint.inspect_path = String::from(val);
                state.focus_field(FocusField::BpInspectPath);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_CAP_HOME => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_bp_cap(0);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_CAP_NET => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_bp_cap(1);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_CAP_AUDIO => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_bp_cap(2);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_CAP_CLIP => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_bp_cap(3);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_BP_FORMAT_CYCLE => match action {
            SemanticAction::Invoke => {
                state.cycle_blueprint_format();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_BP_SUB_BASE..NODE_BP_SUB_BASE + BlueprintSubView::ALL.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.bp_sub = BlueprintSubView::ALL[(id - NODE_BP_SUB_BASE) as usize];
                    state.bp_scroll = 0;
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_BTN_BP_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.bp_scroll = state.bp_scroll.saturating_sub(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_bp_scroll(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_BP_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = state.bp_max_scroll();
                state.bp_scroll = state.bp_scroll.saturating_add(4).min(max_s);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_bp_scroll(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_BP_COPY => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyBlueprintOutput),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_DOC_BP_PREVIEW => match action {
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            SemanticAction::Scroll(arg) => (handle_bp_scroll(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_SCAN_SUMMARY | NODE_LBL_BP_MODULES | NODE_LBL_BP_SEMANTIC | NODE_LBL_BP_EXPORTS => {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        }
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_providers_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        NODE_LIST_PROVIDERS => match action {
            SemanticAction::Scroll(arg) => {
                (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        id if (NODE_PROV_ITEM_BASE..NODE_PROV_ITEM_BASE + ByokKind::ALL.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_provider(ByokKind::ALL[(id - NODE_PROV_ITEM_BASE) as usize]);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
                }
                SemanticAction::Scroll(arg) => {
                    (handle_sidebar_scroll(state, arg), SemanticSideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
            }
        }
        NODE_INPUT_PROV_URL => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::ProvUrl);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.active_profile_mut().endpoint_url = String::from(val);
                state.focus_field(FocusField::ProvUrl);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_PROV_MODEL => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::ProvModel);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.active_profile_mut().model = String::from(val);
                state.focus_field(FocusField::ProvModel);
                state.recompile();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_INPUT_PROV_API_KEY => match action {
            SemanticAction::Focus => {
                state.focus_field(FocusField::ProvApiKey);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::SetValue(val) => {
                state.set_active_api_key(val);
                state.focus_field(FocusField::ProvApiKey);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CLEAR_KEY => match action {
            SemanticAction::Invoke => {
                state.clear_active_api_key();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_TIMEOUT_DEC => match action {
            SemanticAction::Invoke => {
                state.step_timeout(-5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_timeout(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_TIMEOUT_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_timeout(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_TIMEOUT_INC => match action {
            SemanticAction::Invoke => {
                state.step_timeout(5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => (adjust_timeout(state, arg), SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_MAXTOK_DEC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(false);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                (adjust_max_tokens(state, arg), SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_MAXTOK_VAL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (adjust_max_tokens(state, arg), SemanticSideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_MAXTOK_INC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(true);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                (adjust_max_tokens(state, arg), SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_VERIFY_TLS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let p = state.active_profile_mut();
                p.verify_tls = !p.verify_tls;
                let on = p.verify_tls;
                state.set_status(
                    format!("TLS certificate verification: {}", if on { "ON" } else { "OFF" }),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_CHK_PACK_META => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                let p = state.active_profile_mut();
                p.include_meta_in_pack = !p.include_meta_in_pack;
                let on = p.include_meta_in_pack;
                state.set_status(
                    format!(
                        "Include non-secret endpoint metadata in .craft.json: {}",
                        if on { "ON" } else { "OFF" }
                    ),
                    false,
                );
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_VALIDATE_PROV => match action {
            SemanticAction::Invoke => {
                state.validate_active_provider();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_RESET_PROV => match action {
            SemanticAction::Invoke => {
                state.reset_active_provider();
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_DOC_AUTH_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Scroll(_) => {
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_LBL_SEC_GUARD | NODE_LBL_KEY_STATUS => {
            (SemanticOutcome::Unsupported, SemanticSideEffect::None)
        }
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}
