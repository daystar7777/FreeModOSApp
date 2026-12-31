//! GraphLab — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! interactive graphing calculator & calculus studio (pure Q16.16 integer math).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod calculus;
mod export;
mod expr;
mod fixed;
mod layout;
mod model;
mod plot;
mod semantic;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = model::GraphDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;
    use alloc::format;
    use alloc::string::String;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
        NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{decode_image, FsBackend, MemoryFs};

    use crate::calculus::{
        definite_integral, find_extrema, find_intersections, find_roots, numerical_derivative,
        PointKind,
    };
    use crate::expr::{parse_expr, EvalEnv};
    use crate::fixed::{
        fmt_q16, fmt_q16_compact, from_centi, from_int, from_milli, parse_q16, q_abs, q_cos,
        q_div, q_exp, q_floor, q_ln, q_mul, q_pow, q_sin, q_sqrt, q_tan, E_CONST, HALF, HALF_PI,
        LN2, ONE, PI, Q16, TWO_PI,
    };
    use crate::layout::{PLOT_H, PLOT_W, WIN_H, WIN_W};
    use crate::model::{
        CoordMode, GraphDocument, DEFAULT_PROJECT_PATH, EXPORT_PDF_PATH, EXPORT_PNG_PATH,
        EXPORT_SVG_PATH, MAX_UNDO,
    };
    use crate::plot::{plot_fingerprint, px_to_world, render_plot_rgba, world_to_px};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_CANVAS,
        NID_EXPORT_PDF, NID_EXPORT_PNG, NID_EXPORT_SVG, NID_EXPR_INPUT_BASE, NID_EXPR_VIS_BASE,
        NID_GRID, NID_INTEGRAL, NID_INT_BOUNDS, NID_LOAD, NID_MODE_POLAR, NID_PAN_RIGHT,
        NID_PARAM_INC_BASE, NID_PARAM_VAL_BASE, NID_PRESET_BASE, NID_REDO, NID_SAVE, NID_TANGENT,
        NID_TRACE_VAL, NID_UNDO, NID_ZOOM_IN,
    };

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => return Err(format!("bad escape {:?} at {}", other, self.i)),
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    fn assert_q16_near(actual: Q16, expected: Q16, tol: Q16, label: &str) {
        let diff = (actual - expected).abs();
        assert!(
            diff <= tol,
            "{label}: expected {} ({expected}), got {} ({actual}), diff={diff} > tol={tol}",
            fmt_q16(expected, 4),
            fmt_q16(actual, 4)
        );
    }

    #[test]
    fn q16_trig_exp_ln_sqrt_pow_accuracy_and_safety() {
        // sin & cos exact key angles (tolerance <= 16 LSB = 0.00025)
        assert_q16_near(q_sin(0), 0, 2, "sin(0)");
        assert_q16_near(q_sin(HALF_PI), ONE, 4, "sin(pi/2)");
        assert_q16_near(q_sin(PI), 0, 8, "sin(pi)");
        assert_q16_near(q_sin(-HALF_PI), -ONE, 4, "sin(-pi/2)");
        assert_q16_near(q_sin(PI / 6), HALF, 8, "sin(pi/6)");
        assert_q16_near(q_cos(0), ONE, 2, "cos(0)");
        assert_q16_near(q_cos(HALF_PI), 0, 8, "cos(pi/2)");
        assert_q16_near(q_cos(PI), -ONE, 4, "cos(pi)");
        assert_q16_near(q_cos(PI / 3), HALF, 10, "cos(pi/3)");
        // Large angle range reduction: sin(10*pi + pi/6) == 0.5
        assert_q16_near(q_sin(5 * TWO_PI + PI / 6), HALF, 32, "sin(10pi + pi/6)");

        // tan & vertical asymptote guard
        assert_q16_near(q_tan(PI / 4).unwrap(), ONE, 16, "tan(pi/4)");
        assert!(q_tan(HALF_PI).is_none(), "tan(pi/2) must safely return None");

        // exp & ln
        assert_q16_near(q_exp(0).unwrap(), ONE, 2, "exp(0)");
        assert_q16_near(q_exp(ONE).unwrap(), E_CONST, 16, "exp(1)");
        assert_q16_near(q_exp(LN2).unwrap(), 2 * ONE, 16, "exp(ln2)");
        assert_q16_near(q_exp(-ONE).unwrap(), from_milli(368), 32, "exp(-1)");
        assert!(q_exp(25 * ONE).is_none(), "exp overflow must return None");
        assert_eq!(q_exp(-25 * ONE), Some(0));

        assert_q16_near(q_ln(ONE).unwrap(), 0, 2, "ln(1)");
        assert_q16_near(q_ln(2 * ONE).unwrap(), LN2, 12, "ln(2)");
        assert_q16_near(q_ln(E_CONST).unwrap(), ONE, 16, "ln(e)");
        assert_q16_near(q_ln(HALF).unwrap(), -LN2, 12, "ln(0.5)");
        assert!(q_ln(0).is_none() && q_ln(-ONE).is_none(), "ln(<=0) must return None");

        // sqrt, abs, floor, pow, div-by-zero
        assert_q16_near(q_sqrt(from_int(9)).unwrap(), from_int(3), 2, "sqrt(9)");
        assert_q16_near(q_sqrt(from_int(2)).unwrap(), from_milli(1414), 32, "sqrt(2)");
        assert!(q_sqrt(-ONE).is_none());
        assert_eq!(q_abs(-from_int(7)), from_int(7));
        assert_eq!(q_floor(from_centi(275)), from_int(2));
        assert_eq!(q_floor(from_centi(-125)), from_int(-2));
        assert_eq!(q_pow(-from_int(2), from_int(3)), Some(-from_int(8)));
        assert_eq!(q_pow(-from_int(2), from_int(2)), Some(from_int(4)));
        assert_q16_near(q_pow(from_int(9), HALF).unwrap(), from_int(3), 32, "9^0.5");
        assert!(q_div(ONE, 0).is_none(), "div by zero must return None");

        // Parse & format helpers
        assert_eq!(parse_q16("3.14"), Some(from_centi(314)));
        assert_eq!(parse_q16("-0.25"), Some(-ONE / 4));
        assert_eq!(parse_q16("pi"), Some(PI));
        assert_eq!(fmt_q16(from_centi(-125), 2), "-1.25");
        assert_eq!(fmt_q16_compact(from_int(2)), "2");
        assert_eq!(fmt_q16_compact(from_centi(250)), "2.5");
    }

    #[test]
    fn expr_parser_precedence_functions_implicit_mul_and_error_safety() {
        let env = EvalEnv::cartesian(from_int(3), from_int(2), HALF, from_int(1));

        // Precedence: -x^2 = -(3^2) = -9
        let e1 = parse_expr("-x^2").unwrap();
        assert_eq!(e1.eval(env), Some(-from_int(9)));

        // Right-associative power: 2^3^2 = 2^9 = 512
        let e2 = parse_expr("2^3^2").unwrap();
        assert_eq!(e2.eval(env), Some(from_int(512)));

        // Negative exponent: 2^-3 = 0.125
        let e3 = parse_expr("2^-3").unwrap();
        assert_eq!(e3.eval(env), Some(ONE / 8));

        // Implicit multiplication & variables: a*sin(b*x) vs 2x + c
        let e4 = parse_expr("2x + c").unwrap();
        assert_eq!(e4.eval(env), Some(from_int(7)));

        let e5 = parse_expr("y = abs(-4) + floor(2.9) + sqrt(16) + ln(e)").unwrap();
        assert_q16_near(e5.eval(env).unwrap(), from_int(11), 32, "combined funcs");

        // Division by zero & domain gaps evaluate cleanly to None without panic
        let e_div0 = parse_expr("1 / (x - 3)").unwrap();
        assert!(e_div0.eval(env).is_none());
        let e_bad_sqrt = parse_expr("sqrt(-x)").unwrap();
        assert!(e_bad_sqrt.eval(env).is_none());

        // Syntax errors never panic
        assert!(parse_expr("").is_err());
        assert!(parse_expr("sin(x").is_err());
        assert!(parse_expr("(x + 1))").is_err());
        assert!(parse_expr("2 + * 3").is_err());
        assert!(parse_expr("foobar(x)").is_err());
        assert!(parse_expr("((((((((((((((((((((((((((((((((((((((((((((x))))))))))))))))))))))))))))))))))))))))))))").is_err());
    }

    #[test]
    fn calculus_engine_matches_known_analytic_values() {
        // 1. Definite integral: ∫_0^pi sin(x) dx = 2.000
        let f_sin = parse_expr("sin(x)").unwrap();
        let area = definite_integral(&f_sin, 0, PI, ONE, ONE, ONE, false).unwrap();
        assert_q16_near(area, from_int(2), 160, "int_0^pi sin(x) dx == 2.0");

        // 2. Definite integral: ∫_0^2 x^2 dx = 8/3 = 2.6667
        let f_sq = parse_expr("x^2").unwrap();
        let area_sq = definite_integral(&f_sq, 0, from_int(2), ONE, ONE, ONE, false).unwrap();
        assert_q16_near(area_sq, from_milli(2667), 160, "int_0^2 x^2 dx == 8/3");

        // 3. Numerical derivatives: d/dx sin(x) = cos(x), d/dx x^2 = 2x
        assert_q16_near(
            numerical_derivative(&f_sin, 0, ONE, ONE, ONE).unwrap(),
            ONE,
            128,
            "d/dx sin(0) == 1",
        );
        assert_q16_near(
            numerical_derivative(&f_sin, PI / 3, ONE, ONE, ONE).unwrap(),
            HALF,
            256,
            "d/dx sin(pi/3) == 0.5",
        );
        assert_q16_near(
            numerical_derivative(&f_sq, from_int(3), ONE, ONE, ONE).unwrap(),
            from_int(6),
            256,
            "d/dx (x^2) at 3 == 6",
        );

        // 4. Root finding: 0.25*x^2 - 1 has exact roots at x = -2 and x = +2
        let f_para = parse_expr("0.25*x^2 - 1").unwrap();
        let roots = find_roots(&f_para, from_int(-4), from_int(4), from_int(6), ONE, ONE, ONE);
        assert_eq!(roots.len(), 2, "expected 2 roots for 0.25*x^2 - 1");
        assert_q16_near(roots[0].x, from_int(-2), 128, "root -2");
        assert_q16_near(roots[1].x, from_int(2), 128, "root +2");

        // 5. Extrema: 0.25*x^2 - 1 has local min at (0, -1); sin(x) has max at pi/2 and min at -pi/2
        let ext = find_extrema(&f_para, from_int(-4), from_int(4), from_int(6), ONE, ONE, ONE);
        assert_eq!(ext.len(), 1);
        assert_eq!(ext[0].kind, PointKind::LocalMin);
        assert_q16_near(ext[0].x, 0, 64, "parabola min x");
        assert_q16_near(ext[0].y, -ONE, 64, "parabola min y");

        let sin_ext = find_extrema(&f_sin, -PI, PI, from_int(4), ONE, ONE, ONE);
        assert_eq!(sin_ext.len(), 2);
        assert_eq!(sin_ext[0].kind, PointKind::LocalMin);
        assert_q16_near(sin_ext[0].x, -HALF_PI, 128, "sin min x");
        assert_eq!(sin_ext[1].kind, PointKind::LocalMax);
        assert_q16_near(sin_ext[1].x, HALF_PI, 128, "sin max x");

        // 6. Intersections: sin(x) and 0.25*x^2 - 1 intersect twice in [-4, 4]
        let isects = find_intersections(
            &f_sin,
            &f_para,
            from_int(-4),
            from_int(4),
            from_int(6),
            ONE,
            ONE,
            ONE,
        );
        assert_eq!(isects.len(), 2, "expected 2 intersections for sin(x) & 0.25x^2-1");
        for pt in &isects {
            let env = EvalEnv::cartesian(pt.x, ONE, ONE, ONE);
            let y1 = f_sin.eval(env).unwrap();
            let y2 = f_para.eval(env).unwrap();
            assert_q16_near(y1, y2, 320, "intersection residual");
        }

        // 7. Asymptote safety: 1/x has NO roots and NO extrema on [-4, 4]
        let f_inv = parse_expr("1/x").unwrap();
        assert!(find_roots(&f_inv, from_int(-4), from_int(4), from_int(6), ONE, ONE, ONE).is_empty());
        assert!(find_extrema(&f_inv, from_int(-4), from_int(4), from_int(6), ONE, ONE, ONE).is_empty());
    }

    #[test]
    fn showcase_defaults_polar_mode_and_undo_redo_work() {
        let mut doc = GraphDocument::new();
        assert_eq!(doc.mode, CoordMode::Cartesian);
        assert_eq!(doc.slots[0].text, "a*sin(b*x)");
        assert_eq!(doc.slots[1].text, "0.25*x^2 - c");
        assert_eq!(doc.slots[2].text, "cos(x) + 0.5*x");
        assert!(doc.slots[0].visible && doc.slots[1].visible && doc.slots[2].visible);
        assert!(doc.show_tangent && doc.show_integral && doc.show_points);

        // Showcase integral on [0, 3.14] for 1.0*sin(1.0*x) ≈ 2.000
        assert_q16_near(doc.analysis.integral.unwrap(), from_int(2), 200, "showcase integral");
        assert!(doc.analysis.roots.len() >= 3);
        assert!(doc.analysis.extrema.len() >= 2);
        assert_eq!(doc.analysis.intersections.len(), 2);

        // Switch to Polar Rose preset (index 2): r = 2*cos(3t)
        // Polar area on [0, pi]: 0.5 * ∫_0^pi 4*cos^2(3t) dt = pi ≈ 3.1416
        doc.load_preset(2);
        assert_eq!(doc.mode, CoordMode::Polar);
        assert_q16_near(doc.analysis.integral.unwrap(), PI, 400, "polar rose area == pi");
        let polar_img = render_plot_rgba(&doc, PLOT_W, PLOT_H, true);
        assert_eq!((polar_img.width, polar_img.height), (PLOT_W, PLOT_H));

        // 24-level Undo/Redo ring test
        for k in 0..(MAX_UNDO + 4) {
            doc.set_param(0, from_centi(-200 + (k as i64) * 15), true);
        }
        let mut undone = 0;
        while doc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO);
        assert!(doc.redo());
    }

    #[test]
    fn exports_svg_png_pdf_and_graph_json_roundtrip_via_memory_fs() {
        let mut doc = GraphDocument::new();
        let mut fs = MemoryFs::new();

        // Plot cache fingerprint determinism & invalidation
        let fp1 = plot_fingerprint(&doc, true, PLOT_W, PLOT_H);
        let fp2 = plot_fingerprint(&doc, true, PLOT_W, PLOT_H);
        assert_eq!(fp1, fp2);
        doc.set_param(0, from_centi(150), true);
        let fp3 = plot_fingerprint(&doc, true, PLOT_W, PLOT_H);
        assert_ne!(fp1, fp3);

        // Coordinate roundtrip
        let (px, py) = world_to_px(ONE, -HALF, doc.x_min, doc.x_max, doc.y_min, doc.y_max, PLOT_W as i32, PLOT_H as i32);
        let (wx, wy) = px_to_world(px, py, doc.x_min, doc.x_max, doc.y_min, doc.y_max, PLOT_W as i32, PLOT_H as i32);
        assert_q16_near(wx, ONE, 2048, "world->px->world x");
        assert_q16_near(wy, -HALF, 2048, "world->px->world y");

        // 1. Vector SVG export
        doc.export_svg_to_fs(&mut fs).unwrap();
        let svg_bytes = fs.read_file(EXPORT_SVG_PATH, 1024 * 1024).unwrap();
        let svg = core::str::from_utf8(&svg_bytes).unwrap();
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("<svg ") && svg.contains("<path ") && svg.contains("<polygon "));
        assert!(svg.contains("<circle "));

        // 2. High-Res PNG export
        doc.export_png_to_fs(&mut fs).unwrap();
        let png_bytes = fs.read_file(EXPORT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        let dec = decode_image(&png_bytes).unwrap();
        assert_eq!((dec.width, dec.height), (960, 540));
        // Ensure multiple distinct colors (not blank)
        let distinct: BTreeSet<u32> = dec.pixels.iter().step_by(31).copied().collect();
        assert!(distinct.len() >= 6, "PNG plot should have rich curve/grid/marker colors");

        // 3. A4 Math Worksheet PDF 1.4 export
        doc.export_pdf_to_fs(&mut fs).unwrap();
        let pdf_bytes = fs.read_file(EXPORT_PDF_PATH, 4 * 1024 * 1024).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
        assert!(pdf_bytes.ends_with(b"%%EOF\n"));
        assert!(pdf_bytes.windows(12).any(|w| w == b"/FlateDecode"));
        assert!(pdf_bytes.windows(6).any(|w| w == b"/Image"));

        // 4. `.graph.json` lossless round-trip
        doc.set_mode(CoordMode::Polar);
        doc.set_expr(3, "2*sin(4*t)");
        doc.save_project_to_fs(&mut fs).unwrap();
        assert!(fs.read_file(DEFAULT_PROJECT_PATH, 65536).is_ok());

        let mut loaded = GraphDocument::new();
        loaded.load_project_from_fs(&fs).unwrap();
        assert_eq!(loaded.mode, CoordMode::Polar);
        assert_eq!(loaded.params[0], from_centi(150));
        assert_eq!(loaded.slots[3].text, "2*sin(4*t)");
        assert!(loaded.slots[3].visible);
    }

    #[test]
    fn semantic_tree_invariants_zero_overlap_and_act_routing() {
        let mut doc = GraphDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(tree.len() <= 96, "semantic tree len {} > 96", tree.len());

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "GraphLab Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let p0 = tree.find(NID_PARAM_VAL_BASE).unwrap();
        assert_eq!(p0.role, Role::Slider);
        assert_ne!(p0.states & CAP_ADJUST, 0);

        let tr = tree.find(NID_TRACE_VAL).unwrap();
        assert_eq!(tr.role, Role::Slider);
        assert_ne!(tr.states & CAP_ADJUST, 0);

        let cv = tree.find(NID_CANVAS).unwrap();
        assert_eq!(cv.role, Role::Canvas);
        assert_ne!(cv.states & CAP_COMMAND, 0);
        assert_ne!(cv.states & CAP_SCROLL, 0);

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(
            (35..=80).contains(&interactive),
            "expected 35..=80 interactive nodes, got {interactive}"
        );

        // Strict pairwise zero-overlap invariant across ALL semantic nodes!
        let nodes = tree.nodes();
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                let a = nodes[i].rect;
                let b = nodes[j].rect;
                let overlap = !a.intersect(b).is_empty();
                assert!(
                    !overlap,
                    "semantic node overlap: {} ('{}', {:?}) vs {} ('{}', {:?})",
                    nodes[i].id, nodes[i].label, a, nodes[j].id, nodes[j].label, b
                );
            }
        }

        // Verify direct SemanticAct mutations & outcomes
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_EXPR_INPUT_BASE, SemanticAction::SetValue("x^2 - 4")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.slots[0].text, "x^2 - 4");
        assert_eq!(doc.analysis.roots.len(), 2);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARAM_VAL_BASE, SemanticAction::SetValue("2.5")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.params[0], from_centi(250));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PARAM_INC_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.params[1], from_centi(125));

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TRACE_VAL, SemanticAction::SetValue("2")),
            SemanticOutcome::Ok
        );
        assert_q16_near(doc.analysis.trace_deriv.unwrap(), from_int(4), 256, "d/dx (x^2-4) at x=2");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_INT_BOUNDS, SemanticAction::SetValue("0,2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.int_a, 0);
        assert_eq!(doc.int_b, from_int(2));

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_GRID, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_grid);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_TANGENT, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_tangent);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_INTEGRAL, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.show_integral);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPR_VIS_BASE + 2, SemanticAction::Toggle), SemanticOutcome::Ok);
        assert!(!doc.slots[2].visible);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PAN_RIGHT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_IN, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MODE_POLAR, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.mode, CoordMode::Polar);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 1, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.preset_idx, Some(1));
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::SetValue("trace:1.5")), SemanticOutcome::Ok);

        // Save, Load & Export actions via semantic bus
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SVG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PDF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke), SemanticOutcome::NotFound);

        // Verify semantic fingerprint changes cleanly
        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(tree.fingerprint(), tree_after.fingerprint());

        // Suppress unused q_mul warning in tests
        assert_eq!(q_mul(ONE, ONE), Some(ONE));
    }

    #[test]
    fn v3_commands_sliders_canvas_scroll_adjust_and_set_value_fallback() {
        let mut doc = GraphDocument::new();
        let mut fs = MemoryFs::new();

        // SetValue fallback on NID_APP_CTL -> Command
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("expr slot=1 text=\"x^3 - 2*x\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.slots[0].text, "x^3 - 2*x");

        // Parameter Slider Adjust (+0.5, dec, min, max) & Trace Slider Adjust
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_VAL_BASE,
                SemanticAction::Adjust("+0.5")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.params[0], from_centi(150));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PARAM_VAL_BASE,
                SemanticAction::Adjust("dec")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.params[0], from_centi(125));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_TRACE_VAL,
                SemanticAction::Adjust("=2.0")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.trace_x, from_int(2));

        // Canvas Scroll, Adjust, Command
        let x_before = doc.x_min;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );
        assert!(doc.x_min > x_before);
        let span_before = doc.x_max - doc.x_min;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CANVAS, SemanticAction::Adjust("in")),
            SemanticOutcome::Ok
        );
        assert!(doc.x_max - doc.x_min < span_before);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CANVAS,
                SemanticAction::Command("zoom reset")
            ),
            SemanticOutcome::Ok
        );

        // Full command suite on NID_APP_CTL
        for cmd in [
            "show slot=3 off",
            "active 2",
            "param b +1.0",
            "trace +0.5",
            "integral a=-1 b=2",
            "mode polar",
            "mode cartesian",
            "preset 1",
            "preset next",
            "pan left",
            "zoom out",
            "zoom fit",
            "view xmin=-4 xmax=4 ymin=-2 ymax=2",
            "grid off",
            "axes off",
            "tangent off",
            "shade off",
            "points off",
            "undo",
            "redo",
            "path /home/custom.graph.json",
            "save",
            "load",
            "export svg",
            "export png",
            "export pdf",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {cmd}"
            );
        }
        assert!(fs.read_file("/home/custom.graph.json", 65536).is_ok());
        assert!(fs.read_file(EXPORT_SVG_PATH, 1024 * 1024).is_ok());
        assert!(fs.read_file(EXPORT_PNG_PATH, 4 * 1024 * 1024).is_ok());
        assert!(fs.read_file(EXPORT_PDF_PATH, 4 * 1024 * 1024).is_ok());

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "expr slot=9 text=x",
            "active 9",
            "param z 1",
            "mode spherical",
            "preset 9",
            "zoom sideways",
            "view xmin=5 xmax=1 ymin=0 ymax=2",
            "export bmp",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command {:?}",
                bad
            );
        }

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_startup_dispatch_bounded_and_redacted() {
        let mut doc = GraphDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty());
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("graphlab");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            31,
            Some(SemanticAction::SetValue("param a 2.5")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.params[0], from_centi(250));
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "GraphLab Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = GraphDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be strictly valid JSON");
        assert!(json.contains("\"app_id\":\"graphlab\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_doc)"
        );
    }

    #[test]
    fn all_four_presets_asymptote_safety_and_light_theme_render_cleanly() {
        let mut doc = GraphDocument::new();
        for idx in 0..4 {
            doc.load_preset(idx);
            assert_eq!(doc.preset_idx, Some(idx));
            let dark_img = render_plot_rgba(&doc, PLOT_W, PLOT_H, true);
            let light_img = render_plot_rgba(&doc, PLOT_W, PLOT_H, false);
            assert_eq!((dark_img.width, dark_img.height), (PLOT_W, PLOT_H));
            assert_ne!(dark_img.pixels[0], light_img.pixels[0]);
            let tree = build_semantic_tree(&doc);
            tree.assert_valid_v3(WIN_W, WIN_H);
        }

        // Asymptote-heavy expressions (tan(x), 1/x, ln(x)) break SVG polyline runs cleanly
        doc.set_mode(CoordMode::Cartesian);
        doc.set_expr(0, "tan(x)");
        let runs = crate::plot::sample_curve_runs(&doc, 0, 0, 0, PLOT_W as i32, PLOT_H as i32);
        assert!(runs.len() >= 3, "tan(x) on [-5.4, 5.4] must break into >=3 separate branches");

        // Reversed integral interval [pi, 0] negates integral sign
        doc.set_expr(0, "sin(x)");
        doc.set_integral_bounds(PI, 0);
        assert_q16_near(doc.analysis.integral.unwrap(), -from_int(2), 200, "reversed int_pi^0 sin(x)dx");
    }

    #[test]
    fn layout_hit_testing_matches_semantic_rects() {
        use crate::layout::{self, UiTarget};
        let check = |r: gui_core::Rect, expected: UiTarget| {
            let cx = r.left + r.width() / 2;
            let cy = r.top + r.height() / 2;
            assert_eq!(layout::hit_ui(cx, cy), Some(expected));
        };
        check(layout::save_btn_rect(), UiTarget::SaveProj);
        check(layout::export_svg_rect(), UiTarget::ExportSvg);
        check(layout::export_png_rect(), UiTarget::ExportPng);
        check(layout::export_pdf_rect(), UiTarget::ExportPdf);
        check(layout::mode_polar_rect(), UiTarget::ModePolar);
        check(layout::preset_rect(2), UiTarget::Preset(2));
        check(layout::expr_input_rect(0), UiTarget::ExprInput(0));
        check(layout::param_slider_rect(1), UiTarget::ParamSlider(1));
        check(layout::trace_slider_rect(), UiTarget::TraceSlider);
        check(layout::int_bounds_rect(), UiTarget::IntBounds);
        check(layout::zoom_in_rect(), UiTarget::ZoomIn);
        check(layout::PLOT_CARD_RECT, UiTarget::PlotCanvas);
    }
}
