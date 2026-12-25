//! Non-recursive heap-stack XML DOM parser & streaming XML writer for OOXML and SVG.
//!
//! Safely handles namespaces (`w:p`, `a:t`, `p:sp`, `r:id`), XML declarations, comments,
//! CDATA sections, self-closing tags, numeric & named entities, and UTF-8 Korean text.

use alloc::{string::String, vec::Vec};

pub const MAX_XML_DEPTH: usize = 64;
pub const MAX_XML_NODES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlNode {
    Elem(XmlElem),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElem {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<XmlNode>,
}

/// Strip XML namespace prefix (`"w:p"` -> `"p"`, `"svg"` -> `"svg"`).
#[inline]
pub fn local_name(qname: &str) -> &str {
    match qname.rfind(':') {
        Some(idx) => &qname[idx + 1..],
        None => qname,
    }
}

impl XmlElem {
    #[inline]
    pub fn local(&self) -> &str {
        local_name(&self.name)
    }

    /// Look up attribute by exact name first, then by local name (ignoring namespace prefix).
    pub fn attr(&self, key: &str) -> Option<&str> {
        if let Some((_, v)) = self.attrs.iter().find(|(k, _)| k == key) {
            return Some(v.as_str());
        }
        let target_local = local_name(key);
        self.attrs
            .iter()
            .find(|(k, _)| local_name(k) == target_local)
            .map(|(_, v)| v.as_str())
    }

    /// Return first direct child element matching exact or local name.
    pub fn child(&self, name: &str) -> Option<&XmlElem> {
        let want = local_name(name);
        self.children.iter().find_map(|n| match n {
            XmlNode::Elem(e) if e.name == name || e.local() == want => Some(e),
            _ => None,
        })
    }

    /// Iterate all direct child elements matching exact or local name.
    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlElem> {
        let want = local_name(name);
        self.children.iter().filter_map(move |n| match n {
            XmlNode::Elem(e) if e.name == name || e.local() == want => Some(e),
            _ => None,
        })
    }

    /// Iterate all direct child elements.
    pub fn child_elems(&self) -> impl Iterator<Item = &XmlElem> {
        self.children.iter().filter_map(|n| match n {
            XmlNode::Elem(e) => Some(e),
            _ => None,
        })
    }

    /// Collect all descendant text iteratively (zero call-stack recursion!).
    pub fn text_content(&self) -> String {
        let mut out = String::new();
        let mut stack: Vec<&XmlNode> = self.children.iter().rev().collect();
        while let Some(node) = stack.pop() {
            match node {
                XmlNode::Text(t) => out.push_str(t),
                XmlNode::Elem(e) => {
                    for ch in e.children.iter().rev() {
                        stack.push(ch);
                    }
                }
            }
        }
        out
    }

    /// Find all descendant elements matching a local name iteratively (document order).
    pub fn find_all<'a>(&'a self, name: &str) -> Vec<&'a XmlElem> {
        let want = local_name(name);
        let mut out = Vec::new();
        let mut stack: Vec<&XmlElem> = Vec::new();
        for n in self.children.iter().rev() {
            if let XmlNode::Elem(ch) = n {
                stack.push(ch);
            }
        }
        while let Some(el) = stack.pop() {
            if el.name == name || el.local() == want {
                out.push(el);
            }
            for ch in el.children.iter().rev() {
                if let XmlNode::Elem(sub) = ch {
                    stack.push(sub);
                }
            }
        }
        out
    }
}

/// Decode XML character & named entities cleanly into UTF-8.
pub fn unescape_xml(s: &str) -> String {
    if !s.contains('&') {
        return String::from(s);
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(rel) = s[i..].find(';') {
                let ent = &s[i + 1..i + rel];
                let decoded = match ent {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some(' '),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32)
                    }
                    _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    i += rel + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Escape text or attribute values for XML 1.0 output.
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.')
}

/// Parse an XML document into its root `XmlElem` using an explicit heap stack.
pub fn parse_xml(input: &str) -> Result<XmlElem, String> {
    let s = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let b = s.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<XmlElem> = Vec::new();
    let mut root: Option<XmlElem> = None;
    let mut node_count = 0usize;

    while pos < b.len() {
        if b[pos] == b'<' {
            // Comments: <!-- ... -->
            if s[pos..].starts_with("<!--") {
                if let Some(end) = s[pos + 4..].find("-->") {
                    pos += 4 + end + 3;
                    continue;
                }
                return Err(String::from("XML unterminated comment"));
            }
            // CDATA: <![CDATA[ ... ]]>
            if s[pos..].starts_with("<![CDATA[") {
                if let Some(end) = s[pos + 9..].find("]]>") {
                    let txt = &s[pos + 9..pos + 9 + end];
                    if let Some(top) = stack.last_mut() {
                        top.children.push(XmlNode::Text(String::from(txt)));
                    }
                    pos += 9 + end + 3;
                    continue;
                }
                return Err(String::from("XML unterminated CDATA"));
            }
            // Processing instructions: <? ... ?>
            if s[pos..].starts_with("<?") {
                if let Some(end) = s[pos + 2..].find("?>") {
                    pos += 2 + end + 2;
                    continue;
                }
                return Err(String::from("XML unterminated PI"));
            }
            // DOCTYPE / declarations: <! ... >
            if s[pos..].starts_with("<!") {
                let mut depth = 1usize;
                pos += 2;
                while pos < b.len() && depth > 0 {
                    if b[pos] == b'<' {
                        depth += 1;
                    } else if b[pos] == b'>' {
                        depth -= 1;
                    }
                    pos += 1;
                }
                continue;
            }
            // Closing tag: </name>
            if s[pos..].starts_with("</") {
                pos += 2;
                while pos < b.len() && is_ws(b[pos]) {
                    pos += 1;
                }
                let start = pos;
                while pos < b.len() && is_name_char(b[pos]) {
                    pos += 1;
                }
                let close_name = &s[start..pos];
                while pos < b.len() && b[pos] != b'>' {
                    pos += 1;
                }
                if pos < b.len() {
                    pos += 1;
                }
                if let Some(mut finished) = stack.pop() {
                    // Lenient mismatch handling for HTML/SVG-like quirks: pop up to matching tag if needed
                    if finished.name != close_name && !stack.is_empty() {
                        let mut temp = Vec::new();
                        temp.push(finished);
                        let mut matched = None;
                        while let Some(cand) = stack.pop() {
                            if cand.name == close_name {
                                matched = Some(cand);
                                break;
                            }
                            temp.push(cand);
                        }
                        if let Some(mut m) = matched {
                            for extra in temp.into_iter().rev() {
                                m.children.push(XmlNode::Elem(extra));
                            }
                            finished = m;
                        } else {
                            // Restore stack except top
                            finished = temp.remove(0);
                            for back in temp.into_iter().rev() {
                                stack.push(back);
                            }
                        }
                    }
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(XmlNode::Elem(finished));
                    } else {
                        root = Some(finished);
                    }
                }
                continue;
            }

            // Opening tag: <name attr="val" ...> or <name ... />
            pos += 1;
            while pos < b.len() && is_ws(b[pos]) {
                pos += 1;
            }
            let name_start = pos;
            while pos < b.len() && is_name_char(b[pos]) {
                pos += 1;
            }
            if pos == name_start {
                return Err(String::from("XML empty tag name"));
            }
            let tag_name = String::from(&s[name_start..pos]);
            let mut attrs = Vec::new();
            let mut self_close = false;

            loop {
                while pos < b.len() && is_ws(b[pos]) {
                    pos += 1;
                }
                if pos >= b.len() {
                    return Err(String::from("XML unexpected EOF in tag"));
                }
                if b[pos] == b'/' && pos + 1 < b.len() && b[pos + 1] == b'>' {
                    self_close = true;
                    pos += 2;
                    break;
                }
                if b[pos] == b'>' {
                    pos += 1;
                    break;
                }
                let ak_start = pos;
                while pos < b.len() && is_name_char(b[pos]) {
                    pos += 1;
                }
                if pos == ak_start {
                    pos += 1;
                    continue;
                }
                let ak = String::from(&s[ak_start..pos]);
                while pos < b.len() && is_ws(b[pos]) {
                    pos += 1;
                }
                let mut av = String::new();
                if pos < b.len() && b[pos] == b'=' {
                    pos += 1;
                    while pos < b.len() && is_ws(b[pos]) {
                        pos += 1;
                    }
                    if pos < b.len() && (b[pos] == b'"' || b[pos] == b'\'') {
                        let q = b[pos];
                        pos += 1;
                        let vs = pos;
                        while pos < b.len() && b[pos] != q {
                            pos += 1;
                        }
                        av = unescape_xml(&s[vs..pos]);
                        if pos < b.len() {
                            pos += 1;
                        }
                    }
                }
                attrs.push((ak, av));
            }

            node_count += 1;
            if node_count > MAX_XML_NODES {
                return Err(String::from("XML exceeds node limit"));
            }
            let elem = XmlElem {
                name: tag_name,
                attrs,
                children: Vec::new(),
            };
            if self_close {
                if let Some(parent) = stack.last_mut() {
                    parent.children.push(XmlNode::Elem(elem));
                } else {
                    root = Some(elem);
                }
            } else {
                if stack.len() >= MAX_XML_DEPTH {
                    return Err(String::from("XML exceeds nesting depth limit"));
                }
                stack.push(elem);
            }
        } else {
            let start = pos;
            while pos < b.len() && b[pos] != b'<' {
                pos += 1;
            }
            if let Some(top) = stack.last_mut() {
                let slice = &s[start..pos];
                // Preserve meaningful spaces (OOXML `xml:space="preserve"`), skip pure indentation between elements if empty
                if !slice.is_empty() {
                    top.children.push(XmlNode::Text(unescape_xml(slice)));
                }
            }
        }
    }

    while let Some(unclosed) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(XmlNode::Elem(unclosed));
        } else if root.is_none() {
            root = Some(unclosed);
        }
    }
    root.ok_or_else(|| String::from("XML contains no root element"))
}

/// Simple, zero-overhead XML 1.0 builder.
#[derive(Debug, Default, Clone)]
pub struct XmlWriter {
    buf: String,
}

impl XmlWriter {
    pub fn new() -> Self {
        Self {
            buf: String::with_capacity(512),
        }
    }

    pub fn with_decl() -> Self {
        let mut w = Self::new();
        w.buf.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n");
        w
    }

    pub fn raw(&mut self, s: &str) {
        self.buf.push_str(s);
    }

    pub fn open(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.buf.push('<');
        self.buf.push_str(tag);
        for &(k, v) in attrs {
            self.buf.push(' ');
            self.buf.push_str(k);
            self.buf.push_str("=\"");
            self.buf.push_str(&escape_xml(v));
            self.buf.push('"');
        }
        self.buf.push('>');
    }

    pub fn empty(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        self.buf.push('<');
        self.buf.push_str(tag);
        for &(k, v) in attrs {
            self.buf.push(' ');
            self.buf.push_str(k);
            self.buf.push_str("=\"");
            self.buf.push_str(&escape_xml(v));
            self.buf.push('"');
        }
        self.buf.push_str("/>");
    }

    pub fn text(&mut self, s: &str) {
        self.buf.push_str(&escape_xml(s));
    }

    pub fn elem_text(&mut self, tag: &str, attrs: &[(&str, &str)], body: &str) {
        self.open(tag, attrs);
        self.text(body);
        self.close(tag);
    }

    pub fn close(&mut self, tag: &str) {
        self.buf.push_str("</");
        self.buf.push_str(tag);
        self.buf.push('>');
    }

    pub fn finish(self) -> String {
        self.buf
    }

    pub fn finish_bytes(self) -> Vec<u8> {
        self.buf.into_bytes()
    }
}
