//! Proposed new file names: "Sender - Type - Amount - Date.ext".
//! Illegal Windows characters are stripped, reserved device names are
//! avoided, and the full destination path stays within the 260-char limit.
//! Low confidence keeps the original name (and flags needs-review).

use super::classify::{DocType, LOW_CONFIDENCE};

pub const MAX_PATH: usize = 260;

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL",
    "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
    "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Strip characters Windows forbids in file names, plus control chars.
pub fn sanitize(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for c in part.chars() {
        match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => out.push(' '),
            c if (c as u32) < 0x20 => out.push(' '),
            _ => out.push(c),
        }
    }
    // Collapse runs of whitespace, trim trailing dots/spaces (illegal at end).
    let collapsed: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.trim_matches(|c| c == '.' || c == ' ').to_string()
}

fn stem_and_ext(file_name: &str) -> (String, String) {
    match file_name.rfind('.') {
        Some(i) if i > 0 => (
            file_name[..i].to_string(),
            file_name[i + 1..].to_string(),
        ),
        _ => (file_name.to_string(), String::new()),
    }
}

pub struct ProposedName {
    pub name: String,
    pub needs_review: bool,
}

/// Build the proposed name. `dest_dir_len` is the character length of the
/// destination folder path, so truncation can honour the 260-char limit.
pub fn propose_name(
    original_name: &str,
    doc_type: DocType,
    sender: Option<&str>,
    amount: Option<&str>,
    date: Option<&str>,
    confidence: f64,
    dest_dir_len: usize,
) -> ProposedName {
    let (stem, ext) = stem_and_ext(original_name);
    let ext_part = if ext.is_empty() {
        String::new()
    } else {
        format!(".{}", sanitize(&ext))
    };

    if confidence < LOW_CONFIDENCE {
        // Nothing trusted enough to rename by: keep the original, flag it.
        let name = fit(original_name, dest_dir_len);
        return ProposedName { name, needs_review: true };
    }

    let mut parts: Vec<String> = Vec::new();
    if let Some(sender) = sender {
        let s = sanitize(sender);
        if !s.is_empty() {
            parts.push(s);
        }
    }
    parts.push(doc_type.label().to_string());
    if let Some(amount) = amount {
        let a = sanitize(amount);
        if !a.is_empty() {
            parts.push(a);
        }
    }
    if let Some(date) = date {
        parts.push(date.to_string());
    }

    let mut base = parts.join(" - ");
    if base.trim().is_empty() {
        base = sanitize(&stem);
    }
    if base.trim().is_empty() {
        base = "file".to_string();
    }
    // Reserved device names (CON, NUL, ...) cannot be file names.
    let stem_upper = base.to_uppercase();
    if RESERVED.contains(&stem_upper.as_str()) {
        base = format!("{base}_");
    }

    let name = format!("{base}{ext_part}");
    ProposedName {
        name: fit(&name, dest_dir_len),
        needs_review: false,
    }
}

/// Truncate the stem so dir + separator + name fits MAX_PATH, keeping the
/// extension intact. Never returns an empty name.
fn fit(name: &str, dest_dir_len: usize) -> String {
    let (stem, ext) = stem_and_ext(name);
    let ext_part = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    // dir + '\' + stem + ext <= MAX_PATH
    let budget = MAX_PATH
        .saturating_sub(dest_dir_len)
        .saturating_sub(1)
        .saturating_sub(ext_part.chars().count());
    if budget == 0 {
        return format!("file{ext_part}");
    }
    let stem: String = stem.chars().take(budget).collect();
    let stem = stem.trim_end_matches(|c| c == '.' || c == ' ').to_string();
    if stem.is_empty() {
        return format!("file{ext_part}");
    }
    format!("{stem}{ext_part}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sorter::classify::DocType;

    #[test]
    fn builds_sender_type_amount_date_name() {
        let p = propose_name(
            "aws.pdf",
            DocType::Invoice,
            Some("Amazon"),
            Some("$1234.00"),
            Some("2025-01-12"),
            0.9,
            20,
        );
        assert_eq!(p.name, "Amazon - Invoice - $1234.00 - 2025-01-12.pdf");
        assert!(!p.needs_review);
    }

    #[test]
    fn strips_illegal_characters() {
        let p = propose_name(
            "x.pdf",
            DocType::Invoice,
            Some("A/B: C<D>*E?F|G\"H"),
            None,
            None,
            0.9,
            20,
        );
        assert!(p.name.starts_with("A B C D E F G H - Invoice"));
        assert!(!p.name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*']));
    }

    #[test]
    fn low_confidence_keeps_original_name() {
        let p = propose_name(
            "IMG_4021.jpg",
            DocType::Other,
            Some("Someone"),
            Some("$5.00"),
            None,
            0.3,
            20,
        );
        assert_eq!(p.name, "IMG_4021.jpg");
        assert!(p.needs_review);
    }

    #[test]
    fn long_paths_are_truncated_with_extension_kept() {
        let long_sender = "S".repeat(400);
        let p = propose_name(
            "doc.pdf",
            DocType::Invoice,
            Some(&long_sender),
            None,
            None,
            0.9,
            240,
        );
        assert!(p.name.ends_with(".pdf"), "{}", p.name);
        assert!(240 + 1 + p.name.chars().count() <= MAX_PATH, "{}", p.name);
    }

    #[test]
    fn never_returns_empty_name() {
        let p = propose_name("..pdf", DocType::Other, Some("///"), None, None, 0.9, 10);
        assert!(!p.name.trim().is_empty());
        assert!(p.name.ends_with("pdf"));
    }

    #[test]
    fn reserved_names_are_avoided() {
        // A bare "NUL" stem is a Windows device name; the built name must
        // never be exactly that stem.
        let p = propose_name("nul.pdf", DocType::Other, Some("NUL"), None, None, 0.9, 10);
        assert!(!p.name.eq_ignore_ascii_case("nul.pdf"), "{}", p.name);
        assert!(p.name.starts_with("NUL"), "{}", p.name);
    }
}
