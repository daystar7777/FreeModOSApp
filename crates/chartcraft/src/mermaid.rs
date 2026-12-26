//! ChartCraft — Bidirectional Mermaid (`.mmd`) serializer & parser.
//! Supports `flowchart LR/TD`, `graph LR/TD`, `sequenceDiagram`, and `erDiagram`,
//! plus all 5 node shapes (`[Rect]`, `(Rounded)`, `{Diamond}`, `[(Cylinder)]`,
//! `([Stadium])`), edge labels (`-->|label|`, `-- label -->`, `-.->`, `==>`),
//! chained edges, and comments. Pure integer, `no_std + alloc`.

use alloc::{
    collections::BTreeSet,
    format,
    string::String,
    vec::Vec,
};

use crate::model::{
    recommended_node_width, DiagramEdge, DiagramMode, DiagramNode, LayoutDir, NodeShape,
    MAX_EDGES_GRAPH, MAX_NODES_GRAPH,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedMermaid {
    pub mode: DiagramMode,
    pub layout_dir: LayoutDir,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
}

fn sanitize_code_id(raw: &str, fallback_idx: usize) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        }
    }
    if out.is_empty() {
        format!("N{}", fallback_idx + 1)
    } else {
        out
    }
}

fn sanitize_label_for_mermaid(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            '[' | ']' | '(' | ')' | '{' | '}' | '|' | '"' => {}
            _ => out.push(ch),
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        String::from("Node")
    } else {
        String::from(trimmed)
    }
}

fn format_node_decl(node: &DiagramNode) -> String {
    let id = sanitize_code_id(&node.code_id, node.id as usize);
    let lbl = sanitize_label_for_mermaid(&node.label);
    match node.shape {
        NodeShape::Rect => format!("{id}[{lbl}]"),
        NodeShape::Rounded => format!("{id}({lbl})"),
        NodeShape::Diamond => format!("{id}{{{lbl}}}"),
        NodeShape::Cylinder => format!("{id}[({lbl})]"),
        NodeShape::Stadium => format!("{id}([{lbl}])"),
    }
}

fn sanitize_erd_entity(s: &str, fallback_idx: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch.to_ascii_uppercase());
        } else if ch == ' ' || ch == '-' {
            out.push('_');
        }
    }
    if out.is_empty() {
        format!("ENTITY_{}", fallback_idx + 1)
    } else {
        out
    }
}

/// Serialize the live diagram into clean, valid Mermaid `.mmd` syntax.
pub fn serialize_mermaid(
    mode: DiagramMode,
    dir: LayoutDir,
    nodes: &[DiagramNode],
    edges: &[DiagramEdge],
) -> String {
    match mode {
        DiagramMode::Sequence => serialize_sequence(nodes, edges),
        DiagramMode::Erd => serialize_erd(nodes, edges),
        DiagramMode::Flowchart | DiagramMode::Architecture => {
            serialize_flowchart(dir, nodes, edges)
        }
    }
}

fn serialize_flowchart(dir: LayoutDir, nodes: &[DiagramNode], edges: &[DiagramEdge]) -> String {
    let mut out = format!("flowchart {}\n", dir.code());
    let mut declared: BTreeSet<u32> = BTreeSet::new();

    for edge in edges {
        let Some(from) = nodes.iter().find(|n| n.id == edge.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == edge.to) else {
            continue;
        };
        let lhs = if declared.insert(from.id) {
            format_node_decl(from)
        } else {
            sanitize_code_id(&from.code_id, from.id as usize)
        };
        let rhs = if declared.insert(to.id) {
            format_node_decl(to)
        } else {
            sanitize_code_id(&to.code_id, to.id as usize)
        };
        let arrow = if edge.dashed { "-.->" } else { "-->" };
        let clean_lbl = edge.label.replace('|', "/").replace('\n', " ");
        let lbl = clean_lbl.trim();
        if lbl.is_empty() {
            out.push_str(&format!("    {lhs} {arrow} {rhs}\n"));
        } else {
            out.push_str(&format!("    {lhs} {arrow}|{lbl}| {rhs}\n"));
        }
    }

    for n in nodes {
        if !declared.contains(&n.id) {
            out.push_str(&format!("    {}\n", format_node_decl(n)));
        }
    }
    out
}

fn serialize_sequence(nodes: &[DiagramNode], edges: &[DiagramEdge]) -> String {
    let mut out = String::from("sequenceDiagram\n");
    for (idx, n) in nodes.iter().enumerate() {
        let id = sanitize_code_id(&n.code_id, idx);
        let lbl = n.label.replace('\n', " ");
        let lbl = lbl.trim();
        if lbl.is_empty() || lbl == id {
            out.push_str(&format!("    participant {id}\n"));
        } else {
            out.push_str(&format!("    participant {id} as {lbl}\n"));
        }
    }
    for e in edges {
        let Some(from) = nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        let fid = sanitize_code_id(&from.code_id, from.id as usize);
        let tid = sanitize_code_id(&to.code_id, to.id as usize);
        let arrow = if e.dashed { "-->>" } else { "->>" };
        let lbl = e.label.trim();
        let msg = if lbl.is_empty() { "call" } else { lbl };
        out.push_str(&format!("    {fid}{arrow}{tid}: {msg}\n"));
    }
    out
}

fn serialize_erd(nodes: &[DiagramNode], edges: &[DiagramEdge]) -> String {
    let mut out = String::from("erDiagram\n");
    let mut used: BTreeSet<u32> = BTreeSet::new();

    for e in edges {
        let Some(from) = nodes.iter().find(|n| n.id == e.from) else {
            continue;
        };
        let Some(to) = nodes.iter().find(|n| n.id == e.to) else {
            continue;
        };
        used.insert(from.id);
        used.insert(to.id);
        let fid = sanitize_erd_entity(&from.label, from.id as usize);
        let tid = sanitize_erd_entity(&to.label, to.id as usize);
        let rel = if !e.erd_rel.trim().is_empty() {
            e.erd_rel.trim()
        } else if e.dashed {
            "}o..||"
        } else {
            "||--o{"
        };
        let lbl = e.label.trim();
        let lbl = if lbl.is_empty() { "relates" } else { lbl };
        out.push_str(&format!("    {fid} {rel} {tid} : {lbl}\n"));
    }

    for (idx, n) in nodes.iter().enumerate() {
        if !used.contains(&n.id) {
            let ent = sanitize_erd_entity(&n.label, idx);
            out.push_str(&format!("    {ent} {{\n        string id PK\n    }}\n"));
        }
    }
    out
}

// ============================================================================
// Bidirectional Mermaid Parser
// ============================================================================

struct ParseBuilder {
    nodes: Vec<DiagramNode>,
    edges: Vec<DiagramEdge>,
}

impl ParseBuilder {
    fn new() -> Self {
        Self {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    fn upsert_node(
        &mut self,
        code_id: &str,
        label_opt: Option<&str>,
        shape_opt: Option<NodeShape>,
    ) -> Option<u32> {
        let clean_id = sanitize_code_id(code_id, self.nodes.len());
        if let Some(existing) = self.nodes.iter_mut().find(|n| n.code_id == clean_id) {
            if let Some(lbl) = label_opt {
                let t = lbl.trim().trim_matches('"').trim();
                if !t.is_empty() {
                    existing.label = String::from(t);
                    existing.w = recommended_node_width(&existing.label, existing.shape);
                }
            }
            if let Some(sh) = shape_opt {
                existing.shape = sh;
                existing.h = sh.default_height();
                existing.w = recommended_node_width(&existing.label, sh);
            }
            return Some(existing.id);
        }
        if self.nodes.len() >= MAX_NODES_GRAPH {
            return None;
        }
        let id = (self.nodes.len() as u32) + 1;
        let shape = shape_opt.unwrap_or(NodeShape::Rect);
        let raw_lbl = label_opt.unwrap_or(&clean_id).trim().trim_matches('"').trim();
        let label = if raw_lbl.is_empty() {
            clean_id.clone()
        } else {
            String::from(raw_lbl)
        };
        let w = recommended_node_width(&label, shape);
        let h = shape.default_height();
        let color_idx = (self.nodes.len()) % 6;
        self.nodes.push(DiagramNode {
            id,
            code_id: clean_id,
            label,
            shape,
            color_idx,
            x: 24,
            y: 40,
            w,
            h,
        });
        Some(id)
    }

    fn push_edge(&mut self, from: u32, to: u32, label: &str, dashed: bool, erd_rel: &str) {
        if self.edges.len() >= MAX_EDGES_GRAPH {
            return;
        }
        let id = (self.edges.len() as u32) + 1;
        self.edges.push(DiagramEdge {
            id,
            from,
            to,
            label: String::from(label.trim()),
            dashed,
            erd_rel: String::from(erd_rel.trim()),
        });
    }
}

/// Parse a single flowchart node token into `(code_id, Option<label>, Option<shape>)`.
/// Checks double-delimiters `([..])` and `[(..)]` BEFORE single delimiters `[..]`, `(..)`, `{..}`.
fn parse_node_token(raw: &str) -> Option<(String, Option<String>, Option<NodeShape>)> {
    let s = raw.trim().trim_end_matches(';').trim();
    if s.is_empty() {
        return None;
    }

    // Find first shape delimiter `[`, `(`, or `{`
    let delim_idx = s.find(['[', '(', '{']);
    match delim_idx {
        None => {
            // Bare node ID
            let id = s.split_whitespace().next()?;
            if id.is_empty() {
                return None;
            }
            Some((String::from(id), None, None))
        }
        Some(idx) => {
            let id = s[..idx].trim();
            if id.is_empty() {
                return None;
            }
            let rest = s[idx..].trim();
            // Stadium: ([Label])
            if let Some(inner) = rest.strip_prefix("([").and_then(|r| r.strip_suffix("])")) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Stadium)));
            }
            // Cylinder: [(Label)]
            if let Some(inner) = rest.strip_prefix("[(").and_then(|r| r.strip_suffix(")]")) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Cylinder)));
            }
            // Double-circle / subroutine fallbacks: (([...])) or [[...]]
            if let Some(inner) = rest.strip_prefix("((").and_then(|r| r.strip_suffix("))")) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Stadium)));
            }
            if let Some(inner) = rest.strip_prefix("[[").and_then(|r| r.strip_suffix("]]")) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Rect)));
            }
            // Diamond: {Label}
            if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Diamond)));
            }
            // Rect: [Label]
            if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Rect)));
            }
            // Rounded: (Label)
            if let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
                return Some((String::from(id), Some(String::from(inner)), Some(NodeShape::Rounded)));
            }
            Some((String::from(id), None, None))
        }
    }
}

struct ArrowMatch {
    start: usize,
    end: usize,
    label: String,
    dashed: bool,
}

/// Find the next flowchart arrow operator outside bracketed node labels.
fn find_next_flow_arrow(line: &str) -> Option<ArrowMatch> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut depth_sq = 0i32;
    let mut depth_par = 0i32;
    let mut depth_cur = 0i32;

    while i < len {
        let b = bytes[i];
        match b {
            b'[' => { depth_sq += 1; i += 1; continue; }
            b']' => { depth_sq = (depth_sq - 1).max(0); i += 1; continue; }
            b'(' => { depth_par += 1; i += 1; continue; }
            b')' => { depth_par = (depth_par - 1).max(0); i += 1; continue; }
            b'{' => { depth_cur += 1; i += 1; continue; }
            b'}' => { depth_cur = (depth_cur - 1).max(0); i += 1; continue; }
            _ => {}
        }

        if depth_sq == 0 && depth_par == 0 && depth_cur == 0 {
            let rem = &line[i..];

            // Inline label arrows: `-- label -->` or `-. label .->` or `== label ==>`
            if let Some(after) = rem.strip_prefix("-- ") {
                if let Some(end_rel) = after.find("-->") {
                    let lbl = after[..end_rel].trim();
                    return Some(ArrowMatch {
                        start: i,
                        end: i + 3 + end_rel + 3,
                        label: String::from(lbl),
                        dashed: false,
                    });
                }
            }
            if let Some(after) = rem.strip_prefix("-. ") {
                if let Some(end_rel) = after.find(".->") {
                    let lbl = after[..end_rel].trim();
                    return Some(ArrowMatch {
                        start: i,
                        end: i + 3 + end_rel + 3,
                        label: String::from(lbl),
                        dashed: true,
                    });
                }
            }

            // Standard arrow tokens (longest first)
            let ops: [(&str, bool); 9] = [
                ("-.->", true),
                ("===>", false),
                ("==>", false),
                ("--->", false),
                ("-->", false),
                ("-.-", true),
                ("---", false),
                ("===", false),
                ("->", false),
            ];
            for (op, dashed) in ops {
                if rem.starts_with(op) {
                    let mut end = i + op.len();
                    // Check for optional `|label|` immediately following arrow (with optional spaces)
                    let tail = &line[end..];
                    let ws_len = tail.len() - tail.trim_start().len();
                    let after_ws = &tail[ws_len..];
                    let mut label = String::new();
                    if let Some(pipe_rest) = after_ws.strip_prefix('|') {
                        if let Some(close_pipe) = pipe_rest.find('|') {
                            label = String::from(pipe_rest[..close_pipe].trim());
                            end += ws_len + 1 + close_pipe + 1;
                        }
                    }
                    return Some(ArrowMatch {
                        start: i,
                        end,
                        label,
                        dashed,
                    });
                }
            }
        }
        i += 1;
    }
    None
}

fn parse_flowchart_line(line: &str, builder: &mut ParseBuilder) {
    let trimmed = line.trim().trim_end_matches(';').trim();
    if trimmed.is_empty()
        || trimmed.starts_with("%%")
        || trimmed.starts_with("classDef ")
        || trimmed.starts_with("class ")
        || trimmed.starts_with("style ")
        || trimmed.starts_with("linkStyle ")
        || trimmed.starts_with("subgraph ")
        || trimmed == "end"
        || trimmed.starts_with("direction ")
    {
        return;
    }

    let mut rest = trimmed;
    let mut prev_node: Option<u32> = None;

    if let Some(first_arrow) = find_next_flow_arrow(rest) {
        let lhs = rest[..first_arrow.start].trim();
        if let Some((cid, lbl, sh)) = parse_node_token(lhs) {
            prev_node = builder.upsert_node(&cid, lbl.as_deref(), sh);
        }
        let mut cur_arrow = first_arrow;
        loop {
            rest = &rest[cur_arrow.end..];
            if let Some(next_arrow) = find_next_flow_arrow(rest) {
                let mid = rest[..next_arrow.start].trim();
                let mid_id = parse_node_token(mid)
                    .and_then(|(cid, lbl, sh)| builder.upsert_node(&cid, lbl.as_deref(), sh));
                if let (Some(a), Some(b)) = (prev_node, mid_id) {
                    builder.push_edge(a, b, &cur_arrow.label, cur_arrow.dashed, "");
                }
                prev_node = mid_id;
                cur_arrow = next_arrow;
            } else {
                let rhs = rest.trim();
                let rhs_id = parse_node_token(rhs)
                    .and_then(|(cid, lbl, sh)| builder.upsert_node(&cid, lbl.as_deref(), sh));
                if let (Some(a), Some(b)) = (prev_node, rhs_id) {
                    builder.push_edge(a, b, &cur_arrow.label, cur_arrow.dashed, "");
                }
                break;
            }
        }
    } else if let Some((cid, lbl, sh)) = parse_node_token(trimmed) {
        let _ = builder.upsert_node(&cid, lbl.as_deref(), sh);
    }
}

fn parse_sequence_line(line: &str, builder: &mut ParseBuilder) {
    let trimmed = line.trim().trim_end_matches(';').trim();
    if trimmed.is_empty()
        || trimmed.starts_with("%%")
        || trimmed.starts_with("Note ")
        || trimmed.starts_with("autonumber")
        || trimmed.starts_with("loop ")
        || trimmed.starts_with("alt ")
        || trimmed.starts_with("else")
        || trimmed.starts_with("opt ")
        || trimmed == "end"
    {
        return;
    }

    if let Some(rest) = trimmed
        .strip_prefix("participant ")
        .or_else(|| trimmed.strip_prefix("actor "))
    {
        let is_actor = trimmed.starts_with("actor ");
        let shape = if is_actor {
            NodeShape::Stadium
        } else {
            NodeShape::Rounded
        };
        if let Some(as_idx) = rest.find(" as ") {
            let cid = rest[..as_idx].trim();
            let lbl = rest[as_idx + 4..].trim();
            let _ = builder.upsert_node(cid, Some(lbl), Some(shape));
        } else {
            let cid = rest.trim();
            let _ = builder.upsert_node(cid, Some(cid), Some(shape));
        }
        return;
    }

    let seq_ops: [(&str, bool); 6] = [
        ("-->>", true),
        ("->>", false),
        ("-->", true),
        ("->", false),
        ("--)", true),
        ("-)", false),
    ];
    for (op, dashed) in seq_ops {
        if let Some(pos) = trimmed.find(op) {
            let lhs = trimmed[..pos].trim();
            let after = &trimmed[pos + op.len()..];
            let (rhs, msg) = if let Some(col) = after.find(':') {
                (after[..col].trim(), after[col + 1..].trim())
            } else {
                (after.trim(), "")
            };
            let rhs = rhs.trim_start_matches(['+', '-']).trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                let a = builder.upsert_node(lhs, None, None);
                let b = builder.upsert_node(rhs, None, None);
                if let (Some(fa), Some(tb)) = (a, b) {
                    builder.push_edge(fa, tb, msg, dashed, "");
                }
            }
            return;
        }
    }
}

fn parse_erd_line(line: &str, in_block: &mut bool, builder: &mut ParseBuilder) {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with("%%") {
        return;
    }
    if *in_block {
        if trimmed.contains('}') {
            *in_block = false;
        }
        return;
    }
    if let Some(head) = trimmed.strip_suffix('{') {
        let ent = head.trim();
        if !ent.is_empty() {
            let _ = builder.upsert_node(ent, Some(ent), Some(NodeShape::Rect));
        }
        *in_block = true;
        return;
    }

    // Parse relationship: `ENTITY_A ||--o{ ENTITY_B : label`
    let (rel_part, label) = if let Some(col) = trimmed.find(':') {
        (trimmed[..col].trim(), trimmed[col + 1..].trim().trim_matches('"'))
    } else {
        (trimmed, "")
    };

    let parts: Vec<&str> = rel_part.split_whitespace().collect();
    if parts.len() >= 3 && (parts[1].contains("--") || parts[1].contains("..")) {
        let lhs = parts[0];
        let op = parts[1];
        let rhs = parts[2];
        let dashed = op.contains("..");
        let a = builder.upsert_node(lhs, Some(lhs), Some(NodeShape::Rect));
        let b = builder.upsert_node(rhs, Some(rhs), Some(NodeShape::Rect));
        if let (Some(fa), Some(tb)) = (a, b) {
            builder.push_edge(fa, tb, label, dashed, op);
        }
    }
}

/// Parse Mermaid source (`flowchart`, `graph`, `sequenceDiagram`, `erDiagram`) into nodes & edges.
pub fn parse_mermaid(input: &str) -> Result<ParsedMermaid, String> {
    let cleaned = input.trim_start_matches('\u{FEFF}');
    let mut mode = DiagramMode::Flowchart;
    let mut layout_dir = LayoutDir::Lr;
    let mut header_seen = false;
    let mut in_erd_block = false;
    let mut builder = ParseBuilder::new();

    for raw_line in cleaned.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if !header_seen {
            let lower = line.to_ascii_lowercase();
            if lower.starts_with("sequencediagram") {
                mode = DiagramMode::Sequence;
                layout_dir = LayoutDir::Lr;
                header_seen = true;
                continue;
            } else if lower.starts_with("erdiagram") {
                mode = DiagramMode::Erd;
                layout_dir = LayoutDir::Lr;
                header_seen = true;
                continue;
            } else if lower.starts_with("flowchart") || lower.starts_with("graph") {
                mode = DiagramMode::Flowchart;
                let dir_tok = line.split_whitespace().nth(1).unwrap_or("LR");
                layout_dir = match dir_tok.to_ascii_uppercase().as_str() {
                    "TD" | "TB" | "BT" => LayoutDir::Td,
                    _ => LayoutDir::Lr,
                };
                header_seen = true;
                continue;
            }
            header_seen = true;
        }

        match mode {
            DiagramMode::Sequence => parse_sequence_line(line, &mut builder),
            DiagramMode::Erd => parse_erd_line(line, &mut in_erd_block, &mut builder),
            DiagramMode::Flowchart | DiagramMode::Architecture => {
                parse_flowchart_line(line, &mut builder);
            }
        }
    }

    if builder.nodes.is_empty() {
        return Err(String::from("No valid Mermaid nodes found"));
    }

    Ok(ParsedMermaid {
        mode,
        layout_dir,
        nodes: builder.nodes,
        edges: builder.edges,
    })
}
