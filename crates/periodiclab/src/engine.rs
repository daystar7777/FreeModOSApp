//! PeriodicLab — Application State, Element Selection, Temperature Simulation,
//! and Built-in Element Quiz Engine (`#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String};
use app_semantic::SemanticLogger;
use studio_io::FsBackend;

use crate::elements::{
    by_z, find_by_query, fmt_milli, matches_search, Category, ColorMode, Element, Phase, ELEMENTS,
};
use crate::export;
use crate::formula::{balance_equation, parse_formula, FormulaResult};

pub const MIN_TEMP_K: i32 = 0;
pub const MAX_TEMP_K: i32 = 4000;
pub const DEFAULT_TEMP_K: i32 = 298;
pub const TEMP_PRESETS: [i32; 4] = [77, 298, 1000, 3000];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Search,
    Formula,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuizKind {
    SymbolToName,
    NameToSymbol,
    NumberToElement,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuizQuestion {
    pub kind: QuizKind,
    pub target_z: u8,
    pub prompt: String,
    pub options: [String; 4],
    pub option_zs: [u8; 4],
    pub correct_idx: usize,
}

#[derive(Debug, Clone)]
pub struct QuizState {
    pub active: bool,
    pub score: u32,
    pub attempts: u32,
    pub streak: u32,
    pub best_streak: u32,
    pub question_num: u32,
    rng_state: u64,
    pub current: QuizQuestion,
    pub answered: Option<usize>,
}

/// Curated pool of well-known & curriculum elements for engaging quiz questions.
const QUIZ_POOL: [u8; 48] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 24, 25, 26, 27, 28,
    29, 30, 33, 35, 36, 47, 50, 53, 54, 55, 56, 74, 78, 79, 80, 82, 86, 88, 92, 94, 99, 118,
];

impl QuizState {
    pub fn new() -> Self {
        let mut s = Self {
            active: false,
            score: 0,
            attempts: 0,
            streak: 0,
            best_streak: 0,
            question_num: 0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
            current: QuizQuestion {
                kind: QuizKind::SymbolToName,
                target_z: 79,
                prompt: String::new(),
                options: [String::new(), String::new(), String::new(), String::new()],
                option_zs: [79, 47, 29, 80],
                correct_idx: 0,
            },
            answered: None,
        };
        s.next_question();
        s
    }

    fn next_rand(&mut self) -> u64 {
        // Pure-integer SplitMix64 step
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn next_question(&mut self) {
        self.question_num = self.question_num.saturating_add(1);
        self.answered = None;

        let kind = match self.question_num % 3 {
            1 => QuizKind::SymbolToName,
            2 => QuizKind::NameToSymbol,
            _ => QuizKind::NumberToElement,
        };

        let target_idx = (self.next_rand() as usize) % QUIZ_POOL.len();
        let target_z = QUIZ_POOL[target_idx];
        let target = by_z(target_z).unwrap_or(&ELEMENTS[5]);

        // Pick 3 unique distractors from the pool (preferring same category or close Z)
        let mut chosen_zs: [u8; 4] = [target_z, 0, 0, 0];
        let mut filled = 1usize;
        let mut guard = 0usize;
        while filled < 4 && guard < 256 {
            guard += 1;
            let cand_z = QUIZ_POOL[(self.next_rand() as usize) % QUIZ_POOL.len()];
            if chosen_zs[..filled].contains(&cand_z) {
                continue;
            }
            // Prefer plausible distractors on first passes
            if guard < 40 {
                let cand = by_z(cand_z).unwrap_or(&ELEMENTS[0]);
                let close_z = cand_z.abs_diff(target_z) <= 18;
                if cand.category != target.category && !close_z {
                    continue;
                }
            }
            chosen_zs[filled] = cand_z;
            filled += 1;
        }
        // Fallback fill if ever needed
        for &cand_z in &QUIZ_POOL {
            if filled >= 4 {
                break;
            }
            if !chosen_zs[..filled].contains(&cand_z) {
                chosen_zs[filled] = cand_z;
                filled += 1;
            }
        }

        // Fisher-Yates shuffle of the 4 options
        for i in (1..4).rev() {
            let j = (self.next_rand() as usize) % (i + 1);
            chosen_zs.swap(i, j);
        }
        let correct_idx = chosen_zs
            .iter()
            .position(|&z| z == target_z)
            .unwrap_or(0);

        let prompt = match kind {
            QuizKind::SymbolToName => {
                format!("Which element has symbol '{}'?", target.symbol)
            }
            QuizKind::NameToSymbol => {
                format!("Symbol for {} ({})?", target.name_en, target.name_ko)
            }
            QuizKind::NumberToElement => {
                format!("Which element is Atomic #{}?", target.z)
            }
        };

        let mut options: [String; 4] = [String::new(), String::new(), String::new(), String::new()];
        for (i, &oz) in chosen_zs.iter().enumerate() {
            let el = by_z(oz).unwrap_or(&ELEMENTS[0]);
            options[i] = match kind {
                QuizKind::SymbolToName => format!("{} ({})", el.name_en, el.name_ko),
                QuizKind::NameToSymbol => format!("{}  (#{} · {})", el.symbol, el.z, el.category.short_label()),
                QuizKind::NumberToElement => format!("{} · {} ({})", el.symbol, el.name_en, el.name_ko),
            };
        }

        self.current = QuizQuestion {
            kind,
            target_z,
            prompt,
            options,
            option_zs: chosen_zs,
            correct_idx,
        };
    }

    /// Submit an answer choice `0..4`. Returns `Some(is_correct)` if newly answered.
    pub fn answer(&mut self, choice_idx: usize) -> Option<bool> {
        if choice_idx >= 4 || self.answered.is_some() {
            return None;
        }
        self.answered = Some(choice_idx);
        self.attempts = self.attempts.saturating_add(1);
        let correct = choice_idx == self.current.correct_idx;
        if correct {
            self.score = self.score.saturating_add(1);
            self.streak = self.streak.saturating_add(1);
            if self.streak > self.best_streak {
                self.best_streak = self.streak;
            }
        } else {
            self.streak = 0;
        }
        Some(correct)
    }
}

pub struct PeriodicDoc {
    pub selected_z: u8,
    pub color_mode: ColorMode,
    pub category_filter: Option<Category>,
    pub group_filter: Option<u8>,
    pub temp_k: i32,
    pub search: String,
    pub formula_input: String,
    pub formula_result: Result<FormulaResult, String>,
    pub last_balanced: Option<String>,
    pub focus: FocusField,
    pub orbit_anim: bool,
    pub orbit_phase_deg: i32,
    pub quiz: QuizState,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl PeriodicDoc {
    pub fn new() -> Self {
        let default_formula = String::from("C6H12O6");
        let formula_result = parse_formula(&default_formula);
        Self {
            selected_z: 6, // Carbon (6 C) on launch
            color_mode: ColorMode::Family,
            category_filter: None,
            group_filter: None,
            temp_k: DEFAULT_TEMP_K,
            search: String::new(),
            formula_input: default_formula,
            formula_result,
            last_balanced: None,
            focus: FocusField::None,
            orbit_anim: false,
            orbit_phase_deg: 0,
            quiz: QuizState::new(),
            status: String::from(
                "Ready · Carbon (6 C) · C6H12O6 = 180.156 g/mol · Click any element or edit formula",
            ),
            sem_log: SemanticLogger::new("periodiclab"),
        }
    }

    pub fn selected(&self) -> &'static Element {
        by_z(self.selected_z).unwrap_or(&ELEMENTS[5])
    }

    pub fn select_z(&mut self, z: u8) {
        if let Some(el) = by_z(z) {
            self.selected_z = el.z;
            let ph = el.phase_at(self.temp_k);
            self.status = format!(
                "#{} {} · {} ({}) · {} u · {} @ {} K · Shells {}",
                el.z,
                el.symbol,
                el.name_en,
                el.name_ko,
                fmt_milli(el.mass_milli as u64),
                ph.name(),
                self.temp_k,
                el.shells_string()
            );
        }
    }

    pub fn element_highlighted(&self, el: &Element) -> bool {
        let cat_ok = self.category_filter.map_or(true, |c| el.category == c);
        let group_ok = self.group_filter.map_or(true, |g| el.group == g);
        let search_ok = matches_search(el, &self.search);
        cat_ok && group_ok && search_ok
    }

    pub fn prev_element(&mut self) {
        let mut z = self.selected_z;
        for _ in 0..118 {
            z = if z <= 1 { 118 } else { z - 1 };
            if let Some(el) = by_z(z) {
                if self.element_highlighted(el) {
                    self.select_z(z);
                    return;
                }
            }
        }
        self.select_z(if self.selected_z <= 1 { 118 } else { self.selected_z - 1 });
    }

    pub fn next_element(&mut self) {
        let mut z = self.selected_z;
        for _ in 0..118 {
            z = if z >= 118 { 1 } else { z + 1 };
            if let Some(el) = by_z(z) {
                if self.element_highlighted(el) {
                    self.select_z(z);
                    return;
                }
            }
        }
        self.select_z(if self.selected_z >= 118 { 1 } else { self.selected_z + 1 });
    }

    pub fn set_color_mode(&mut self, mode: ColorMode) {
        self.color_mode = mode;
        self.status = format!("Color Map: {} (Temp: {} K)", mode.name(), self.temp_k);
    }

    pub fn set_group_filter(&mut self, group: Option<u8>) {
        self.group_filter = group.filter(|&g| (1..=18).contains(&g));
        match self.group_filter {
            None => {
                self.status = String::from("Group filter: All groups (1-18)");
            }
            Some(g) => {
                let count = ELEMENTS.iter().filter(|e| e.group == g).count();
                if self.selected().group != g {
                    if let Some(first) = ELEMENTS.iter().find(|e| e.group == g) {
                        self.selected_z = first.z;
                    }
                }
                self.status = format!("Group {}: {} elements", g, count);
            }
        }
    }

    pub fn balance_reaction(&mut self, eq: &str) -> Result<String, String> {
        match balance_equation(eq) {
            Ok(bal) => {
                self.last_balanced = Some(bal.formatted.clone());
                self.status = format!("Balanced: {}", bal.formatted);
                Ok(bal.formatted)
            }
            Err(err) => {
                self.status = format!("Balance error: {}", err);
                Err(err)
            }
        }
    }

    pub fn compute_stoich_grams(&mut self, formula: &str, grams_milli: u64) -> Result<u64, String> {
        self.set_formula(formula);
        let res = self.formula_result.clone()?;
        let moles_milli = ((grams_milli as u128 * 1000 + (res.total_milli as u128 / 2))
            / (res.total_milli as u128)) as u64;
        self.status = format!(
            "Stoich: {} g {} = {} mol ({})",
            fmt_milli(grams_milli),
            res.formula,
            fmt_milli(moles_milli),
            res.molar_mass_str()
        );
        Ok(moles_milli)
    }

    pub fn compute_stoich_moles(&mut self, formula: &str, moles_milli: u64) -> Result<u64, String> {
        self.set_formula(formula);
        let res = self.formula_result.clone()?;
        let grams_milli = ((moles_milli as u128 * res.total_milli as u128 + 500) / 1000) as u64;
        self.status = format!(
            "Stoich: {} mol {} = {} g ({})",
            fmt_milli(moles_milli),
            res.formula,
            fmt_milli(grams_milli),
            res.molar_mass_str()
        );
        Ok(grams_milli)
    }

    pub fn set_category_filter(&mut self, cat: Option<Category>) {
        self.category_filter = cat;
        match cat {
            None => {
                self.status = String::from("Filter: All 118 Elements");
            }
            Some(c) => {
                let count = ELEMENTS.iter().filter(|e| e.category == c).count();
                if self.selected().category != c {
                    if let Some(first) = ELEMENTS.iter().find(|e| e.category == c) {
                        self.selected_z = first.z;
                    }
                }
                self.status = format!("Filter: {} ({} elements)", c.name(), count);
            }
        }
    }

    pub fn set_temp_k(&mut self, t: i32) {
        self.temp_k = t.clamp(MIN_TEMP_K, MAX_TEMP_K);
        let (s, l, g, u) = self.phase_counts();
        let el = self.selected();
        self.status = format!(
            "Temp: {} K · {} is {} · Table: {} Solid, {} Liquid, {} Gas, {} Unk",
            self.temp_k,
            el.symbol,
            el.phase_at(self.temp_k).name(),
            s,
            l,
            g,
            u
        );
    }

    pub fn step_temp(&mut self, delta: i32) {
        let next = self.temp_k.saturating_add(delta);
        self.set_temp_k(next);
    }

    pub fn phase_counts(&self) -> (u8, u8, u8, u8) {
        let (mut s, mut l, mut g, mut u) = (0u8, 0u8, 0u8, 0u8);
        for el in &ELEMENTS {
            match el.phase_at(self.temp_k) {
                Phase::Solid => s += 1,
                Phase::Liquid => l += 1,
                Phase::Gas => g += 1,
                Phase::Unknown => u += 1,
            }
        }
        (s, l, g, u)
    }

    pub fn set_search(&mut self, q: &str) {
        self.search.clear();
        for ch in q.chars().take(32) {
            self.search.push(ch);
        }
        if self.search.trim().is_empty() {
            self.status = String::from("Search cleared · showing all 118 elements");
        } else if let Some(el) = find_by_query(&self.search) {
            self.selected_z = el.z;
            let cnt = ELEMENTS.iter().filter(|e| matches_search(e, &self.search)).count();
            self.status = format!(
                "Search '{}': {} match(es) · selected #{} {} ({})",
                self.search.trim(),
                cnt,
                el.z,
                el.symbol,
                el.name_en
            );
        } else {
            self.status = format!("Search '{}': 0 matches", self.search.trim());
        }
    }

    pub fn set_formula(&mut self, formula: &str) {
        self.formula_input.clear();
        for ch in formula.chars().take(48) {
            self.formula_input.push(ch);
        }
        self.recompute_formula();
    }

    pub fn recompute_formula(&mut self) {
        self.formula_result = parse_formula(&self.formula_input);
        match &self.formula_result {
            Ok(res) => {
                self.status = format!(
                    "{} = {} ({} atoms) · {}",
                    res.formula,
                    res.molar_mass_str(),
                    res.total_atoms,
                    res.composition_summary()
                );
            }
            Err(err) => {
                self.status = format!("Formula error: {err}");
            }
        }
    }

    pub fn append_selected_to_formula(&mut self) {
        let sym = self.selected().symbol;
        if self.formula_input.len() + sym.len() <= 48 {
            self.formula_input.push_str(sym);
            self.recompute_formula();
        }
    }

    pub fn toggle_quiz(&mut self) {
        self.quiz.active = !self.quiz.active;
        if self.quiz.active {
            if self.quiz.answered.is_some() {
                self.quiz.next_question();
            }
            self.status = format!(
                "Quiz Mode ON · Q{}: {}",
                self.quiz.question_num, self.quiz.current.prompt
            );
        } else {
            self.status = format!(
                "Quiz Mode OFF · Final Score {}/{} (Best Streak {})",
                self.quiz.score, self.quiz.attempts, self.quiz.best_streak
            );
        }
    }

    pub fn answer_quiz(&mut self, option_idx: usize) {
        if !self.quiz.active {
            self.quiz.active = true;
        }
        if let Some(correct) = self.quiz.answer(option_idx) {
            let target_z = self.quiz.current.target_z;
            self.selected_z = target_z;
            let el = by_z(target_z).unwrap_or(&ELEMENTS[0]);
            if correct {
                self.status = format!(
                    "Correct! #{} {} ({}) · Score {}/{} · Streak {}",
                    el.z, el.symbol, el.name_en, self.quiz.score, self.quiz.attempts, self.quiz.streak
                );
            } else {
                self.status = format!(
                    "Incorrect — Answer: #{} {} ({}) · Score {}/{}",
                    el.z, el.symbol, el.name_en, self.quiz.score, self.quiz.attempts
                );
            }
        }
    }

    pub fn next_quiz_question(&mut self) {
        if !self.quiz.active {
            self.quiz.active = true;
        }
        self.quiz.next_question();
        self.status = format!(
            "Quiz Q{}: {}",
            self.quiz.question_num, self.quiz.current.prompt
        );
    }

    pub fn toggle_orbit(&mut self) {
        self.orbit_anim = !self.orbit_anim;
        self.status = if self.orbit_anim {
            String::from("Bohr Orbital Animation: ON")
        } else {
            String::from("Bohr Orbital Animation: PAUSED")
        };
    }

    pub fn step_orbit(&mut self) {
        self.orbit_phase_deg = (self.orbit_phase_deg + 4) % 360;
    }

    /// Execute direct semantic commands on the Periodic Table document node (`NID_TABLE_DOC`).
    /// Examples: `"select Fe"`, `"select 79"`, `"select 탄소"`, `"mode phase"`, `"temp 1000"`,
    /// `"formula H2SO4"`, `"filter halogen"`, `"quiz on"`. Supports `;`-separated batches.
    #[cfg_attr(target_os = "none", allow(dead_code))]
    pub fn exec_table_command(&mut self, cmd_str: &str) -> bool {
        let mut any_ok = false;
        for raw_part in cmd_str.split(';') {
            let part = raw_part.trim();
            if part.is_empty() {
                continue;
            }
            let mut it = part.splitn(2, char::is_whitespace);
            let verb = it.next().unwrap_or("").to_ascii_lowercase();
            let arg = it.next().unwrap_or("").trim();

            match verb.as_str() {
                "select" | "elem" | "element" | "z" => {
                    if let Some(el) = find_by_query(arg) {
                        self.select_z(el.z);
                        any_ok = true;
                    }
                }
                "mode" | "colormap" => {
                    let al = arg.to_ascii_lowercase();
                    let m = match al.as_str() {
                        "family" | "category" => Some(ColorMode::Family),
                        "phase" | "state" | "temp" => Some(ColorMode::Phase),
                        "eneg" | "electronegativity" | "en" => Some(ColorMode::Electronegativity),
                        "radius" | "size" => Some(ColorMode::Radius),
                        _ => None,
                    };
                    if let Some(mode) = m {
                        self.set_color_mode(mode);
                        any_ok = true;
                    }
                }
                "temp" | "temperature" => {
                    let clean = arg.trim_end_matches(|c: char| c == 'K' || c == 'k' || c == ' ');
                    if let Ok(t) = clean.parse::<i32>() {
                        self.set_temp_k(t);
                        any_ok = true;
                    }
                }
                "formula" | "calc" | "molar" => {
                    if !arg.is_empty() {
                        self.set_formula(arg);
                        any_ok = true;
                    }
                }
                "filter" | "family" => {
                    let al = arg.to_ascii_lowercase();
                    if al == "all" || al == "none" || al.is_empty() {
                        self.set_category_filter(None);
                        any_ok = true;
                    } else if let Some(cat) = Category::ALL.iter().copied().find(|c| {
                        c.name().to_ascii_lowercase().contains(&al)
                            || c.short_label().to_ascii_lowercase().contains(&al)
                    }) {
                        self.set_category_filter(Some(cat));
                        any_ok = true;
                    }
                }
                "quiz" => {
                    let al = arg.to_ascii_lowercase();
                    if al == "on" || al == "start" {
                        if !self.quiz.active {
                            self.toggle_quiz();
                        }
                        any_ok = true;
                    } else if al == "off" || al == "exit" {
                        if self.quiz.active {
                            self.toggle_quiz();
                        }
                        any_ok = true;
                    } else if al == "next" {
                        self.next_quiz_question();
                        any_ok = true;
                    }
                }
                _ => {
                    // Direct element lookup shorthand (`"Fe"`, `"79"`, `"Carbon"`)
                    if let Some(el) = find_by_query(part) {
                        self.select_z(el.z);
                        any_ok = true;
                    }
                }
            }
        }
        any_ok
    }

    pub fn export_csv_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let csv = export::render_periodic_csv(self.temp_k);
        fs.write_file(export::CSV_PATH, csv.as_bytes())?;
        self.status = format!("Exported 118 elements CSV -> {} ({} B)", export::CSV_PATH, csv.len());
        Ok(String::from(export::CSV_PATH))
    }

    pub fn export_md_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let md = export::render_stoichiometry_md(self);
        fs.write_file(export::MD_PATH, md.as_bytes())?;
        self.status = format!("Exported Stoichiometry MD -> {} ({} B)", export::MD_PATH, md.len());
        Ok(String::from(export::MD_PATH))
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let pdf = export::render_study_sheet_pdf(self);
        fs.write_file(export::PDF_PATH, &pdf)?;
        self.status = format!(
            "Exported A4 Study Sheet PDF -> {} ({} B)",
            export::PDF_PATH,
            pdf.len()
        );
        Ok(String::from(export::PDF_PATH))
    }

    pub fn matching_element_count(&self) -> usize {
        ELEMENTS
            .iter()
            .filter(|e| self.element_highlighted(e))
            .count()
    }

    /// Return constituent components of the current valid formula, if any.
    pub fn formula_summary_line(&self) -> String {
        match &self.formula_result {
            Ok(res) => format!("{} | {}", res.molar_mass_str(), res.composition_summary()),
            Err(e) => format!("Error: {e}"),
        }
    }
}
