//! Cross-target OS-Native Semantic UI builder and `OP_SEMANTIC_ACT` router for CraftStudio Pro.
//!
//! CRITICAL SECURITY INVARIANT (ZERO-LEAK):
//! - NEVER publish ANY raw `ByokProfile::api_key` characters in ANY `SemanticNode.label` or
//!   `SemanticNode.value` across all 3 tabs!
//! - `NODE_INPUT_PROV_API_KEY` MUST ALWAYS use `tree.password(...)` (`Role::Password` + `ST_SECRET`,
//!   empty value `""`).
//! - Redacted preview documents and status readouts ONLY emit constant masks (`••••`) or boolean
//!   configuration states.

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{truncate_ellipsis, AppTab, CraftState, FocusField, Layout};
use crate::formats::{build_redacted_envelope_preview, sanitize_crate_id};
use crate::model::{
    BlueprintSubView, ByokKind, CreativeMedium, PipelineStage, BLUEPRINT_PRESET_NAMES,
    CURATED_RECIPES,
};

// ---------------------------------------------------------------------------
// Stable Semantic Node IDs (86 unique interactive controls + readouts)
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

// Readouts & Status Nodes (100..139)
pub const NODE_BRAND_STATUS: u32 = 100;
pub const NODE_STATUS_BAR: u32 = 101;
pub const NODE_LBL_TOKEN_EST: u32 = 110;
pub const NODE_LBL_SEED_VAL: u32 = 111;
pub const NODE_LBL_STEPS_VAL: u32 = 112;
pub const NODE_LBL_CFG_VAL: u32 = 113;
pub const NODE_LBL_STAGE_HINT: u32 = 114;

pub const NODE_LBL_SCAN_SUMMARY: u32 = 120;
pub const NODE_LBL_BP_MODULES: u32 = 121;
pub const NODE_LBL_BP_SEMANTIC: u32 = 122;
pub const NODE_LBL_BP_EXPORTS: u32 = 123;

pub const NODE_LBL_SEC_GUARD: u32 = 130;
pub const NODE_LBL_KEY_STATUS: u32 = 131;
pub const NODE_LBL_TIMEOUT_VAL: u32 = 132;
pub const NODE_LBL_MAXTOK_VAL: u32 = 133;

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

pub fn build_semantic_tree(state: &CraftState, lay: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Always-visible top toolbar
    let prof = state.active_profile();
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
    for (i, rec) in CURATED_RECIPES.iter().enumerate() {
        let label = format!("Recipe: {}", rec.name);
        let val = format!("{} | {}", rec.badge, rec.aspect.label());
        tree.list_item(
            NODE_RECIPE_BASE + i as u32,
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
    tree.label_val(NODE_LBL_SEED_VAL, lay.lbl_seed_val, "Seed", &seed_val);
    tree.button(NODE_BTN_SEED_INC, lay.btn_seed_inc, "Increase Seed", true, false);
    tree.button(NODE_BTN_SEED_RAND, lay.btn_seed_rand, "Randomize Seed", true, false);

    let out_lbl = format!("Output Asset: {}", truncate_ellipsis(&state.pipeline.output_asset, 32));
    tree.button(NODE_BTN_OUTPUT_CYCLE, lay.btn_output, &out_lbl, true, false);

    tree.button(
        NODE_BTN_STEPS_DEC,
        lay.btn_steps_dec,
        "Decrease Steps",
        state.pipeline.steps > 8,
        false,
    );
    let steps_val = format!("{} steps", state.pipeline.steps);
    tree.label_val(NODE_LBL_STEPS_VAL, lay.lbl_steps_val, "Steps", &steps_val);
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
    tree.label_val(NODE_LBL_CFG_VAL, lay.lbl_cfg_val, "CFG Scale", &cfg_val);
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

    for (i, (name, sub)) in BLUEPRINT_PRESET_NAMES.iter().enumerate() {
        let lbl = format!("Blueprint: {name}");
        tree.list_item(
            NODE_BP_PRESET_BASE + i as u32,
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
    let snippet: String = preview.lines().skip(state.bp_scroll).take(4).collect::<alloc::vec::Vec<_>>().join(" | ");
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
    for (i, kind) in ByokKind::ALL.iter().enumerate() {
        let p = &state.profiles[i];
        let lbl = format!("Provider: {}", kind.title());
        // SECURITY: Only emit model + boolean key status (never raw api_key!)
        let val = format!("{} | {}", p.model, p.key_status_label());
        tree.list_item(
            NODE_PROV_ITEM_BASE + i as u32,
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
    tree.label_val(NODE_LBL_TIMEOUT_VAL, lay.lbl_timeout_val, "Timeout", &to_val);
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
    tree.label_val(NODE_LBL_MAXTOK_VAL, lay.lbl_maxtok_val, "Max Tokens", &mt_val);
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
        .collect::<alloc::vec::Vec<_>>()
        .join(" | ");
    tree.document(
        NODE_DOC_AUTH_PREVIEW,
        lay.doc_auth_preview,
        "Redacted Auth Envelope Preview",
        &summary,
        false,
    );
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
        id if (NODE_RECIPE_BASE..NODE_RECIPE_BASE + CURATED_RECIPES.len() as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.apply_recipe((id - NODE_RECIPE_BASE) as usize);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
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
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_SEED_INC => match action {
            SemanticAction::Invoke => {
                state.step_seed(100);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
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
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_STEPS_INC => match action {
            SemanticAction::Invoke => {
                state.step_steps(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CFG_DEC => match action {
            SemanticAction::Invoke => {
                state.step_cfg(-5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_CFG_INC => match action {
            SemanticAction::Invoke => {
                state.step_cfg(5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_blueprint_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        id if (NODE_BP_PRESET_BASE..NODE_BP_PRESET_BASE + BLUEPRINT_PRESET_NAMES.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.apply_blueprint_preset((id - NODE_BP_PRESET_BASE) as usize);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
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
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_BP_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.bp_scroll = state.bp_scroll.saturating_add(4);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_BP_COPY => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticSideEffect::CopyBlueprintOutput),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_DOC_BP_PREVIEW => match action {
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}

fn handle_providers_act(
    state: &mut CraftState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticSideEffect) {
    match node_id {
        id if (NODE_PROV_ITEM_BASE..NODE_PROV_ITEM_BASE + ByokKind::ALL.len() as u32)
            .contains(&id) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.select_provider(ByokKind::ALL[(id - NODE_PROV_ITEM_BASE) as usize]);
                    (SemanticOutcome::Ok, SemanticSideEffect::None)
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
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_TIMEOUT_INC => match action {
            SemanticAction::Invoke => {
                state.step_timeout(5);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_MAXTOK_DEC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(false);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        NODE_BTN_MAXTOK_INC => match action {
            SemanticAction::Invoke => {
                state.step_max_tokens(true);
                (SemanticOutcome::Ok, SemanticSideEffect::None)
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticSideEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticSideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticSideEffect::None),
    }
}
