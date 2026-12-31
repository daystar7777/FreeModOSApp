//! PeriodicLab — OS-Native Semantic Control v3 Tree (`58..61` nodes `<= 120`,
//! strictly pairwise disjoint rects, reserved `NID_APP_CTL` `id=1`, `Role::Canvas`,
//! `Role::Slider`, explicit `CAP_*` bits, declarative `COMMANDS` + `schema_json`)
//! and `OP_SEMANTIC_ACT` direct action router (`#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::elements::{
    by_z, find_by_query, fmt_hundredths, fmt_milli, Category, ColorMode, QUICK_ELEMENT_ZS,
};
use crate::engine::{FocusField, PeriodicDoc, MAX_TEMP_K, MIN_TEMP_K, TEMP_PRESETS};
use crate::formula::{parse_milli_u64, SAMPLE_FORMULAS};
use crate::layout::{
    self, APP_CTL_RECT, BOHR_RECT, INSPECTOR_BODY_RECT, QUIZ_PROMPT_RECT, STATUS_RECT, TABLE_RECT,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved)
pub const NID_SEARCH: u32 = 10;
pub const NID_PREV_ELEM: u32 = 11;
pub const NID_NEXT_ELEM: u32 = 12;
pub const NID_MODE_BASE: u32 = 14; // 14..=17 (4 color-map modes)
pub const NID_TEMP_DOWN: u32 = 18;
pub const NID_TEMP_SLIDER: u32 = 19;
pub const NID_TEMP_UP: u32 = 20;
pub const NID_QUIZ_TOGGLE: u32 = 21;
pub const NID_ORBIT_TOGGLE: u32 = 22;
pub const NID_EXPORT_CSV: u32 = 23;
pub const NID_EXPORT_MD: u32 = 24;
pub const NID_EXPORT_PDF: u32 = 25;

pub const NID_CAT_ALL: u32 = 30;
pub const NID_CAT_BASE: u32 = 31; // 31..=40 (10 chemical families)
pub const NID_TEMP_PRESET_BASE: u32 = 42; // 42..=45 (77K, 298K, 1000K, 3000K)

pub const NID_TABLE_DOC: u32 = 50;

pub const NID_FORMULA_INPUT: u32 = 52;
pub const NID_CALC_SUMMARY: u32 = 53;
pub const NID_FORMULA_PRESET_BASE: u32 = 54; // 54..=61 (8 sample formulas)
pub const NID_FORMULA_CLEAR: u32 = 62;
pub const NID_QUICK_ELEM_BASE: u32 = 64; // 64..=73 (10 famous elements)

pub const NID_BOHR_PANEL: u32 = 76;
pub const NID_INSPECTOR_PANEL: u32 = 77;
pub const NID_ADD_TO_FORMULA: u32 = 78;
pub const NID_START_QUIZ: u32 = 79;

pub const NID_QUIZ_PROMPT: u32 = 80;
pub const NID_QUIZ_OPT_BASE: u32 = 81; // 81..=84 (4 answer choices)
pub const NID_QUIZ_NEXT: u32 = 85;
pub const NID_QUIZ_EXIT: u32 = 86;

pub const NID_STATUS: u32 = 90;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "select",
        args: "<Z|Symbol|Name>",
        summary: "Select element by Z, symbol, or name",
    },
    CommandSpec {
        verb: "prev",
        args: "",
        summary: "Select previous matching element",
    },
    CommandSpec {
        verb: "next",
        args: "",
        summary: "Select next matching element",
    },
    CommandSpec {
        verb: "search",
        args: "[query]",
        summary: "Filter elements by query (empty clears)",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|alkali|alkaline|trans|post|metld|nonmt|halogen|noble|lanth|actin>",
        summary: "Filter table by chemical family",
    },
    CommandSpec {
        verb: "group",
        args: "<1..18|all>",
        summary: "Filter table by IUPAC group number",
    },
    CommandSpec {
        verb: "mode",
        args: "<family|phase|eneg|radius>",
        summary: "Switch table heatmap color mode",
    },
    CommandSpec {
        verb: "temp",
        args: "<+N|-N|=N|0..4000|min|max>",
        summary: "Adjust or set temperature in Kelvin",
    },
    CommandSpec {
        verb: "formula",
        args: "<FORMULA>",
        summary: "Compute molar mass and mass composition",
    },
    CommandSpec {
        verb: "formula.append",
        args: "",
        summary: "Append selected element symbol to formula",
    },
    CommandSpec {
        verb: "formula.clear",
        args: "",
        summary: "Clear active chemical formula",
    },
    CommandSpec {
        verb: "formula.preset",
        args: "<0..7>",
        summary: "Load sample chemical formula preset",
    },
    CommandSpec {
        verb: "stoich",
        args: "<FORMULA> grams=<N>|mol=<N>",
        summary: "Convert between grams and moles",
    },
    CommandSpec {
        verb: "balance",
        args: "<REACTANTS -> PRODUCTS>",
        summary: "Balance chemical equation (exact integer)",
    },
    CommandSpec {
        verb: "orbit",
        args: "<on|off|toggle|step>",
        summary: "Control 2D Bohr orbital animation",
    },
    CommandSpec {
        verb: "quiz",
        args: "<on|off|toggle|next|answer <1..4>>",
        summary: "Control interactive element quiz mode",
    },
    CommandSpec {
        verb: "export.csv",
        args: "",
        summary: "Export 118-element CSV to /home",
    },
    CommandSpec {
        verb: "export.md",
        args: "",
        summary: "Export stoichiometry report Markdown",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export A4 chemistry study sheet PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh element, temp, and formula status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for PeriodicLab.
pub fn schema_json(doc: &PeriodicDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("periodiclab", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`58..61 <= 120` nodes, strictly pairwise disjoint rects) Semantic v3 tree.
pub fn build_semantic_tree(doc: &PeriodicDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let el = doc.selected();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar band, zero overlap)
    let grp_tag = match doc.group_filter {
        Some(g) => format!(" G{}", g),
        None => String::new(),
    };
    let ctl_summary = format!(
        "#{} {} ({}) | {}K | {} | {}{}",
        el.z,
        el.symbol,
        el.phase_at(doc.temp_k).name(),
        doc.temp_k,
        doc.color_mode.short_label(),
        if doc.formula_input.is_empty() {
            "none"
        } else {
            &doc.formula_input
        },
        grp_tag
    );
    tree.app_control(APP_CTL_RECT, "PeriodicLab Control", &ctl_summary);

    // 1. Top Toolbar (15 interactive controls)
    tree.textbox(
        NID_SEARCH,
        layout::search_input_rect(),
        "Search Element (Symbol, Name, Z)",
        &doc.search,
        doc.focus == FocusField::Search,
    );
    tree.button(NID_PREV_ELEM, layout::prev_elem_rect(), "Previous Element", true, false);
    tree.button(NID_NEXT_ELEM, layout::next_elem_rect(), "Next Element", true, false);

    for (i, mode) in ColorMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Map: {}", mode.name());
        tree.button(
            NID_MODE_BASE + i as u32,
            layout::color_mode_rect(i),
            &lbl,
            true,
            doc.color_mode == mode,
        );
    }

    tree.button(
        NID_TEMP_DOWN,
        layout::temp_down_rect(),
        "Decrease Temperature (-100 K)",
        doc.temp_k > MIN_TEMP_K,
        false,
    );
    let temp_val = format!("{} K", doc.temp_k);
    tree.slider(
        NID_TEMP_SLIDER,
        layout::temp_slider_rect(),
        "Temperature Slider (0-4000 K)",
        &temp_val,
        true,
        false,
    );
    tree.button(
        NID_TEMP_UP,
        layout::temp_up_rect(),
        "Increase Temperature (+100 K)",
        doc.temp_k < MAX_TEMP_K,
        false,
    );

    tree.checkbox(
        NID_QUIZ_TOGGLE,
        layout::quiz_toggle_rect(),
        "Element Quiz Mode",
        doc.quiz.active,
        true,
    );
    tree.checkbox(
        NID_ORBIT_TOGGLE,
        layout::orbit_toggle_rect(),
        "Animate Bohr Orbits",
        doc.orbit_anim,
        true,
    );
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export 118-Element CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Stoichiometry Markdown", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Study Sheet PDF", true, false);

    // 2. Category Filter & Quick Temperature Strip (15 interactive controls)
    tree.button(
        NID_CAT_ALL,
        layout::cat_all_rect(),
        "Filter: All Families",
        true,
        doc.category_filter.is_none() && doc.group_filter.is_none(),
    );
    for (i, cat) in Category::ALL.iter().copied().enumerate() {
        let lbl = format!("Filter: {}", cat.name());
        tree.button(
            NID_CAT_BASE + i as u32,
            layout::cat_filter_rect(i),
            &lbl,
            true,
            doc.category_filter == Some(cat),
        );
    }
    for (i, &tk) in TEMP_PRESETS.iter().enumerate() {
        let lbl = format!("Set Temperature {} K", tk);
        tree.button(
            NID_TEMP_PRESET_BASE + i as u32,
            layout::temp_preset_rect(i),
            &lbl,
            true,
            doc.temp_k == tk,
        );
    }

    // 3. Complete 118-Element Periodic Table Interactive Canvas
    let table_val = format!(
        "#{} {} {} | {} u | {} @ {}K | Shells {} | Mode:{}",
        el.z,
        el.symbol,
        el.name_en,
        fmt_milli(el.mass_milli as u64),
        el.phase_at(doc.temp_k).name(),
        doc.temp_k,
        el.shells_csv(),
        doc.color_mode.short_label(),
    );
    let mut table_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL;
    if doc.focus == FocusField::None {
        table_st |= ST_FOCUSED;
    }
    tree.push(
        NID_TABLE_DOC,
        Role::Canvas,
        table_st,
        TABLE_RECT,
        "Periodic Table Canvas (118 Elements)",
        &table_val,
    );

    // 4. Molar Mass & Stoichiometry Calculator + Quick Famous Elements (21 nodes)
    tree.textbox(
        NID_FORMULA_INPUT,
        layout::formula_input_rect(),
        "Chemical Formula Input",
        &doc.formula_input,
        doc.focus == FocusField::Formula,
    );
    let calc_val = doc.formula_summary_line();
    tree.label_val(
        NID_CALC_SUMMARY,
        layout::calc_summary_rect(),
        "Molar Mass & Composition",
        &calc_val,
    );
    for (i, &(formula, name)) in SAMPLE_FORMULAS.iter().enumerate() {
        let lbl = format!("Formula Preset: {} ({})", formula, name);
        tree.button(
            NID_FORMULA_PRESET_BASE + i as u32,
            layout::formula_preset_rect(i),
            &lbl,
            true,
            doc.formula_input == formula,
        );
    }
    tree.button(NID_FORMULA_CLEAR, layout::formula_clear_rect(), "Clear Formula", true, false);

    for (i, &qz) in QUICK_ELEMENT_ZS.iter().enumerate() {
        if let Some(qe) = by_z(qz) {
            let lbl = format!("Quick Select #{} {} ({})", qe.z, qe.symbol, qe.name_en);
            tree.button(
                NID_QUICK_ELEM_BASE + i as u32,
                layout::quick_elem_rect(i),
                &lbl,
                true,
                doc.selected_z == qe.z,
            );
        }
    }

    // 5. Right Pane: Interactive 2D Bohr Canvas + Element Inspector OR Quiz Mode
    let bohr_val = format!(
        "#{} {} ({}) | Shells: {} | Valence: {} | {}deg",
        el.z,
        el.symbol,
        el.name_en,
        el.shells_string(),
        el.valence_electrons(),
        doc.orbit_phase_deg
    );
    tree.push(
        NID_BOHR_PANEL,
        Role::Canvas,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE | CAP_SCROLL,
        BOHR_RECT,
        "2D Bohr Electron Shell Diagram",
        &bohr_val,
    );

    if doc.quiz.active {
        let qval = format!(
            "Q{} | Score {}/{} | Streak {} | {}",
            doc.quiz.question_num,
            doc.quiz.score,
            doc.quiz.attempts,
            doc.quiz.streak,
            doc.quiz.current.prompt
        );
        tree.panel(NID_QUIZ_PROMPT, QUIZ_PROMPT_RECT, "Element Quiz Question", &qval);
        for i in 0..4 {
            let lbl = format!("Quiz Answer {}: {}", i + 1, doc.quiz.current.options[i]);
            let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
            if doc.quiz.answered.is_none() {
                st |= ST_ENABLED;
            }
            if doc.quiz.answered == Some(i) {
                st |= ST_SELECTED;
            }
            tree.push_child(
                NID_QUIZ_OPT_BASE + i as u32,
                NID_QUIZ_PROMPT,
                Role::Button,
                st,
                layout::quiz_option_rect(i),
                &lbl,
                "",
            );
        }
        tree.button(NID_QUIZ_NEXT, layout::quiz_next_rect(), "Next Quiz Question", true, false);
        tree.button(NID_QUIZ_EXIT, layout::quiz_exit_rect(), "Exit Quiz Mode", true, false);
    } else {
        let eneg_s = if el.eneg_x100 > 0 {
            fmt_hundredths(el.eneg_x100 as u32)
        } else {
            String::from("N/A")
        };
        let rad_s = if el.radius_pm > 0 {
            format!("{}pm", el.radius_pm)
        } else {
            String::from("N/A")
        };
        let insp_val = format!(
            "{} u | {} | EN {} | R {} | {} | {}",
            fmt_milli(el.mass_milli as u64),
            el.category.name(),
            eneg_s,
            rad_s,
            el.phase_at(doc.temp_k).name(),
            el.config
        );
        tree.panel(
            NID_INSPECTOR_PANEL,
            INSPECTOR_BODY_RECT,
            "Element Properties Inspector",
            &insp_val,
        );
        tree.button(
            NID_ADD_TO_FORMULA,
            layout::add_to_formula_rect(),
            "Append Selected Element to Formula",
            true,
            false,
        );
        tree.button(
            NID_START_QUIZ,
            layout::start_quiz_rect(),
            "Start Element Quiz Mode",
            true,
            false,
        );
    }

    // 6. Status Bar (1 label node)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn handle_temp_arg(doc: &mut PeriodicDoc, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .trim_end_matches(|c: char| c == 'K' || c == 'k' || c == ' ');
    let Some(next) = parse_adjust_delta(clean, doc.temp_k, 100, MIN_TEMP_K, MAX_TEMP_K) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_temp_k(next);
    SemanticOutcome::Ok
}

fn handle_table_scroll(doc: &mut PeriodicDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "next") || verb_eq(s, "down") || verb_eq(s, "right") {
        doc.next_element();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "up") || verb_eq(s, "left") {
        doc.prev_element();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        let target = (doc.selected_z.saturating_add(10)).min(118);
        doc.select_z(target);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        let target = doc.selected_z.saturating_sub(10).max(1);
        doc.select_z(target);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.select_z(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.select_z(118);
        return SemanticOutcome::Ok;
    }
    if let Some(next_z) = parse_adjust_delta(s, doc.selected_z as i32, 1, 1, 118) {
        doc.select_z(next_z as u8);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_bohr_scroll(doc: &mut PeriodicDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let delta = if verb_eq(s, "up") || verb_eq(s, "right") || verb_eq(s, "cw") {
        15
    } else if verb_eq(s, "down") || verb_eq(s, "left") || verb_eq(s, "ccw") {
        -15
    } else if verb_eq(s, "reset") || verb_eq(s, "top") {
        doc.orbit_phase_deg = 0;
        doc.status = String::from("Bohr orbit angle reset to 0 deg");
        return SemanticOutcome::Ok;
    } else if let Some(next) = parse_adjust_delta(s, doc.orbit_phase_deg, 15, -360, 720) {
        doc.orbit_phase_deg = next.rem_euclid(360);
        doc.status = format!("Bohr orbit angle: {} deg", doc.orbit_phase_deg);
        return SemanticOutcome::Ok;
    } else {
        return SemanticOutcome::Unsupported;
    };
    doc.orbit_phase_deg = (doc.orbit_phase_deg + delta).rem_euclid(360);
    doc.status = format!("Bohr orbit angle: {} deg", doc.orbit_phase_deg);
    SemanticOutcome::Ok
}

fn execute_single_command(
    doc: &mut PeriodicDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "select") || verb_eq(verb, "elem") || verb_eq(verb, "element") || verb_eq(verb, "z") {
        let Some(el) = find_by_query(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_z(el.z);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "prev") {
        doc.prev_element();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "next") {
        doc.next_element();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "search") {
        doc.set_search(args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") || verb_eq(verb, "family") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "all") || verb_eq(a, "none") {
            doc.set_category_filter(None);
            doc.group_filter = None;
            return SemanticOutcome::Ok;
        }
        let al = a.to_ascii_lowercase();
        let Some(cat) = Category::ALL.iter().copied().find(|c| {
            c.name().to_ascii_lowercase().contains(&al)
                || c.short_label().to_ascii_lowercase().contains(&al)
        }) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_category_filter(Some(cat));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "group") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "all") || verb_eq(a, "none") || a == "0" {
            doc.set_group_filter(None);
            return SemanticOutcome::Ok;
        }
        let Ok(g) = a.parse::<u8>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(1..=18).contains(&g) {
            return SemanticOutcome::Unsupported;
        }
        doc.set_group_filter(Some(g));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mode") || verb_eq(verb, "colormap") {
        let a = args.trim();
        let mode = if verb_eq(a, "family") || verb_eq(a, "category") {
            Some(ColorMode::Family)
        } else if verb_eq(a, "phase") || verb_eq(a, "state") || verb_eq(a, "temp") {
            Some(ColorMode::Phase)
        } else if verb_eq(a, "eneg") || verb_eq(a, "electronegativity") || verb_eq(a, "en") {
            Some(ColorMode::Electronegativity)
        } else if verb_eq(a, "radius") || verb_eq(a, "size") {
            Some(ColorMode::Radius)
        } else {
            None
        };
        let Some(m) = mode else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_color_mode(m);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "temp") || verb_eq(verb, "temperature") {
        return handle_temp_arg(doc, args);
    }

    if verb_eq(verb, "formula") || verb_eq(verb, "molar") || verb_eq(verb, "calc") {
        if args.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_formula(args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "formula.append") {
        doc.append_selected_to_formula();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "formula.clear") {
        doc.set_formula("");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "formula.preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let Some(&(formula, _)) = SAMPLE_FORMULAS.get(idx) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_formula(formula);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stoich") || verb_eq(verb, "stoichiometry") {
        let (first_tok, rest) = parse_command_line(args);
        let formula = if first_tok.contains('=') {
            parse_kv_arg(args, "formula").unwrap_or(&doc.formula_input)
        } else if !first_tok.is_empty() {
            first_tok
        } else {
            return SemanticOutcome::Unsupported;
        };
        let formula_owned = String::from(formula);
        let kv_scope = if first_tok.contains('=') { args } else { rest };
        if let Some(g_str) = parse_kv_arg(kv_scope, "grams").or_else(|| parse_kv_arg(kv_scope, "g"))
        {
            let Some(gm) = parse_milli_u64(g_str) else {
                return SemanticOutcome::Unsupported;
            };
            return match doc.compute_stoich_grams(&formula_owned, gm) {
                Ok(_) => SemanticOutcome::Ok,
                Err(_) => SemanticOutcome::Unsupported,
            };
        }
        if let Some(m_str) =
            parse_kv_arg(kv_scope, "mol").or_else(|| parse_kv_arg(kv_scope, "moles"))
        {
            let Some(mm) = parse_milli_u64(m_str) else {
                return SemanticOutcome::Unsupported;
            };
            return match doc.compute_stoich_moles(&formula_owned, mm) {
                Ok(_) => SemanticOutcome::Ok,
                Err(_) => SemanticOutcome::Unsupported,
            };
        }
        // Fallback: compute molar mass of formula
        doc.set_formula(&formula_owned);
        return if doc.formula_result.is_ok() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "balance") || verb_eq(verb, "balancer") {
        if args.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        return match doc.balance_reaction(args) {
            Ok(_) => SemanticOutcome::Ok,
            Err(_) => SemanticOutcome::Unsupported,
        };
    }

    if verb_eq(verb, "orbit") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_orbit();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "on") || a == "1" {
            if !doc.orbit_anim {
                doc.toggle_orbit();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "off") || a == "0" {
            if doc.orbit_anim {
                doc.toggle_orbit();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "step") {
            doc.step_orbit();
            doc.status = format!("Bohr orbit angle: {} deg", doc.orbit_phase_deg);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "quiz") {
        let (sub, rest) = parse_command_line(args);
        if sub.is_empty() || verb_eq(sub, "toggle") {
            doc.toggle_quiz();
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "on") || verb_eq(sub, "start") {
            if !doc.quiz.active {
                doc.toggle_quiz();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "off") || verb_eq(sub, "exit") {
            if doc.quiz.active {
                doc.toggle_quiz();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "next") {
            doc.next_quiz_question();
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "answer") {
            let Ok(choice) = rest.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if !(1..=4).contains(&choice) {
                return SemanticOutcome::Unsupported;
            }
            doc.answer_quiz(choice - 1);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "export.csv") {
        if let Err(e) = doc.export_csv_to_fs(fs) {
            doc.status = format!("CSV export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.md") {
        if let Err(e) = doc.export_md_to_fs(fs) {
            doc.status = format!("MD export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.pdf") {
        if let Err(e) = doc.export_pdf_to_fs(fs) {
            doc.status = format!("PDF export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: select prev next search filter group mode temp formula stoich balance orbit quiz export.*",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let el = doc.selected();
        let bal = doc
            .last_balanced
            .as_deref()
            .map(|b| format!(" | Eq: {}", b))
            .unwrap_or_default();
        doc.status = format!(
            "#{} {} ({}) | {}K | {} | {} | {} match(es){}",
            el.z,
            el.symbol,
            el.name_en,
            doc.temp_k,
            doc.color_mode.short_label(),
            doc.formula_summary_line(),
            doc.matching_element_count(),
            bal
        );
        return SemanticOutcome::Ok;
    }

    // Direct element lookup shorthand (`"Fe"`, `"79"`, `"Carbon"`)
    if let Some(el) = find_by_query(raw.trim()) {
        doc.select_z(el.z);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Execute one or more `;`-separated Semantic Control v3 commands on `PeriodicDoc`.
pub fn execute_command(
    doc: &mut PeriodicDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if !trimmed.contains(';') {
        return execute_single_command(doc, fs, trimmed);
    }
    let mut any_ok = false;
    for part in trimmed.split(';') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if execute_single_command(doc, fs, p) == SemanticOutcome::Ok {
            any_ok = true;
        } else {
            return SemanticOutcome::Unsupported;
        }
    }
    if any_ok {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `PeriodicDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut PeriodicDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback.
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_SEARCH => match action {
            SemanticAction::SetValue(val) => {
                doc.set_search(val);
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_ELEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.prev_element();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEXT_ELEM => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.next_element();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_MODE_BASE..NID_MODE_BASE + ColorMode::ALL.len() as u32).contains(&id) => {
            if is_click {
                let idx = (id - NID_MODE_BASE) as usize;
                doc.set_color_mode(ColorMode::ALL[idx]);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_TEMP_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.step_temp(-100);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_temp_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEMP_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.step_temp(100);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_temp_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEMP_SLIDER => match action {
            SemanticAction::SetValue(val) | SemanticAction::Adjust(val) => {
                handle_temp_arg(doc, val)
            }
            SemanticAction::Invoke => {
                doc.set_temp_k(298);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_QUIZ_TOGGLE => {
            if is_toggle {
                doc.toggle_quiz();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_ORBIT_TOGGLE => {
            if is_toggle {
                doc.toggle_orbit();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_CSV => {
            if is_click {
                if let Err(e) = doc.export_csv_to_fs(fs) {
                    doc.status = format!("CSV export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_MD => {
            if is_click {
                if let Err(e) = doc.export_md_to_fs(fs) {
                    doc.status = format!("MD export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_EXPORT_PDF => {
            if is_click {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF export failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CAT_ALL => {
            if is_click {
                doc.set_category_filter(None);
                doc.group_filter = None;
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_CAT_BASE..NID_CAT_BASE + Category::ALL.len() as u32).contains(&id) => {
            if is_click {
                let idx = (id - NID_CAT_BASE) as usize;
                doc.set_category_filter(Some(Category::ALL[idx]));
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_TEMP_PRESET_BASE..NID_TEMP_PRESET_BASE + TEMP_PRESETS.len() as u32)
            .contains(&id) =>
        {
            if is_click {
                let idx = (id - NID_TEMP_PRESET_BASE) as usize;
                doc.set_temp_k(TEMP_PRESETS[idx]);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_TABLE_DOC => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_table_scroll(doc, arg),
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FORMULA_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.set_formula(val);
                doc.focus = FocusField::Formula;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Formula;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FORMULA_PRESET_BASE..NID_FORMULA_PRESET_BASE + SAMPLE_FORMULAS.len() as u32)
            .contains(&id) =>
        {
            if is_click {
                let idx = (id - NID_FORMULA_PRESET_BASE) as usize;
                doc.set_formula(SAMPLE_FORMULAS[idx].0);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_FORMULA_CLEAR => {
            if is_click {
                doc.set_formula("");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if (NID_QUICK_ELEM_BASE..NID_QUICK_ELEM_BASE + QUICK_ELEMENT_ZS.len() as u32)
            .contains(&id) =>
        {
            if is_click {
                let idx = (id - NID_QUICK_ELEM_BASE) as usize;
                doc.select_z(QUICK_ELEMENT_ZS[idx]);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_BOHR_PANEL => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_orbit();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_bohr_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ADD_TO_FORMULA if !doc.quiz.active => {
            if is_click {
                doc.append_selected_to_formula();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_START_QUIZ if !doc.quiz.active => {
            if is_click {
                doc.toggle_quiz();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        id if doc.quiz.active && (NID_QUIZ_OPT_BASE..NID_QUIZ_OPT_BASE + 4).contains(&id) => {
            if is_click {
                let idx = (id - NID_QUIZ_OPT_BASE) as usize;
                doc.answer_quiz(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_QUIZ_NEXT if doc.quiz.active => {
            if is_click {
                doc.next_quiz_question();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_QUIZ_EXIT if doc.quiz.active => {
            if is_click {
                doc.toggle_quiz();
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        NID_CALC_SUMMARY | NID_INSPECTOR_PANEL | NID_QUIZ_PROMPT | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
