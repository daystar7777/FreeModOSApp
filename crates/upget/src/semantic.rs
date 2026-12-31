//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router for UpGet.

#![deny(clippy::float_arithmetic)]

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use gui_core::Rect;

use crate::catalog::{
    category_count, find_recipe, Category, PackageKind, RunnerKind, TierFilter, RECIPES,
};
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

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "category",
        args: "<all|llm|dev|creator|browsers|runtimes>",
        summary: "Switch active recipe category tab",
    },
    CommandSpec {
        verb: "tier",
        args: "<all|verified|ready|experimental>",
        summary: "Filter recipes by compatibility tier",
    },
    CommandSpec {
        verb: "search",
        args: "[query]",
        summary: "Filter upstream catalog by keyword (empty clears)",
    },
    CommandSpec {
        verb: "select",
        args: "<id|index|next|prev|first|last>",
        summary: "Select an upstream recipe",
    },
    CommandSpec {
        verb: "runtime",
        args: "<node|python|mesa>",
        summary: "Jump directly to official runtime recipe",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll recipe catalog list",
    },
    CommandSpec {
        verb: "consent",
        args: "<on|off|toggle>",
        summary: "Set or toggle official vendor download consent",
    },
    CommandSpec {
        verb: "local_path",
        args: "<path|reset>",
        summary: "Set local installer path or reset Downloads default",
    },
    CommandSpec {
        verb: "install",
        args: "[id] [consent=yes]",
        summary: "Download and install recipe from official vendor HTTPS",
    },
    CommandSpec {
        verb: "install_local",
        args: "[path=FILE] [id=ID] [consent=yes]",
        summary: "Install recipe from local installer file",
    },
    CommandSpec {
        verb: "install_dep",
        args: "",
        summary: "Install missing required runtime dependency",
    },
    CommandSpec {
        verb: "launch",
        args: "[id]",
        summary: "Launch installed upstream app or runtime",
    },
    CommandSpec {
        verb: "verify",
        args: "[id]",
        summary: "Verify installed files and manifest",
    },
    CommandSpec {
        verb: "remove",
        args: "[id]",
        summary: "Remove installed upstream app from disk",
    },
    CommandSpec {
        verb: "refresh",
        args: "",
        summary: "Rescan /home/apps-upstream installed state",
    },
    CommandSpec {
        verb: "copy_url",
        args: "",
        summary: "Copy selected recipe official vendor URL",
    },
    CommandSpec {
        verb: "clear_log",
        args: "",
        summary: "Clear activity log view",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available UpGet commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh catalog, selection, and install status",
    },
];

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

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for UpGet.
pub fn schema_json(state: &UpgetState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("upget", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

pub fn build_semantic_tree(state: &UpgetState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let r = state.selected_recipe();
    let installed = state.is_installed_idx(state.selected_idx);
    let consent = state.consent_checked();

    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let ctl_summary = format!(
        "cat={} tier={} sel={} inst={}/{} {}",
        state.category.label(),
        state.tier_filter.label(),
        r.id,
        state.installed_count(),
        RECIPES.len(),
        if state.busy { "BUSY" } else { "READY" },
    );
    tree.app_control(layout::APP_CTL_RECT, "UpGet Control", &ctl_summary);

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
        let rt_installed = state.is_installed_id(RUNTIME_IDS[i]);
        let selected = r.id == RUNTIME_IDS[i];
        let lbl = if rt_installed {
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
    tree.button(
        NID_REFRESH,
        layout::BTN_REFRESH,
        "Refresh Installed Status",
        !state.busy,
        false,
    );
    tree.button(
        NID_CLEAR_LOG,
        layout::BTN_CLEAR_LOG,
        "Clear Activity Log",
        true,
        false,
    );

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

    // 5. Scrollable Recipe List (ScrollArea + CAP_SCROLL) + up to 9 visible list_item_in children
    let vis = state.filtered_indices();
    let list_val = format!(
        "{} matching of {} recipes (scroll {})",
        vis.len(),
        RECIPES.len(),
        state.list_scroll
    );
    tree.scrollarea(
        NID_LIST_CONTAINER,
        layout::LIST_AREA,
        "Upstream App Recipes",
        &list_val,
    );

    let start = state.list_scroll.min(vis.len());
    let end = (start + VISIBLE_LIST_ROWS).min(vis.len());
    for (row, &idx) in vis[start..end].iter().enumerate() {
        let rec = &RECIPES[idx];
        let st = if state.is_installed_idx(idx) {
            "Installed"
        } else {
            "Not Installed"
        };
        let val = format!(
            "{} | {} | {} | v{}",
            rec.id,
            rec.tier.short_badge(),
            st,
            rec.version
        );
        tree.list_item_in(
            NID_LIST_ROW_BASE + row as u32,
            NID_LIST_CONTAINER,
            layout::list_row_rect(row),
            rec.title,
            &val,
            idx == state.selected_idx,
        );
    }

    // 6. List pagination buttons (4 interactive)
    let can_up = state.list_scroll > 0;
    let can_down = state.list_scroll + VISIBLE_LIST_ROWS < vis.len();
    tree.button(
        NID_LIST_FIRST,
        layout::BTN_LIST_FIRST,
        "First Page",
        can_up,
        false,
    );
    tree.button(
        NID_LIST_PREV,
        layout::BTN_LIST_PREV,
        "Previous Page",
        can_up,
        false,
    );
    tree.button(
        NID_LIST_NEXT,
        layout::BTN_LIST_NEXT,
        "Next Page",
        can_down,
        false,
    );
    tree.button(
        NID_LIST_LAST,
        layout::BTN_LIST_LAST,
        "Last Page",
        can_down,
        false,
    );

    // 7. Right Pane Detail & Installer Info Nodes (non-interactive semantic telemetry)
    tree.heading(
        NID_DETAIL_HEADING,
        Rect::from_xywh(364, 80, 396, 22),
        &format!("{} ({})", r.title, r.id),
    );
    tree.label_val(
        NID_DETAIL_PUBLISHER,
        Rect::from_xywh(364, 104, 514, 18),
        "Publisher & License",
        &format!(
            "{} | {} | v{} (~{} MiB)",
            r.publisher, r.license, r.version, r.size_hint_mb
        ),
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
    tree.button(
        NID_RECIPE_PREV,
        layout::BTN_RECIPE_PREV,
        "Previous Recipe",
        true,
        false,
    );
    tree.button(
        NID_RECIPE_NEXT,
        layout::BTN_RECIPE_NEXT,
        "Next Recipe",
        true,
        false,
    );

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
    let can_official = !state.busy && (r.pkg_kind == PackageKind::LocalOrPortal || consent);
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

fn unquote_arg(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_str(s: &str) -> Option<bool> {
    let t = s.trim();
    if t.eq_ignore_ascii_case("1")
        || t.eq_ignore_ascii_case("true")
        || t.eq_ignore_ascii_case("yes")
        || t.eq_ignore_ascii_case("on")
    {
        Some(true)
    } else if t.eq_ignore_ascii_case("0")
        || t.eq_ignore_ascii_case("false")
        || t.eq_ignore_ascii_case("no")
        || t.eq_ignore_ascii_case("off")
    {
        Some(false)
    } else {
        None
    }
}

fn parse_category(arg: &str) -> Option<Category> {
    let t = arg.trim();
    if let Ok(n) = t.parse::<usize>() {
        return Category::ALL_TABS.get(n).copied();
    }
    if verb_eq(t, "all") {
        Some(Category::All)
    } else if verb_eq(t, "llm") || verb_eq(t, "ai") || verb_eq(t, "llm/ai") || verb_eq(t, "llmai") {
        Some(Category::LlmAi)
    } else if verb_eq(t, "dev")
        || verb_eq(t, "dev3d")
        || verb_eq(t, "tools")
        || verb_eq(t, "dev/tools")
    {
        Some(Category::Dev3d)
    } else if verb_eq(t, "creator") || verb_eq(t, "media") {
        Some(Category::Creator)
    } else if verb_eq(t, "browsers") || verb_eq(t, "browser") || verb_eq(t, "internet") {
        Some(Category::Browsers)
    } else if verb_eq(t, "runtimes") || verb_eq(t, "runtime") {
        Some(Category::Runtimes)
    } else {
        None
    }
}

fn parse_tier(arg: &str) -> Option<TierFilter> {
    let t = arg.trim();
    if let Ok(n) = t.parse::<usize>() {
        return TierFilter::ALL_FILTERS.get(n).copied();
    }
    if verb_eq(t, "all") {
        Some(TierFilter::All)
    } else if verb_eq(t, "verified") {
        Some(TierFilter::Verified)
    } else if verb_eq(t, "ready")
        || verb_eq(t, "runtime_ready")
        || verb_eq(t, "runtime-ready")
        || verb_eq(t, "runtime")
    {
        Some(TierFilter::RuntimeReady)
    } else if verb_eq(t, "exp") || verb_eq(t, "experimental") {
        Some(TierFilter::Experimental)
    } else {
        None
    }
}

fn handle_list_scroll(state: &mut UpgetState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let vis_len = state.filtered_indices().len();
    let max_scroll = vis_len.saturating_sub(VISIBLE_LIST_ROWS);
    if verb_eq(s, "up") {
        state.scroll_list(-2);
    } else if verb_eq(s, "down") {
        state.scroll_list(2);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_list(-(VISIBLE_LIST_ROWS as isize));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_list(VISIBLE_LIST_ROWS as isize);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.list_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.list_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, state.list_scroll as i32, 2, 0, max_scroll as i32)
    {
        state.list_scroll = next.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status_line = format!("Catalog scroll {}/{}", state.list_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_list_adjust(state: &mut UpgetState, raw: &str) -> SemanticOutcome {
    let vis = state.filtered_indices();
    if vis.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur_pos = vis
        .iter()
        .position(|&i| i == state.selected_idx)
        .unwrap_or(0);
    let max_pos = (vis.len() - 1) as i32;
    let Some(next) = parse_adjust_delta(raw, cur_pos as i32, 1, 0, max_pos) else {
        return SemanticOutcome::Unsupported;
    };
    state.select_by_index(vis[next as usize]);
    SemanticOutcome::Ok
}

/// First non-`key=value` positional token in `args` (if any).
fn first_positional_token(args: &str) -> Option<&str> {
    for tok in args.split_whitespace() {
        if !tok.contains('=') {
            return Some(unquote_arg(tok));
        }
    }
    None
}

/// Execute a Semantic Control v3 command string against `UpgetState`.
pub fn execute_command(state: &mut UpgetState, raw: &str) -> (SemanticOutcome, SemanticEffect) {
    let (verb, rest) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "category") || verb_eq(verb, "tab") {
        let Some(cat) = parse_category(rest) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.set_category(cat);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "tier") {
        let Some(tf) = parse_tier(rest) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.set_tier_filter(tf);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "search") {
        let q = parse_kv_arg(rest, "q").unwrap_or_else(|| unquote_arg(rest));
        state.set_search(q);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "select") {
        let arg = parse_kv_arg(rest, "id").unwrap_or_else(|| unquote_arg(rest));
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if verb_eq(arg, "next") {
            state.step_selection(1);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(arg, "prev") {
            state.step_selection(-1);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if verb_eq(arg, "first") {
            let vis = state.filtered_indices();
            if let Some(&first) = vis.first() {
                state.select_by_index(first);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        if verb_eq(arg, "last") {
            let vis = state.filtered_indices();
            if let Some(&last) = vis.last() {
                state.select_by_index(last);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        if state.select_by_id(arg) {
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        if let Ok(pos) = arg.parse::<usize>() {
            let vis = state.filtered_indices();
            if let Some(&idx) = vis.get(pos) {
                state.select_by_index(idx);
                return (SemanticOutcome::Ok, SemanticEffect::None);
            }
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "runtime") {
        let arg = rest.trim();
        let target_id = if verb_eq(arg, "node") || verb_eq(arg, "nodejs") || verb_eq(arg, "0") {
            Some(RUNTIME_IDS[0])
        } else if verb_eq(arg, "python") || verb_eq(arg, "py") || verb_eq(arg, "uv") || verb_eq(arg, "1") {
            Some(RUNTIME_IDS[1])
        } else if verb_eq(arg, "mesa") || verb_eq(arg, "dxvk") || verb_eq(arg, "2") {
            Some(RUNTIME_IDS[2])
        } else {
            None
        };
        let Some(id) = target_id else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.select_by_id(id);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "scroll") {
        return (handle_list_scroll(state, rest), SemanticEffect::None);
    }

    if verb_eq(verb, "consent") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            state.toggle_consent();
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Some(on) = parse_bool_str(arg) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        state.set_consent(on);
        let r = state.selected_recipe();
        state.status_line = if on {
            format!("Consent granted for {} ({})", r.title, r.license)
        } else {
            format!("Consent cleared for {}", r.title)
        };
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "local_path") {
        let arg = parse_kv_arg(rest, "path").unwrap_or_else(|| unquote_arg(rest));
        if arg.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if verb_eq(arg, "reset") {
            let r = state.selected_recipe();
            state.local_path = format!("{DOWNLOADS_DIR}/{}", r.local_hint);
            state.status_line = format!("Local path reset to {}", state.local_path);
        } else {
            state.local_path = String::from(arg);
            state.status_line = format!("Local path set to {}", state.local_path);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "install") {
        if let Some(id_arg) = parse_kv_arg(rest, "id").or_else(|| first_positional_token(rest)) {
            if !state.select_by_id(id_arg) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
        if let Some(c_arg) = parse_kv_arg(rest, "consent") {
            let Some(on) = parse_bool_str(c_arg) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            state.set_consent(on);
        }
        return handle_semantic_act(state, NID_INSTALL_OFFICIAL, SemanticAction::Invoke);
    }

    if verb_eq(verb, "install_local") {
        if let Some(id_arg) = parse_kv_arg(rest, "id") {
            if !state.select_by_id(id_arg) {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
        }
        if let Some(path_arg) = parse_kv_arg(rest, "path").or_else(|| first_positional_token(rest)) {
            if !path_arg.is_empty() {
                state.local_path = String::from(path_arg);
            }
        }
        if let Some(c_arg) = parse_kv_arg(rest, "consent") {
            let Some(on) = parse_bool_str(c_arg) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            state.set_consent(on);
        }
        return handle_semantic_act(state, NID_INSTALL_LOCAL, SemanticAction::Invoke);
    }

    if verb_eq(verb, "install_dep") {
        return handle_semantic_act(state, NID_INSTALL_DEP, SemanticAction::Invoke);
    }

    if verb_eq(verb, "launch") {
        let id = if let Some(id_arg) = parse_kv_arg(rest, "id").or_else(|| first_positional_token(rest)) {
            if find_recipe(id_arg).is_none() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.select_by_id(id_arg);
            String::from(id_arg)
        } else {
            String::from(state.selected_recipe().id)
        };
        return (SemanticOutcome::Ok, SemanticEffect::Launch { id });
    }

    if verb_eq(verb, "verify") {
        let id = if let Some(id_arg) = parse_kv_arg(rest, "id").or_else(|| first_positional_token(rest)) {
            if find_recipe(id_arg).is_none() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.select_by_id(id_arg);
            String::from(id_arg)
        } else {
            String::from(state.selected_recipe().id)
        };
        return (SemanticOutcome::Ok, SemanticEffect::Verify { id });
    }

    if verb_eq(verb, "remove") {
        let id = if let Some(id_arg) = parse_kv_arg(rest, "id").or_else(|| first_positional_token(rest)) {
            if find_recipe(id_arg).is_none() {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            }
            state.select_by_id(id_arg);
            String::from(id_arg)
        } else {
            String::from(state.selected_recipe().id)
        };
        return (SemanticOutcome::Ok, SemanticEffect::Remove { id });
    }

    if verb_eq(verb, "refresh") {
        return (SemanticOutcome::Ok, SemanticEffect::RefreshInstalled);
    }

    if verb_eq(verb, "copy_url") {
        return (
            SemanticOutcome::Ok,
            SemanticEffect::CopyUrl {
                url: String::from(state.selected_recipe().url),
            },
        );
    }

    if verb_eq(verb, "clear_log") {
        state.clear_logs();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "help") {
        state.status_line = format!(
            "Commands ({}): category, tier, search, select, runtime, scroll, consent, local_path, install, install_local, install_dep, launch, verify, remove, refresh, copy_url, clear_log, help, schema, status",
            COMMANDS.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let tree = build_semantic_tree(state);
        let js = schema_json(state);
        state.status_line = format!(
            "Schema v3: {} cmds, {} nodes ({}B)",
            COMMANDS.len(),
            tree.len(),
            js.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let r = state.selected_recipe();
        let inst = if state.is_installed_idx(state.selected_idx) {
            "installed"
        } else {
            "available"
        };
        state.status_line = format!(
            "UpGet {} | cat={} tier={} | sel={} v{} ({}) | consent={} | installed={}/{}",
            env!("CARGO_PKG_VERSION"),
            state.category.label(),
            state.tier_filter.label(),
            r.id,
            r.version,
            inst,
            if state.consent_checked() { "yes" } else { "no" },
            state.installed_count(),
            RECIPES.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

pub fn handle_semantic_act(
    state: &mut UpgetState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(state, raw)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Category tabs
    if (NID_CAT_BASE..NID_CAT_BASE + Category::ALL_TABS.len() as u32).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_CAT_BASE) as usize;
                state.set_category(Category::ALL_TABS[idx]);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Runtime quick-jump pills
    if (NID_RUNTIME_JUMP_BASE..NID_RUNTIME_JUMP_BASE + 3).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_RUNTIME_JUMP_BASE) as usize;
                state.select_by_id(RUNTIME_IDS[idx]);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Tier filter pills
    if (NID_TIER_BASE..NID_TIER_BASE + 4).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_TIER_BASE) as usize;
                state.set_tier_filter(TierFilter::ALL_FILTERS[idx]);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Scrollable Recipe List Container
    if node_id == NID_LIST_CONTAINER {
        return match action {
            SemanticAction::Scroll(arg) => (handle_list_scroll(state, arg), SemanticEffect::None),
            SemanticAction::Adjust(arg) => (handle_list_adjust(state, arg), SemanticEffect::None),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // List rows
    if (NID_LIST_ROW_BASE..NID_LIST_ROW_BASE + VISIBLE_LIST_ROWS as u32).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                let row = (node_id - NID_LIST_ROW_BASE) as usize;
                let vis = state.filtered_indices();
                if let Some(&idx) = vis.get(state.list_scroll + row) {
                    state.select_by_index(idx);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::NotFound, SemanticEffect::None)
                }
            }
            SemanticAction::Scroll(arg) => (handle_list_scroll(state, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NID_REFRESH => match action {
            SemanticAction::Invoke => (SemanticOutcome::Ok, SemanticEffect::RefreshInstalled),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CLEAR_LOG => match action {
            SemanticAction::Invoke => {
                state.clear_logs();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_FIRST => match action {
            SemanticAction::Invoke => {
                state.list_scroll = 0;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_PREV => match action {
            SemanticAction::Invoke => {
                state.scroll_list(-(VISIBLE_LIST_ROWS as isize));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_NEXT => match action {
            SemanticAction::Invoke => {
                state.scroll_list(VISIBLE_LIST_ROWS as isize);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LIST_LAST => match action {
            SemanticAction::Invoke => {
                let len = state.filtered_indices().len();
                state.list_scroll = len.saturating_sub(VISIBLE_LIST_ROWS);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_RECIPE_PREV => match action {
            SemanticAction::Invoke => {
                state.step_selection(-1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_RECIPE_NEXT => match action {
            SemanticAction::Invoke => {
                state.step_selection(1);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CONSENT_CHECKBOX => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_consent();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(v) => {
                if let Some(on) = parse_bool_str(v) {
                    state.set_consent(on);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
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
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAUNCH => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Launch {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_VERIFY => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Verify {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_REMOVE => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::Remove {
                    id: String::from(state.selected_recipe().id),
                },
            ),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_COPY_URL => match action {
            SemanticAction::Invoke => (
                SemanticOutcome::Ok,
                SemanticEffect::CopyUrl {
                    url: String::from(state.selected_recipe().url),
                },
            ),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}
