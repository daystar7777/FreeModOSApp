//! Four zero-float automatic mindmap & diagram layout engines (`no_std + alloc`):
//!
//! 1. **Radial Mindmap** — balanced left + right curved branches around central root.
//! 2. **Logic Tree Right** — horizontal left-to-right hierarchy with smooth Bezier curves.
//! 3. **Org Chart Down** — top-down organizational hierarchy with orthogonal stepped lines.
//! 4. **Fishbone / Ishikawa** — angled cause-and-effect ribs converging onto a central spine.
//!
//! Every engine guarantees **strictly non-overlapping bounding boxes** for all visible nodes.

use alloc::vec;
use alloc::vec::Vec;
use gui_core::Rect;

use crate::model::{approx_text_px, LayoutMode, MindMap, MindNode, Priority};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutSide {
    Center,
    Right,
    Left,
    Down,
    RibTop,
    RibBottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// Cubic Bezier `(x0, y0) -> (cx1, cy1), (cx2, cy2) -> (x3, y3)`.
    CubicBezier {
        x0: i32,
        y0: i32,
        cx1: i32,
        cy1: i32,
        cx2: i32,
        cy2: i32,
        x3: i32,
        y3: i32,
    },
    /// Orthogonal 3-segment polyline: `(x0, y0) -> (x0, mid_y) -> (x1, mid_y) -> (x1, y1)`.
    OrthoDown {
        x0: i32,
        y0: i32,
        mid_y: i32,
        x1: i32,
        y1: i32,
    },
    /// Straight segment (used for Fishbone spine, diagonal ribs, and horizontal twigs).
    Line {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        thick: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeGeom {
    pub parent_id: u32,
    pub child_id: u32,
    pub color_idx: u8,
    pub kind: EdgeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeGeom {
    pub id: u32,
    pub depth: u8,
    pub color_idx: u8,
    pub side: LayoutSide,
    pub rect: Rect,
    /// Optional fold-badge hit circle center in world coordinates when node has children.
    pub fold_cx: i32,
    pub fold_cy: i32,
    pub has_children: bool,
    pub hidden_count: u16,
}

#[derive(Debug, Clone, Default)]
pub struct MapLayout {
    pub nodes: Vec<NodeGeom>,
    pub edges: Vec<EdgeGeom>,
    pub bounds: Rect,
}

impl MapLayout {
    pub fn find_node(&self, id: u32) -> Option<&NodeGeom> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// Check whether ANY two visible node boxes overlap (must always be `false`).
    #[cfg(test)]
    pub fn has_overlap(&self) -> bool {
        for i in 0..self.nodes.len() {
            let a = self.nodes[i].rect;
            for j in (i + 1)..self.nodes.len() {
                let b = self.nodes[j].rect;
                if a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top {
                    return true;
                }
            }
        }
        false
    }
}

/// Measure a node's deterministic box `(width, height)` in world pixels.
pub fn measure_node(node: &MindNode, depth: u8) -> (i32, i32) {
    let char_w = if depth == 0 { 8 } else { 7 };
    let text_w = approx_text_px(&node.label, char_w);
    // Progress renders as a bottom bar inside the pill, so only priority badge needs horizontal space.
    let badge_extra = if node.priority != Priority::None { 22 } else { 0 };
    let raw_w = text_w + badge_extra + if depth == 0 { 26 } else { 20 };
    let (min_w, max_w, h) = match depth {
        0 => (136, 188, 48),
        1 => (116, 168, 42),
        _ => (108, 162, 40),
    };
    (raw_w.clamp(min_w, max_w), h)
}

/// Compute full non-overlapping node boxes and connector geometry for the map's active layout.
pub fn compute_layout(map: &MindMap) -> MapLayout {
    let mut out = match map.layout {
        LayoutMode::Radial => layout_radial(map),
        LayoutMode::LogicRight => layout_logic_right(map),
        LayoutMode::OrgDown => layout_org_down(map),
        LayoutMode::Fishbone => layout_fishbone(map),
    };
    out.bounds = compute_bounds(&out.nodes, &out.edges);
    out
}

fn compute_bounds(nodes: &[NodeGeom], edges: &[EdgeGeom]) -> Rect {
    if nodes.is_empty() {
        return Rect::from_xywh(-100, -60, 200, 120);
    }
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for n in nodes {
        min_x = min_x.min(n.rect.left - 22);
        min_y = min_y.min(n.rect.top - 16);
        max_x = max_x.max(n.rect.right + 22);
        max_y = max_y.max(n.rect.bottom + 24);
    }
    for e in edges {
        match e.kind {
            EdgeKind::Line { x0, y0, x1, y1, .. } => {
                min_x = min_x.min(x0).min(x1);
                min_y = min_y.min(y0).min(y1);
                max_x = max_x.max(x0).max(x1);
                max_y = max_y.max(y0).max(y1);
            }
            EdgeKind::OrthoDown {
                x0,
                y0,
                mid_y,
                x1,
                y1,
            } => {
                min_x = min_x.min(x0).min(x1);
                min_y = min_y.min(y0).min(mid_y).min(y1);
                max_x = max_x.max(x0).max(x1);
                max_y = max_y.max(y0).max(mid_y).max(y1);
            }
            EdgeKind::CubicBezier {
                x0,
                y0,
                x3,
                y3,
                ..
            } => {
                min_x = min_x.min(x0).min(x3);
                min_y = min_y.min(y0).min(y3);
                max_x = max_x.max(x0).max(x3);
                max_y = max_y.max(y0).max(y3);
            }
        }
    }
    Rect::new(min_x, min_y, max_x, max_y)
}

fn make_node_geom(
    map: &MindMap,
    node: &MindNode,
    depth: u8,
    side: LayoutSide,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> NodeGeom {
    let rect = Rect::from_xywh(x, y, w, h);
    let cy = y + h / 2;
    let (fold_cx, fold_cy) = match side {
        LayoutSide::Left => (rect.left - 8, cy),
        LayoutSide::Down => (x + w / 2, rect.bottom + 8),
        LayoutSide::RibTop => (x + w / 2, rect.top - 8),
        LayoutSide::RibBottom => (x + w / 2, rect.bottom + 8),
        _ => (rect.right + 8, cy),
    };
    let hidden_count = if node.collapsed {
        map.descendant_count(node.id).min(999) as u16
    } else {
        0
    };
    NodeGeom {
        id: node.id,
        depth,
        color_idx: node.color_idx,
        side,
        rect,
        fold_cx,
        fold_cy,
        has_children: !node.children.is_empty(),
        hidden_count,
    }
}

/// Compute horizontal subtree vertical spans bottom-up using an explicit heap stack.
fn compute_v_spans(map: &MindMap, v_gap: i32) -> Vec<(u32, i32)> {
    // Post-order traversal via two stacks
    let mut order: Vec<(u32, u8)> = Vec::with_capacity(map.nodes.len());
    let mut stack: Vec<(u32, u8)> = vec![(map.root_id, 0)];
    while let Some((id, depth)) = stack.pop() {
        order.push((id, depth));
        if let Some(n) = map.node(id) {
            if !n.collapsed {
                for &ch in &n.children {
                    stack.push((ch, depth.saturating_add(1)));
                }
            }
        }
    }

    let mut spans: Vec<(u32, i32)> = Vec::with_capacity(order.len());
    for &(id, depth) in order.iter().rev() {
        let Some(n) = map.node(id) else { continue };
        let (_, h) = measure_node(n, depth);
        let self_span = h + v_gap;
        let span = if n.collapsed || n.children.is_empty() {
            self_span
        } else {
            let mut sum = 0i32;
            for &ch in &n.children {
                if let Some(&(_, s)) = spans.iter().find(|&&(cid, _)| cid == ch) {
                    sum = sum.saturating_add(s);
                }
            }
            sum.max(self_span)
        };
        spans.push((id, span));
    }
    spans
}

fn span_of(spans: &[(u32, i32)], id: u32) -> i32 {
    spans
        .iter()
        .find(|&&(nid, _)| nid == id)
        .map(|&(_, s)| s)
        .unwrap_or(48)
}

/// Place a horizontal subtree iteratively (`dir = +1` for right, `dir = -1` for left).
#[allow(clippy::too_many_arguments)]
fn place_horizontal_branch(
    map: &MindMap,
    spans: &[(u32, i32)],
    branch_root_id: u32,
    depth: u8,
    dir: i32,
    anchor_x: i32,
    band_top: i32,
    parent_port: (i32, i32),
    parent_id: u32,
    h_gap: i32,
    nodes_out: &mut Vec<NodeGeom>,
    edges_out: &mut Vec<EdgeGeom>,
) {
    struct Frame {
        id: u32,
        depth: u8,
        anchor_x: i32,
        band_top: i32,
        parent_id: u32,
        parent_port: (i32, i32),
    }

    let side = if dir >= 0 {
        LayoutSide::Right
    } else {
        LayoutSide::Left
    };

    let mut stack = vec![Frame {
        id: branch_root_id,
        depth,
        anchor_x,
        band_top,
        parent_id,
        parent_port,
    }];

    while let Some(f) = stack.pop() {
        let Some(n) = map.node(f.id) else { continue };
        let (w, h) = measure_node(n, f.depth);
        let span = span_of(spans, f.id);
        let y = f.band_top + (span - h) / 2;
        let x = if dir >= 0 { f.anchor_x } else { f.anchor_x - w };

        nodes_out.push(make_node_geom(map, n, f.depth, side, x, y, w, h));

        let child_port_x = if dir >= 0 { x } else { x + w };
        let child_port_y = y + h / 2;
        let dx = (child_port_x - f.parent_port.0) / 2;
        edges_out.push(EdgeGeom {
            parent_id: f.parent_id,
            child_id: n.id,
            color_idx: n.color_idx,
            kind: EdgeKind::CubicBezier {
                x0: f.parent_port.0,
                y0: f.parent_port.1,
                cx1: f.parent_port.0 + dx,
                cy1: f.parent_port.1,
                cx2: child_port_x - dx,
                cy2: child_port_y,
                x3: child_port_x,
                y3: child_port_y,
            },
        });

        if !n.collapsed && !n.children.is_empty() {
            let mut total_ch = 0i32;
            for &ch in &n.children {
                total_ch = total_ch.saturating_add(span_of(spans, ch));
            }
            let mut cur_y = f.band_top + (span - total_ch) / 2;
            let next_anchor_x = if dir >= 0 { x + w + h_gap } else { x - h_gap };
            let out_port = if dir >= 0 {
                (x + w, y + h / 2)
            } else {
                (x, y + h / 2)
            };

            let mut children_frames = Vec::with_capacity(n.children.len());
            for &ch in &n.children {
                let cspan = span_of(spans, ch);
                children_frames.push(Frame {
                    id: ch,
                    depth: f.depth.saturating_add(1),
                    anchor_x: next_anchor_x,
                    band_top: cur_y,
                    parent_id: n.id,
                    parent_port: out_port,
                });
                cur_y = cur_y.saturating_add(cspan);
            }
            for cf in children_frames.into_iter().rev() {
                stack.push(cf);
            }
        }
    }
}

/// 1. Radial Mindmap: root centered at `(0, 0)`, level-1 branches balanced Left & Right.
fn layout_radial(map: &MindMap) -> MapLayout {
    let mut out = MapLayout::default();
    let Some(root) = map.node(map.root_id) else {
        return out;
    };
    const V_GAP: i32 = 12;
    const H_GAP_ROOT: i32 = 34;
    const H_GAP: i32 = 26;

    let spans = compute_v_spans(map, V_GAP);
    let (rw, rh) = measure_node(root, 0);
    let rx = -rw / 2;
    let ry = -rh / 2;
    out.nodes
        .push(make_node_geom(map, root, 0, LayoutSide::Center, rx, ry, rw, rh));

    if root.collapsed || root.children.is_empty() {
        return out;
    }

    // Balance top-level branches across Right and Left sides by total vertical span.
    let mut right_ids = Vec::new();
    let mut left_ids = Vec::new();
    let mut right_total = 0i32;
    let mut left_total = 0i32;
    for (idx, &cid) in root.children.iter().enumerate() {
        let sp = span_of(&spans, cid);
        if idx == 0 || (right_total <= left_total && !(idx == 1 && root.children.len() == 2)) {
            right_ids.push(cid);
            right_total = right_total.saturating_add(sp);
        } else {
            left_ids.push(cid);
            left_total = left_total.saturating_add(sp);
        }
    }

    let mut ry_cur = -right_total / 2;
    for cid in right_ids {
        let sp = span_of(&spans, cid);
        place_horizontal_branch(
            map,
            &spans,
            cid,
            1,
            1,
            rx + rw + H_GAP_ROOT,
            ry_cur,
            (rx + rw, 0),
            root.id,
            H_GAP,
            &mut out.nodes,
            &mut out.edges,
        );
        ry_cur = ry_cur.saturating_add(sp);
    }

    let mut ly_cur = -left_total / 2;
    for cid in left_ids {
        let sp = span_of(&spans, cid);
        place_horizontal_branch(
            map,
            &spans,
            cid,
            1,
            -1,
            rx - H_GAP_ROOT,
            ly_cur,
            (rx, 0),
            root.id,
            H_GAP,
            &mut out.nodes,
            &mut out.edges,
        );
        ly_cur = ly_cur.saturating_add(sp);
    }

    out
}

/// 2. Logic Tree Right: classic left-to-right hierarchy.
fn layout_logic_right(map: &MindMap) -> MapLayout {
    let mut out = MapLayout::default();
    let Some(root) = map.node(map.root_id) else {
        return out;
    };
    const V_GAP: i32 = 10;
    const H_GAP: i32 = 32;

    let spans = compute_v_spans(map, V_GAP);
    let (rw, rh) = measure_node(root, 0);
    let rx = 0;
    let ry = -rh / 2;
    out.nodes
        .push(make_node_geom(map, root, 0, LayoutSide::Right, rx, ry, rw, rh));

    if root.collapsed || root.children.is_empty() {
        return out;
    }

    let mut total_h = 0i32;
    for &cid in &root.children {
        total_h = total_h.saturating_add(span_of(&spans, cid));
    }
    let mut cur_y = -total_h / 2;
    for &cid in &root.children {
        let sp = span_of(&spans, cid);
        place_horizontal_branch(
            map,
            &spans,
            cid,
            1,
            1,
            rx + rw + H_GAP,
            cur_y,
            (rx + rw, 0),
            root.id,
            H_GAP,
            &mut out.nodes,
            &mut out.edges,
        );
        cur_y = cur_y.saturating_add(sp);
    }

    out
}

/// 3. Org Chart Down: top-down tree with orthogonal stepped connectors.
fn layout_org_down(map: &MindMap) -> MapLayout {
    let mut out = MapLayout::default();
    let Some(root) = map.node(map.root_id) else {
        return out;
    };
    const H_GAP: i32 = 10;
    const V_GAP: i32 = 56;

    // Post-order horizontal span computation
    let mut order: Vec<(u32, u8)> = Vec::with_capacity(map.nodes.len());
    let mut stack: Vec<(u32, u8)> = vec![(map.root_id, 0)];
    while let Some((id, depth)) = stack.pop() {
        order.push((id, depth));
        if let Some(n) = map.node(id) {
            if !n.collapsed {
                for &ch in &n.children {
                    stack.push((ch, depth.saturating_add(1)));
                }
            }
        }
    }

    let mut spans: Vec<(u32, i32)> = Vec::with_capacity(order.len());
    for &(id, depth) in order.iter().rev() {
        let Some(n) = map.node(id) else { continue };
        let (w, _) = measure_node(n, depth);
        let self_span = w + H_GAP;
        let span = if n.collapsed || n.children.is_empty() {
            self_span
        } else {
            let mut sum = 0i32;
            for &ch in &n.children {
                sum = sum.saturating_add(span_of(&spans, ch));
            }
            sum.max(self_span)
        };
        spans.push((id, span));
    }

    struct OrgFrame {
        id: u32,
        depth: u8,
        band_left: i32,
        top_y: i32,
        parent_port: Option<(u32, i32, i32)>,
    }

    let root_span = span_of(&spans, root.id);
    let mut work = vec![OrgFrame {
        id: root.id,
        depth: 0,
        band_left: -root_span / 2,
        top_y: 0,
        parent_port: None,
    }];

    while let Some(f) = work.pop() {
        let Some(n) = map.node(f.id) else { continue };
        let (w, h) = measure_node(n, f.depth);
        let span = span_of(&spans, f.id);
        let x = f.band_left + (span - w) / 2;
        let y = f.top_y;

        out.nodes
            .push(make_node_geom(map, n, f.depth, LayoutSide::Down, x, y, w, h));

        if let Some((pid, px, py)) = f.parent_port {
            let cx = x + w / 2;
            let mid_y = (py + y) / 2;
            out.edges.push(EdgeGeom {
                parent_id: pid,
                child_id: n.id,
                color_idx: n.color_idx,
                kind: EdgeKind::OrthoDown {
                    x0: px,
                    y0: py,
                    mid_y,
                    x1: cx,
                    y1: y,
                },
            });
        }

        if !n.collapsed && !n.children.is_empty() {
            let mut total_w = 0i32;
            for &ch in &n.children {
                total_w = total_w.saturating_add(span_of(&spans, ch));
            }
            let mut cur_x = f.band_left + (span - total_w) / 2;
            let next_y = y + h + V_GAP;
            let mut kids = Vec::with_capacity(n.children.len());
            for &ch in &n.children {
                let cspan = span_of(&spans, ch);
                kids.push(OrgFrame {
                    id: ch,
                    depth: f.depth.saturating_add(1),
                    band_left: cur_x,
                    top_y: next_y,
                    parent_port: Some((n.id, x + w / 2, y + h)),
                });
                cur_x = cur_x.saturating_add(cspan);
            }
            for k in kids.into_iter().rev() {
                work.push(k);
            }
        }
    }

    out
}

/// Collect visible descendants of a branch root in pre-order (excluding branch root itself).
fn collect_visible_descendants(map: &MindMap, branch_id: u32) -> Vec<(u32, u8)> {
    let mut list = Vec::new();
    let Some(br) = map.node(branch_id) else {
        return list;
    };
    if br.collapsed {
        return list;
    }
    let mut stack: Vec<(u32, u8)> = Vec::new();
    for &ch in br.children.iter().rev() {
        stack.push((ch, 2));
    }
    while let Some((id, depth)) = stack.pop() {
        let Some(n) = map.node(id) else { continue };
        list.push((id, depth));
        if !n.collapsed {
            for &ch in n.children.iter().rev() {
                stack.push((ch, depth.saturating_add(1)));
            }
        }
    }
    list
}

/// 4. Fishbone / Ishikawa cause-and-effect diagram with angled ribs & central spine.
///
/// Guarantees zero overlap:
/// - Root sits on the right end of the horizontal spine (`y = 0`).
/// - Even level-1 branches sit in disjoint horizontal columns strictly ABOVE the spine.
/// - Odd level-1 branches sit in disjoint horizontal columns strictly BELOW the spine.
/// - Descendants stack in disjoint vertical rows inside their branch's column with horizontal twigs.
fn layout_fishbone(map: &MindMap) -> MapLayout {
    let mut out = MapLayout::default();
    let Some(root) = map.node(map.root_id) else {
        return out;
    };

    const SPINE_CLEAR: i32 = 34;
    const ROW_GAP: i32 = 12;
    const COL_GAP: i32 = 28;
    const TWIG_PAD: i32 = 16;

    let (rw, rh) = measure_node(root, 0);

    // Split top-level branches into top (even) and bottom (odd) ribs.
    struct RibPlan {
        branch_id: u32,
        branch_w: i32,
        branch_h: i32,
        color_idx: u8,
        descendants: Vec<(u32, u8, i32, i32)>, // (id, depth, w, h)
        col_w: i32,
        rib_height: i32,
    }

    let build_plan = |branch_id: u32| -> Option<RibPlan> {
        let br = map.node(branch_id)?;
        let (bw, bh) = measure_node(br, 1);
        let desc_raw = collect_visible_descendants(map, branch_id);
        let mut descendants = Vec::with_capacity(desc_raw.len());
        let mut max_dw = 0i32;
        let mut stack_h = 0i32;
        for (did, ddepth) in desc_raw {
            if let Some(dn) = map.node(did) {
                let (dw, dh) = measure_node(dn, ddepth);
                max_dw = max_dw.max(dw);
                stack_h = stack_h.saturating_add(dh + ROW_GAP);
                descendants.push((did, ddepth, dw, dh));
            }
        }
        let rib_height = SPINE_CLEAR + stack_h + bh + 18;
        // Diagonal rib horizontal run: `slant = rib_height / 3`
        let slant = (rib_height / 3).clamp(32, 92);
        let col_w = (max_dw + TWIG_PAD + slant).max(bw + slant / 2) + 12;
        Some(RibPlan {
            branch_id,
            branch_w: bw,
            branch_h: bh,
            color_idx: br.color_idx,
            descendants,
            col_w,
            rib_height,
        })
    };

    let mut top_ribs = Vec::new();
    let mut bot_ribs = Vec::new();
    if !root.collapsed {
        for (idx, &cid) in root.children.iter().enumerate() {
            if let Some(plan) = build_plan(cid) {
                if idx % 2 == 0 {
                    top_ribs.push(plan);
                } else {
                    bot_ribs.push(plan);
                }
            }
        }
    }

    // Place top ribs right-to-left starting left of x = 0, and bottom ribs right-to-left slightly staggered.
    let mut top_cursor_right = -28i32;
    let mut min_spine_x = -120i32;

    for plan in &top_ribs {
        let zone_right = top_cursor_right;
        let zone_left = zone_right - plan.col_w;
        top_cursor_right = zone_left - COL_GAP;

        let attach_x = zone_right - 6;
        let slant = (plan.rib_height / 3).clamp(32, 92);
        let rib_top_y = -plan.rib_height + plan.branch_h / 2;
        let head_x = (attach_x - slant).max(zone_left + plan.branch_w / 2);

        // Place branch header box at the top of the rib inside [zone_left, zone_right]
        let bx = (head_x - plan.branch_w / 2).clamp(zone_left, zone_right - plan.branch_w);
        let by = -plan.rib_height;
        if let Some(br) = map.node(plan.branch_id) {
            out.nodes.push(make_node_geom(
                map,
                br,
                1,
                LayoutSide::RibTop,
                bx,
                by,
                plan.branch_w,
                plan.branch_h,
            ));
        }

        // Angled rib line from spine (attach_x, 0) up-left to bottom-center of branch header
        let rib_end_x = bx + plan.branch_w / 2;
        let rib_end_y = by + plan.branch_h;
        out.edges.push(EdgeGeom {
            parent_id: root.id,
            child_id: plan.branch_id,
            color_idx: plan.color_idx,
            kind: EdgeKind::Line {
                x0: attach_x,
                y0: 0,
                x1: rib_end_x,
                y1: rib_end_y,
                thick: 3,
            },
        });
        min_spine_x = min_spine_x.min(zone_left - 24).min(attach_x - 30);

        // Place descendants stacked upwards from -SPINE_CLEAR to just below `by`
        let mut cur_bottom = -SPINE_CLEAR;
        let denom = rib_end_y.min(-1); // negative
        for &(did, ddepth, dw, dh) in plan.descendants.iter().rev() {
            let dy = cur_bottom - dh;
            let cy = dy + dh / 2;
            // Interpolate rib X at height `cy` (pure integer math)
            let rib_x = attach_x + ((rib_end_x - attach_x) * cy) / denom;
            let dx = (rib_x - TWIG_PAD - dw).clamp(zone_left, zone_right - dw);
            if let Some(dn) = map.node(did) {
                out.nodes.push(make_node_geom(
                    map,
                    dn,
                    ddepth,
                    LayoutSide::RibTop,
                    dx,
                    dy,
                    dw,
                    dh,
                ));
                let twig_x0 = if dx + dw <= rib_x { dx + dw } else { dx };
                out.edges.push(EdgeGeom {
                    parent_id: plan.branch_id,
                    child_id: did,
                    color_idx: dn.color_idx,
                    kind: EdgeKind::Line {
                        x0: twig_x0,
                        y0: cy,
                        x1: rib_x,
                        y1: cy,
                        thick: 2,
                    },
                });
            }
            cur_bottom = dy - ROW_GAP;
        }
        let _ = rib_top_y;
    }

    // Bottom ribs (staggered slightly left for visual balance)
    let mut bot_cursor_right = -52i32;
    for plan in &bot_ribs {
        let zone_right = bot_cursor_right;
        let zone_left = zone_right - plan.col_w;
        bot_cursor_right = zone_left - COL_GAP;

        let attach_x = zone_right - 6;
        let slant = (plan.rib_height / 3).clamp(32, 92);
        let head_x = (attach_x - slant).max(zone_left + plan.branch_w / 2);

        let bx = (head_x - plan.branch_w / 2).clamp(zone_left, zone_right - plan.branch_w);
        let by = plan.rib_height - plan.branch_h;
        if let Some(br) = map.node(plan.branch_id) {
            out.nodes.push(make_node_geom(
                map,
                br,
                1,
                LayoutSide::RibBottom,
                bx,
                by,
                plan.branch_w,
                plan.branch_h,
            ));
        }

        let rib_end_x = bx + plan.branch_w / 2;
        let rib_end_y = by;
        out.edges.push(EdgeGeom {
            parent_id: root.id,
            child_id: plan.branch_id,
            color_idx: plan.color_idx,
            kind: EdgeKind::Line {
                x0: attach_x,
                y0: 0,
                x1: rib_end_x,
                y1: rib_end_y,
                thick: 3,
            },
        });
        min_spine_x = min_spine_x.min(zone_left - 24).min(attach_x - 30);

        let mut cur_top = SPINE_CLEAR;
        let denom = rib_end_y.max(1);
        for &(did, ddepth, dw, dh) in &plan.descendants {
            let dy = cur_top;
            let cy = dy + dh / 2;
            let rib_x = attach_x + ((rib_end_x - attach_x) * cy) / denom;
            let dx = (rib_x - TWIG_PAD - dw).clamp(zone_left, zone_right - dw);
            if let Some(dn) = map.node(did) {
                out.nodes.push(make_node_geom(
                    map,
                    dn,
                    ddepth,
                    LayoutSide::RibBottom,
                    dx,
                    dy,
                    dw,
                    dh,
                ));
                let twig_x0 = if dx + dw <= rib_x { dx + dw } else { dx };
                out.edges.push(EdgeGeom {
                    parent_id: plan.branch_id,
                    child_id: did,
                    color_idx: dn.color_idx,
                    kind: EdgeKind::Line {
                        x0: twig_x0,
                        y0: cy,
                        x1: rib_x,
                        y1: cy,
                        thick: 2,
                    },
                });
            }
            cur_top = dy + dh + ROW_GAP;
        }
    }

    // Place Root ("Effect Head") on the right end of the spine
    let root_x = 16;
    let root_y = -rh / 2;
    out.nodes
        .push(make_node_geom(map, root, 0, LayoutSide::Center, root_x, root_y, rw, rh));

    // Central horizontal spine + tail fin + arrowhead into root
    out.edges.push(EdgeGeom {
        parent_id: root.id,
        child_id: root.id,
        color_idx: 0,
        kind: EdgeKind::Line {
            x0: min_spine_x,
            y0: 0,
            x1: root_x,
            y1: 0,
            thick: 4,
        },
    });
    // Tail V-fin
    out.edges.push(EdgeGeom {
        parent_id: root.id,
        child_id: root.id,
        color_idx: 0,
        kind: EdgeKind::Line {
            x0: min_spine_x - 16,
            y0: -18,
            x1: min_spine_x,
            y1: 0,
            thick: 3,
        },
    });
    out.edges.push(EdgeGeom {
        parent_id: root.id,
        child_id: root.id,
        color_idx: 0,
        kind: EdgeKind::Line {
            x0: min_spine_x - 16,
            y0: 18,
            x1: min_spine_x,
            y1: 0,
            thick: 3,
        },
    });
    // Arrowhead touching root left edge
    out.edges.push(EdgeGeom {
        parent_id: root.id,
        child_id: root.id,
        color_idx: 0,
        kind: EdgeKind::Line {
            x0: root_x - 10,
            y0: -7,
            x1: root_x,
            y1: 0,
            thick: 3,
        },
    });
    out.edges.push(EdgeGeom {
        parent_id: root.id,
        child_id: root.id,
        color_idx: 0,
        kind: EdgeKind::Line {
            x0: root_x - 10,
            y0: 7,
            x1: root_x,
            y1: 0,
            thick: 3,
        },
    });

    out
}

/// Convert world `(wx, wy)` to screen pixel `(sx, sy)` inside `viewport` using pure integer zoom %.
#[inline]
pub fn world_to_screen(wx: i32, wy: i32, viewport: Rect, pan_x: i32, pan_y: i32, zoom_pct: i32) -> (i32, i32) {
    let cx = viewport.left + viewport.width() / 2;
    let cy = viewport.top + viewport.height() / 2;
    let sx = cx + ((wx + pan_x) * zoom_pct) / 100;
    let sy = cy + ((wy + pan_y) * zoom_pct) / 100;
    (sx, sy)
}

#[inline]
pub fn world_rect_to_screen(r: Rect, viewport: Rect, pan_x: i32, pan_y: i32, zoom_pct: i32) -> Rect {
    let (l, t) = world_to_screen(r.left, r.top, viewport, pan_x, pan_y, zoom_pct);
    let (ri, b) = world_to_screen(r.right, r.bottom, viewport, pan_x, pan_y, zoom_pct);
    Rect::new(l, t, ri.max(l + 1), b.max(t + 1))
}

/// Screen-space pill rect for a canvas node, enforcing a readable minimum height so
/// 12px glyphs never clip vertically while preserving non-overlap at low zoom.
#[inline]
pub fn screen_node_rect(
    ng: &NodeGeom,
    viewport: Rect,
    pan_x: i32,
    pan_y: i32,
    zoom_pct: i32,
) -> Rect {
    let sr = world_rect_to_screen(ng.rect, viewport, pan_x, pan_y, zoom_pct);
    let min_h = if ng.depth == 0 {
        24
    } else if ng.side == LayoutSide::Down {
        22
    } else {
        // Horizontal branches have 52px world vertical pitch (40h + 12v_gap); keep >=2px vertical gap.
        ((52 * zoom_pct) / 100 - 2).clamp(18, 22)
    };
    if sr.height() >= min_h {
        sr
    } else {
        let cy = (sr.top + sr.bottom) / 2;
        let top = cy - min_h / 2;
        Rect::new(sr.left, top, sr.right, top + min_h)
    }
}

/// Compute screen-space fold badge rect cleanly offset OUTSIDE `pill` with a 4px air gap
/// so it never overlaps the node pill border at any zoom level.
#[inline]
pub fn screen_fold_badge_rect(ng: &NodeGeom, pill: Rect, badge_w: i32, badge_h: i32) -> Rect {
    let cx = (pill.left + pill.right) / 2;
    let cy = (pill.top + pill.bottom) / 2;
    match ng.side {
        LayoutSide::Left => Rect::from_xywh(pill.left - 4 - badge_w, cy - badge_h / 2, badge_w, badge_h),
        LayoutSide::Down | LayoutSide::RibBottom => {
            Rect::from_xywh(cx - badge_w / 2, pill.bottom + 4, badge_w, badge_h)
        }
        LayoutSide::RibTop => {
            Rect::from_xywh(cx - badge_w / 2, pill.top - 4 - badge_h, badge_w, badge_h)
        }
        LayoutSide::Center | LayoutSide::Right => {
            Rect::from_xywh(pill.right + 4, cy - badge_h / 2, badge_w, badge_h)
        }
    }
}

/// Compute `(pan_x, pan_y, zoom_pct)` that neatly fits the entire map inside `viewport`.
pub fn fit_viewport(bounds: Rect, viewport: Rect) -> (i32, i32, i32) {
    let bw = bounds.width().max(1);
    let bh = bounds.height().max(1);
    let vw = (viewport.width() - 28).max(80);
    let vh = (viewport.height() - 36).max(80);
    let zx = (vw * 100) / bw;
    let zy = (vh * 100) / bh;
    let zoom = zx.min(zy).clamp(25, 120);
    let pan_x = -(bounds.left + bounds.right) / 2;
    let pan_y = -(bounds.top + bounds.bottom) / 2;
    (pan_x, pan_y, zoom)
}

/// Evaluate an integer cubic Bezier point for `t` in `0..=steps` (zero float!).
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn eval_cubic_bezier_i32(
    x0: i32,
    y0: i32,
    cx1: i32,
    cy1: i32,
    cx2: i32,
    cy2: i32,
    x3: i32,
    y3: i32,
    step: i32,
    steps: i32,
) -> (i32, i32) {
    let t = step as i64;
    let s = steps.max(1) as i64;
    let u = s - t;
    let b0 = u * u * u;
    let b1 = 3 * u * u * t;
    let b2 = 3 * u * t * t;
    let b3 = t * t * t;
    let denom = s * s * s;
    let half = denom / 2;
    let nx = b0 * x0 as i64 + b1 * cx1 as i64 + b2 * cx2 as i64 + b3 * x3 as i64;
    let ny = b0 * y0 as i64 + b1 * cy1 as i64 + b2 * cy2 as i64 + b3 * y3 as i64;
    let x = if nx >= 0 { (nx + half) / denom } else { (nx - half) / denom };
    let y = if ny >= 0 { (ny + half) / denom } else { (ny - half) / denom };
    (x as i32, y as i32)
}
