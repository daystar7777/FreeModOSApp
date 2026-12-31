//! Pure state machine, zero-float 860x580 layout geometry, hit-testing, and FsBackend actions.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::SemanticLogger;
use gui_core::Rect;
use studio_io::FsBackend;

use crate::formats::{
    compile_structured_prompt, estimate_tokens, export_craft_json, export_profiles_metadata_json,
    export_spec_pdf, format_blueprint_overview, generate_blueprint_markdown, generate_cargo_toml,
    generate_semantic_rs, inspect_directory_into_blueprint, load_profiles_metadata_json,
    parse_craft_json, APPDATA_DIR, EXPORT_CARGO_PATH, EXPORT_MD_PATH, EXPORT_PACK_PATH,
    EXPORT_PDF_PATH, EXPORT_RS_PATH, PROFILES_META_PATH, WORKSPACE_PACK_PATH,
};
use crate::model::{
    BlueprintSubView, ByokKind, ByokProfile, CreativeMedium, CreativePipeline, PipelineStage,
    SoftwareBlueprint, BLUEPRINT_FORMATS, BLUEPRINT_PRESET_NAMES, CURATED_RECIPES, MASK_LITERAL,
    OUTPUT_PRESETS,
};

pub const WIN_W: u32 = 860;
pub const WIN_H: u32 = 580;
pub const WIN_X: i32 = 82;
pub const WIN_Y: i32 = 54;

pub const TITLEBAR_H: i32 = 30;
pub const TOOLBAR_H: i32 = 38;
pub const BODY_TOP: i32 = TITLEBAR_H + TOOLBAR_H; // 68
pub const BODY_BOT: i32 = 552;
pub const SIDEBAR_W: i32 = 224;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTab {
    Pipeline,
    Blueprint,
    Providers,
}

impl AppTab {
    pub const ALL: [AppTab; 3] = [Self::Pipeline, Self::Blueprint, Self::Providers];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    PipeTitle,
    PromptSpec,
    StyleModifiers,
    NegativePrompt,
    BpAppName,
    BpCrateId,
    BpInspectPath,
    ProvUrl,
    ProvModel,
    ProvApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(AppTab),
    SaveAll,
    ExportJson,
    ExportMd,
    ExportRs,
    ExportPdf,

    // Tab 1: Creative Pipeline
    Recipe(usize),
    NewBlankPipe,
    DupPipe,
    ResetRecipe,
    Stage(PipelineStage),
    Input(FocusField),
    Medium(CreativeMedium),
    AspectCycle,
    SeedDec,
    SeedInc,
    SeedRand,
    StepsDec,
    StepsInc,
    CfgDec,
    CfgInc,
    OutputCycle,
    CompilePrompt,
    CopyPrompt,

    // Tab 2: Blueprint Crafter
    BpPreset(usize),
    ScanHome,
    GenScaffold,
    CapHome,
    CapNet,
    CapAudio,
    CapClip,
    BpFormatCycle,
    BpSub(BlueprintSubView),
    BpCopy,
    BpScrollUp,
    BpScrollDown,

    // Tab 3: BYOK Providers
    Provider(ByokKind),
    ClearApiKey,
    TimeoutDec,
    TimeoutInc,
    MaxTokDec,
    MaxTokInc,
    ToggleVerifyTls,
    TogglePackMeta,
    ValidateProv,
    ResetProv,
}

pub struct Layout {
    pub app_control: Rect,
    pub sidebar_list_hdr: Rect,
    pub toolbar: Rect,
    pub brand_badge: Rect,
    pub brand_readout: Rect,
    pub tabs: [Rect; 3],
    pub btn_save: Rect,
    pub btn_exp_json: Rect,
    pub btn_exp_md: Rect,
    pub btn_exp_rs: Rect,
    pub btn_exp_pdf: Rect,
    pub sidebar: Rect,
    pub status_bar: Rect,
    pub status_left: Rect,
    pub status_right: Rect,

    // Tab 1 rects
    pub recipe_cards: [Rect; 6],
    pub btn_new_pipe: Rect,
    pub btn_dup_pipe: Rect,
    pub btn_reset_recipe: Rect,
    pub stage_pills: [Rect; 5],
    pub in_pipe_title: Rect,
    pub lbl_stage_hint: Rect,
    pub in_prompt_spec: Rect,
    pub in_style_mod: Rect,
    pub in_negative: Rect,
    pub medium_btns: [Rect; 6],
    pub params_card: Rect,
    pub btn_aspect: Rect,
    pub btn_seed_dec: Rect,
    pub lbl_seed_val: Rect,
    pub btn_seed_inc: Rect,
    pub btn_seed_rand: Rect,
    pub btn_output: Rect,
    pub btn_steps_dec: Rect,
    pub lbl_steps_val: Rect,
    pub btn_steps_inc: Rect,
    pub btn_cfg_dec: Rect,
    pub lbl_cfg_val: Rect,
    pub btn_cfg_inc: Rect,
    pub lbl_token_est: Rect,
    pub btn_compile: Rect,
    pub btn_copy_prompt: Rect,
    pub doc_prompt_preview: Rect,

    // Tab 2 rects
    pub bp_preset_cards: [Rect; 4],
    pub in_bp_path: Rect,
    pub btn_scan_home: Rect,
    pub lbl_scan_summary: Rect,
    pub btn_gen_scaffold: Rect,
    pub in_bp_name: Rect,
    pub in_bp_crate: Rect,
    pub btn_bp_format: Rect,
    pub chk_cap_home: Rect,
    pub chk_cap_net: Rect,
    pub chk_cap_audio: Rect,
    pub chk_cap_clip: Rect,
    pub lbl_bp_modules: Rect,
    pub bp_sub_tabs: [Rect; 4],
    pub btn_bp_copy: Rect,
    pub btn_bp_up: Rect,
    pub btn_bp_down: Rect,
    pub doc_bp_preview: Rect,
    pub lbl_bp_semantic: Rect,
    pub lbl_bp_exports: Rect,

    // Tab 3 rects
    pub prov_cards: [Rect; 4],
    pub lbl_sec_guard: Rect,
    pub prov_header: Rect,
    pub lbl_key_status: Rect,
    pub in_prov_url: Rect,
    pub in_prov_model: Rect,
    pub in_prov_api_key: Rect,
    pub btn_clear_key: Rect,
    pub btn_timeout_dec: Rect,
    pub lbl_timeout_val: Rect,
    pub btn_timeout_inc: Rect,
    pub btn_maxtok_dec: Rect,
    pub lbl_maxtok_val: Rect,
    pub btn_maxtok_inc: Rect,
    pub chk_verify_tls: Rect,
    pub chk_pack_meta: Rect,
    pub btn_validate_prov: Rect,
    pub btn_reset_prov: Rect,
    pub doc_auth_preview: Rect,
}

impl Layout {
    pub fn compute() -> Self {
        let mut recipe_cards = [Rect::from_xywh(0, 0, 1, 1); 6];
        for (i, r) in recipe_cards.iter_mut().enumerate() {
            *r = Rect::from_xywh(10, 98 + (i as i32) * 62, 204, 56);
        }

        let mut stage_pills = [Rect::from_xywh(0, 0, 1, 1); 5];
        for (i, r) in stage_pills.iter_mut().enumerate() {
            *r = Rect::from_xywh(235 + (i as i32) * 125, 76, 112, 36);
        }

        let mut medium_btns = [Rect::from_xywh(0, 0, 1, 1); 6];
        for (i, r) in medium_btns.iter_mut().enumerate() {
            *r = Rect::from_xywh(235 + (i as i32) * 103, 268, 96, 26);
        }

        let mut bp_preset_cards = [Rect::from_xywh(0, 0, 1, 1); 4];
        for (i, r) in bp_preset_cards.iter_mut().enumerate() {
            *r = Rect::from_xywh(10, 98 + (i as i32) * 64, 204, 58);
        }

        let mut prov_cards = [Rect::from_xywh(0, 0, 1, 1); 4];
        for (i, r) in prov_cards.iter_mut().enumerate() {
            *r = Rect::from_xywh(10, 98 + (i as i32) * 72, 204, 64);
        }

        Self {
            app_control: Rect::from_xywh(8, 3, 240, 24),
            sidebar_list_hdr: Rect::from_xywh(10, 74, 204, 20),
            toolbar: Rect::from_xywh(1, TITLEBAR_H, WIN_W as i32 - 2, TOOLBAR_H),
            brand_badge: Rect::from_xywh(10, 36, 26, 26),
            brand_readout: Rect::from_xywh(42, 36, 124, 26),
            tabs: [
                Rect::from_xywh(172, 36, 88, 26),
                Rect::from_xywh(266, 36, 92, 26),
                Rect::from_xywh(364, 36, 92, 26),
            ],
            btn_save: Rect::from_xywh(472, 36, 64, 26),
            btn_exp_json: Rect::from_xywh(542, 36, 78, 26),
            btn_exp_md: Rect::from_xywh(626, 36, 68, 26),
            btn_exp_rs: Rect::from_xywh(700, 36, 68, 26),
            btn_exp_pdf: Rect::from_xywh(774, 36, 74, 26),
            sidebar: Rect::from_xywh(1, BODY_TOP, SIDEBAR_W - 1, BODY_BOT - BODY_TOP),
            status_bar: Rect::from_xywh(1, BODY_BOT, WIN_W as i32 - 2, WIN_H as i32 - BODY_BOT - 1),
            status_left: Rect::from_xywh(10, BODY_BOT + 4, 618, 19),
            status_right: Rect::from_xywh(634, BODY_BOT + 4, 216, 19),

            // Tab 1
            recipe_cards,
            btn_new_pipe: Rect::from_xywh(10, 480, 98, 28),
            btn_dup_pipe: Rect::from_xywh(116, 480, 98, 28),
            btn_reset_recipe: Rect::from_xywh(10, 514, 204, 28),
            stage_pills,
            in_pipe_title: Rect::from_xywh(235, 124, 280, 26),
            lbl_stage_hint: Rect::from_xywh(525, 124, 322, 26),
            in_prompt_spec: Rect::from_xywh(235, 172, 612, 28),
            in_style_mod: Rect::from_xywh(235, 220, 300, 26),
            in_negative: Rect::from_xywh(547, 220, 300, 26),
            medium_btns,
            params_card: Rect::from_xywh(235, 302, 612, 72),
            btn_aspect: Rect::from_xywh(243, 310, 122, 26),
            btn_seed_dec: Rect::from_xywh(373, 310, 24, 26),
            lbl_seed_val: Rect::from_xywh(399, 310, 82, 26),
            btn_seed_inc: Rect::from_xywh(483, 310, 24, 26),
            btn_seed_rand: Rect::from_xywh(511, 310, 50, 26),
            btn_output: Rect::from_xywh(569, 310, 270, 26),
            btn_steps_dec: Rect::from_xywh(243, 342, 24, 26),
            lbl_steps_val: Rect::from_xywh(269, 342, 78, 26),
            btn_steps_inc: Rect::from_xywh(349, 342, 24, 26),
            btn_cfg_dec: Rect::from_xywh(383, 342, 24, 26),
            lbl_cfg_val: Rect::from_xywh(409, 342, 78, 26),
            btn_cfg_inc: Rect::from_xywh(489, 342, 24, 26),
            lbl_token_est: Rect::from_xywh(521, 342, 152, 26),
            btn_compile: Rect::from_xywh(681, 342, 76, 26),
            btn_copy_prompt: Rect::from_xywh(763, 342, 76, 26),
            doc_prompt_preview: Rect::from_xywh(235, 382, 612, 162),

            // Tab 2
            bp_preset_cards,
            in_bp_path: Rect::from_xywh(10, 386, 204, 26),
            btn_scan_home: Rect::from_xywh(10, 418, 204, 28),
            lbl_scan_summary: Rect::from_xywh(10, 452, 204, 52),
            btn_gen_scaffold: Rect::from_xywh(10, 510, 204, 32),
            in_bp_name: Rect::from_xywh(235, 92, 220, 26),
            in_bp_crate: Rect::from_xywh(463, 92, 164, 26),
            btn_bp_format: Rect::from_xywh(635, 92, 212, 26),
            chk_cap_home: Rect::from_xywh(235, 132, 114, 26),
            chk_cap_net: Rect::from_xywh(355, 132, 96, 26),
            chk_cap_audio: Rect::from_xywh(457, 132, 84, 26),
            chk_cap_clip: Rect::from_xywh(547, 132, 104, 26),
            lbl_bp_modules: Rect::from_xywh(659, 132, 188, 26),
            bp_sub_tabs: [
                Rect::from_xywh(235, 170, 108, 26),
                Rect::from_xywh(349, 170, 116, 26),
                Rect::from_xywh(471, 170, 106, 26),
                Rect::from_xywh(583, 170, 112, 26),
            ],
            btn_bp_copy: Rect::from_xywh(703, 170, 64, 26),
            btn_bp_up: Rect::from_xywh(773, 170, 34, 26),
            btn_bp_down: Rect::from_xywh(813, 170, 34, 26),
            doc_bp_preview: Rect::from_xywh(235, 204, 612, 302),
            lbl_bp_semantic: Rect::from_xywh(235, 514, 300, 28),
            lbl_bp_exports: Rect::from_xywh(545, 514, 302, 28),

            // Tab 3
            prov_cards,
            lbl_sec_guard: Rect::from_xywh(10, 392, 204, 150),
            prov_header: Rect::from_xywh(235, 76, 612, 36),
            lbl_key_status: Rect::from_xywh(615, 82, 224, 24),
            in_prov_url: Rect::from_xywh(235, 136, 612, 26),
            in_prov_model: Rect::from_xywh(235, 186, 612, 26),
            in_prov_api_key: Rect::from_xywh(235, 236, 486, 28),
            btn_clear_key: Rect::from_xywh(729, 236, 118, 28),
            btn_timeout_dec: Rect::from_xywh(235, 280, 26, 26),
            lbl_timeout_val: Rect::from_xywh(265, 280, 80, 26),
            btn_timeout_inc: Rect::from_xywh(349, 280, 26, 26),
            btn_maxtok_dec: Rect::from_xywh(395, 280, 26, 26),
            lbl_maxtok_val: Rect::from_xywh(425, 280, 90, 26),
            btn_maxtok_inc: Rect::from_xywh(519, 280, 26, 26),
            chk_verify_tls: Rect::from_xywh(565, 280, 282, 26),
            chk_pack_meta: Rect::from_xywh(235, 314, 310, 26),
            btn_validate_prov: Rect::from_xywh(555, 314, 138, 26),
            btn_reset_prov: Rect::from_xywh(701, 314, 146, 26),
            doc_auth_preview: Rect::from_xywh(235, 354, 612, 190),
        }
    }

    pub fn hit_test(&self, x: i32, y: i32, tab: AppTab) -> Option<Hit> {
        for (i, r) in self.tabs.iter().enumerate() {
            if r.contains_point(x, y) {
                return Some(Hit::Tab(AppTab::ALL[i]));
            }
        }
        if self.btn_save.contains_point(x, y) {
            return Some(Hit::SaveAll);
        }
        if self.btn_exp_json.contains_point(x, y) {
            return Some(Hit::ExportJson);
        }
        if self.btn_exp_md.contains_point(x, y) {
            return Some(Hit::ExportMd);
        }
        if self.btn_exp_rs.contains_point(x, y) {
            return Some(Hit::ExportRs);
        }
        if self.btn_exp_pdf.contains_point(x, y) {
            return Some(Hit::ExportPdf);
        }

        match tab {
            AppTab::Pipeline => {
                for (i, r) in self.recipe_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::Recipe(i));
                    }
                }
                if self.btn_new_pipe.contains_point(x, y) {
                    return Some(Hit::NewBlankPipe);
                }
                if self.btn_dup_pipe.contains_point(x, y) {
                    return Some(Hit::DupPipe);
                }
                if self.btn_reset_recipe.contains_point(x, y) {
                    return Some(Hit::ResetRecipe);
                }
                for (i, r) in self.stage_pills.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::Stage(PipelineStage::ALL[i]));
                    }
                }
                if self.in_pipe_title.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::PipeTitle));
                }
                if self.in_prompt_spec.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::PromptSpec));
                }
                if self.in_style_mod.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::StyleModifiers));
                }
                if self.in_negative.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::NegativePrompt));
                }
                for (i, r) in self.medium_btns.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::Medium(CreativeMedium::ALL[i]));
                    }
                }
                if self.btn_aspect.contains_point(x, y) {
                    return Some(Hit::AspectCycle);
                }
                if self.btn_seed_dec.contains_point(x, y) {
                    return Some(Hit::SeedDec);
                }
                if self.btn_seed_inc.contains_point(x, y) {
                    return Some(Hit::SeedInc);
                }
                if self.btn_seed_rand.contains_point(x, y) {
                    return Some(Hit::SeedRand);
                }
                if self.btn_output.contains_point(x, y) {
                    return Some(Hit::OutputCycle);
                }
                if self.btn_steps_dec.contains_point(x, y) {
                    return Some(Hit::StepsDec);
                }
                if self.btn_steps_inc.contains_point(x, y) {
                    return Some(Hit::StepsInc);
                }
                if self.btn_cfg_dec.contains_point(x, y) {
                    return Some(Hit::CfgDec);
                }
                if self.btn_cfg_inc.contains_point(x, y) {
                    return Some(Hit::CfgInc);
                }
                if self.btn_compile.contains_point(x, y) {
                    return Some(Hit::CompilePrompt);
                }
                if self.btn_copy_prompt.contains_point(x, y) {
                    return Some(Hit::CopyPrompt);
                }
            }
            AppTab::Blueprint => {
                for (i, r) in self.bp_preset_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::BpPreset(i));
                    }
                }
                if self.in_bp_path.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::BpInspectPath));
                }
                if self.btn_scan_home.contains_point(x, y) {
                    return Some(Hit::ScanHome);
                }
                if self.btn_gen_scaffold.contains_point(x, y) {
                    return Some(Hit::GenScaffold);
                }
                if self.in_bp_name.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::BpAppName));
                }
                if self.in_bp_crate.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::BpCrateId));
                }
                if self.btn_bp_format.contains_point(x, y) {
                    return Some(Hit::BpFormatCycle);
                }
                if self.chk_cap_home.contains_point(x, y) {
                    return Some(Hit::CapHome);
                }
                if self.chk_cap_net.contains_point(x, y) {
                    return Some(Hit::CapNet);
                }
                if self.chk_cap_audio.contains_point(x, y) {
                    return Some(Hit::CapAudio);
                }
                if self.chk_cap_clip.contains_point(x, y) {
                    return Some(Hit::CapClip);
                }
                for (i, r) in self.bp_sub_tabs.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::BpSub(BlueprintSubView::ALL[i]));
                    }
                }
                if self.btn_bp_copy.contains_point(x, y) {
                    return Some(Hit::BpCopy);
                }
                if self.btn_bp_up.contains_point(x, y) {
                    return Some(Hit::BpScrollUp);
                }
                if self.btn_bp_down.contains_point(x, y) {
                    return Some(Hit::BpScrollDown);
                }
            }
            AppTab::Providers => {
                for (i, r) in self.prov_cards.iter().enumerate() {
                    if r.contains_point(x, y) {
                        return Some(Hit::Provider(ByokKind::ALL[i]));
                    }
                }
                if self.in_prov_url.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProvUrl));
                }
                if self.in_prov_model.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProvModel));
                }
                if self.in_prov_api_key.contains_point(x, y) {
                    return Some(Hit::Input(FocusField::ProvApiKey));
                }
                if self.btn_clear_key.contains_point(x, y) {
                    return Some(Hit::ClearApiKey);
                }
                if self.btn_timeout_dec.contains_point(x, y) {
                    return Some(Hit::TimeoutDec);
                }
                if self.btn_timeout_inc.contains_point(x, y) {
                    return Some(Hit::TimeoutInc);
                }
                if self.btn_maxtok_dec.contains_point(x, y) {
                    return Some(Hit::MaxTokDec);
                }
                if self.btn_maxtok_inc.contains_point(x, y) {
                    return Some(Hit::MaxTokInc);
                }
                if self.chk_verify_tls.contains_point(x, y) {
                    return Some(Hit::ToggleVerifyTls);
                }
                if self.chk_pack_meta.contains_point(x, y) {
                    return Some(Hit::TogglePackMeta);
                }
                if self.btn_validate_prov.contains_point(x, y) {
                    return Some(Hit::ValidateProv);
                }
                if self.btn_reset_prov.contains_point(x, y) {
                    return Some(Hit::ResetProv);
                }
            }
        }
        None
    }
}

pub struct CraftState {
    pub tab: AppTab,
    pub active_recipe: usize,
    pub active_stage: PipelineStage,
    pub pipeline: CreativePipeline,
    pub compiled_prompt: String,
    pub estimated_tokens: usize,
    pub output_preset_idx: usize,

    pub blueprint: SoftwareBlueprint,
    pub bp_sub: BlueprintSubView,
    pub bp_scroll: usize,

    pub active_provider: ByokKind,
    pub profiles: [ByokProfile; 4],

    pub focus: Option<FocusField>,
    pub cursor: usize,
    pub prng: u64,
    pub status_text: String,
    pub status_err: bool,
    pub sem_log: SemanticLogger,
}

impl CraftState {
    pub fn new() -> Self {
        let profiles = [
            ByokProfile::default_for(ByokKind::OpenAi),
            ByokProfile::default_for(ByokKind::Gemini),
            ByokProfile::default_for(ByokKind::Anthropic),
            ByokProfile::default_for(ByokKind::LocalOllama),
        ];
        let pipeline = CreativePipeline::from_recipe(0);
        let compiled_prompt = compile_structured_prompt(&pipeline, &profiles[0]);
        let estimated_tokens = estimate_tokens(&compiled_prompt);
        Self {
            tab: AppTab::Pipeline,
            active_recipe: 0,
            active_stage: PipelineStage::PromptSpec,
            pipeline,
            compiled_prompt,
            estimated_tokens,
            output_preset_idx: 0,
            blueprint: SoftwareBlueprint::from_preset(1),
            bp_sub: BlueprintSubView::Overview,
            bp_scroll: 0,
            active_provider: ByokKind::OpenAi,
            profiles,
            focus: None,
            cursor: 0,
            prng: 0x9E37_79B9_7F4A_7C15,
            status_text: String::from(
                "Ready — 6 offline recipes, Blueprint Crafter & Zero-Leak BYOK active",
            ),
            status_err: false,
            sem_log: SemanticLogger::new("craftstudio"),
        }
    }

    pub fn active_profile(&self) -> &ByokProfile {
        &self.profiles[self.active_provider.index()]
    }

    pub fn active_profile_mut(&mut self) -> &mut ByokProfile {
        &mut self.profiles[self.active_provider.index()]
    }

    pub fn set_status(&mut self, msg: String, is_err: bool) {
        self.status_text = msg;
        self.status_err = is_err;
    }

    pub fn switch_tab(&mut self, tab: AppTab) {
        self.tab = tab;
        self.focus = match tab {
            AppTab::Pipeline => Some(FocusField::PromptSpec),
            AppTab::Blueprint => Some(FocusField::BpAppName),
            AppTab::Providers => Some(FocusField::ProvUrl),
        };
        if let Some(f) = self.focus {
            self.cursor = self.field_len_chars(f);
        }
        let label = match tab {
            AppTab::Pipeline => "Tab 1: Creative Pipeline Composer",
            AppTab::Blueprint => "Tab 2: Software Blueprint Crafter",
            AppTab::Providers => "Tab 3: BYOK Provider Profiles (Zero-Leak Masked)",
        };
        self.set_status(String::from(label), false);
    }

    pub fn recompile(&mut self) {
        let compiled = compile_structured_prompt(&self.pipeline, self.active_profile());
        self.estimated_tokens = estimate_tokens(&compiled);
        self.compiled_prompt = compiled;
    }

    pub fn apply_recipe(&mut self, idx: usize) {
        let clamped = idx.min(CURATED_RECIPES.len() - 1);
        self.active_recipe = clamped;
        self.pipeline = CreativePipeline::from_recipe(clamped);
        self.output_preset_idx = clamped;
        self.active_stage = PipelineStage::PromptSpec;
        self.recompile();
        self.set_status(
            format!(
                "Loaded recipe '{}' ({}, ~{} tok)",
                self.pipeline.title,
                self.pipeline.medium.label(),
                self.estimated_tokens
            ),
            false,
        );
    }

    pub fn new_blank_pipeline(&mut self) {
        self.pipeline = CreativePipeline::blank();
        self.active_stage = PipelineStage::PromptSpec;
        self.recompile();
        self.set_status(String::from("Created blank creative pipeline"), false);
    }

    pub fn duplicate_pipeline(&mut self) {
        if !self.pipeline.title.ends_with(" (Copy)") {
            self.pipeline.title.push_str(" (Copy)");
        }
        self.randomize_seed();
        self.recompile();
        self.set_status(
            format!("Duplicated pipeline with new seed {}", self.pipeline.seed),
            false,
        );
    }

    pub fn reset_active_recipe(&mut self) {
        self.apply_recipe(self.active_recipe);
    }

    pub fn select_stage(&mut self, stage: PipelineStage) {
        self.active_stage = stage;
        self.focus = match stage {
            PipelineStage::PromptSpec => Some(FocusField::PromptSpec),
            PipelineStage::StyleNegative => Some(FocusField::StyleModifiers),
            _ => self.focus,
        };
        if let Some(f) = self.focus {
            self.cursor = self.field_len_chars(f);
        }
        self.set_status(format!("{} — {}", stage.full_label(), stage.hint()), false);
    }

    pub fn set_medium(&mut self, m: CreativeMedium) {
        self.pipeline.medium = m;
        self.pipeline.output_asset = String::from(m.default_output());
        self.active_stage = PipelineStage::TargetMedium;
        self.recompile();
        self.set_status(
            format!("Target medium: {} -> {}", m.label(), self.pipeline.output_asset),
            false,
        );
    }

    pub fn cycle_aspect(&mut self) {
        self.pipeline.aspect = self.pipeline.aspect.next();
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
        self.set_status(
            format!(
                "Aspect ratio: {} ({})",
                self.pipeline.aspect.label(),
                self.pipeline.aspect.dimensions_hint()
            ),
            false,
        );
    }

    pub fn step_seed(&mut self, delta: i64) {
        if delta < 0 {
            self.pipeline.seed = self.pipeline.seed.saturating_sub(delta.unsigned_abs());
        } else {
            self.pipeline.seed = self.pipeline.seed.saturating_add(delta as u64).min(9_999_999);
        }
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn randomize_seed(&mut self) {
        // Deterministic xorshift64*
        let mut x = self.prng ^ (self.pipeline.seed.wrapping_add(0x517C_C1B7_2722_0A95));
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.prng = x;
        self.pipeline.seed = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) % 899_999) + 100_000;
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
        self.set_status(format!("Randomized seed -> {}", self.pipeline.seed), false);
    }

    pub fn step_steps(&mut self, delta: i16) {
        let next = (self.pipeline.steps as i32 + delta as i32).clamp(8, 100) as u16;
        self.pipeline.steps = next;
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn set_seed(&mut self, seed: u64) {
        self.pipeline.seed = seed.min(9_999_999);
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn set_steps(&mut self, steps: u16) {
        self.pipeline.steps = steps.clamp(8, 100);
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn step_cfg(&mut self, delta: i16) {
        let next = (self.pipeline.cfg_tenths as i32 + delta as i32).clamp(10, 150) as u16;
        self.pipeline.cfg_tenths = next;
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn set_cfg_tenths(&mut self, cfg_tenths: u16) {
        self.pipeline.cfg_tenths = cfg_tenths.clamp(10, 150);
        self.active_stage = PipelineStage::Parameters;
        self.recompile();
    }

    pub fn cycle_output_asset(&mut self) {
        self.output_preset_idx = (self.output_preset_idx + 1) % OUTPUT_PRESETS.len();
        self.pipeline.output_asset = String::from(OUTPUT_PRESETS[self.output_preset_idx]);
        self.active_stage = PipelineStage::OutputAsset;
        self.recompile();
        self.set_status(format!("Output target: {}", self.pipeline.output_asset), false);
    }

    // ---- Tab 2 Blueprint Crafter ----

    pub fn apply_blueprint_preset(&mut self, idx: usize) {
        let clamped = idx.min(BLUEPRINT_PRESET_NAMES.len() - 1);
        self.blueprint = SoftwareBlueprint::from_preset(clamped);
        self.bp_scroll = 0;
        self.set_status(
            format!(
                "Loaded blueprint '{}' ({} modules, {} semantic controls)",
                self.blueprint.app_name,
                self.blueprint.modules.len(),
                self.blueprint.semantic_controls.len()
            ),
            false,
        );
    }

    pub fn cycle_blueprint_format(&mut self) {
        self.blueprint.primary_format_idx =
            (self.blueprint.primary_format_idx + 1) % BLUEPRINT_FORMATS.len();
        let fmt_name = self.blueprint.primary_format();
        if self.blueprint.data_formats.is_empty() {
            self.blueprint.data_formats.push(String::from(fmt_name));
        } else {
            self.blueprint.data_formats[0] = String::from(fmt_name);
        }
        self.set_status(format!("Blueprint primary format: {fmt_name}"), false);
    }

    pub fn toggle_bp_cap(&mut self, which: u8) {
        match which {
            0 => self.blueprint.caps.home_files = !self.blueprint.caps.home_files,
            1 => self.blueprint.caps.network = !self.blueprint.caps.network,
            2 => self.blueprint.caps.audio = !self.blueprint.caps.audio,
            _ => self.blueprint.caps.clipboard = !self.blueprint.caps.clipboard,
        }
        let caps = self.blueprint.caps.caps_list().join(", ");
        self.set_status(format!("Blueprint capabilities: {caps}"), false);
    }

    pub fn blueprint_view_text(&self) -> String {
        match self.bp_sub {
            BlueprintSubView::Overview => format_blueprint_overview(&self.blueprint),
            BlueprintSubView::Markdown => generate_blueprint_markdown(&self.blueprint),
            BlueprintSubView::CargoToml => generate_cargo_toml(&self.blueprint),
            BlueprintSubView::SemanticRs => generate_semantic_rs(&self.blueprint),
        }
    }

    pub fn bp_max_scroll(&self) -> usize {
        self.blueprint_view_text()
            .lines()
            .count()
            .saturating_sub(14)
    }

    pub fn regenerate_scaffold(&mut self) {
        if self.bp_sub == BlueprintSubView::Overview {
            self.bp_sub = BlueprintSubView::Markdown;
        }
        self.bp_scroll = 0;
        self.set_status(
            format!(
                "Generated Markdown + Cargo.toml + semantic.rs scaffold for '{}'",
                self.blueprint.app_name
            ),
            false,
        );
    }

    pub fn scan_home_fs<F: FsBackend>(&mut self, fs: &F) -> Result<usize, String> {
        match inspect_directory_into_blueprint(&mut self.blueprint, fs) {
            Ok(count) => {
                self.bp_scroll = 0;
                self.set_status(
                    format!(
                        "Inspected '{}': {} item(s) decomposed into blueprint",
                        self.blueprint.inspect_path, count
                    ),
                    false,
                );
                Ok(count)
            }
            Err(e) => {
                self.set_status(format!("Scan failed: {e}"), true);
                Err(e)
            }
        }
    }

    // ---- Tab 3 BYOK Provider Profiles (Zero-Leak Security) ----

    pub fn select_provider(&mut self, kind: ByokKind) {
        self.active_provider = kind;
        self.recompile();
        self.set_status(
            format!(
                "Active BYOK profile: {} ({})",
                kind.title(),
                self.active_profile().key_status_label()
            ),
            false,
        );
    }

    pub fn set_active_api_key(&mut self, key: &str) {
        self.active_profile_mut().api_key = String::from(key);
        self.recompile();
        // SECURITY: NEVER echo any part of `key` into status_text!
        self.set_status(
            format!(
                "{} API key updated (strictly masked {MASK_LITERAL})",
                self.active_provider.short_name()
            ),
            false,
        );
    }

    pub fn clear_active_api_key(&mut self) {
        self.active_profile_mut().clear_key_secure();
        self.recompile();
        self.set_status(
            format!(
                "Cleared & zeroized {} API key",
                self.active_provider.short_name()
            ),
            false,
        );
    }

    pub fn step_timeout(&mut self, delta: i16) {
        let p = self.active_profile_mut();
        p.timeout_secs = (p.timeout_secs as i32 + delta as i32).clamp(5, 180) as u16;
    }

    pub fn set_timeout(&mut self, secs: u16) {
        self.active_profile_mut().timeout_secs = secs.clamp(5, 180);
    }

    pub fn set_max_tokens(&mut self, tokens: u16) {
        self.active_profile_mut().max_tokens = tokens.clamp(256, 16384);
    }

    pub fn step_max_tokens(&mut self, up: bool) {
        const STEPS: [u16; 7] = [256, 512, 1024, 2048, 4096, 8192, 16384];
        let p = self.active_profile_mut();
        let cur = p.max_tokens;
        if up {
            if let Some(&n) = STEPS.iter().find(|&&v| v > cur) {
                p.max_tokens = n;
            }
        } else if let Some(&n) = STEPS.iter().rev().find(|&&v| v < cur) {
            p.max_tokens = n;
        }
    }

    pub fn validate_active_provider(&mut self) {
        let p = self.active_profile();
        let url_ok = p.endpoint_url.starts_with("https://")
            || p.endpoint_url.starts_with("http://127.0.0.1")
            || p.endpoint_url.starts_with("http://localhost")
            || p.endpoint_url.starts_with("http://10.0.2.2");
        let model_ok = !p.model.trim().is_empty();
        let key_ok = p.kind == ByokKind::LocalOllama || p.has_api_key();
        if !url_ok {
            self.set_status(
                String::from("Validation warning: use https:// or local http:// endpoint"),
                true,
            );
        } else if !model_ok {
            self.set_status(String::from("Validation error: Model ID cannot be empty"), true);
        } else if !key_ok {
            self.set_status(
                format!(
                    "{} URL & model OK — running offline (no API key set)",
                    p.kind.short_name()
                ),
                false,
            );
        } else {
            self.set_status(
                format!(
                    "{} profile valid — URL, model & masked key ({MASK_LITERAL}) ready",
                    p.kind.short_name()
                ),
                false,
            );
        }
    }

    pub fn reset_active_provider(&mut self) {
        let kind = self.active_provider;
        self.profiles[kind.index()].clear_key_secure();
        self.profiles[kind.index()] = ByokProfile::default_for(kind);
        self.recompile();
        self.set_status(format!("Reset {} profile to defaults", kind.title()), false);
    }

    // ---- Persistence & Real Open-Format Exports ----

    pub fn load_from_fs<F: FsBackend>(&mut self, fs: &F) {
        if let Ok(bytes) = fs.read_file(PROFILES_META_PATH, 32 * 1024) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(active) = load_profiles_metadata_json(text, &mut self.profiles) {
                    self.active_provider = active;
                }
            }
        }
        if let Ok(bytes) = fs.read_file(WORKSPACE_PACK_PATH, 64 * 1024) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                if let Ok(pipe) = parse_craft_json(text) {
                    self.pipeline = pipe;
                }
            }
        }
        self.recompile();
    }

    pub fn save_workspace_fs<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        let _ = fs.ensure_dir_tree(APPDATA_DIR);
        let pack = export_craft_json(&self.pipeline, self.active_profile());
        let profs = export_profiles_metadata_json(&self.profiles, self.active_provider);
        let ok1 = fs.write_file(WORKSPACE_PACK_PATH, pack.as_bytes()).is_ok();
        let ok2 = fs.write_file(PROFILES_META_PATH, profs.as_bytes()).is_ok();
        if ok1 && ok2 {
            self.set_status(
                format!("Saved workspace & redacted profiles to {APPDATA_DIR}"),
                false,
            );
            true
        } else {
            self.set_status(format!("Could not persist to {APPDATA_DIR}"), true);
            false
        }
    }

    pub fn export_pack_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let json = export_craft_json(&self.pipeline, self.active_profile());
        fs.write_file(EXPORT_PACK_PATH, json.as_bytes())?;
        let _ = fs.ensure_dir_tree(APPDATA_DIR);
        let _ = fs.write_file(WORKSPACE_PACK_PATH, json.as_bytes());
        self.set_status(
            format!("Exported {} ({} B)", EXPORT_PACK_PATH, json.len()),
            false,
        );
        Ok(String::from(EXPORT_PACK_PATH))
    }

    pub fn export_blueprint_md_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let md = generate_blueprint_markdown(&self.blueprint);
        fs.write_file(EXPORT_MD_PATH, md.as_bytes())?;
        self.set_status(
            format!("Exported {} ({} B)", EXPORT_MD_PATH, md.len()),
            false,
        );
        Ok(String::from(EXPORT_MD_PATH))
    }

    pub fn export_scaffold_rs_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let rs = generate_semantic_rs(&self.blueprint);
        let cargo = generate_cargo_toml(&self.blueprint);
        fs.write_file(EXPORT_RS_PATH, rs.as_bytes())?;
        fs.write_file(EXPORT_CARGO_PATH, cargo.as_bytes())?;
        self.set_status(
            format!(
                "Exported {} ({} B) + Cargo.toml",
                EXPORT_RS_PATH,
                rs.len()
            ),
            false,
        );
        Ok(String::from(EXPORT_RS_PATH))
    }

    pub fn export_spec_pdf_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<String, String> {
        let pdf = export_spec_pdf(&self.pipeline, &self.blueprint, self.active_profile());
        fs.write_file(EXPORT_PDF_PATH, &pdf)?;
        self.set_status(
            format!("Exported {} ({} B, PDF 1.4)", EXPORT_PDF_PATH, pdf.len()),
            false,
        );
        Ok(String::from(EXPORT_PDF_PATH))
    }

    // ---- Text Input Editing ----

    pub fn focus_field(&mut self, f: FocusField) {
        self.focus = Some(f);
        self.cursor = self.field_len_chars(f);
    }

    fn field_ref(&self, f: FocusField) -> &str {
        match f {
            FocusField::PipeTitle => &self.pipeline.title,
            FocusField::PromptSpec => &self.pipeline.prompt_spec,
            FocusField::StyleModifiers => &self.pipeline.style_modifiers,
            FocusField::NegativePrompt => &self.pipeline.negative_prompt,
            FocusField::BpAppName => &self.blueprint.app_name,
            FocusField::BpCrateId => &self.blueprint.crate_id,
            FocusField::BpInspectPath => &self.blueprint.inspect_path,
            FocusField::ProvUrl => &self.active_profile().endpoint_url,
            FocusField::ProvModel => &self.active_profile().model,
            FocusField::ProvApiKey => &self.active_profile().api_key,
        }
    }

    fn field_mut(&mut self, f: FocusField) -> &mut String {
        match f {
            FocusField::PipeTitle => &mut self.pipeline.title,
            FocusField::PromptSpec => &mut self.pipeline.prompt_spec,
            FocusField::StyleModifiers => &mut self.pipeline.style_modifiers,
            FocusField::NegativePrompt => &mut self.pipeline.negative_prompt,
            FocusField::BpAppName => &mut self.blueprint.app_name,
            FocusField::BpCrateId => &mut self.blueprint.crate_id,
            FocusField::BpInspectPath => &mut self.blueprint.inspect_path,
            FocusField::ProvUrl => &mut self.active_profile_mut().endpoint_url,
            FocusField::ProvModel => &mut self.active_profile_mut().model,
            FocusField::ProvApiKey => &mut self.active_profile_mut().api_key,
        }
    }

    pub fn field_len_chars(&self, f: FocusField) -> usize {
        self.field_ref(f).chars().count()
    }

    fn char_to_byte(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(s.len())
    }

    pub fn insert_char_active(&mut self, ch: char) -> bool {
        let Some(f) = self.focus else {
            return false;
        };
        let max_chars = match f {
            FocusField::PromptSpec | FocusField::StyleModifiers | FocusField::NegativePrompt => 320,
            FocusField::ProvApiKey => 160,
            _ => 128,
        };
        let cur_len = self.field_len_chars(f);
        if cur_len >= max_chars {
            return false;
        }
        let pos = self.cursor.min(cur_len);
        let s = self.field_mut(f);
        let byte_idx = Self::char_to_byte(s, pos);
        s.insert(byte_idx, ch);
        self.cursor = pos + 1;
        if matches!(
            f,
            FocusField::PipeTitle
                | FocusField::PromptSpec
                | FocusField::StyleModifiers
                | FocusField::NegativePrompt
                | FocusField::ProvModel
                | FocusField::ProvApiKey
        ) {
            self.recompile();
        }
        true
    }

    pub fn backspace_active(&mut self) -> bool {
        let Some(f) = self.focus else {
            return false;
        };
        let cur_len = self.field_len_chars(f);
        let pos = self.cursor.min(cur_len);
        if pos == 0 {
            return false;
        }
        let s = self.field_mut(f);
        let b0 = Self::char_to_byte(s, pos - 1);
        let b1 = Self::char_to_byte(s, pos);
        s.replace_range(b0..b1, "");
        self.cursor = pos - 1;
        self.recompile();
        true
    }

    pub fn delete_active(&mut self) -> bool {
        let Some(f) = self.focus else {
            return false;
        };
        let cur_len = self.field_len_chars(f);
        let pos = self.cursor.min(cur_len);
        if pos >= cur_len {
            return false;
        }
        let s = self.field_mut(f);
        let b0 = Self::char_to_byte(s, pos);
        let b1 = Self::char_to_byte(s, pos + 1);
        s.replace_range(b0..b1, "");
        self.recompile();
        true
    }

    pub fn move_cursor_active(&mut self, delta: i32) -> bool {
        let Some(f) = self.focus else {
            return false;
        };
        let max = self.field_len_chars(f);
        let next = if delta < 0 {
            self.cursor.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            self.cursor.saturating_add(delta as usize).min(max)
        };
        self.cursor = next;
        true
    }

    pub fn home_end_active(&mut self, end: bool) -> bool {
        let Some(f) = self.focus else {
            return false;
        };
        self.cursor = if end { self.field_len_chars(f) } else { 0 };
        true
    }

    pub fn paste_active(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            if matches!(ch, '\n' | '\r' | '\t') {
                changed |= self.insert_char_active(' ');
            } else if !ch.is_control() {
                changed |= self.insert_char_active(ch);
            }
        }
        changed
    }

    pub fn cycle_focus_in_tab(&mut self, reverse: bool) {
        let order: &[FocusField] = match self.tab {
            AppTab::Pipeline => &[
                FocusField::PipeTitle,
                FocusField::PromptSpec,
                FocusField::StyleModifiers,
                FocusField::NegativePrompt,
            ],
            AppTab::Blueprint => &[
                FocusField::BpAppName,
                FocusField::BpCrateId,
                FocusField::BpInspectPath,
            ],
            AppTab::Providers => &[
                FocusField::ProvUrl,
                FocusField::ProvModel,
                FocusField::ProvApiKey,
            ],
        };
        let next = match self.focus.and_then(|f| order.iter().position(|&x| x == f)) {
            Some(i) => {
                if reverse {
                    order[(i + order.len() - 1) % order.len()]
                } else {
                    order[(i + 1) % order.len()]
                }
            }
            None => order[0],
        };
        self.focus_field(next);
    }
}

pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return String::from(s);
    }
    let mut out = String::new();
    for ch in s.chars().take(max_chars.saturating_sub(1)) {
        out.push(ch);
    }
    out.push_str("...");
    out
}

pub fn wrap_lines(text: &str, max_cols: usize) -> Vec<String> {
    let max_cols = max_cols.max(1);
    let mut lines = Vec::new();
    for raw in text.lines() {
        if raw.is_empty() {
            lines.push(String::new());
            continue;
        }
        if raw.chars().count() <= max_cols {
            lines.push(String::from(raw));
            continue;
        }
        let lead_spaces = raw.chars().take_while(|c| *c == ' ').count();
        let indent_len = lead_spaces.min(max_cols.saturating_sub(1));
        let mut cur = String::new();
        for _ in 0..indent_len {
            cur.push(' ');
        }
        let body = raw.trim_start_matches(' ');
        if body.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur_len = indent_len;
        let mut has_word = false;
        for word in body.split_whitespace() {
            let wlen = word.chars().count();
            let sep = if has_word { 1 } else { 0 };
            if cur_len + sep + wlen <= max_cols {
                if has_word {
                    cur.push(' ');
                    cur_len += 1;
                }
                cur.push_str(word);
                cur_len += wlen;
                has_word = true;
            } else {
                if has_word {
                    lines.push(cur);
                    cur = String::new();
                    cur_len = 0;
                }
                if wlen <= max_cols {
                    cur.push_str(word);
                    cur_len = wlen;
                    has_word = true;
                } else {
                    for ch in word.chars() {
                        if cur_len >= max_cols {
                            lines.push(cur);
                            cur = String::new();
                            cur_len = 0;
                        }
                        cur.push(ch);
                        cur_len += 1;
                    }
                    has_word = cur_len > 0;
                }
            }
        }
        if has_word {
            lines.push(cur);
        }
    }
    lines
}
