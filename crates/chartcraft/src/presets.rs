//! ChartCraft — 4 curated showcase presets across Flowchart, Sequence, ERD,
//! and Architecture modes, plus quick bidirectional Mermaid demo snippets.

use alloc::{string::String, vec, vec::Vec};

use crate::model::{DiagramEdge, DiagramMode, DiagramNode, LayoutDir, NodeShape};

pub struct PresetGraph {
    pub mode: DiagramMode,
    pub title: String,
    pub layout_dir: LayoutDir,
    pub orthogonal: bool,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
    pub selected_node: Option<u32>,
    pub selected_edge: Option<u32>,
}

fn node(
    id: u32,
    code_id: &str,
    label: &str,
    shape: NodeShape,
    color_idx: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> DiagramNode {
    DiagramNode {
        id,
        code_id: String::from(code_id),
        label: String::from(label),
        shape,
        color_idx,
        x,
        y,
        w,
        h,
    }
}

fn edge(id: u32, from: u32, to: u32, label: &str, dashed: bool, erd_rel: &str) -> DiagramEdge {
    DiagramEdge {
        id,
        from,
        to,
        label: String::from(label),
        dashed,
        erd_rel: String::from(erd_rel),
    }
}

pub fn build_preset(mode: DiagramMode) -> PresetGraph {
    match mode {
        DiagramMode::Flowchart => preset_ai_agent_flowchart(),
        DiagramMode::Sequence => preset_oauth_pqc_sequence(),
        DiagramMode::Erd => preset_appstore_erd(),
        DiagramMode::Architecture => preset_host_microkernel_arch(),
    }
}

/// Preset 1: "FreeModOS AI Agent Architecture"
/// 7 crisp nodes spanning ALL 5 shapes (Stadium, Rounded, Diamond, Cylinder, Rect)
/// and ALL 6 accent colors, laid out cleanly across 640x344 with zero crossings.
fn preset_ai_agent_flowchart() -> PresetGraph {
    let nodes = vec![
        node(1, "U", "User Intent", NodeShape::Stadium, 0, 16, 152, 98, 42),
        node(2, "P", "Agent Planner", NodeShape::Rounded, 1, 164, 150, 108, 46),
        node(3, "G", "Policy Check", NodeShape::Diamond, 3, 320, 52, 122, 58),
        node(4, "M", "Memory Vault", NodeShape::Cylinder, 5, 320, 242, 122, 56),
        node(5, "T", "Tool Sandbox", NodeShape::Rect, 2, 496, 58, 126, 44),
        node(6, "C", "UITK Compositor", NodeShape::Rect, 0, 496, 152, 126, 44),
        node(7, "O", "Verified Output", NodeShape::Stadium, 4, 496, 250, 126, 42),
    ];
    let edges = vec![
        edge(1, 1, 2, "Prompt", false, ""),
        edge(2, 2, 3, "Verify", false, ""),
        edge(3, 2, 4, "Recall", false, ""),
        edge(4, 3, 5, "Allow", false, ""),
        edge(5, 5, 6, "Render", false, ""),
        edge(6, 4, 6, "Context", true, ""),
        edge(7, 6, 7, "Output", false, ""),
    ];
    PresetGraph {
        mode: DiagramMode::Flowchart,
        title: String::from(DiagramMode::Flowchart.preset_title()),
        layout_dir: LayoutDir::Lr,
        orthogonal: true,
        nodes,
        edges,
        selected_node: Some(2),
        selected_edge: Some(1),
    }
}

/// Preset 2: "OAuth2 + PQC Store Publish"
/// Sequence-diagram workflow with bidirectional calls & dashed replies.
fn preset_oauth_pqc_sequence() -> PresetGraph {
    let nodes = vec![
        node(1, "CLI", "Dev CLI", NodeShape::Stadium, 0, 18, 152, 94, 42),
        node(2, "AUTH", "OAuth2 IDP", NodeShape::Rounded, 1, 166, 56, 112, 46),
        node(3, "PQC", "ML-DSA Sign", NodeShape::Diamond, 3, 166, 232, 118, 58),
        node(4, "API", "Store API", NodeShape::Rect, 2, 344, 150, 112, 46),
        node(5, "REG", "Package DB", NodeShape::Cylinder, 5, 506, 146, 114, 56),
    ];
    let edges = vec![
        edge(1, 1, 2, "Auth Req", false, ""),
        edge(2, 2, 1, "JWT Token", true, ""),
        edge(3, 1, 3, "Sign FMP", false, ""),
        edge(4, 3, 4, "ML-DSA Sig", false, ""),
        edge(5, 4, 5, "Publish", false, ""),
        edge(6, 5, 4, "201 OK", true, ""),
    ];
    PresetGraph {
        mode: DiagramMode::Sequence,
        title: String::from(DiagramMode::Sequence.preset_title()),
        layout_dir: LayoutDir::Lr,
        orthogonal: true,
        nodes,
        edges,
        selected_node: Some(3),
        selected_edge: Some(4),
    }
}

/// Preset 3: "App Store Relational Schema"
/// ERD entities with standard Mermaid crow's-foot cardinality notations.
fn preset_appstore_erd() -> PresetGraph {
    let nodes = vec![
        node(1, "DEVELOPERS", "DEVELOPERS", NodeShape::Rect, 0, 20, 150, 114, 46),
        node(2, "APPLICATIONS", "APPLICATIONS", NodeShape::Rect, 1, 194, 150, 122, 46),
        node(3, "RELEASES", "RELEASES", NodeShape::Cylinder, 2, 376, 62, 112, 54),
        node(4, "PQC_SIGS", "PQC_SIGS", NodeShape::Diamond, 3, 514, 62, 108, 56),
        node(5, "REVIEWS", "REVIEWS", NodeShape::Rounded, 4, 376, 236, 112, 46),
        node(6, "AUDIT_LOG", "AUDIT_LOG", NodeShape::Cylinder, 5, 514, 232, 108, 54),
    ];
    let edges = vec![
        edge(1, 1, 2, "publishes", false, "||--o{"),
        edge(2, 2, 3, "versions", false, "||--|{"),
        edge(3, 3, 4, "signed_by", false, "||--||"),
        edge(4, 2, 5, "receives", false, "||--o{"),
        edge(5, 5, 6, "logged_in", true, "}o--||"),
    ];
    PresetGraph {
        mode: DiagramMode::Erd,
        title: String::from(DiagramMode::Erd.preset_title()),
        layout_dir: LayoutDir::Lr,
        orthogonal: true,
        nodes,
        edges,
        selected_node: Some(2),
        selected_edge: Some(1),
    }
}

/// Preset 4: "Host Player <-> Microkernel"
/// Architecture diagram bridging Host Player, VirtIO, Microkernel, Compsrv, UITK & VFS.
fn preset_host_microkernel_arch() -> PresetGraph {
    let nodes = vec![
        node(1, "HOST", "Host Player", NodeShape::Stadium, 0, 18, 152, 108, 42),
        node(2, "VIO", "VirtIO Ring", NodeShape::Rounded, 1, 174, 150, 108, 46),
        node(3, "KERN", "Microkernel", NodeShape::Diamond, 3, 326, 144, 118, 58),
        node(4, "COMP", "Compsrv SHM", NodeShape::Rect, 2, 496, 56, 124, 44),
        node(5, "UITK", "UITK Native", NodeShape::Rounded, 4, 496, 152, 124, 44),
        node(6, "VFS", "VFS Storage", NodeShape::Cylinder, 5, 496, 244, 124, 54),
    ];
    let edges = vec![
        edge(1, 1, 2, "Input/Fb", false, ""),
        edge(2, 2, 3, "IPC IRQ", false, ""),
        edge(3, 3, 4, "SHM Map", false, ""),
        edge(4, 4, 5, "UiEvent", false, ""),
        edge(5, 5, 4, "Commit", true, ""),
        edge(6, 3, 6, "Block IO", false, ""),
    ];
    PresetGraph {
        mode: DiagramMode::Architecture,
        title: String::from(DiagramMode::Architecture.preset_title()),
        layout_dir: LayoutDir::Lr,
        orthogonal: true,
        nodes,
        edges,
        selected_node: Some(3),
        selected_edge: Some(3),
    }
}

/// Built-in Mermaid snippets cycled by the `Demo .mmd` toolbar action to showcase
/// instant live `.mmd` -> visual graph bidirectional parsing.
pub const MERMAID_DEMO_SNIPPETS: [&str; 3] = [
    "flowchart LR\n    A([Client]) -->|HTTPS| B{API Gateway}\n    B -->|Auth| C(Token Service)\n    B -->|Query| D[(SQLite Store)]\n    D -->|Rows| E[JSON Render]",
    "flowchart TD\n    S([Build Start]) --> L[Cargo Test]\n    L --> C{Zero Floats?}\n    C -->|Yes| E[ELF Release]\n    C -->|No| F[Fix Clippy]\n    E --> P[(FMP Bundle)]",
    "sequenceDiagram\n    participant U as User\n    participant A as Agent\n    participant S as Sandbox\n    U->>A: Run Task\n    A->>S: Semantic Act\n    S-->>A: State Diff\n    A-->>U: Summary",
];
