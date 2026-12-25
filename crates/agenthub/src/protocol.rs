//! Multi-provider HTTP/JSON request envelope formatting, response extraction,
//! integer token estimation, and bilingual Offline RAG/Simulated Assistant.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::json::{fmt_tenths_decimal, json_str, parse_json};
use crate::model::{
    ChatMessage, MsgRole, ProviderKind, ProviderProfile, RagHit, SystemPreset, KEY_MASK_DISPLAY,
};
use crate::rag::format_rag_context_block;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub fn parse_url(raw: &str) -> Option<ParsedUrl> {
    let trimmed = raw.trim();
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return None;
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return None;
    }
    let (host, port) = match authority.rfind(':') {
        Some(colon) => {
            let h = &authority[..colon];
            let p_str = &authority[colon + 1..];
            if h.is_empty() || p_str.is_empty() {
                return None;
            }
            let p: u16 = p_str.parse().ok()?;
            (h, p)
        }
        None => (authority, if https { 443 } else { 80 }),
    };
    Some(ParsedUrl {
        https,
        host: String::from(host),
        port,
        path: String::from(path),
    })
}

pub fn parse_ipv4(host: &str) -> Option<[u8; 4]> {
    let mut parts = host.split('.');
    let a: u8 = parts.next()?.parse().ok()?;
    let b: u8 = parts.next()?.parse().ok()?;
    let c: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([a, b, c, d])
}

/// Pure-integer token estimator (zero-float).
/// Approximates ~4 ASCII bytes per token and ~0.75 tokens per CJK/Hangul char.
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut ascii_bytes = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_bytes += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    let ascii_toks = (ascii_bytes + 3) / 4;
    let ko_toks = (non_ascii_chars * 3 + 3) / 4;
    (ascii_toks + ko_toks).max(1)
}

/// Estimate total tokens for active system prompt + RAG context + thread messages + draft.
pub fn estimate_conversation_tokens(
    preset: SystemPreset,
    rag_context: &str,
    messages: &[ChatMessage],
    draft: &str,
) -> usize {
    let mut total = estimate_tokens(preset.prompt());
    if !rag_context.is_empty() {
        total += estimate_tokens(rag_context);
    }
    for m in messages {
        total += 4 + estimate_tokens(&m.content);
    }
    if !draft.is_empty() {
        total += estimate_tokens(draft);
    }
    total
}

/// Build the exact provider-specific JSON request body for live HTTP/HTTPS API dispatch.
/// NEVER includes any API key inside the JSON body.
pub fn build_provider_request_json(
    profile: &ProviderProfile,
    preset: SystemPreset,
    messages: &[ChatMessage],
    rag_hits: &[RagHit],
    attach_rag: bool,
    temp_tenths: i32,
    max_tokens: u32,
) -> String {
    let mut full_system = String::from(preset.prompt());
    if attach_rag && !rag_hits.is_empty() {
        full_system.push_str("\n\n");
        full_system.push_str(&format_rag_context_block(rag_hits));
    }
    let temp_str = fmt_tenths_decimal(temp_tenths.clamp(0, 20));
    let model_j = json_str(&profile.model);

    match profile.kind {
        ProviderKind::OllamaLocal => {
            // Ollama native /api/chat envelope
            let mut out = format!(
                "{{\"model\":{},\"stream\":false,\"options\":{{\"temperature\":{},\"num_predict\":{}}},\"messages\":[{{\"role\":\"system\",\"content\":{}}}",
                model_j,
                temp_str,
                max_tokens,
                json_str(&full_system)
            );
            for m in messages.iter().rev().take(12).rev() {
                out.push_str(&format!(
                    ",{{\"role\":{},\"content\":{}}}",
                    json_str(m.role.as_str()),
                    json_str(&m.content)
                ));
            }
            out.push_str("]}");
            out
        }
        ProviderKind::Anthropic => {
            // Anthropic /v1/messages envelope
            let mut out = format!(
                "{{\"model\":{},\"max_tokens\":{},\"temperature\":{},\"system\":{},\"messages\":[",
                model_j,
                max_tokens,
                temp_str,
                json_str(&full_system)
            );
            let mut first = true;
            for m in messages.iter().rev().take(12).rev() {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str(&format!(
                    "{{\"role\":{},\"content\":{}}}",
                    json_str(m.role.as_str()),
                    json_str(&m.content)
                ));
            }
            out.push_str("]}");
            out
        }
        ProviderKind::Gemini if profile.endpoint_url.contains(":generateContent") => {
            // Native Gemini v1beta :generateContent envelope
            let mut out = format!(
                "{{\"systemInstruction\":{{\"parts\":[{{\"text\":{}}}]}},\"contents\":[",
                json_str(&full_system)
            );
            let mut first = true;
            for m in messages.iter().rev().take(12).rev() {
                if !first {
                    out.push(',');
                }
                first = false;
                let g_role = match m.role {
                    MsgRole::User => "user",
                    MsgRole::Assistant => "model",
                };
                out.push_str(&format!(
                    "{{\"role\":\"{}\",\"parts\":[{{\"text\":{}}}]}}",
                    g_role,
                    json_str(&m.content)
                ));
            }
            out.push_str(&format!(
                "],\"generationConfig\":{{\"temperature\":{},\"maxOutputTokens\":{}}}}}",
                temp_str, max_tokens
            ));
            out
        }
        ProviderKind::OpenAi
        | ProviderKind::Gemini
        | ProviderKind::OpenRouter
        | ProviderKind::CustomOpenAi => {
            // OpenAI-compatible /v1/chat/completions envelope
            let mut out = format!(
                "{{\"model\":{},\"temperature\":{},\"max_tokens\":{},\"messages\":[{{\"role\":\"system\",\"content\":{}}}",
                model_j,
                temp_str,
                max_tokens,
                json_str(&full_system)
            );
            for m in messages.iter().rev().take(12).rev() {
                out.push_str(&format!(
                    ",{{\"role\":{},\"content\":{}}}",
                    json_str(m.role.as_str()),
                    json_str(&m.content)
                ));
            }
            out.push_str("]}");
            out
        }
    }
}

/// Build an HTTP/1.1 POST wire request.
/// SECURITY: Always pass `redact_secret = true` for any UI display, preview, or test log!
/// Pass `redact_secret = false` ONLY inside `net.rs` right before `send_all`, then zeroize!
pub fn build_http_wire_request(
    profile: &ProviderProfile,
    json_body: &str,
    redact_secret: bool,
) -> Option<(ParsedUrl, String)> {
    let parsed = parse_url(&profile.endpoint_url)?;
    let host_hdr = if (parsed.https && parsed.port == 443) || (!parsed.https && parsed.port == 80) {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };

    let mut req = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: AgentHub/0.1 FreeModOS\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        parsed.path,
        host_hdr,
        json_body.len()
    );

    let key_val = if redact_secret {
        if profile.has_key() {
            KEY_MASK_DISPLAY
        } else {
            ""
        }
    } else {
        profile.api_key.as_str()
    };

    match profile.kind {
        ProviderKind::Anthropic => {
            req.push_str("anthropic-version: 2023-06-01\r\n");
            if !key_val.is_empty() {
                req.push_str("x-api-key: ");
                req.push_str(key_val);
                req.push_str("\r\n");
            }
        }
        ProviderKind::Gemini if profile.endpoint_url.contains(":generateContent") => {
            if !key_val.is_empty() {
                req.push_str("x-goog-api-key: ");
                req.push_str(key_val);
                req.push_str("\r\n");
            }
        }
        ProviderKind::OpenRouter => {
            req.push_str("HTTP-Referer: https://freemodos.com\r\nX-Title: AgentHub\r\n");
            if !key_val.is_empty() {
                req.push_str("Authorization: Bearer ");
                req.push_str(key_val);
                req.push_str("\r\n");
            }
        }
        ProviderKind::OllamaLocal => {
            if !key_val.is_empty() {
                req.push_str("Authorization: Bearer ");
                req.push_str(key_val);
                req.push_str("\r\n");
            }
        }
        ProviderKind::OpenAi | ProviderKind::Gemini | ProviderKind::CustomOpenAi => {
            if !key_val.is_empty() {
                req.push_str("Authorization: Bearer ");
                req.push_str(key_val);
                req.push_str("\r\n");
            }
        }
    }

    req.push_str("\r\n");
    req.push_str(json_body);
    Some((parsed, req))
}

/// Build an HTTP/1.1 GET endpoint health probe request (used ONLY on explicit "Test Endpoint").
pub fn build_http_probe_request(
    profile: &ProviderProfile,
    redact_secret: bool,
) -> Option<(ParsedUrl, String)> {
    let mut parsed = parse_url(&profile.endpoint_url)?;
    parsed.path = match profile.kind {
        ProviderKind::OllamaLocal => String::from("/api/tags"),
        ProviderKind::Gemini if profile.endpoint_url.contains(":generateContent") => {
            String::from("/v1beta/models")
        }
        _ => String::from("/v1/models"),
    };
    let host_hdr = if (parsed.https && parsed.port == 443) || (!parsed.https && parsed.port == 80) {
        parsed.host.clone()
    } else {
        format!("{}:{}", parsed.host, parsed.port)
    };
    let mut req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: AgentHub/0.1 FreeModOS\r\nAccept: application/json\r\nConnection: close\r\n",
        parsed.path, host_hdr
    );
    let key_val = if redact_secret {
        if profile.has_key() {
            KEY_MASK_DISPLAY
        } else {
            ""
        }
    } else {
        profile.api_key.as_str()
    };
    if profile.kind == ProviderKind::Anthropic {
        req.push_str("anthropic-version: 2023-06-01\r\n");
        if !key_val.is_empty() {
            req.push_str("x-api-key: ");
            req.push_str(key_val);
            req.push_str("\r\n");
        }
    } else if profile.kind == ProviderKind::Gemini && profile.endpoint_url.contains(":generateContent") {
        if !key_val.is_empty() {
            req.push_str("x-goog-api-key: ");
            req.push_str(key_val);
            req.push_str("\r\n");
        }
    } else if !key_val.is_empty() {
        req.push_str("Authorization: Bearer ");
        req.push_str(key_val);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    Some((parsed, req))
}

/// Extract assistant text from Ollama, OpenAI, Anthropic, or Gemini JSON response bodies.
pub fn extract_assistant_reply(kind: ProviderKind, raw_body: &str) -> Result<String, String> {
    let val = parse_json(raw_body.trim())?;

    if let Some(err_msg) = val
        .get("error")
        .and_then(|e| e.get("message").or(Some(e)))
        .and_then(|v| v.as_str())
    {
        return Err(format!("API error: {err_msg}"));
    }

    match kind {
        ProviderKind::OllamaLocal => {
            if let Some(txt) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|v| v.as_str())
            {
                return Ok(String::from(txt));
            }
            if let Some(txt) = val.get("response").and_then(|v| v.as_str()) {
                return Ok(String::from(txt));
            }
        }
        ProviderKind::Anthropic => {
            if let Some(txt) = val
                .get("content")
                .and_then(|c| c.index(0))
                .and_then(|item| item.get("text"))
                .and_then(|v| v.as_str())
            {
                return Ok(String::from(txt));
            }
        }
        ProviderKind::Gemini => {
            if let Some(txt) = val
                .get("candidates")
                .and_then(|c| c.index(0))
                .and_then(|c0| c0.get("content"))
                .and_then(|ct| ct.get("parts"))
                .and_then(|p| p.index(0))
                .and_then(|p0| p0.get("text"))
                .and_then(|v| v.as_str())
            {
                return Ok(String::from(txt));
            }
        }
        _ => {}
    }

    // OpenAI / OpenRouter / Custom / Gemini OpenAI-compat fallback
    if let Some(txt) = val
        .get("choices")
        .and_then(|c| c.index(0))
        .and_then(|c0| c0.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|v| v.as_str())
    {
        return Ok(String::from(txt));
    }

    Err(String::from("Unrecognized JSON response schema"))
}

fn contains_hangul(s: &str) -> bool {
    s.chars().any(|ch| {
        let c = ch as u32;
        (0xAC00..=0xD7A3).contains(&c) || (0x3131..=0x318E).contains(&c)
    })
}

/// Generate an instant bilingual Offline RAG / Simulated Assistant response grounded in local hits.
pub fn generate_offline_reply(
    prompt: &str,
    preset: SystemPreset,
    profile: &ProviderProfile,
    rag_hits: &[RagHit],
    attach_rag: bool,
) -> (String, Vec<String>) {
    let is_ko = contains_hangul(prompt);
    let mut citations = Vec::new();
    let mut out = String::new();

    if is_ko {
        out.push_str(&format!(
            "[오프라인 {} · {} ({})] 요청을 분석했습니다.\n",
            preset.name(),
            profile.kind.short_name(),
            profile.model
        ));
    } else {
        out.push_str(&format!(
            "[Offline {} · {} ({})] Analyzed your prompt.\n",
            preset.name(),
            profile.kind.short_name(),
            profile.model
        ));
    }

    if attach_rag && !rag_hits.is_empty() {
        if is_ko {
            out.push_str("로컬 BM25 RAG 상위 근거:\n");
        } else {
            out.push_str("Grounded local BM25 RAG context:\n");
        }
        for hit in rag_hits.iter().take(3) {
            if !citations.contains(&hit.citation) {
                citations.push(hit.citation.clone());
            }
            out.push_str(&format!(
                "- {} (score {}) — {}\n",
                hit.citation, hit.score, hit.snippet
            ));
        }
    }

    match preset {
        SystemPreset::CodingAgent => {
            if is_ko {
                out.push_str("구현 체크리스트: `no_std + alloc`, `#![deny(clippy::float_arithmetic)]`, 힙 박싱 상태(`Box<App>`), 시멘틱 노드 `<= 96` 및 키 제로리크(`ST_SECRET`)를 확인하세요.");
            } else {
                out.push_str("Implementation checklist: verify `no_std + alloc`, `#![deny(clippy::float_arithmetic)]`, heap-boxed state (`Box<App>`), bounded semantic nodes (`<= 96`), and volatile key zeroization.");
            }
        }
        SystemPreset::Architect => {
            if is_ko {
                out.push_str("아키텍처 권장: 순수 엔진/프로토콜 모듈과 OS UI/네트워크 계층을 분리하고 `FsBackend`(`NativeFs`/`MemoryFs`)로 호스트 단위 테스트를 검증하세요.");
            } else {
                out.push_str("Architecture guidance: decouple pure engine/RAG/protocol modules from bare-metal `uitk`/`NetClient` layers and validate via `MemoryFs` host tests.");
            }
        }
        SystemPreset::Translator => {
            if is_ko {
                out.push_str("번역 요약(EN): FreeModOS AgentHub unifies multi-provider chat, local BM25 RAG with [source:path] citations, MCP inspection, and zero-leak BYOK security.");
            } else {
                out.push_str("번역 요약(KO): AgentHub는 멀티 프로바이더 AI 채팅, 로컬 BM25 RAG([source:path] 인용), MCP 도구 검사 및 제로리크 BYOK 보안을 하나로 통합합니다.");
            }
        }
        SystemPreset::DocsWriter => {
            if is_ko {
                out.push_str("문서 초안: `## 개요`, `## 주요 기능`, `## 보안 모델(Zero-Leak BYOK)`, `## 실행 방법` 4개 섹션으로 구성하고 `chat.md` / `chat.pdf`로 즉시 내보낼 수 있습니다.");
            } else {
                out.push_str("Documentation outline: structure into Overview, Features, Zero-Leak BYOK Security, and Launch steps — ready to export as `chat.md`, `chat.pdf`, or `workspace.agent.json`.");
            }
        }
    }

    (out, citations)
}

/// Build a strictly redacted wire preview string for Tab 4 (NEVER leaks any raw key!).
pub fn build_redacted_wire_preview(
    profile: &ProviderProfile,
    preset: SystemPreset,
    temp_tenths: i32,
    max_tokens: u32,
) -> String {
    let sample_msg = [ChatMessage {
        role: MsgRole::User,
        content: String::from("Ping AgentHub provider envelope"),
        provider_tag: String::from(profile.kind.short_name()),
        model_tag: profile.model.clone(),
        citations: Vec::new(),
        is_live: false,
    }];
    let body = build_provider_request_json(
        profile,
        preset,
        &sample_msg,
        &[],
        false,
        temp_tenths,
        max_tokens,
    );
    match build_http_wire_request(profile, &body, true) {
        Some((_, wire)) => wire,
        None => String::from("(Invalid endpoint URL — expected http:// or https://)"),
    }
}
