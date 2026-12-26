//! CiteVault — 5 Academic Citation Formatters (APA 7th, IEEE, MLA 9th, Chicago, Nature)
//! and LaTeX `\cite{key}` helper.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use crate::model::{
    doi_url, parse_author_name, split_authors, AuthorName, CitationStyle, EntryType, PaperEntry,
};

fn parsed_authors(entry: &PaperEntry) -> Vec<AuthorName> {
    split_authors(&entry.authors)
        .into_iter()
        .map(|s| parse_author_name(&s))
        .collect()
}

fn ensure_period(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.ends_with('.') || trimmed.ends_with('?') || trimmed.ends_with('!') {
        trimmed.to_string()
    } else {
        format!("{trimmed}.")
    }
}

fn format_apa_author(a: &AuthorName) -> String {
    if a.is_org || a.given.is_empty() {
        a.family.clone()
    } else {
        let init = a.initials_spaced();
        if init.is_empty() {
            a.family.clone()
        } else {
            format!("{}, {init}", a.family)
        }
    }
}

fn format_ieee_author(a: &AuthorName) -> String {
    if a.is_org || a.given.is_empty() {
        a.family.clone()
    } else {
        let init = a.initials_spaced();
        if init.is_empty() {
            a.family.clone()
        } else {
            format!("{init} {}", a.family)
        }
    }
}

fn format_mla_first_author(a: &AuthorName) -> String {
    if a.is_org || a.given.is_empty() {
        a.family.clone()
    } else {
        format!("{}, {}", a.family, a.given)
    }
}

fn format_mla_other_author(a: &AuthorName) -> String {
    if a.is_org || a.given.is_empty() {
        a.family.clone()
    } else {
        format!("{} {}", a.given, a.family)
    }
}

fn format_nature_author(a: &AuthorName) -> String {
    if a.is_org || a.given.is_empty() {
        a.family.clone()
    } else {
        let init = a.initials_spaced();
        if init.is_empty() {
            a.family.clone()
        } else {
            format!("{}, {init}", a.family)
        }
    }
}

/// Format a paper entry in **APA 7th** edition style.
/// Example: `Vaswani, A., et al. (2017). Attention Is All You Need. NeurIPS, 30, 5998-6008. https://doi.org/10.48550/arXiv.1706.03762`
pub fn format_apa7(entry: &PaperEntry) -> String {
    let authors = parsed_authors(entry);
    let author_str = match authors.len() {
        0 => String::from("Anonymous"),
        1 => format_apa_author(&authors[0]),
        2 => format!(
            "{}, & {}",
            format_apa_author(&authors[0]),
            format_apa_author(&authors[1])
        ),
        _ => format!("{}, et al.", format_apa_author(&authors[0])),
    };

    let year_str = if entry.year > 0 {
        format!("({})", entry.year)
    } else {
        String::from("(n.d.)")
    };

    let title = ensure_period(&entry.display_title());
    let mut out = format!("{author_str} {year_str}. {title}");

    let venue = entry.display_venue();
    if !venue.is_empty() {
        out.push(' ');
        out.push_str(&venue);
        if !entry.volume.trim().is_empty() {
            out.push_str(&format!(", {}", entry.volume.trim()));
        }
        if !entry.pages.trim().is_empty() {
            out.push_str(&format!(", {}", entry.pages.trim()));
        }
        out.push('.');
    }

    let link = if !entry.doi.trim().is_empty() {
        doi_url(&entry.doi)
    } else {
        entry.url.trim().to_string()
    };
    if !link.is_empty() {
        out.push(' ');
        out.push_str(&link);
    }
    out
}

/// Format a paper entry in **IEEE** style with 1-based reference number.
/// Example: `[1] A. Vaswani et al., "Attention Is All You Need," in NeurIPS, vol. 30, pp. 5998-6008, 2017.`
pub fn format_ieee(entry: &PaperEntry, index_1based: usize) -> String {
    let idx = index_1based.max(1);
    let authors = parsed_authors(entry);
    let author_str = match authors.len() {
        0 => String::from("Anonymous"),
        1 => format_ieee_author(&authors[0]),
        2 => format!(
            "{} and {}",
            format_ieee_author(&authors[0]),
            format_ieee_author(&authors[1])
        ),
        _ => format!("{} et al.", format_ieee_author(&authors[0])),
    };

    let title = entry.display_title();
    let venue = entry.display_venue();
    let mut out = if entry.entry_type == EntryType::Book {
        format!("[{idx}] {author_str}, {}.", title.trim_end_matches('.'))
    } else {
        format!("[{idx}] {author_str}, \"{title},\"")
    };

    if !venue.is_empty() {
        if entry.entry_type == EntryType::InProceedings {
            out.push_str(&format!(" in {venue}"));
        } else {
            out.push_str(&format!(" {venue}"));
        }
        if !entry.volume.trim().is_empty() {
            out.push_str(&format!(", vol. {}", entry.volume.trim()));
        }
        if !entry.pages.trim().is_empty() {
            out.push_str(&format!(", pp. {}", entry.pages.trim()));
        }
        if entry.year > 0 {
            out.push_str(&format!(", {}.", entry.year));
        } else {
            out.push('.');
        }
    } else if entry.year > 0 {
        out.push_str(&format!(" {}.", entry.year));
    }

    if !entry.doi.trim().is_empty() {
        out.push_str(&format!(" doi: {}.", entry.doi.trim()));
    }
    out
}

/// Format a paper entry in **MLA 9th** edition style.
pub fn format_mla9(entry: &PaperEntry) -> String {
    let authors = parsed_authors(entry);
    let author_str = match authors.len() {
        0 => String::from("Anonymous"),
        1 => format_mla_first_author(&authors[0]),
        2 => format!(
            "{}, and {}",
            format_mla_first_author(&authors[0]),
            format_mla_other_author(&authors[1])
        ),
        _ => format!("{}, et al.", format_mla_first_author(&authors[0])),
    };

    let title = entry.display_title();
    let venue = entry.display_venue();
    let mut out = if entry.entry_type == EntryType::Book {
        format!("{}. {}.", author_str.trim_end_matches('.'), title.trim_end_matches('.'))
    } else {
        format!("{}. \"{}.\"", author_str.trim_end_matches('.'), title.trim_end_matches('.'))
    };

    let mut details: Vec<String> = Vec::new();
    if !venue.is_empty() {
        details.push(venue);
    }
    if !entry.volume.trim().is_empty() {
        details.push(format!("vol. {}", entry.volume.trim()));
    }
    if entry.year > 0 {
        details.push(format!("{}", entry.year));
    }
    if !entry.pages.trim().is_empty() {
        details.push(format!("pp. {}", entry.pages.trim()));
    }
    if !details.is_empty() {
        out.push(' ');
        out.push_str(&details.join(", "));
        out.push('.');
    }

    let link = if !entry.doi.trim().is_empty() {
        doi_url(&entry.doi)
    } else {
        entry.url.trim().to_string()
    };
    if !link.is_empty() {
        out.push(' ');
        out.push_str(&link);
        out.push('.');
    }
    out
}

/// Format a paper entry in **Chicago** (Author-Date 17th) scholarly style.
pub fn format_chicago(entry: &PaperEntry) -> String {
    let authors = parsed_authors(entry);
    let author_str = match authors.len() {
        0 => String::from("Anonymous"),
        1 => format_mla_first_author(&authors[0]),
        2 => format!(
            "{}, and {}",
            format_mla_first_author(&authors[0]),
            format_mla_other_author(&authors[1])
        ),
        _ => format!("{}, et al.", format_mla_first_author(&authors[0])),
    };

    let year_str = if entry.year > 0 {
        format!("{}", entry.year)
    } else {
        String::from("n.d.")
    };
    let title = entry.display_title();
    let venue = entry.display_venue();

    let mut out = if entry.entry_type == EntryType::Book {
        format!(
            "{}. {year_str}. {}.",
            author_str.trim_end_matches('.'),
            title.trim_end_matches('.')
        )
    } else {
        format!(
            "{}. {year_str}. \"{}.\"",
            author_str.trim_end_matches('.'),
            title.trim_end_matches('.')
        )
    };

    if !venue.is_empty() {
        out.push(' ');
        out.push_str(&venue);
        if !entry.volume.trim().is_empty() {
            out.push_str(&format!(" {}", entry.volume.trim()));
        }
        if !entry.pages.trim().is_empty() {
            if entry.volume.trim().is_empty() {
                out.push_str(&format!(", {}", entry.pages.trim()));
            } else {
                out.push_str(&format!(": {}", entry.pages.trim()));
            }
        }
        out.push('.');
    }

    let link = if !entry.doi.trim().is_empty() {
        doi_url(&entry.doi)
    } else {
        entry.url.trim().to_string()
    };
    if !link.is_empty() {
        out.push(' ');
        out.push_str(&link);
        out.push('.');
    }
    out
}

/// Format a paper entry in **Nature** journal style.
pub fn format_nature(entry: &PaperEntry) -> String {
    let authors = parsed_authors(entry);
    let author_str = match authors.len() {
        0 => String::from("Anonymous"),
        1 => format_nature_author(&authors[0]),
        2 => format!(
            "{} & {}",
            format_nature_author(&authors[0]),
            format_nature_author(&authors[1])
        ),
        _ => format!("{} et al.", format_nature_author(&authors[0])),
    };

    let title = ensure_period(&entry.display_title());
    let venue = entry.display_venue();
    let mut out = format!("{author_str} {title}");

    if !venue.is_empty() {
        out.push(' ');
        out.push_str(&venue);
        if !entry.volume.trim().is_empty() {
            out.push_str(&format!(" {}", entry.volume.trim()));
        }
        if !entry.pages.trim().is_empty() {
            out.push_str(&format!(", {}", entry.pages.trim()));
        }
        if entry.year > 0 {
            out.push_str(&format!(" ({}).", entry.year));
        } else {
            out.push('.');
        }
    } else if entry.year > 0 {
        out.push_str(&format!(" ({}).", entry.year));
    }

    if !entry.doi.trim().is_empty() {
        out.push(' ');
        out.push_str(&doi_url(&entry.doi));
    }
    out
}

/// Dispatch to the selected `CitationStyle`.
pub fn format_citation(entry: &PaperEntry, style: CitationStyle, index_1based: usize) -> String {
    match style {
        CitationStyle::Apa7 => format_apa7(entry),
        CitationStyle::Ieee => format_ieee(entry, index_1based),
        CitationStyle::Mla9 => format_mla9(entry),
        CitationStyle::Chicago => format_chicago(entry),
        CitationStyle::Nature => format_nature(entry),
    }
}

/// Format a LaTeX `\cite{key}` command for clipboard copy.
pub fn format_latex_cite(entry: &PaperEntry) -> String {
    let key = if entry.citekey.trim().is_empty() {
        entry.generate_citekey()
    } else {
        entry.citekey.trim().to_string()
    };
    format!("\\cite{{{key}}}")
}
