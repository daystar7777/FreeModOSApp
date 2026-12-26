//! OS-Native Semantic UI tree builder & zero-coordinate action dispatcher for UpGet.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use gui_core::Rect;

use crate::catalog::{category_count, Category, PackageKind, RunnerKind, TierFilter, RECIPES};
use crate::engine::{FocusField, UpgetState, DOWNLOADS_DIR, UPSTREAM_ROOT, VISIBLE_LIST_ROWS};
use crate::layout;

pub const NID_CAT_BASE: u32 = 100; // 100..105 (6)
pub const NID_RUNTIME_JUMP_BASE: u32 = 110; // 110..112 (3)
pub const NID_REFRESH: u32 = 120;
pub const NID_CLEAR_LOG: u32 = 121;

pub const NID_SEARCH_INPUT: u32 = 200;
pub const NID_CLEAR_SEARCH: u32 = 201;
pub const NID_TIER_BASE: u32 = 210; // 210..213 (4)
pub const NID_LIST_CONTAINER: u32 = 220;
pub const NID_LIST_ROW_BASE: u32 = 230; // 230..238 (9)
pub const NID_LIST_FIRST: u32 = 250;
pub const NID_LIST_PREV: u32 = 251;
pub const NID_LIST_NEXT: u32 = 252;
pub const NID_LIST_LAST: u32 = 253;

pub const NID_DETAIL_HEADING: u32 = 300;
pub const NID_DETAIL_PUBLISHER: u32 = 301;
pub const NID_DETAIL_URL: u32 = 302;
pub const NID_DETAIL_SHA: u32 = 303;
pub const NID_DETAIL_DEPS: u32 = 304;
pub const NID_DETAIL_POLICY: u32 = 305;
pub const NID_DETAIL_STATUS: u32 = 306;
pub const NID_DETAIL_PROGRESS: u32 = 307;
pub const NID_DETAIL_LOG: u32 = 308;
pub const NID_STATUS_BAR: u32 = 309;

pub const NID_RECIPE_PREV: u32 = 400;
pub const NID_RECIPE_NEXT: u32 = 401;
pub const NID_INSTALL_DEP: u32 = 402;
pub const NID_LOCAL_PATH: u32 = 403;
pub const NID_RESET_LOCAL_HINT: u32 = 404;
pub const NID_CONSENT_CHECKBOX: u32 = 405;
pub const NID_INSTALL_OFFICIAL: u32 = 406;
pub const NID_INSTALL_LOCAL: u32 = 407;
pub const NID_LAUNCH: u32 = 408;
pub const NID_VERIFY: u32 = 409;
pub const NID_REMOVE: u32 = 410;
pub const NID_COPY_URL: u32 = 411;

pub const RUNTIME_IDS: [&str; 3] = ["up-runtime-node", "up-runtime-python", "up-runtime-mesa"];
pub const RUNTIME_LABELS: [&str; 3] = ["Node.js Runtime", "Python+uv Runtime", "Mesa+DXVK Runtime"];

/// Side effect returned by `handle_semantic_act` for the OS runtime (`ops.rs` / `ui.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    RefreshInstalled,
    InstallOfficial { id: String },
    InstallLocal { id: String, path: String },
    InstallDependency { dep_id: String },
    Launch { id: String },
    Verify { id: String },
    Remove { id: String },
    CopyUrl { url: String },
}

pub fn build_semantic_tree(state: &UpgetState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Category tabs (6 interactive)
    for (i, &cat) in Category::ALL_TABS.iter().enumerate() {
        let lbl = format!("{} ({})", cat.label(), category_count(cat));
        tree.tab(
            NID_CAT_BASE + i as u32,
            layout::CAT_PILLS[i],
            &lbl,
            state.category == cat,
            false,
        );
    }

    // 2. Quick Runtime Jump buttons (3 interactive)
    for i in 0..3 {
        let installed = state.is_installed_id(RUNTIME_IDS[i]);
        let selected = state.selected_recipe().id == RUNTIME_IDS[i];
        let lbl = if installed {
            format!("{} [Installed]", RUNTIME_LABELS[i])
        } else {
            String::from(RUNTIME_LABELS[i])
        };
        tree.button(
            NID_RUNTIME_JUMP_BASE + i as u32,
            layout::RUNTIME_JUMP_PILLS[i],
            &lbl,
            true,
            selected,
        );
    }

    // 3. Top utility buttons (2 interactive)
    tree.button(NID_REFRESH, layout::BTN_REFRESH, "Refresh Installed Status", !state.busy, false);
    tree.button(NID_CLEAR_LOG, layout::BTN_CLEAR_LOG, "Clear Activity Log", true, false);

    // 4. Search & Tier filters (6 interactive)
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::SEARCH_INPUT,
        "Search Official Upstream Recipes",
        &state.search,
        state.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::BTN_CLEAR_SEARCH,
        "Clear Search",
        !state.search.is_empty(),
        false,
    );
    for (i, &tf) in TierFilter::ALL_FILTERS.iter().enumerate() {
        tree.button(
            NID_TIER_BASE + i as u32,
            layout::TIER_PILLS[i],
            tf.label(),
            true,
            state.tier_filter == tf,
        );
    }

    // 5. Scrollable Recipe List + up to 9 visible list items (1 list + up to 9 interactive)
    let vis = state.filtered_indices();
    let list_val = format!("{} matching of {} recipes", vis.len(), RECIPES.len());
    tree.list(NID_LIST_CONTAINER, layout::LIST_AREA, "Upstream App Recipes", &list_val);

    let start = state.list_scroll.min(vis.len());
    let end = (start + VISIBLE_LIST_ROWS).min(vis.len());
    for (row, &idx) in vis[start..end].iter().enumerate() {
        let r = &RECIPES[idx];
        let st = if state.is_installed_idx(idx) {
            "Installed"
        } else {
            "Not Installed"
        };
        let val = format!("{} | {} | {} | v{}", r.id, r.tier.short_badge(), st, r.version);
        tree.list_item(
            NID_LIST_ROW_BASE + row as u32,
            layout::list_row_rect(row),
            r.title,
            &val,
            idx == state.selected_idx,
        );
    }

    // 6. List pagination buttons (4 interactive)
    let can_up = state.list_scroll > 0;
    let can_down = state.list_scroll + VISIBLE_LIST_ROWS < vis.len();
    tree.button(NID_LIST_FIRST, layout::BTN_LIST_FIRST, "First Page", can_up, false);
    tree.button(NID_LIST_PREV, layout::BTN_LIST_PREV, "Previous Page", can_up, false);
    tree.button(NID_LIST_NEXT, layout::BTN_LIST_NEXT, "Next Page", can_down, false);
    tree.button(NID_LIST_LAST, layout::BTN_LIST_LAST, "Last Page", can_down, false);

    // 7. Right Pane Detail & Installer Info Nodes (non-interactive semantic telemetry)
    let r = state.selected_recipe();
    let installed = state.is_installed_idx(state.selected_idx);
    let consent = state.consent_checked();

    tree.heading(
        NID_DETAIL_HEADING,
        Rect::from_xywh(364, 80, 396, 22),
        &format!("{} ({})", r.title, r.id),
    );
    tree.label_val(
        NID_DETAIL_PUBLISHER,
        Rect::from_xywh(364, 104, 514, 18),
        "Publisher & License",
        &format!("{} | {} | v{} (~{} MiB)", r.publisher, r.license, r.version, r.size_hint_mb),
    );
    tree.label_val(
        NID_DETAIL_POLICY,
        Rect::from_xywh(364, 126, 514, 22),
        "Zero-Rehosting Policy",
        "Official vendor HTTPS download only; FreeModOS never hosts third-party binaries",
    );
    tree.label_val(
        NID_DETAIL_URL,
        Rect::from_xywh(364, 165, 514, 18),
        "Official Source URL",
        r.url,
    );
    let sha_summary = if r.sha256.is_empty() {
        String::from("Rolling vendor release (HTTPS TLS + file magic verification)")
    } else {
        format!("SHA-256 pinned: {}...", &r.sha256[..16.min(r.sha256.len())])
    };
    tree.label_val(
        NID_DETAIL_SHA,
        Rect::from_xywh(364, 182, 514, 18),
        "Integrity Verification",
        &sha_summary,
    );

    let dep_summary = if r.deps.is_empty() {
        String::from("None")
    } else if let Some(missing) = state.missing_dependency() {
        format!("Missing required runtime: {missing}")
    } else {
        format!("All dependencies satisfied ({})", r.deps.join(", "))
    };
    tree.label_val(
        NID_DETAIL_DEPS,
        Rect::from_xywh(364, 238, 338, 20),
        "Dependencies",
        &dep_summary,
    );

    // 8. Right Pane Interactive Controls (12 interactive)
    tree.button(NID_RECIPE_PREV, layout::BTN_RECIPE_PREV, "Previous Recipe", true, false);
    tree.button(NID_RECIPE_NEXT, layout::BTN_RECIPE_NEXT, "Next Recipe", true, false);

    let missing_dep = state.missing_dependency();
    let dep_btn_label = match missing_dep {
        Some(dep) => format!("Install Dependency ({dep})"),
        None => String::from("Dependencies Satisfied"),
    };
    tree.button(
        NID_INSTALL_DEP,
        layout::BTN_INSTALL_DEP,
        &dep_btn_label,
        !state.busy && missing_dep.is_some(),
        false,
    );

    tree.textbox(
        NID_LOCAL_PATH,
        layout::LOCAL_PATH_INPUT,
        "Local Installer File Path",
        &state.local_path,
        state.focus == FocusField::LocalPath,
    );
    tree.button(
        NID_RESET_LOCAL_HINT,
        layout::BTN_RESET_LOCAL_HINT,
        "Default Downloads Path",
        true,
        false,
    );

    let consent_label = format!(
        "I agree to download directly from {} ({})",
        r.publisher, r.license
    );
    tree.checkbox(
        NID_CONSENT_CHECKBOX,
        layout::CHK_CONSENT,
        &consent_label,
        consent,
        !state.busy,
    );

    let official_label = if r.pkg_kind == PackageKind::LocalOrPortal {
        "Official Vendor Portal Instructions"
    } else {
        "Download & Install from Official Source"
    };
    let can_official = !state.busy
        && (r.pkg_kind == PackageKind::LocalOrPortal || consent);
    tree.button(
        NID_INSTALL_OFFICIAL,
        layout::BTN_INSTALL_OFFICIAL,
        official_label,
        can_official,
        false,
    );

    tree.button(
        NID_INSTALL_LOCAL,
        layout::BTN_INSTALL_LOCAL,
        "Install from /home/Downloads",
        !state.busy && consent,
        false,
    );

    let launch_label = match r.runner {
        RunnerKind::Peldr => "Launch via Peldr",
        RunnerKind::MsiExec => "Run Installer / Launch",
        RunnerKind::Node => "Launch via Node Runtime",
        RunnerKind::Python => "Launch via Python Runtime",
        RunnerKind::RuntimeLib => "Inspect Runtime DLLs",
    };
    tree.button(
        NID_LAUNCH,
        layout::BTN_LAUNCH,
        launch_label,
        !state.busy && installed,
        false,
    );
    tree.button(
        NID_VERIFY,
        layout::BTN_VERIFY,
        "Verify Installation",
        !state.busy,
        false,
    );
    tree.button(
        NID_REMOVE,
        layout::BTN_REMOVE,
        "Remove Installed App",
        !state.busy && installed,
        false,
    );
    tree.button(
        NID_COPY_URL,
        layout::BTN_COPY_URL,
        "Copy Official URL",
        true,
        false,
    );

    // 9. Progress, Log, and Status Bar info nodes
    tree.label_val(
        NID_DETAIL_PROGRESS,
        layout::PROGRESS_BAR_RECT,
        "Transfer Progress",
        &format!("{}% - {}", state.progress_pct, state.progress_label),
    );
    let last_log = state.logs.last().map(|s| s.as_str()).unwrap_or("Ready");
    tree.panel(NID_DETAIL_LOG, layout::LOG_VIEW_RECT, "Activity Log", last_log);

    let install_state_val = if installed {
        format!("Installed at {}/{}", UPSTREAM_ROOT, r.id)
    } else {
        format!("Not installed ({})", r.tier.label())
    };
    tree.label_val(
        NID_DETAIL_STATUS,
        Rect::from_xywh(364, layout::DETAIL_LOG_CARD.top + 4, 514, 18),
        "Installation State",
        &install_state_val,
    );
    tree.label_val(
        NID_STATUS_BAR,
        layout::STATUS_BAR,
        "Status",
        &state.status_line,
    );

    tree
}

pub fn handle_semantic_act(
    state: &mut UpgetState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Category tabs
    if (NID_CAT_BASE..NID_CAT_BASE + Category::ALL_TABS.len() as u32).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            let idx = (node_id - NID_CAT_BASE) as usize;
            state.set_category(Category::ALL_TABS[idx]);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    // Runtime quick-jump pills
    if (NID_RUNTIME_JUMP_BASE..NID_RUNTIME_JUMP_BASE + 3).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            let idx = (node_id - NID_RUNTIME_JUMP_BASE) as usize;
            state.select_by_id(RUNTIME_IDS[idx]);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    // Tier filter pills
    if (NID_TIER_BASE..NID_TIER_BASE + 4).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select) {
            let idx = (node_id - NID_TIER_BASE) as usize;
            state.set_tier_filter(TierFilter::ALL_FILTERS[idx]);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    // List rows
    if (NID_LIST_ROW_BASE..NID_LIST_ROW_BASE + VISIBLE_LIST_ROWS as u32).contains(&node_id) {
        if matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus) {
            let row = (node_id - NID_LIST_ROW_BASE) as usize;
            let vis = state.filtered_indices();
            if let Some(&idx) = vis.get(state.list_scroll + row) {
                state.select_by_index(idx);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    match node_id {
        NID_REFRESH => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::RefreshInstalled),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CLEAR_LOG => match action {
            SemanticAction::Invoke => {
                state.clear_logs();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::Search;
                state.set_search(v);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::Search;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CLEAR_SEARCH => match action {
            SemanticAction::Invoke => {
                state.set_search("");
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_FIRST => match action {
            SemanticAction::Invoke => {
                state.list_scroll = 0;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_PREV => match action {
            SemanticAction::Invoke => {
                state.scroll_list(-(VISIBLE_LIST_ROWS as isize));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_NEXT => match action {
            SemanticAction::Invoke => {
                state.scroll_list(VISIBLE_LIST_ROWS as isize);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_LAST => match action {
            SemanticAction::Invoke => {
                let len = state.filtered_indices().len();
                state.list_scroll = len.saturating_sub(VISIBLE_LIST_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_RECIPE_PREV => match action {
            SemanticAction::Invoke => {
                state.step_selection(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_RECIPE_NEXT => match action {
            SemanticAction::Invoke => {
                state.step_selection(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_INSTALL_DEP => match action {
            SemanticAction::Invoke => {
                if let Some(dep) = state.missing_dependency() {
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::InstallDependency {
                            dep_id: String::from(dep),
                        },
                    )
                } else {
                    state.status_line = String::from("All dependencies are already installed.");
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LOCAL_PATH => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::LocalPath;
                state.local_path = String::from(v.trim());
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusField::LocalPath;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_RESET_LOCAL_HINT => match action {
            SemanticAction::Invoke => {
                let r = state.selected_recipe();
                state.local_path = format!("{DOWNLOADS_DIR}/{}", r.local_hint);
                state.status_line = format!("Local path reset to {}", state.local_path);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CONSENT_CHECKBOX => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_consent();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(v) => {
                let on = matches!(v.trim(), "1" | "true" | "yes" | "on");
                state.set_consent(on);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_INSTALL_OFFICIAL => match action {
            SemanticAction::Invoke => {
                let r = state.selected_recipe();
                if r.pkg_kind == PackageKind::LocalOrPortal {
                    state.status_line = format!(
                        "Visit {} to download {}, then click Install from /home/Downloads",
                        r.url, r.local_hint
                    );
                    state.push_log(format!(
                        "[portal] {} requires official trial/license download from {} (free MIT alternative: bonestudio)",
                        r.title, r.url
                    ));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else if !state.consent_checked() {
                    state.status_line = String::from(
                        "Please check the License Consent box before downloading from the official vendor.",
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::InstallOfficial {
                            id: String::from(r.id),
                        },
                    )
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_INSTALL_LOCAL => match action {
            SemanticAction::Invoke => {
                let r = state.selected_recipe();
                if !state.consent_checked() {
                    state.status_line = String::from(
                        "Please check the License Consent box before installing.",
                    );
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (
                        SemanticOutcome::Ok,
                        SemanticEffect::InstallLocal {
                            id: String::from(r.id),
                            path: state.local_path.clone(),
                        },
                    )
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAUNCH => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Launch {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_VERIFY => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Verify {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_REMOVE => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Remove {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_COPY_URL => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::CopyUrl {
                    url: String::from(state.selected_recipe().url),
                },
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}
