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
    use gui_core::Font8x16;
    use studio_io::NativeFs;
    use uitk::{clipboard, key_char, vk_to_ascii, GuiClient, ShmWindow, UiEvent};
    use winproto::{
        CLIENT_FLAG_NONE, KEY_FLAG_DOWN, MK_LBUTTON, MOD_CTRL, MOD_SHIFT, POINTER_KIND_DOWN,
        POINTER_KIND_MOVE, POINTER_KIND_UP, POINTER_KIND_WHEEL, VK_BACK, VK_DELETE, VK_DOWN,
        VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_TAB,
        VK_UP, WS_VISIBLE,
    };

    use crate::engine::{AppTab, CraftState, Hit, Layout, WIN_H, WIN_W, WIN_X, WIN_Y};
    use crate::semantic::{self, SemanticSideEffect};
    use crate::ui::{self, PointerUi};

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
            state.load_from_fs(&fs);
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

        fn copy_text(&mut self, client: &mut GuiClient, text: &str, label: &str) {
            let ok = client.clipboard_set_text(text).is_ok() || clipboard::fs_set_text(text).is_ok();
            if ok {
                self.state
                    .set_status(format!("Copied {label} ({} chars)", text.chars().count()), false);
            } else {
                self.state
                    .set_status(String::from("Clipboard unavailable"), true);
            }
        }

        fn paste_text(&self, client: &mut GuiClient) -> Option<String> {
            client
                .clipboard_get_text()
                .or_else(clipboard::fs_get_text)
        }

        fn apply_side_effect(&mut self, fx: SemanticSideEffect, client: &mut GuiClient) {
            match fx {
                SemanticSideEffect::None => {}
                SemanticSideEffect::SaveWorkspace => {
                    let _ = self.state.save_workspace_fs(&mut self.fs);
                }
                SemanticSideEffect::ExportJson => {
                    if let Err(e) = self.state.export_pack_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .craft.json failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportMd => {
                    if let Err(e) = self.state.export_blueprint_md_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .md failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportRs => {
                    if let Err(e) = self.state.export_scaffold_rs_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .rs failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ExportPdf => {
                    if let Err(e) = self.state.export_spec_pdf_fs(&mut self.fs) {
                        self.state.set_status(format!("Export PDF failed: {e}"), true);
                    }
                }
                SemanticSideEffect::ScanHome => {
                    let _ = self.state.scan_home_fs(&self.fs);
                }
                SemanticSideEffect::CopyCompiledPrompt => {
                    let txt = self.state.compiled_prompt.clone();
                    self.copy_text(client, &txt, "compiled prompt");
                }
                SemanticSideEffect::CopyBlueprintOutput => {
                    let txt = self.state.blueprint_view_text();
                    self.copy_text(client, &txt, "blueprint output");
                }
            }
        }

        fn handle_click(&mut self, hit: Hit, client: &mut GuiClient) {
            match hit {
                Hit::Tab(t) => self.state.switch_tab(t),
                Hit::SaveAll => {
                    let _ = self.state.save_workspace_fs(&mut self.fs);
                }
                Hit::ExportJson => {
                    if let Err(e) = self.state.export_pack_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .craft.json failed: {e}"), true);
                    }
                }
                Hit::ExportMd => {
                    if let Err(e) = self.state.export_blueprint_md_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .md failed: {e}"), true);
                    }
                }
                Hit::ExportRs => {
                    if let Err(e) = self.state.export_scaffold_rs_fs(&mut self.fs) {
                        self.state.set_status(format!("Export .rs failed: {e}"), true);
                    }
                }
                Hit::ExportPdf => {
                    if let Err(e) = self.state.export_spec_pdf_fs(&mut self.fs) {
                        self.state.set_status(format!("Export PDF failed: {e}"), true);
                    }
                }
                Hit::Recipe(i) => self.state.apply_recipe(i),
                Hit::NewBlankPipe => self.state.new_blank_pipeline(),
                Hit::DupPipe => self.state.duplicate_pipeline(),
                Hit::ResetRecipe => self.state.reset_active_recipe(),
                Hit::Stage(st) => self.state.select_stage(st),
                Hit::Input(f) => self.state.focus_field(f),
                Hit::Medium(m) => self.state.set_medium(m),
                Hit::AspectCycle => self.state.cycle_aspect(),
                Hit::SeedDec => self.state.step_seed(-100),
                Hit::SeedInc => self.state.step_seed(100),
                Hit::SeedRand => self.state.randomize_seed(),
                Hit::StepsDec => self.state.step_steps(-4),
                Hit::StepsInc => self.state.step_steps(4),
                Hit::CfgDec => self.state.step_cfg(-5),
                Hit::CfgInc => self.state.step_cfg(5),
                Hit::OutputCycle => self.state.cycle_output_asset(),
                Hit::CompilePrompt => {
                    self.state.recompile();
                    self.state.set_status(
                        format!("Compiled prompt (~{} tok)", self.state.estimated_tokens),
                        false,
                    );
                }
                Hit::CopyPrompt => {
                    let txt = self.state.compiled_prompt.clone();
                    self.copy_text(client, &txt, "compiled prompt");
                }
                Hit::BpPreset(i) => self.state.apply_blueprint_preset(i),
                Hit::ScanHome => {
                    let _ = self.state.scan_home_fs(&self.fs);
                }
                Hit::GenScaffold => self.state.regenerate_scaffold(),
                Hit::CapHome => self.state.toggle_bp_cap(0),
                Hit::CapNet => self.state.toggle_bp_cap(1),
                Hit::CapAudio => self.state.toggle_bp_cap(2),
                Hit::CapClip => self.state.toggle_bp_cap(3),
                Hit::BpFormatCycle => self.state.cycle_blueprint_format(),
                Hit::BpSub(sub) => {
                    self.state.bp_sub = sub;
                    self.state.bp_scroll = 0;
                }
                Hit::BpCopy => {
                    let txt = self.state.blueprint_view_text();
                    self.copy_text(client, &txt, "blueprint output");
                }
                Hit::BpScrollUp => {
                    self.state.bp_scroll = self.state.bp_scroll.saturating_sub(4);
                }
                Hit::BpScrollDown => {
                    self.state.bp_scroll = self.state.bp_scroll.saturating_add(4);
                }
                Hit::Provider(k) => self.state.select_provider(k),
                Hit::ClearApiKey => self.state.clear_active_api_key(),
                Hit::TimeoutDec => self.state.step_timeout(-5),
                Hit::TimeoutInc => self.state.step_timeout(5),
                Hit::MaxTokDec => self.state.step_max_tokens(false),
                Hit::MaxTokInc => self.state.step_max_tokens(true),
                Hit::ToggleVerifyTls => {
                    let p = self.state.active_profile_mut();
                    p.verify_tls = !p.verify_tls;
                }
                Hit::TogglePackMeta => {
                    let p = self.state.active_profile_mut();
                    p.include_meta_in_pack = !p.include_meta_in_pack;
                }
                Hit::ValidateProv => self.state.validate_active_provider(),
                Hit::ResetProv => self.state.reset_active_provider(),
            }
        }

        fn handle_key(&mut self, vk: u16, mods: u32, input: u32, client: &mut GuiClient) -> bool {
            let ctrl = (mods & MOD_CTRL) != 0;
            let shift = (mods & MOD_SHIFT) != 0;

            if ctrl {
                match vk {
                    0x31 => {
                        self.state.switch_tab(AppTab::Pipeline);
                        return true;
                    }
                    0x32 => {
                        self.state.switch_tab(AppTab::Blueprint);
                        return true;
                    }
                    0x33 => {
                        self.state.switch_tab(AppTab::Providers);
                        return true;
                    }
                    0x53 => {
                        let _ = self.state.save_workspace_fs(&mut self.fs);
                        return true;
                    }
                    0x45 => {
                        let _ = self.state.export_pack_fs(&mut self.fs);
                        return true;
                    }
                    0x50 => {
                        let _ = self.state.export_spec_pdf_fs(&mut self.fs);
                        return true;
                    }
                    0x56 => {
                        if let Some(clip) = self.paste_text(client) {
                            return self.state.paste_active(&clip);
                        }
                        return false;
                    }
                    0x43 => {
                        match self.state.tab {
                            AppTab::Pipeline => {
                                let txt = self.state.compiled_prompt.clone();
                                self.copy_text(client, &txt, "compiled prompt");
                            }
                            AppTab::Blueprint => {
                                let txt = self.state.blueprint_view_text();
                                self.copy_text(client, &txt, "blueprint output");
                            }
                            AppTab::Providers => {
                                // SECURITY: never copy raw API key on Ctrl+C; copy redacted envelope
                                let txt = crate::formats::build_redacted_envelope_preview(
                                    &self.state.pipeline,
                                    self.state.active_profile(),
                                );
                                self.copy_text(client, &txt, "redacted envelope");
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
                    } else if self.state.tab == AppTab::Blueprint {
                        self.state.regenerate_scaffold();
                    } else {
                        self.state.validate_active_provider();
                    }
                    return true;
                }
                VK_BACK => return self.state.backspace_active(),
                VK_DELETE => return self.state.delete_active(),
                VK_LEFT => return self.state.move_cursor_active(-1),
                VK_RIGHT => return self.state.move_cursor_active(1),
                VK_HOME => return self.state.home_end_active(false),
                VK_END => return self.state.home_end_active(true),
                VK_UP | VK_PRIOR if self.state.tab == AppTab::Blueprint => {
                    let step = if vk == VK_PRIOR { 10 } else { 3 };
                    self.state.bp_scroll = self.state.bp_scroll.saturating_sub(step);
                    return true;
                }
                VK_DOWN | VK_NEXT if self.state.tab == AppTab::Blueprint => {
                    let step = if vk == VK_NEXT { 10 } else { 3 };
                    self.state.bp_scroll = self.state.bp_scroll.saturating_add(step);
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
                return self.state.insert_char_active(c);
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
                        let _ = app.state.save_workspace_fs(&mut app.fs);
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
                        let mut fx = SemanticSideEffect::None;
                        let handled = app_semantic::dispatch_semantic_act(
                            act,
                            &win,
                            &mut client,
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
                        if handled {
                            app.apply_side_effect(fx, &mut client);
                            redraw = true;
                        }
                    }
                    UiEvent::Key(k) if k.flags & KEY_FLAG_DOWN != 0 => {
                        if app_semantic::is_alt_f4(k.vk, k.modifiers) {
                            let _ = app.state.save_workspace_fs(&mut app.fs);
                            let _ = client.destroy_window(win.wid);
                            return 0;
                        }
                        redraw |= app.handle_key(k.vk, k.modifiers, k.input, &mut client);
                    }
                    UiEvent::Pointer(p) => match p.kind {
                        POINTER_KIND_DOWN if p.buttons & MK_LBUTTON != 0 => {
                            if win.close_btn_rect().contains_point(p.x, p.y) {
                                let _ = app.state.save_workspace_fs(&mut app.fs);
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
                                if p.wheel > 0 {
                                    app.state.bp_scroll = app.state.bp_scroll.saturating_sub(3);
                                } else {
                                    app.state.bp_scroll = app.state.bp_scroll.saturating_add(3);
                                }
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
            client.maybe_send_idle_ack(win.pending_commit);
            if client.is_disconnected() || client.wait_forever().is_err() {
                return 0;
            }
        }
    }

    userlib::entry!(main);
}

#[cfg(not(target_os = "none"))]
fn main() {}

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
}
