//! CraftStudio Pro — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! AI Creative Prompt Pipeline Composer & Software Blueprint Crafter with Zero-Leak BYOK Masking.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod formats;
mod json;
mod model;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
mod app {
    use alloc::boxed::Box;
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use userlib::syscall;
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::engine::{AppTab, CraftState, FocusField, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::formats::{
        EXPORT_MD_PATH, EXPORT_PACK_PATH, EXPORT_PDF_PATH, EXPORT_RS_PATH, WORKSPACE_PACK_PATH,
    };
    use crate::semantic::{
        self, SemanticSideEffect, NID_APP_CTL, NODE_BP_PRESET_BASE, NODE_BP_SUB_BASE,
        NODE_BTN_ASPECT_CYCLE, NODE_BTN_BP_COPY, NODE_BTN_BP_FORMAT_CYCLE, NODE_BTN_BP_SCROLL_DOWN,
        NODE_BTN_BP_SCROLL_UP, NODE_BTN_CFG_DEC, NODE_BTN_CFG_INC, NODE_BTN_CLEAR_KEY,
        NODE_BTN_COMPILE_PROMPT, NODE_BTN_COPY_PROMPT, NODE_BTN_DUP_PIPELINE, NODE_BTN_EXPORT_JSON,
        NODE_BTN_EXPORT_MD, NODE_BTN_EXPORT_PDF, NODE_BTN_EXPORT_RS, NODE_BTN_GEN_SCAFFOLD,
        NODE_BTN_MAXTOK_DEC, NODE_BTN_MAXTOK_INC, NODE_BTN_NEW_PIPELINE, NODE_BTN_OUTPUT_CYCLE,
        NODE_BTN_RESET_PROV, NODE_BTN_RESET_RECIPE, NODE_BTN_SAVE_ALL, NODE_BTN_SCAN_HOME,
        NODE_BTN_SEED_DEC, NODE_BTN_SEED_INC, NODE_BTN_SEED_RAND, NODE_BTN_STEPS_DEC,
        NODE_BTN_STEPS_INC, NODE_BTN_TIMEOUT_DEC, NODE_BTN_TIMEOUT_INC, NODE_BTN_VALIDATE_PROV,
        NODE_CHK_CAP_AUDIO, NODE_CHK_CAP_CLIP, NODE_CHK_CAP_HOME, NODE_CHK_CAP_NET,
        NODE_CHK_PACK_META, NODE_CHK_VERIFY_TLS, NODE_DOC_BP_PREVIEW, NODE_INPUT_BP_CRATE,
        NODE_INPUT_BP_NAME, NODE_INPUT_BP_PATH, NODE_INPUT_NEGATIVE, NODE_INPUT_PIPE_TITLE,
        NODE_INPUT_PROMPT_SPEC, NODE_INPUT_PROV_API_KEY, NODE_INPUT_PROV_MODEL,
        NODE_INPUT_PROV_URL, NODE_INPUT_STYLE_MOD, NODE_MEDIUM_BASE, NODE_PROV_ITEM_BASE,
        NODE_RECIPE_BASE, NODE_STAGE_BASE, NODE_TAB_BLUEPRINT, NODE_TAB_PIPELINE,
        NODE_TAB_PROVIDERS,
    };
    use crate::ui::{self, PointerUi};

    #[inline]
    fn now_ms() -> u64 {
        syscall::clock_ns() / 1_000_000
    }

    fn field_node_id(f: FocusField) -> u32 {
        match f {
            FocusField::PipeTitle => NODE_INPUT_PIPE_TITLE,
            FocusField::PromptSpec => NODE_INPUT_PROMPT_SPEC,
            FocusField::StyleModifiers => NODE_INPUT_STYLE_MOD,
            FocusField::NegativePrompt => NODE_INPUT_NEGATIVE,
            FocusField::BpAppName => NODE_INPUT_BP_NAME,
            FocusField::BpCrateId => NODE_INPUT_BP_CRATE,
            FocusField::BpInspectPath => NODE_INPUT_BP_PATH,
            FocusField::ProvUrl => NODE_INPUT_PROV_URL,
            FocusField::ProvModel => NODE_INPUT_PROV_MODEL,
            FocusField::ProvApiKey => NODE_INPUT_PROV_API_KEY,
        }
    }

    struct CraftApp {
        state: CraftState,
        lay: Layout,
        fs: NativeFs,
        ptr: PointerUi,
        drag: Option<(i32, i32)>,
        font: Font8x16<'static>,
        semantic_hash: u64,
    }

    impl CraftApp {
        fn new_boxed() -> Box<Self> {
            let fs = NativeFs::new();
            let mut state = CraftState::new();
            let ts = now_ms();
            state.load_from_fs(&fs);
            state.sem_log.log_file(
                ts,
                LogActor::App,
                "workspace.load",
                WORKSPACE_PACK_PATH,
                &format!("recipe={} tok={}", state.active_recipe, state.estimated_tokens),
            );
            state.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::App,
                false,
                true,
                "app.start",
                "craftstudio",
                &format!(
                    "medium={} prov={}",
                    state.pipeline.medium.id_str(),
                    state.active_provider.id_str()
                ),
            );
            Box::new(Self {
                state,
                lay: Layout::compute(),
                fs,
                ptr: PointerUi::default(),
                drag: None,
                font: Font8x16::embedded(),
                semantic_hash: 0,
            })
        }

        fn log_exit(&mut self, client: &mut GuiClient, wid: u32, reason: &str) {
            let ts = now_ms();
            let saved = self.state.save_workspace_fs(&mut self.fs);
            if saved {
                self.state.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "workspace.save",
                    WORKSPACE_PACK_PATH,
                    reason,
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_SAVE_ALL,
                    "workspace.save",
                    WORKSPACE_PACK_PATH,
                    "write failed on exit",
                );
            }
            self.state.sem_log.record(
                ts,
                NID_APP_CTL,
                0,
                LogKind::Lifecycle,
                LogLevel::Info,
                LogActor::Human,
                false,
                true,
                "app.exit",
                "craftstudio",
                reason,
            );
            let _ = self.state.sem_log.flush_to_os(client, wid);
        }

        fn publish_semantic(&mut self, client: &mut GuiClient, win: &ShmWindow) {
            let tree = semantic::build_semantic_tree(&self.state, &self.lay);
            let _ = tree.commit_if_changed(client, win, &mut self.semantic_hash);
        }

        fn draw(&mut self, client: &mut GuiClient, win: &mut ShmWindow) {
            let mut surf = client.surface_mut(win);
            ui::paint(&mut surf, &self.font, win.active, &self.state, &self.lay, self.ptr);
            drop(surf);
            let _ = client.commit_full(win);
            self.publish_semantic(client, win);
        }

        fn copy_text(&mut self, client: &mut GuiClient, text: &str, label: &str, actor: LogActor) {
            let ts = now_ms();
            let ok = client.clipboard_set_text(text).is_ok() || clipboard::fs_set_text(text).is_ok();
            if ok {
                let n = text.chars().count();
                self.state
                    .set_status(format!("Copied {label} ({n} chars)"), false);
                self.state.sem_log.record(
                    ts,
                    NODE_BTN_COPY_PROMPT,
                    0,
                    LogKind::UiAct,
                    LogLevel::Action,
                    actor,
                    false,
                    false,
                    "clipboard.copy",
                    label,
                    &format!("{n} chars"),
                );
            } else {
                self.state
                    .set_status(String::from("Clipboard unavailable"), true);
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_COPY_PROMPT,
                    "clipboard.copy",
                    label,
                    "clipboard unavailable",
                );
            }
        }

        fn paste_text(&self, client: &mut GuiClient) -> Option<String> {
            client
                .clipboard_get_text()
                .or_else(clipboard::fs_get_text)
        }

        fn save_workspace_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            if self.state.save_workspace_fs(&mut self.fs) {
                self.state.sem_log.log_file(
                    ts,
                    actor,
                    "workspace.save",
                    WORKSPACE_PACK_PATH,
                    "ok",
                );
            } else {
                self.state.sem_log.log_error(
                    ts,
                    NODE_BTN_SAVE_ALL,
                    "workspace.save",
                    WORKSPACE_PACK_PATH,
                    "write failed",
                );
            }
        }

        fn export_json_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            match self.state.export_pack_fs(&mut self.fs) {
                Ok(_) => self
                    .state
                    .sem_log
                    .log_file(ts, actor, "export.json", EXPORT_PACK_PATH, "ok"),
                Err(e) => {
                    self.state
                        .set_status(format!("Export .craft.json failed: {e}"), true);
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_EXPORT_JSON,
                        "export.json",
                        EXPORT_PACK_PATH,
                        &e,
                    );
                }
            }
        }

        fn export_md_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            match self.state.export_blueprint_md_fs(&mut self.fs) {
                Ok(_) => self
                    .state
                    .sem_log
                    .log_file(ts, actor, "export.md", EXPORT_MD_PATH, "ok"),
                Err(e) => {
                    self.state
                        .set_status(format!("Export .md failed: {e}"), true);
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_EXPORT_MD,
                        "export.md",
                        EXPORT_MD_PATH,
                        &e,
                    );
                }
            }
        }

        fn export_rs_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            match self.state.export_scaffold_rs_fs(&mut self.fs) {
                Ok(_) => self
                    .state
                    .sem_log
                    .log_file(ts, actor, "export.rs", EXPORT_RS_PATH, "ok"),
                Err(e) => {
                    self.state
                        .set_status(format!("Export .rs failed: {e}"), true);
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_EXPORT_RS,
                        "export.rs",
                        EXPORT_RS_PATH,
                        &e,
                    );
                }
            }
        }

        fn export_pdf_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            match self.state.export_spec_pdf_fs(&mut self.fs) {
                Ok(_) => self
                    .state
                    .sem_log
                    .log_file(ts, actor, "export.pdf", EXPORT_PDF_PATH, "ok"),
                Err(e) => {
                    self.state
                        .set_status(format!("Export PDF failed: {e}"), true);
                    self.state.sem_log.log_error(
                        ts,
                        NODE_BTN_EXPORT_PDF,
                        "export.pdf",
                        EXPORT_PDF_PATH,
                        &e,
                    );
                }
            }
        }

        fn scan_home_logged(&mut self, actor: LogActor) {
            let ts = now_ms();
            let path = self.state.blueprint.inspect_path.clone();
            match self.state.scan_home_fs(&self.fs) {
                Ok(n) => self.state.sem_log.log_file(
                    ts,
                    actor,
                    "bp.scan",
                    &path,
                    &format!("{n} items"),
                ),
                Err(e) => {
                    self.state
                        .sem_log
                        .log_error(ts, NODE_BTN_SCAN_HOME, "bp.scan", &path, &e);
                }
            }
        }

        fn apply_side_effect(&mut self, fx: SemanticSideEffect, client: &mut GuiClient) {
            match fx {
                SemanticSideEffect::None => {}
                SemanticSideEffect::SaveWorkspace => self.save_workspace_logged(LogActor::Agent),
                SemanticSideEffect::ExportJson => self.export_json_logged(LogActor::Agent),
                SemanticSideEffect::ExportMd => self.export_md_logged(LogActor::Agent),
                SemanticSideEffect::ExportRs => self.export_rs_logged(LogActor::Agent),
                SemanticSideEffect::ExportPdf => self.export_pdf_logged(LogActor::Agent),
                SemanticSideEffect::ScanHome => self.scan_home_logged(LogActor::Agent),
                SemanticSideEffect::CopyCompiledPrompt => {
                    let txt = self.state.compiled_prompt.clone();
                    self.copy_text(client, &txt, "compiled prompt", LogActor::Agent);
                }
                SemanticSideEffect::CopyBlueprintOutput => {
                    let txt = self.state.blueprint_view_text();
                    self.copy_text(client, &txt, "blueprint output", LogActor::Agent);
                }
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            let ts = now_ms();
            match hit {
                Hit::Tab(t) => {
                    self.state.switch_tab(t);
                    let nid = match t {
                        AppTab::Pipeline => NODE_TAB_PIPELINE,
                        AppTab::Blueprint => NODE_TAB_BLUEPRINT,
                        AppTab::Providers => NODE_TAB_PROVIDERS,
                    };
                    self.state
                        .sem_log
                        .log_human(ts, nid, "tab", &self.state.status_text, "select");
                }
                Hit::SaveAll => self.save_workspace_logged(LogActor::Human),
                Hit::ExportJson => self.export_json_logged(LogActor::Human),
                Hit::ExportMd => self.export_md_logged(LogActor::Human),
                Hit::ExportRs => self.export_rs_logged(LogActor::Human),
                Hit::ExportPdf => self.export_pdf_logged(LogActor::Human),
                Hit::Recipe(i) => {
                    self.state.apply_recipe(i);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_RECIPE_BASE + i as u32,
                        "recipe",
                        &self.state.pipeline.title,
                        &format!("idx={i}"),
                    );
                }
                Hit::NewBlankPipe => {
                    self.state.new_blank_pipeline();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_NEW_PIPELINE, "recipe.new", "Pipeline", "blank");
                }
                Hit::DupPipe => {
                    self.state.duplicate_pipeline();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_DUP_PIPELINE,
                        "recipe.dup",
                        "Pipeline",
                        &format!("seed={}", self.state.pipeline.seed),
                    );
                }
                Hit::ResetRecipe => {
                    self.state.reset_active_recipe();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RESET_RECIPE,
                        "recipe.reset",
                        "Pipeline",
                        &format!("idx={}", self.state.active_recipe),
                    );
                }
                Hit::Stage(st) => {
                    self.state.select_stage(st);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_STAGE_BASE,
                        "stage",
                        st.short_label(),
                        "select",
                    );
                }
                Hit::Input(f) => {
                    self.state.focus_field(f);
                    if f == FocusField::ProvApiKey {
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            NODE_INPUT_PROV_API_KEY,
                            "focus",
                            "API Key",
                        );
                    } else {
                        self.state.sem_log.log_human(
                            ts,
                            field_node_id(f),
                            "focus",
                            "Input",
                            "clicked",
                        );
                    }
                }
                Hit::Medium(m) => {
                    self.state.set_medium(m);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_MEDIUM_BASE,
                        "medium",
                        m.label(),
                        m.id_str(),
                    );
                }
                Hit::AspectCycle => {
                    self.state.cycle_aspect();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_ASPECT_CYCLE,
                        "aspect",
                        "Aspect Ratio",
                        self.state.pipeline.aspect.label(),
                    );
                }
                Hit::SeedDec => {
                    self.state.step_seed(-100);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_SEED_DEC,
                        "seed",
                        "Seed",
                        &format!("{}", self.state.pipeline.seed),
                    );
                }
                Hit::SeedInc => {
                    self.state.step_seed(100);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_SEED_INC,
                        "seed",
                        "Seed",
                        &format!("{}", self.state.pipeline.seed),
                    );
                }
                Hit::SeedRand => {
                    self.state.randomize_seed();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_SEED_RAND,
                        "seed.rand",
                        "Seed",
                        &format!("{}", self.state.pipeline.seed),
                    );
                }
                Hit::StepsDec => {
                    self.state.step_steps(-4);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_STEPS_DEC,
                        "steps",
                        "Steps",
                        &format!("{}", self.state.pipeline.steps),
                    );
                }
                Hit::StepsInc => {
                    self.state.step_steps(4);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_STEPS_INC,
                        "steps",
                        "Steps",
                        &format!("{}", self.state.pipeline.steps),
                    );
                }
                Hit::CfgDec => {
                    self.state.step_cfg(-5);
                    let d = self.state.pipeline.cfg_display();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_CFG_DEC, "cfg", "CFG Scale", &d);
                }
                Hit::CfgInc => {
                    self.state.step_cfg(5);
                    let d = self.state.pipeline.cfg_display();
                    self.state
                        .sem_log
                        .log_human(ts, NODE_BTN_CFG_INC, "cfg", "CFG Scale", &d);
                }
                Hit::OutputCycle => {
                    self.state.cycle_output_asset();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_OUTPUT_CYCLE,
                        "output",
                        "Output Asset",
                        &self.state.pipeline.output_asset,
                    );
                }
                Hit::CompilePrompt => {
                    self.state.recompile();
                    self.state.set_status(
                        format!("Compiled prompt (~{} tok)", self.state.estimated_tokens),
                        false,
                    );
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_COMPILE_PROMPT,
                        "compile",
                        "Pipeline",
                        &format!("~{} tok", self.state.estimated_tokens),
                    );
                }
                Hit::CopyPrompt => {
                    let txt = self.state.compiled_prompt.clone();
                    self.copy_text(client, &txt, "compiled prompt", LogActor::Human);
                }
                Hit::BpPreset(i) => {
                    self.state.apply_blueprint_preset(i);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BP_PRESET_BASE + i as u32,
                        "bp.preset",
                        &self.state.blueprint.app_name,
                        &format!("idx={i}"),
                    );
                }
                Hit::ScanHome => self.scan_home_logged(LogActor::Human),
                Hit::GenScaffold => {
                    self.state.regenerate_scaffold();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_GEN_SCAFFOLD,
                        "bp.generate",
                        &self.state.blueprint.crate_id,
                        "ok",
                    );
                }
                Hit::CapHome => {
                    self.state.toggle_bp_cap(0);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_CAP_HOME,
                        "bp.cap",
                        "home-files",
                        if self.state.blueprint.caps.home_files { "on" } else { "off" },
                    );
                }
                Hit::CapNet => {
                    self.state.toggle_bp_cap(1);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_CAP_NET,
                        "bp.cap",
                        "network",
                        if self.state.blueprint.caps.network { "on" } else { "off" },
                    );
                }
                Hit::CapAudio => {
                    self.state.toggle_bp_cap(2);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_CAP_AUDIO,
                        "bp.cap",
                        "audio",
                        if self.state.blueprint.caps.audio { "on" } else { "off" },
                    );
                }
                Hit::CapClip => {
                    self.state.toggle_bp_cap(3);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_CAP_CLIP,
                        "bp.cap",
                        "clipboard",
                        if self.state.blueprint.caps.clipboard { "on" } else { "off" },
                    );
                }
                Hit::BpFormatCycle => {
                    self.state.cycle_blueprint_format();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_BP_FORMAT_CYCLE,
                        "bp.format",
                        "Format",
                        self.state.blueprint.primary_format(),
                    );
                }
                Hit::BpSub(sub) => {
                    self.state.bp_sub = sub;
                    self.state.bp_scroll = 0;
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BP_SUB_BASE,
                        "bp.view",
                        sub.label(),
                        "select",
                    );
                }
                Hit::BpCopy => {
                    let txt = self.state.blueprint_view_text();
                    self.copy_text(client, &txt, "blueprint output", LogActor::Human);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_BP_COPY,
                        "bp.copy",
                        self.state.bp_sub.label(),
                        "copied",
                    );
                }
                Hit::BpScrollUp => {
                    self.state.bp_scroll = self.state.bp_scroll.saturating_sub(4);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_BP_SCROLL_UP,
                        "bp.scroll",
                        "Blueprint Preview",
                        &format!("line={}", self.state.bp_scroll + 1),
                    );
                }
                Hit::BpScrollDown => {
                    let max_s = self.state.bp_max_scroll();
                    self.state.bp_scroll = self.state.bp_scroll.saturating_add(4).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_BP_SCROLL_DOWN,
                        "bp.scroll",
                        "Blueprint Preview",
                        &format!("line={}", self.state.bp_scroll + 1),
                    );
                }
                Hit::Provider(k) => {
                    self.state.select_provider(k);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_PROV_ITEM_BASE + k.index() as u32,
                        "prov.select",
                        k.short_name(),
                        k.id_str(),
                    );
                }
                Hit::ClearApiKey => {
                    self.state.clear_active_api_key();
                    self.state.sem_log.log_secret(
                        ts,
                        LogActor::Human,
                        NODE_BTN_CLEAR_KEY,
                        "prov.clear_key",
                        self.state.active_provider.short_name(),
                    );
                }
                Hit::TimeoutDec => {
                    self.state.step_timeout(-5);
                    let t = self.state.active_profile().timeout_secs;
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_TIMEOUT_DEC,
                        "prov.timeout",
                        "Timeout",
                        &format!("{t}s"),
                    );
                }
                Hit::TimeoutInc => {
                    self.state.step_timeout(5);
                    let t = self.state.active_profile().timeout_secs;
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_TIMEOUT_INC,
                        "prov.timeout",
                        "Timeout",
                        &format!("{t}s"),
                    );
                }
                Hit::MaxTokDec => {
                    self.state.step_max_tokens(false);
                    let m = self.state.active_profile().max_tokens;
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_MAXTOK_DEC,
                        "prov.max_tokens",
                        "Max Tokens",
                        &format!("{m}"),
                    );
                }
                Hit::MaxTokInc => {
                    self.state.step_max_tokens(true);
                    let m = self.state.active_profile().max_tokens;
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_MAXTOK_INC,
                        "prov.max_tokens",
                        "Max Tokens",
                        &format!("{m}"),
                    );
                }
                Hit::ToggleVerifyTls => {
                    let on = {
                        let p = self.state.active_profile_mut();
                        p.verify_tls = !p.verify_tls;
                        p.verify_tls
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_VERIFY_TLS,
                        "prov.tls",
                        "Verify TLS",
                        if on { "on" } else { "off" },
                    );
                }
                Hit::TogglePackMeta => {
                    let on = {
                        let p = self.state.active_profile_mut();
                        p.include_meta_in_pack = !p.include_meta_in_pack;
                        p.include_meta_in_pack
                    };
                    self.state.sem_log.log_human(
                        ts,
                        NODE_CHK_PACK_META,
                        "prov.meta",
                        "Pack Meta",
                        if on { "on" } else { "off" },
                    );
                }
                Hit::ValidateProv => {
                    self.state.validate_active_provider();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_VALIDATE_PROV,
                        "prov.validate",
                        self.state.active_provider.short_name(),
                        &self.state.status_text,
                    );
                }
                Hit::ResetProv => {
                    self.state.reset_active_provider();
                    self.state.sem_log.log_human(
                        ts,
                        NODE_BTN_RESET_PROV,
                        "prov.reset",
                        self.state.active_provider.short_name(),
                        "defaults",
                    );
                }
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32, client: &mut GuiClient) -> bool {
            let ts = now_ms();
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if ctrl {
                match vk {
                    0x31 => {
                        self.state.switch_tab(AppTab::Pipeline);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_TAB_PIPELINE,
                            "key.tab",
                            "Pipeline",
                            "ctrl+1",
                        );
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(AppTab::Blueprint);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_TAB_BLUEPRINT,
                            "key.tab",
                            "Blueprint",
                            "ctrl+2",
                        );
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(AppTab::Providers);
                        self.state.sem_log.log_human(
                            ts,
                            NODE_TAB_PROVIDERS,
                            "key.tab",
                            "Providers",
                            "ctrl+3",
                        );
                        return true;
                    }
                    0x53 => {
                        self.save_workspace_logged(LogActor::Human);
                        return true;
                    }
                    0x45 => {
                        self.export_json_logged(LogActor::Human);
                        return true;
                    }
                    0x50 => {
                        self.export_pdf_logged(LogActor::Human);
                        return true;
                    }
                    0x56 => {
                        if let Some(clip) = self.paste_text(client) {
                            let changed = self.state.paste_active(&clip);
                            if changed {
                                if self.state.focus == Some(FocusField::ProvApiKey) {
                                    // ZERO-LEAK: never log pasted API key characters!
                                    self.state.sem_log.log_secret(
                                        ts,
                                        LogActor::Human,
                                        NODE_INPUT_PROV_API_KEY,
                                        "key.paste",
                                        "API Key",
                                    );
                                } else if let Some(f) = self.state.focus {
                                    self.state.sem_log.log_human(
                                        ts,
                                        field_node_id(f),
                                        "key.paste",
                                        "Input",
                                        &format!("{} chars", clip.chars().count()),
                                    );
                                }
                            }
                            return changed;
                        }
                        return false;
                    }
                    0x43 => {
                        match self.state.tab {
                            AppTab::Pipeline => {
                                let txt = self.state.compiled_prompt.clone();
                                self.copy_text(client, &txt, "compiled prompt", LogActor::Human);
                            }
                            AppTab::Blueprint => {
                                let txt = self.state.blueprint_view_text();
                                self.copy_text(client, &txt, "blueprint output", LogActor::Human);
                            }
                            AppTab::Providers => {
                                // SECURITY: never copy raw API key on Ctrl+C; copy redacted envelope
                                let txt = crate::formats::build_redacted_envelope_preview(
                                    &self.state.pipeline,
                                    self.state.active_profile(),
                                );
                                self.copy_text(client, &txt, "redacted envelope", LogActor::Human);
                            }
                        }
                        return true;
                    }
                    _ => return false,
                }
            }

            match vk {
                VK_TAB => {
                    self.state.cycle_focus_in_tab(shift);
                    return true;
                }
                VK_ESCAPE => {
                    self.state.focus = None;
                    return true;
                }
                VK_RETURN => {
                    if self.state.tab == AppTab::Pipeline {
                        self.state.recompile();
                        self.state.set_status(
                            format!("Compiled pipeline (~{} tok)", self.state.estimated_tokens),
                            false,
                        );
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_COMPILE_PROMPT,
                            "key.compile",
                            "Pipeline",
                            &format!("~{} tok", self.state.estimated_tokens),
                        );
                    } else if self.state.tab == AppTab::Blueprint {
                        self.state.regenerate_scaffold();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_GEN_SCAFFOLD,
                            "key.generate",
                            &self.state.blueprint.crate_id,
                            "ok",
                        );
                    } else {
                        self.state.validate_active_provider();
                        self.state.sem_log.log_human(
                            ts,
                            NODE_BTN_VALIDATE_PROV,
                            "key.validate",
                            self.state.active_provider.short_name(),
                            &self.state.status_text,
                        );
                    }
                    return true;
                }
                VK_BACK => {
                    let changed = self.state.backspace_active();
                    if changed && self.state.focus == Some(FocusField::ProvApiKey) {
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            NODE_INPUT_PROV_API_KEY,
                            "key.edit",
                            "API Key",
                        );
                    }
                    return changed;
                }
                VK_DELETE => {
                    let changed = self.state.delete_active();
                    if changed && self.state.focus == Some(FocusField::ProvApiKey) {
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            NODE_INPUT_PROV_API_KEY,
                            "key.edit",
                            "API Key",
                        );
                    }
                    return changed;
                }
                VK_LEFT => return self.state.move_cursor_active(-1),
                VK_RIGHT => return self.state.move_cursor_active(1),
                VK_HOME => return self.state.home_end_active(false),
                VK_END => return self.state.home_end_active(true),
                VK_UP | VK_PRIOR if self.state.tab == AppTab::Blueprint => {
                    let step = if vk == VK_PRIOR { 10 } else { 3 };
                    self.state.bp_scroll = self.state.bp_scroll.saturating_sub(step);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_DOC_BP_PREVIEW,
                        "key.scroll",
                        "Blueprint Preview",
                        &format!("line={}", self.state.bp_scroll + 1),
                    );
                    return true;
                }
                VK_DOWN | VK_NEXT if self.state.tab == AppTab::Blueprint => {
                    let step = if vk == VK_NEXT { 10 } else { 3 };
                    let max_s = self.state.bp_max_scroll();
                    self.state.bp_scroll = self.state.bp_scroll.saturating_add(step).min(max_s);
                    self.state.sem_log.log_human(
                        ts,
                        NODE_DOC_BP_PREVIEW,
                        "key.scroll",
                        "Blueprint Preview",
                        &format!("line={}", self.state.bp_scroll + 1),
                    );
                    return true;
                }
                _ => {}
            }

            let ch = key_char(vk, mods, input)
                .filter(|c| !c.is_control())
                .or_else(|| {
                    vk_to_ascii(vk, mods)
                        .filter(|&b| (0x20..=0x7E).contains(&b))
                        .map(|b| b as char)
                });
            if let Some(c) = ch {
                let changed = self.state.insert_char_active(c);
                if changed {
                    if self.state.focus == Some(FocusField::ProvApiKey) {
                        // ZERO-LEAK: NEVER log key characters!
                        self.state.sem_log.log_secret(
                            ts,
                            LogActor::Human,
                            NODE_INPUT_PROV_API_KEY,
                            "key.edit",
                            "API Key",
                        );
                    } else if let Some(f) = self.state.focus {
                        self.state.sem_log.log_human(
                            ts,
                            field_node_id(f),
                            "key.edit",
                            "Input",
                            "typing",
                        );
                    }
                }
                return changed;
            }
            false
        }
    }

    pub fn main(_args: &[u8]) -> i32 {
        let mut app = CraftApp::new_boxed();
        let Ok(mut client) =
            GuiClient::connect(CLIENT_FLAG_NONE, (WIN_W * WIN_H * 4) as usize + 8192)
        else {
            return 1;
        };
        let Ok(mut win) = client.create_window(
            WIN_X,
            WIN_Y,
            WIN_W,
            WIN_H,
            WS_VISIBLE,
            0,
            "CraftStudio Pro",
        ) else {
            return 2;
        };

        app.draw(&mut client, &mut win);
        let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);

        loop {
            let mut redraw = false;
            let prev_pos = (win.x, win.y);
            for ev in client.drain_events() {
                client.apply_event_to_window(&mut win, &ev);
                if client.handle_caption_minimize(&win, &ev, false) {
                    continue;
                }
                match ev {
                    UiEvent::Disconnected => return 0,
                    UiEvent::CloseRequest(_) => {
                        app.log_exit(&mut client, win.wid, "close_request");
                        let _ = client.destroy_window(win.wid);
                        return 0;
                    }
                    UiEvent::ThemeChanged(_) => redraw = true,
                    UiEvent::Activate { .. } | UiEvent::Focus { .. } => {
                        if !win.focused {
                            app.ptr = PointerUi::default();
                            app.drag = None;
                        }
                        redraw = true;
                    }
                    UiEvent::SemanticAct(act) => {
                        let pre_tree = semantic::build_semantic_tree(&app.state, &app.lay);
                        let mut log = core::mem::replace(
                            &mut app.state.sem_log,
                            SemanticLogger::new("craftstudio"),
                        );
                        let mut fx = SemanticSideEffect::None;
                        let handled = app_semantic::dispatch_semantic_act_logged(
                            act,
                            &win,
                            &mut client,
                            &mut log,
                            now_ms(),
                            Some(&pre_tree),
                            |nid, action| {
                                let (out, side) = semantic::handle_semantic_act_with_effect(
                                    &mut app.state,
                                    nid,
                                    action,
                                );
                                fx = side;
                                out
                            },
                        );
                        app.state.sem_log = log;
                        if handled {
                            app.apply_side_effect(fx, &mut client);
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            app.log_exit(&mut client, win.wid, "alt_f4");
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                app.log_exit(&mut client, win.wid, "close_button");
                                let _ = client.destroy_window(win.wid);
                                return 0;
                            }
                            let h = app.lay.hit_test(p.x, p.y, app.state.tab);
                            app.ptr.hover = h;
                            app.ptr.pressed = h;
                            if let Some(Hit::Input(f)) = h {
                                app.state.focus_field(f);
                            } else if h.is_none() && win.is_in_titlebar(p.x, p.y) {
                                app.drag = Some((p.x, p.y));
                            }
                            redraw = true;
                        }
                        POINTER_KIND_MOVE => {
                            if let Some((dx, dy)) = app.drag {
                                let (nx, ny) = (p.screen_x - dx, (p.screen_y - dy).max(0));
                                if (nx, ny) != (win.x, win.y) {
                                    let _ = client.move_window(&mut win, nx, ny);
                                }
                            } else {
                                let hover = app.lay.hit_test(p.x, p.y, app.state.tab);
                                if hover != app.ptr.hover {
                                    app.ptr.hover = hover;
                                    redraw = true;
                                }
                            }
                        }
                        POINTER_KIND_UP => {
                            if let Some(target) = app.ptr.pressed.take() {
                                let now = app.lay.hit_test(p.x, p.y, app.state.tab);
                                app.ptr.hover = now;
                                if now == Some(target) {
                                    app.handle_click(target, &mut client);
                                }
                                redraw = true;
                            }
                            app.drag = None;
                        }
                        POINTER_KIND_WHEEL => {
                            if p.wheel != 0 && app.state.tab == AppTab::Blueprint {
                                let max_s = app.state.bp_max_scroll();
                                if p.wheel > 0 {
                                    app.state.bp_scroll = app.state.bp_scroll.saturating_sub(3);
                                } else {
                                    app.state.bp_scroll =
                                        app.state.bp_scroll.saturating_add(3).min(max_s);
                                }
                                app.state.sem_log.log_human(
                                    now_ms(),
                                    NODE_DOC_BP_PREVIEW,
                                    "wheel.scroll",
                                    "Blueprint Preview",
                                    &format!("line={}", app.state.bp_scroll + 1),
                                );
                                redraw = true;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            if redraw {
                app.draw(&mut client, &mut win);
            } else if (win.x, win.y) != prev_pos {
                app.publish_semantic(&mut client, &win);
            }
            let _ = app.state.sem_log.flush_to_os(&mut client, win.wid);
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let st = engine::CraftState::new();
        let lay = engine::Layout::compute();
        println!("{}", semantic::schema_json(&st, &lay));
    }
}

#[cfg(all(test, not(target_os = "none")))]
mod tests {
    use super::engine::{AppTab, CraftState, Layout, WIN_H, WIN_W};
    use super::formats::{
        build_redacted_envelope_preview, compile_structured_prompt, estimate_tokens,
        export_craft_json, export_spec_pdf, generate_blueprint_markdown, generate_cargo_toml,
        generate_semantic_rs, parse_craft_json, EXPORT_MD_PATH, EXPORT_PACK_PATH, EXPORT_PDF_PATH,
        EXPORT_RS_PATH,
    };
    use super::model::{
        AspectRatio, BlueprintSubView, ByokKind, CreativeMedium, CURATED_RECIPES, MASK_LITERAL,
    };
    use super::semantic::{
        self, SemanticSideEffect, NODE_BTN_ASPECT_CYCLE, NODE_BTN_CFG_INC, NODE_BTN_CLEAR_KEY,
        NODE_BTN_GEN_SCAFFOLD, NODE_BTN_SCAN_HOME, NODE_BTN_SEED_RAND, NODE_BTN_STEPS_INC,
        NODE_CHK_CAP_NET, NODE_INPUT_BP_CRATE, NODE_INPUT_BP_NAME, NODE_INPUT_PIPE_TITLE,
        NODE_INPUT_PROMPT_SPEC, NODE_INPUT_PROV_API_KEY, NODE_INPUT_PROV_MODEL,
        NODE_INPUT_PROV_URL, NODE_MEDIUM_BASE, NODE_PROV_ITEM_BASE, NODE_RECIPE_BASE,
        NODE_TAB_BLUEPRINT, NODE_TAB_PIPELINE, NODE_TAB_PROVIDERS,
    };
    use app_semantic::{Role, SemanticAction, SemanticOutcome, ST_INTERACTIVE, ST_SECRET};
    use std::collections::HashSet;
    use studio_io::{FsBackend, MemoryFs};

    #[test]
    fn creative_pipeline_recipes_compilation_and_token_estimation() {
        let mut st = CraftState::new();
        assert_eq!(CURATED_RECIPES.len(), 6);
        assert!(st.estimated_tokens >= 30);

        for idx in 0..CURATED_RECIPES.len() {
            st.apply_recipe(idx);
            let compiled = compile_structured_prompt(&st.pipeline, st.active_profile());
            assert!(compiled.contains("[STAGE 1: PROMPT SPEC]"));
            assert!(compiled.contains("[STAGE 2B: NEGATIVE / AVOID]"));
            assert!(compiled.contains(st.pipeline.medium.id_str()));
            assert_eq!(st.estimated_tokens, estimate_tokens(&compiled));
            assert!(st.estimated_tokens > 25);
        }

        st.set_medium(CreativeMedium::ThreeD);
        st.cycle_aspect();
        st.step_steps(8);
        st.step_cfg(10);
        assert_eq!(st.pipeline.medium, CreativeMedium::ThreeD);
        assert_eq!(st.pipeline.aspect, AspectRatio::Square1x1);
    }

    #[test]
    fn blueprint_folder_inspection_and_rust_scaffold_generation() {
        let mut st = CraftState::new();
        let mut fs = MemoryFs::new();
        fs.insert_file("/home/notes.md", b"# Roadmap\n");
        fs.insert_file("/home/config.json", b"{\"v\":1}\n");
        fs.insert_file("/home/demo.rs", b"fn main() {}\n");
        fs.insert_file("/home/render.png", b"\x89PNG");
        fs.mkdir("/home/assets").unwrap();

        let count = st.scan_home_fs(&fs).expect("scan /home");
        assert_eq!(count, 5);
        assert!(st.blueprint.modules.iter().any(|m| m.file == "src/inspector.rs"));
        assert!(st
            .blueprint
            .data_formats
            .iter()
            .any(|f| f.contains("JSON")));

        st.blueprint.app_name = String::from("NovaForge App");
        st.blueprint.crate_id = String::from("Nova-Forge");
        st.blueprint.caps.network = true;

        let md = generate_blueprint_markdown(&st.blueprint);
        assert!(md.contains("# NovaForge App — Software Architecture Blueprint"));
        assert!(md.contains("## 1. Crate Module Decomposition"));
        assert!(md.contains("## 4. OS-Native Semantic Controls (`fmos-bus`)"));
        assert!(md.contains("`nova_forge`"));

        let cargo = generate_cargo_toml(&st.blueprint);
        assert!(cargo.contains("name = \"nova_forge\""));
        assert!(cargo.contains("fetch = { path ="));
        assert!(cargo.contains("studio-io"));

        let sem_rs = generate_semantic_rs(&st.blueprint);
        assert!(sem_rs.contains("pub fn build_semantic_tree"));
        assert!(sem_rs.contains("pub fn handle_semantic_act"));
        assert!(sem_rs.contains("tree.password(NODE_INPUT_SECRET"));
    }

    #[test]
    fn strict_zero_leak_semantic_tree_and_exports_never_expose_secret() {
        const TEST_SECRET: &str = "sk-test-SECRET999";
        let mut st = CraftState::new();
        let lay = Layout::compute();

        // Set the secret across all 4 BYOK profiles via semantic action and direct API
        st.switch_tab(AppTab::Providers);
        let (out, _) = semantic::handle_semantic_act_with_effect(
            &mut st,
            NODE_INPUT_PROV_API_KEY,
            SemanticAction::SetValue(TEST_SECRET),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.active_profile().api_key, TEST_SECRET);

        for kind in ByokKind::ALL {
            st.profiles[kind.index()].api_key = String::from(TEST_SECRET);
        }

        // Verify ZERO leak in semantic tree across ALL 3 tabs
        for tab in AppTab::ALL {
            st.tab = tab;
            let tree = semantic::build_semantic_tree(&st, &lay);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);

            for node in tree.nodes() {
                assert!(
                    !node.label.contains(TEST_SECRET) && !node.label.contains("SECRET999"),
                    "SECRET LEAKED in semantic node {} label: {:?}",
                    node.id,
                    node.label
                );
                assert!(
                    !node.value.contains(TEST_SECRET) && !node.value.contains("SECRET999"),
                    "SECRET LEAKED in semantic node {} value: {:?}",
                    node.id,
                    node.value
                );
            }

            if tab == AppTab::Providers {
                let key_node = tree
                    .find(NODE_INPUT_PROV_API_KEY)
                    .expect("API key semantic node missing");
                assert_eq!(key_node.role, Role::Password);
                assert_ne!(key_node.states & ST_SECRET, 0);
                assert!(key_node.value.is_empty());
            }
        }

        // Verify ZERO leak in compiled prompt, redacted envelope, .craft.json, .md, and .pdf
        let compiled = compile_structured_prompt(&st.pipeline, st.active_profile());
        let env = build_redacted_envelope_preview(&st.pipeline, st.active_profile());
        let json = export_craft_json(&st.pipeline, st.active_profile());
        let md = generate_blueprint_markdown(&st.blueprint);
        let pdf = export_spec_pdf(&st.pipeline, &st.blueprint, st.active_profile());

        assert!(env.contains(MASK_LITERAL));
        assert!(!compiled.contains(TEST_SECRET));
        assert!(!env.contains(TEST_SECRET));
        assert!(!json.contains(TEST_SECRET));
        assert!(!md.contains(TEST_SECRET));
        assert!(!String::from_utf8_lossy(&pdf).contains(TEST_SECRET));
        assert!(!st.status_text.contains(TEST_SECRET));

        // Clear key volatile-zeroizes
        st.tab = AppTab::Providers;
        let (clr, _) = semantic::handle_semantic_act_with_effect(
            &mut st,
            NODE_BTN_CLEAR_KEY,
            SemanticAction::Invoke,
        );
        assert_eq!(clr, SemanticOutcome::Ok);
        assert!(st.active_profile().api_key.is_empty());
    }

    #[test]
    fn craft_json_pipeline_pack_roundtrip() {
        let mut st = CraftState::new();
        st.apply_recipe(2); // Cinematic Storyboard
        st.pipeline.title = String::from("Harbor \"Dawn\" Shot\nBeat 1");
        st.pipeline.seed = 777_123;
        st.pipeline.steps = 44;
        st.pipeline.cfg_tenths = 85;
        st.profiles[0].api_key = String::from("sk-test-SECRET999");
        st.recompile();

        let pack_json = export_craft_json(&st.pipeline, st.active_profile());
        assert!(!pack_json.contains("sk-test-SECRET999"));
        assert!(pack_json.contains("\"schema\": \"craftstudio.pipeline.v1\""));

        let parsed = parse_craft_json(&pack_json).expect("round-trip parse .craft.json");
        assert_eq!(parsed, st.pipeline);

        // Corrupt JSON fails gracefully without panic
        assert!(parse_craft_json("{not valid json").is_err());
        assert!(parse_craft_json("{\"schema\":\"other\"}").is_err());
    }

    #[test]
    fn markdown_rust_scaffold_and_pdf14_export_via_memory_fs() {
        let mut st = CraftState::new();
        let mut fs = MemoryFs::new();

        assert!(st.save_workspace_fs(&mut fs));
        st.export_pack_fs(&mut fs).expect("export .craft.json");
        st.export_blueprint_md_fs(&mut fs).expect("export .md");
        st.export_scaffold_rs_fs(&mut fs).expect("export .rs");
        st.export_spec_pdf_fs(&mut fs).expect("export .pdf");

        let pack = fs.read_file(EXPORT_PACK_PATH, 128 * 1024).unwrap();
        let md = fs.read_file(EXPORT_MD_PATH, 128 * 1024).unwrap();
        let rs = fs.read_file(EXPORT_RS_PATH, 128 * 1024).unwrap();
        let pdf = fs.read_file(EXPORT_PDF_PATH, 256 * 1024).unwrap();

        assert!(parse_craft_json(std::str::from_utf8(&pack).unwrap()).is_ok());
        assert!(std::str::from_utf8(&md).unwrap().contains("# PromptPilot AI"));
        assert!(std::str::from_utf8(&rs).unwrap().contains("SemanticTree"));
        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn semantic_ui_exposes_38_plus_labeled_interactive_controls_across_all_tabs() {
        let mut st = CraftState::new();
        let lay = Layout::compute();
        let mut unique_interactive: HashSet<u32> = HashSet::new();

        for tab in AppTab::ALL {
            st.tab = tab;
            let tree = semantic::build_semantic_tree(&st, &lay);
            tree.assert_valid(WIN_W as i32, WIN_H as i32);
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    assert!(!n.label.trim().is_empty());
                    unique_interactive.insert(n.id);
                }
            }
        }

        assert!(
            unique_interactive.len() >= 38,
            "Expected >= 38 interactive controls across 3 tabs, got {}",
            unique_interactive.len()
        );
        assert!(unique_interactive.len() >= 75);
    }

    #[test]
    fn semantic_actions_drive_all_three_tabs_end_to_end() {
        let mut st = CraftState::new();
        let lay = Layout::compute();

        // Tab 1 actions
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_RECIPE_BASE + 3, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.medium, CreativeMedium::ThreeD);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PIPE_TITLE,
                SemanticAction::SetValue("Ceramic Tile Pipeline")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROMPT_SPEC,
                SemanticAction::SetValue("Glazed celadon stoneware tiles")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_MEDIUM_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.medium, CreativeMedium::Vector);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_ASPECT_CYCLE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_SEED_RAND, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_STEPS_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_CFG_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        // Switch to Tab 2 Blueprint Crafter
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_BLUEPRINT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Blueprint);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_BP_NAME,
                SemanticAction::SetValue("SignalForge")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_BP_CRATE,
                SemanticAction::SetValue("signalforge")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_CHK_CAP_NET, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.blueprint.caps.network);
        let (scan_res, scan_fx) = semantic::handle_semantic_act_with_effect(
            &mut st,
            NODE_BTN_SCAN_HOME,
            SemanticAction::Invoke,
        );
        assert_eq!(scan_res, SemanticOutcome::Ok);
        assert_eq!(scan_fx, SemanticSideEffect::ScanHome);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_BTN_GEN_SCAFFOLD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.bp_sub, BlueprintSubView::Markdown);

        // Switch to Tab 3 BYOK Providers
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_PROVIDERS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_PROV_ITEM_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_provider, ByokKind::Gemini);
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROV_URL,
                SemanticAction::SetValue("https://generativelanguage.googleapis.com/v1beta/models")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(
                &mut st,
                NODE_INPUT_PROV_MODEL,
                SemanticAction::SetValue("gemini-2.5-pro")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().model, "gemini-2.5-pro");

        // Return to Tab 1 and verify semantic tree validity
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_TAB_PIPELINE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        semantic::build_semantic_tree(&st, &lay).assert_valid(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn write_verified_interop_v05_sample_artifacts() {
        let out_dir = std::path::Path::new("/tmp/fmos_interop_v05/craftstudio");
        std::fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/craftstudio");

        let mut st = CraftState::new();
        st.apply_recipe(0); // Product Render
        st.profiles[0].api_key = String::from("sk-test-SECRET999");
        st.recompile();

        let pack = export_craft_json(&st.pipeline, st.active_profile());
        let md = generate_blueprint_markdown(&st.blueprint);
        let pdf = export_spec_pdf(&st.pipeline, &st.blueprint, st.active_profile());

        // Double-check zero-leak on disk artifacts too
        assert!(!pack.contains("sk-test-SECRET999"));
        assert!(!md.contains("sk-test-SECRET999"));
        assert!(!String::from_utf8_lossy(&pdf).contains("sk-test-SECRET999"));

        std::fs::write(out_dir.join("pipeline.craft.json"), pack.as_bytes())
            .expect("write pipeline.craft.json");
        std::fs::write(out_dir.join("blueprint.md"), md.as_bytes())
            .expect("write blueprint.md");
        std::fs::write(out_dir.join("spec.pdf"), &pdf).expect("write spec.pdf");

        assert!(out_dir.join("pipeline.craft.json").is_file());
        assert!(out_dir.join("blueprint.md").is_file());
        assert!(out_dir.join("spec.pdf").is_file());
    }

    #[test]
    fn layout_hit_testing_editing_and_persistence_roundtrip() {
        let mut st = CraftState::new();
        let lay = Layout::compute();

        // Hit-test tabs, recipe card, medium, blueprint scan, and provider masked key box
        assert_eq!(
            lay.hit_test(lay.tabs[1].left + 4, lay.tabs[1].top + 4, AppTab::Pipeline),
            Some(super::engine::Hit::Tab(AppTab::Blueprint))
        );
        assert_eq!(
            lay.hit_test(
                lay.recipe_cards[2].left + 10,
                lay.recipe_cards[2].top + 10,
                AppTab::Pipeline
            ),
            Some(super::engine::Hit::Recipe(2))
        );
        assert_eq!(
            lay.hit_test(
                lay.in_prov_api_key.left + 10,
                lay.in_prov_api_key.top + 10,
                AppTab::Providers
            ),
            Some(super::engine::Hit::Input(super::engine::FocusField::ProvApiKey))
        );

        // Keyboard editing + cursor movement + UTF-8 safety
        st.focus_field(super::engine::FocusField::PipeTitle);
        st.pipeline.title = String::from("Studio");
        st.cursor = st.pipeline.title.chars().count();
        assert!(st.paste_active(" Pro"));
        assert_eq!(st.pipeline.title, "Studio Pro");
        assert!(st.backspace_active());
        assert_eq!(st.pipeline.title, "Studio Pr");
        assert!(st.insert_char_active('o'));
        assert_eq!(st.pipeline.title, "Studio Pro");

        // Persistence roundtrip via MemoryFs preserves pipeline + non-secret profile metadata, never raw key
        let mut fs = MemoryFs::new();
        st.select_provider(ByokKind::Anthropic);
        st.active_profile_mut().model = String::from("claude-sonnet-4-custom");
        st.set_active_api_key("sk-test-SECRET999");
        assert!(st.save_workspace_fs(&mut fs));

        let mut restored = CraftState::new();
        restored.load_from_fs(&fs);
        assert_eq!(restored.pipeline.title, "Studio Pro");
        assert_eq!(restored.active_provider, ByokKind::Anthropic);
        assert_eq!(restored.active_profile().model, "claude-sonnet-4-custom");
        assert!(restored.active_profile().api_key.is_empty());
    }

    #[test]
    fn wrap_lines_preserves_word_boundaries_and_breaks_oversized_tokens() {
        let s = "softbox rim lighting, physically accurate micro-scratches, shallow depth of field, studio editorial grade";
        let wrapped = super::engine::wrap_lines(s, 84);
        assert_eq!(wrapped.len(), 2);
        assert_eq!(
            wrapped[0],
            "softbox rim lighting, physically accurate micro-scratches, shallow depth of field,"
        );
        assert_eq!(wrapped[1], "studio editorial grade");

        let long_tok = "abcdefghijklmnopqrstuvwxyz";
        let broken = super::engine::wrap_lines(long_tok, 10);
        assert_eq!(broken, vec!["abcdefghij", "klmnopqrst", "uvwxyz"]);
    }

    #[test]
    fn semantic_v3_invariants_sliders_scroll_and_all_commands() {
        use super::semantic::{
            COMMANDS, NID_APP_CTL, NODE_DOC_BP_PREVIEW, NODE_LBL_CFG_VAL, NODE_LBL_MAXTOK_VAL,
            NODE_LBL_SEED_VAL, NODE_LBL_STEPS_VAL, NODE_LBL_TIMEOUT_VAL, NODE_LIST_BP_PRESETS,
            NODE_LIST_PROVIDERS, NODE_LIST_RECIPES,
        };
        use app_semantic::{CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE};

        let mut st = CraftState::new();
        let lay = Layout::compute();

        // 1. assert_valid_v3 across all 3 tabs + verify ScrollArea parents & Slider caps
        for tab in AppTab::ALL {
            st.tab = tab;
            let tree = semantic::build_semantic_tree(&st, &lay);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);

            let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
            assert_eq!(ctl.role, Role::Command);
            assert_eq!(ctl.label, "CraftStudio Control");
            assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

            match tab {
                AppTab::Pipeline => {
                    assert_eq!(tree.find(NODE_LIST_RECIPES).unwrap().role, Role::ScrollArea);
                    assert_ne!(tree.find(NODE_LIST_RECIPES).unwrap().states & CAP_SCROLL, 0);
                    assert_eq!(tree.find(NODE_RECIPE_BASE).unwrap().parent_id, NODE_LIST_RECIPES);
                    for sid in [NODE_LBL_SEED_VAL, NODE_LBL_STEPS_VAL, NODE_LBL_CFG_VAL] {
                        let sn = tree.find(sid).unwrap();
                        assert_eq!(sn.role, Role::Slider);
                        assert_ne!(sn.states & CAP_ADJUST, 0);
                    }
                }
                AppTab::Blueprint => {
                    assert_eq!(tree.find(NODE_LIST_BP_PRESETS).unwrap().role, Role::ScrollArea);
                    assert_eq!(
                        tree.find(super::semantic::NODE_BP_PRESET_BASE).unwrap().parent_id,
                        NODE_LIST_BP_PRESETS
                    );
                }
                AppTab::Providers => {
                    assert_eq!(tree.find(NODE_LIST_PROVIDERS).unwrap().role, Role::ScrollArea);
                    assert_eq!(tree.find(NODE_PROV_ITEM_BASE).unwrap().parent_id, NODE_LIST_PROVIDERS);
                    for sid in [NODE_LBL_TIMEOUT_VAL, NODE_LBL_MAXTOK_VAL] {
                        let sn = tree.find(sid).unwrap();
                        assert_eq!(sn.role, Role::Slider);
                        assert_ne!(sn.states & CAP_ADJUST, 0);
                    }
                }
            }
        }

        // 2. Test Adjust on Pipeline sliders & Scroll on Recipes list
        st.switch_tab(AppTab::Pipeline);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_SEED_VAL, SemanticAction::Adjust("=555000")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.seed, 555_000);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_SEED_VAL, SemanticAction::Adjust("+250")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.seed, 555_250);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_STEPS_VAL, SemanticAction::Adjust("=40")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.steps, 40);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_CFG_VAL, SemanticAction::Adjust("9.5")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pipeline.cfg_tenths, 95);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LIST_RECIPES, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_recipe, 1);

        // 3. Test Scroll on Blueprint preview & Adjust on Provider sliders
        st.switch_tab(AppTab::Blueprint);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LIST_BP_PRESETS, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_DOC_BP_PREVIEW, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(st.bp_scroll > 0);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_DOC_BP_PREVIEW, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.bp_scroll, 0);

        st.switch_tab(AppTab::Providers);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_TIMEOUT_VAL, SemanticAction::Adjust("=90")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().timeout_secs, 90);
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NODE_LBL_MAXTOK_VAL, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_profile().max_tokens, 4096);

        // 4. Exercise EVERY command verb on NID_APP_CTL + SetValue fallback
        assert_eq!(COMMANDS.len(), 40);
        let cmds_and_fx: &[(&str, SemanticSideEffect)] = &[
            ("tab pipeline", SemanticSideEffect::None),
            ("recipe 2", SemanticSideEffect::None),
            ("recipe dup", SemanticSideEffect::None),
            ("recipe new", SemanticSideEffect::None),
            ("recipe reset", SemanticSideEffect::None),
            ("stage params", SemanticSideEffect::None),
            ("title \"Studio V3 Shot\"", SemanticSideEffect::None),
            ("prompt \"Brushed titanium modular synth\"", SemanticSideEffect::None),
            ("style \"soft rim light\"", SemanticSideEffect::None),
            ("negative \"blurry, noisy\"", SemanticSideEffect::None),
            ("medium vector", SemanticSideEffect::None),
            ("aspect 4:3", SemanticSideEffect::None),
            ("seed =777777", SemanticSideEffect::None),
            ("steps +8", SemanticSideEffect::None),
            ("cfg 8.5", SemanticSideEffect::None),
            ("output next", SemanticSideEffect::None),
            ("compile", SemanticSideEffect::None),
            ("copy prompt", SemanticSideEffect::CopyCompiledPrompt),
            ("tab blueprint", SemanticSideEffect::None),
            ("bp.preset 0", SemanticSideEffect::None),
            ("bp.name \"ForgeKit\"", SemanticSideEffect::None),
            ("bp.crate forgekit", SemanticSideEffect::None),
            ("bp.path /home/work", SemanticSideEffect::None),
            ("bp.scan", SemanticSideEffect::ScanHome),
            ("bp.format 2", SemanticSideEffect::None),
            ("bp.cap net on", SemanticSideEffect::None),
            ("bp.view markdown", SemanticSideEffect::None),
            ("bp.generate", SemanticSideEffect::None),
            ("bp.scroll down", SemanticSideEffect::None),
            ("copy blueprint", SemanticSideEffect::CopyBlueprintOutput),
            ("tab providers", SemanticSideEffect::None),
            ("prov.select gemini", SemanticSideEffect::None),
            ("prov.url https://generativelanguage.googleapis.com/v1beta/models", SemanticSideEffect::None),
            ("prov.model gemini-2.5-pro", SemanticSideEffect::None),
            ("prov.clear_key", SemanticSideEffect::None),
            ("prov.timeout +15", SemanticSideEffect::None),
            ("prov.max_tokens =8192", SemanticSideEffect::None),
            ("prov.tls off", SemanticSideEffect::None),
            ("prov.meta toggle", SemanticSideEffect::None),
            ("prov.validate", SemanticSideEffect::None),
            ("prov.reset", SemanticSideEffect::None),
            ("save", SemanticSideEffect::SaveWorkspace),
            ("export json", SemanticSideEffect::ExportJson),
            ("export md", SemanticSideEffect::ExportMd),
            ("export rs", SemanticSideEffect::ExportRs),
            ("export pdf", SemanticSideEffect::ExportPdf),
            ("help", SemanticSideEffect::None),
            ("schema", SemanticSideEffect::None),
            ("status", SemanticSideEffect::None),
        ];
        for &(cmd, expected_fx) in cmds_and_fx {
            let (out, fx) = semantic::handle_semantic_act_with_effect(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command failed: {cmd}");
            assert_eq!(fx, expected_fx, "wrong side effect for command: {cmd}");
        }

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab pipeline")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, AppTab::Pipeline);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_cmd", "tab unknown", "recipe 99", "medium hologram", "export exe"] {
            assert_eq!(
                semantic::handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_including_byok_password() {
        use super::semantic::NID_APP_CTL;
        use app_semantic::{
            assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        };

        let mut st = CraftState::new();
        let lay = Layout::compute();

        // 1. SetValue fallback on NID_APP_CTL logs as LogKind::Cmd
        let tree1 = semantic::build_semantic_tree(&st, &lay);
        let mut logger = core::mem::replace(&mut st.sem_log, SemanticLogger::new("craftstudio"));
        let out1 = dispatch_action_logged(
            NID_APP_CTL,
            10,
            Some(SemanticAction::SetValue("tab providers")),
            &mut logger,
            1000,
            Some(&tree1),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out1, SemanticOutcome::Ok);
        assert_eq!(st.tab, AppTab::Providers);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "CraftStudio Control");

        // 2. SetValue on API Key password node automatically redacts plaintext secret!
        let tree2 = semantic::build_semantic_tree(&st, &lay);
        let out2 = dispatch_action_logged(
            NODE_INPUT_PROV_API_KEY,
            11,
            Some(SemanticAction::SetValue("sk-live-SUPER-SECRET-999")),
            &mut logger,
            1100,
            Some(&tree2),
            |nid, act| semantic::handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out2, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().detail, "[REDACTED]");
        assert!(logger.last().unwrap().sensitive);
        for e in logger.entries() {
            assert!(!e.detail.contains("SUPER-SECRET-999"));
            assert!(!e.target.contains("SUPER-SECRET-999"));
        }

        // 3. Standard contract check: 100 burst coalesce, 80 distinct ring cap, secret redaction
        assert_logger_bounded_and_redacted(&mut logger);
        st.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        use super::semantic::COMMANDS;
        use app_semantic::SCHEMA_JSON_MAX;

        let st = CraftState::new();
        let lay = Layout::compute();
        let js = semantic::schema_json(&st, &lay);
        assert!(js.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", js.len());
        assert!(super::json::parse_json(&js).is_ok(), "schema_json must be valid JSON");
        assert!(js.contains("\"app_id\":\"craftstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "schema missing verb {}", cmd.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        assert!(super::json::parse_json(disk).is_ok(), "disk semantic.schema.json invalid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "semantic.schema.json out of sync with schema_json()");
    }
}
