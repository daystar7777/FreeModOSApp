//! Zero-Leak Exports & Workspace Persistence for AgentHub:
//! - Markdown conversation export (`chat.md`)
//! - Formatted PDF 1.4 conversation & audit report (`chat.pdf` via `studio-io`)
//! - Redacted JSON workspace round-trip (`workspace.agent.json`)
//!
//! CRITICAL SECURITY INVARIANT:
//! Raw `ProviderProfile::api_key` values are NEVER serialized into Markdown, PDF, or JSON!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use studio_io::pdf::{PdfColor, PdfDoc, PdfFont, PdfPage};

use crate::engine::{AppTab, HubState};
use crate::json::{fmt_tenths_decimal, json_str, parse_json};
use crate::model::{
    ChatMessage, MsgRole, ProviderKind, SendMode, SystemPreset, KEY_MASK_DISPLAY,
};

pub const WORKSPACE_SCHEMA: &str = "agenthub/1.0";

/// Export conversation and active session metadata to UTF-8 Markdown (`chat.md`).
/// STRICTLY REDACTED: never includes any raw API key.
pub fn export_chat_markdown(state: &HubState) -> String {
    let prof = state.active_profile();
    let mut out = String::with_capacity(2048);
    out.push_str("# AgentHub Workspace Transcript\n\n");
    out.push_str("## Session Metadata\n");
    out.push_str(&format!("- **Schema**: `{}`\n", WORKSPACE_SCHEMA));
    out.push_str(&format!(
        "- **Provider**: {} (`{}`)\n",
        prof.kind.name(),
        prof.endpoint_url
    ));
    out.push_str(&format!("- **Model**: `{}`\n", prof.model));
    out.push_str(&format!("- **System Preset**: {}\n", state.preset.name()));
    out.push_str(&format!(
        "- **Parameters**: temperature=`{}`, max_tokens=`{}`\n",
        fmt_tenths_decimal(state.temp_tenths),
        state.max_tokens
    ));
    out.push_str(&format!("- **Send Mode**: {}\n", state.send_mode.label()));
    out.push_str(&format!(
        "- **Attach Top-3 RAG**: {} (indexed docs: {}, chunks: {})\n",
        if state.attach_rag { "enabled" } else { "disabled" },
        state.rag_docs.len(),
        state.rag_chunks.len()
    ));
    out.push_str(&format!(
        "- **BYOK Auth Status**: `{}` (Zero-Leak Redacted — raw key never exported)\n\n",
        if prof.has_key() {
            KEY_MASK_DISPLAY
        } else {
            "not-configured"
        }
    ));

    out.push_str("## Conversation\n\n");
    for (idx, msg) in state.messages.iter().enumerate() {
        let role_hdr = match msg.role {
            MsgRole::User => "User",
            MsgRole::Assistant => "Assistant",
        };
        let mode_lbl = if msg.is_live { "Live API" } else { "Offline RAG" };
        out.push_str(&format!(
            "### {}. {} ({} · {} · {})\n\n",
            idx + 1,
            role_hdr,
            msg.provider_tag,
            msg.model_tag,
            mode_lbl
        ));
        out.push_str(&msg.content);
        out.push_str("\n\n");
        if !msg.citations.is_empty() {
            out.push_str("**Citations**: ");
            out.push_str(&msg.citations.join(", "));
            out.push_str("\n\n");
        }
    }

    out.push_str("## Indexed Local Knowledge (RAG)\n\n");
    for doc in &state.rag_docs {
        out.push_str(&format!(
            "- `[source:{}]` — {} ({} chunks{})\n",
            doc.path,
            doc.title,
            doc.chunk_count,
            if doc.builtin { ", built-in" } else { ", /home" }
        ));
    }

    out.push_str("\n## Installed Agents & MCP Registry\n\n");
    let installed_n = state.agents.iter().filter(|a| a.installed).count();
    out.push_str(&format!(
        "- **Detected Agents**: {}/{}\n",
        installed_n,
        state.agents.len()
    ));
    for ag in &state.agents {
        let st = if ag.installed {
            "Installed"
        } else {
            "Available"
        };
        out.push_str(&format!(
            "  - **{}** [{}] — {} (`{}`)\n",
            ag.name,
            ag.kind.badge(),
            st,
            if ag.installed {
                ag.resolved_path.clone()
            } else {
                ag.install_cmd()
            }
        ));
    }
    out.push_str("\n- **MCP Servers**:\n");
    for srv in &state.mcp_servers {
        out.push_str(&format!(
            "  - `{}` ({}, {}) — tools: `{}`\n",
            srv.name,
            srv.transport,
            if srv.enabled { "enabled" } else { "disabled" },
            srv.tools.join(", ")
        ));
    }
    out
}

/// Convert UTF-8 text into clean Base-14 PDF ASCII lines without raw `?` noise.
fn to_pdf_ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_non_ascii = false;
    for ch in s.chars() {
        match ch {
            '\n' | '\r' | '\t' => {
                in_non_ascii = false;
                out.push(' ');
            }
            c if (c as u32) >= 0x20 && (c as u32) <= 0x7E => {
                in_non_ascii = false;
                out.push(c);
            }
            _ => {
                if !in_non_ascii {
                    out.push_str("[ko]");
                    in_non_ascii = true;
                }
            }
        }
    }
    out
}

fn wrap_ascii(text: &str, max_cols: usize) -> Vec<String> {
    let clean = to_pdf_ascii(text);
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in clean.split_whitespace() {
        if cur.is_empty() {
            if word.len() <= max_cols {
                cur.push_str(word);
            } else {
                let mut rest = word;
                while rest.len() > max_cols {
                    lines.push(String::from(&rest[..max_cols]));
                    rest = &rest[max_cols..];
                }
                cur.push_str(rest);
            }
        } else if cur.len() + 1 + word.len() <= max_cols {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(cur);
            cur = String::from(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Export a formatted 2-page A4 PDF 1.4 report (`chat.pdf`) via `studio-io`.
/// STRICTLY REDACTED: never embeds any raw API key.
pub fn export_chat_pdf(state: &HubState) -> Vec<u8> {
    let prof = state.active_profile();
    let mut doc = PdfDoc::new("AgentHub AI Workspace Transcript");
    doc.author = String::from("AgentHub v0.1.0 (FreeModOS)");

    let navy = PdfColor::rgb(18, 30, 54);
    let slate = PdfColor::rgb(45, 58, 82);
    let accent = PdfColor::rgb(37, 99, 235);
    let emerald = PdfColor::rgb(16, 138, 92);
    let card_bg = PdfColor::rgb(242, 246, 252);
    let border = PdfColor::rgb(203, 213, 225);
    let ink = PdfColor::rgb(24, 32, 46);
    let muted = PdfColor::rgb(96, 112, 136);
    let white = PdfColor::rgb(255, 255, 255);

    // ---------------- Page 1: Session Summary & Conversation Transcript ----------------
    let mut p1 = PdfPage::a4();
    p1.fill_rect(0, 0, 595, 72, navy);
    p1.draw_text(
        36,
        32,
        18,
        PdfFont::HelveticaBold,
        white,
        "AgentHub — Multi-Provider AI Workspace Transcript",
    );
    p1.draw_text(
        36,
        54,
        10,
        PdfFont::Helvetica,
        PdfColor::rgb(186, 212, 248),
        "FreeModOS Native uitk Rust | Local BM25 RAG | MCP Registry | Zero-Leak BYOK",
    );

    // Metadata box
    p1.fill_rect(36, 86, 523, 74, card_bg);
    p1.stroke_rect(36, 86, 523, 74, border, 8);
    p1.draw_text(
        48,
        104,
        10,
        PdfFont::HelveticaBold,
        accent,
        &format!(
            "Provider: {}   |   Model: {}   |   Preset: {}",
            prof.kind.name(),
            to_pdf_ascii(&prof.model),
            state.preset.name()
        ),
    );
    p1.draw_text(
        48,
        122,
        9,
        PdfFont::Courier,
        slate,
        &format!(
            "Endpoint: {}   Temp: {}   MaxTokens: {}",
            to_pdf_ascii(&prof.endpoint_url),
            fmt_tenths_decimal(state.temp_tenths),
            state.max_tokens
        ),
    );
    p1.draw_text(
        48,
        140,
        9,
        PdfFont::Helvetica,
        emerald,
        &format!(
            "RAG Attach: {} ({} docs / {} chunks)  |  BYOK Auth: {} (Zero-Leak Redacted)",
            if state.attach_rag { "ON" } else { "OFF" },
            state.rag_docs.len(),
            state.rag_chunks.len(),
            if prof.has_key() {
                KEY_MASK_DISPLAY
            } else {
                "not-set"
            }
        ),
    );

    p1.draw_text(
        36,
        184,
        13,
        PdfFont::HelveticaBold,
        navy,
        "Conversation Transcript",
    );
    p1.draw_line(36, 190, 559, 190, accent, 12);

    let mut y = 208;
    for (idx, msg) in state.messages.iter().enumerate() {
        if y > 760 {
            break;
        }
        let tag_color = match msg.role {
            MsgRole::User => accent,
            MsgRole::Assistant => emerald,
        };
        let hdr = format!(
            "#{} [{}] {} ({})",
            idx + 1,
            msg.role.badge(),
            to_pdf_ascii(&msg.provider_tag),
            to_pdf_ascii(&msg.model_tag)
        );
        p1.draw_text(36, y, 10, PdfFont::HelveticaBold, tag_color, &hdr);
        y += 14;
        for line in wrap_ascii(&msg.content, 82).into_iter().take(7) {
            if y > 780 {
                break;
            }
            p1.draw_text(44, y, 9, PdfFont::Helvetica, ink, &line);
            y += 12;
        }
        if !msg.citations.is_empty() && y <= 784 {
            let cites = format!("Citations: {}", msg.citations.join(", "));
            p1.draw_text(44, y, 8, PdfFont::Courier, muted, &to_pdf_ascii(&cites));
            y += 13;
        }
        p1.draw_line(36, y, 559, y, border, 5);
        y += 12;
    }

    p1.draw_text(
        36,
        822,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Page 1 of 2 — Generated by AgentHub v0.1.0 on FreeModOS (Zero-Leak Redacted Export)",
    );
    doc.add_page(p1);

    // ---------------- Page 2: Knowledge RAG, Agents & MCP Security Audit ----------------
    let mut p2 = PdfPage::a4();
    p2.fill_rect(0, 0, 595, 56, navy);
    p2.draw_text(
        36,
        34,
        15,
        PdfFont::HelveticaBold,
        white,
        "Knowledge RAG Index, CLI/Desktop Agents & Zero-Leak BYOK Audit",
    );

    let mut y2 = 82;
    p2.draw_text(36, y2, 12, PdfFont::HelveticaBold, accent, "1. Indexed Knowledge RAG Documents");
    y2 += 18;
    for d in state.rag_docs.iter().take(10) {
        let line = format!(
            "- [source:{}] {} ({} chunks)",
            to_pdf_ascii(&d.path),
            to_pdf_ascii(&d.title),
            d.chunk_count
        );
        p2.draw_text(44, y2, 9, PdfFont::Courier, ink, &line);
        y2 += 13;
    }

    y2 += 14;
    p2.draw_text(
        36,
        y2,
        12,
        PdfFont::HelveticaBold,
        accent,
        "2. Auto-Detected FreeModOS & UpGet AI Agents (12 Catalog Entries)",
    );
    y2 += 18;
    for ag in &state.agents {
        let status = if ag.installed { "INSTALLED" } else { "AVAILABLE" };
        let detail = if ag.installed {
            to_pdf_ascii(&ag.resolved_path)
        } else {
            ag.install_cmd()
        };
        let line = format!(
            "- {:18} [{:7}] {:9}  {}",
            ag.name,
            ag.kind.badge(),
            status,
            detail
        );
        p2.draw_text(44, y2, 8, PdfFont::Courier, ink, &line);
        y2 += 12;
    }

    y2 += 14;
    p2.draw_text(
        36,
        y2,
        12,
        PdfFont::HelveticaBold,
        accent,
        "3. Local MCP Tool Registry",
    );
    y2 += 18;
    for srv in &state.mcp_servers {
        let line = format!(
            "- {:14} ({:12}) [{}] tools: {}",
            srv.name,
            srv.transport,
            if srv.enabled { "ON" } else { "OFF" },
            srv.tools.join(", ")
        );
        p2.draw_text(44, y2, 8, PdfFont::Courier, slate, &line);
        y2 += 13;
    }

    y2 += 16;
    p2.fill_rect(36, y2, 523, 66, card_bg);
    p2.stroke_rect(36, y2, 523, 66, emerald, 10);
    p2.draw_text(
        48,
        y2 + 18,
        10,
        PdfFont::HelveticaBold,
        emerald,
        "Zero-Leak BYOK Security Verification",
    );
    p2.draw_text(
        48,
        y2 + 34,
        9,
        PdfFont::Helvetica,
        ink,
        "API key field uses Role::Password + ST_SECRET with empty semantic value, masked as ******** on UI.",
    );
    p2.draw_text(
        48,
        y2 + 49,
        9,
        PdfFont::Helvetica,
        ink,
        "No secret key material is ever written to workspace.agent.json, chat.md, chat.pdf, or status text.",
    );

    p2.draw_text(
        36,
        822,
        8,
        PdfFont::HelveticaOblique,
        muted,
        "Page 2 of 2 — AgentHub v0.1.0 PDF 1.4 Export",
    );
    doc.add_page(p2);

    doc.finish()
}

/// Export strictly redacted workspace JSON (`workspace.agent.json`).
/// NEVER writes any `ProviderProfile::api_key` bytes!
pub fn export_workspace_json(state: &HubState) -> String {
    let mut out = String::with_capacity(4096);
    out.push_str("{\n");
    out.push_str(&format!("  \"schema\": {},\n", json_str(WORKSPACE_SCHEMA)));
    out.push_str(&format!("  \"app\": \"agenthub\",\n"));
    out.push_str(&format!("  \"version\": \"0.1.0\",\n"));
    out.push_str(&format!("  \"zero_leak_redacted\": true,\n"));
    out.push_str(&format!(
        "  \"active_tab\": {},\n",
        json_str(state.tab.id())
    ));
    out.push_str(&format!(
        "  \"active_provider\": {},\n",
        json_str(state.active_provider.id())
    ));
    out.push_str(&format!(
        "  \"system_preset\": {},\n",
        json_str(state.preset.id())
    ));
    out.push_str(&format!("  \"temp_tenths\": {},\n", state.temp_tenths));
    out.push_str(&format!("  \"max_tokens\": {},\n", state.max_tokens));
    out.push_str(&format!("  \"attach_rag\": {},\n", state.attach_rag));
    out.push_str(&format!(
        "  \"send_mode\": {},\n",
        json_str(match state.send_mode {
            SendMode::OfflineRag => "offline",
            SendMode::LiveApi => "live",
        })
    ));

    // Providers (strictly redacted: only boolean api_key_configured, NEVER raw key!)
    out.push_str("  \"providers\": [\n");
    for (i, p) in state.profiles.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"id\": {},\n", json_str(p.kind.id())));
        out.push_str(&format!("      \"name\": {},\n", json_str(p.kind.name())));
        out.push_str(&format!(
            "      \"endpoint_url\": {},\n",
            json_str(&p.endpoint_url)
        ));
        out.push_str(&format!("      \"model\": {},\n", json_str(&p.model)));
        out.push_str(&format!("      \"timeout_sec\": {},\n", p.timeout_sec));
        out.push_str(&format!("      \"verify_tls\": {},\n", p.verify_tls));
        out.push_str(&format!(
            "      \"api_key_configured\": {},\n",
            p.has_key()
        ));
        out.push_str(&format!(
            "      \"api_key_redacted\": {}\n",
            json_str(if p.has_key() {
                KEY_MASK_DISPLAY
            } else {
                ""
            })
        ));
        out.push_str(if i + 1 < state.profiles.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    out.push_str("  ],\n");

    // Conversation messages
    out.push_str("  \"messages\": [\n");
    for (i, m) in state.messages.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"role\": {},\n", json_str(m.role.as_str())));
        out.push_str(&format!("      \"content\": {},\n", json_str(&m.content)));
        out.push_str(&format!(
            "      \"provider\": {},\n",
            json_str(&m.provider_tag)
        ));
        out.push_str(&format!("      \"model\": {},\n", json_str(&m.model_tag)));
        out.push_str(&format!("      \"is_live\": {},\n", m.is_live));
        out.push_str("      \"citations\": [");
        for (ci, c) in m.citations.iter().enumerate() {
            if ci > 0 {
                out.push_str(", ");
            }
            out.push_str(&json_str(c));
        }
        out.push_str("]\n");
        out.push_str(if i + 1 < state.messages.len() {
            "    },\n"
        } else {
            "    }\n"
        });
    }
    out.push_str("  ],\n");

    // RAG documents metadata
    out.push_str("  \"rag_sources\": [\n");
    for (i, d) in state.rag_docs.iter().enumerate() {
        out.push_str(&format!(
            "    {{\"path\": {}, \"title\": {}, \"chunks\": {}, \"builtin\": {}}}",
            json_str(&d.path),
            json_str(&d.title),
            d.chunk_count,
            d.builtin
        ));
        out.push_str(if i + 1 < state.rag_docs.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    out.push_str("  ],\n");

    // MCP registry flags
    out.push_str("  \"mcp_servers\": [\n");
    for (i, s) in state.mcp_servers.iter().enumerate() {
        out.push_str(&format!(
            "    {{\"id\": {}, \"transport\": {}, \"enabled\": {}, \"detected\": {}}}",
            json_str(s.id),
            json_str(s.transport),
            s.enabled,
            s.detected
        ));
        out.push_str(if i + 1 < state.mcp_servers.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

/// Restore non-secret workspace state from a previously saved `workspace.agent.json`.
pub fn import_workspace_json(state: &mut HubState, raw: &str) -> Result<(), String> {
    let root = parse_json(raw)?;

    if let Some(tab_s) = root.get("active_tab").and_then(|v| v.as_str()) {
        if let Some(t) = AppTab::from_id(tab_s) {
            state.tab = t;
        }
    }
    if let Some(pid) = root.get("active_provider").and_then(|v| v.as_str()) {
        if let Some(k) = ProviderKind::from_id(pid) {
            state.active_provider = k;
        }
    }
    if let Some(ps) = root.get("system_preset").and_then(|v| v.as_str()) {
        if let Some(p) = SystemPreset::from_id(ps) {
            state.preset = p;
        }
    }
    if let Some(t) = root.get("temp_tenths").and_then(|v| v.as_i64()) {
        state.temp_tenths = (t as i32).clamp(0, 20);
    }
    if let Some(mt) = root.get("max_tokens").and_then(|v| v.as_i64()) {
        state.max_tokens = (mt as u32).clamp(128, 8192);
    }
    if let Some(ar) = root.get("attach_rag").and_then(|v| v.as_bool()) {
        state.attach_rag = ar;
    }
    if let Some(sm) = root.get("send_mode").and_then(|v| v.as_str()) {
        state.send_mode = if sm == "live" {
            SendMode::LiveApi
        } else {
            SendMode::OfflineRag
        };
    }

    if let Some(provs) = root.get("providers").and_then(|v| v.as_arr()) {
        for pv in provs {
            let Some(id) = pv.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(kind) = ProviderKind::from_id(id) else {
                continue;
            };
            let slot = &mut state.profiles[kind.index()];
            if let Some(url) = pv.get("endpoint_url").and_then(|v| v.as_str()) {
                if !url.is_empty() {
                    slot.endpoint_url = String::from(url);
                }
            }
            if let Some(m) = pv.get("model").and_then(|v| v.as_str()) {
                if !m.is_empty() {
                    slot.model = String::from(m);
                }
            }
            if let Some(ts) = pv.get("timeout_sec").and_then(|v| v.as_i64()) {
                slot.timeout_sec = (ts as u16).clamp(2, 30);
            }
            if let Some(vt) = pv.get("verify_tls").and_then(|v| v.as_bool()) {
                slot.verify_tls = vt;
            }
            // Note: raw api_key is NEVER restored from disk (always stays empty until entered)
        }
    }

    if let Some(msgs) = root.get("messages").and_then(|v| v.as_arr()) {
        let mut restored = Vec::new();
        for mv in msgs.iter().take(64) {
            let role = match mv.get("role").and_then(|v| v.as_str()) {
                Some("user") => MsgRole::User,
                Some("assistant") => MsgRole::Assistant,
                _ => continue,
            };
            let content = mv
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if content.is_empty() {
                continue;
            }
            let provider_tag = String::from(
                mv.get("provider")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Ollama"),
            );
            let model_tag = String::from(
                mv.get("model")
                    .and_then(|v| v.as_str())
                    .unwrap_or("qwen2.5-coder:7b"),
            );
            let is_live = mv.get("is_live").and_then(|v| v.as_bool()).unwrap_or(false);
            let mut citations = Vec::new();
            if let Some(c_arr) = mv.get("citations").and_then(|v| v.as_arr()) {
                for cv in c_arr {
                    if let Some(cs) = cv.as_str() {
                        citations.push(String::from(cs));
                    }
                }
            }
            restored.push(ChatMessage {
                role,
                content: String::from(content),
                provider_tag,
                model_tag,
                citations,
                is_live,
            });
        }
        if !restored.is_empty() {
            state.messages = restored;
        }
    }

    if let Some(mcps) = root.get("mcp_servers").and_then(|v| v.as_arr()) {
        for sv in mcps {
            if let Some(id) = sv.get("id").and_then(|v| v.as_str()) {
                if let Some(slot) = state.mcp_servers.iter_mut().find(|s| s.id == id) {
                    if let Some(en) = sv.get("enabled").and_then(|v| v.as_bool()) {
                        slot.enabled = en;
                    }
                }
            }
        }
    }

    Ok(())
}
