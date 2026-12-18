//! User rules (Phase 3): plain-language rules stored in the sorter settings
//! JSON and applied before the built-in classifier's verdict is used.
//!
//! A rule says: when the file name or text contains `keyword` (and, when
//! set, the built-in classifier agrees on `doc_type`), put the file in
//! `folder`, optionally under a year, month or sender subfolder. Rules are
//! validated on save: an invalid rule is rejected with a specific message
//! instead of being silently stored.

use serde::{Deserialize, Serialize};

use super::classify::DocType;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRule {
    pub id: String,
    /// Plain-language label, e.g. "Cafe receipts".
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    /// Built-in document type id ("invoice", ...), or empty for any type.
    #[serde(default)]
    pub doc_type: String,
    /// Destination folder name inside the sorted root.
    pub folder: String,
    /// "none" | "year" | "month" | "sender"
    #[serde(default = "default_subfolder")]
    pub subfolder: String,
}

fn default_subfolder() -> String {
    "none".to_string()
}

pub const SUBFOLDERS: &[&str] = &["none", "year", "month", "sender"];
pub const DOC_TYPE_IDS: &[&str] = &[
    "invoice",
    "bank_statement",
    "receipt",
    "travel_ticket",
    "resume",
    "screenshot",
    "installer",
    "other",
];

/// Validate one rule. Err carries a plain-language reason for the UI.
pub fn validate_rule(rule: &UserRule) -> Result<(), String> {
    let label = if rule.name.trim().is_empty() {
        "Unnamed rule".to_string()
    } else {
        format!("Rule \"{}\"", rule.name.trim())
    };
    if rule.keyword.trim().is_empty() && rule.doc_type.trim().is_empty() {
        return Err(format!(
            "{label} needs something to match: give it a word to look for, or a document type."
        ));
    }
    if !rule.doc_type.is_empty() && !DOC_TYPE_IDS.contains(&rule.doc_type.as_str()) {
        return Err(format!(
            "{label} has an unknown document type \"{}\". Use one of: {}.",
            rule.doc_type,
            DOC_TYPE_IDS.join(", ")
        ));
    }
    let folder = rule.folder.trim();
    if folder.is_empty() {
        return Err(format!("{label} needs a destination folder."));
    }
    if folder.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || folder.starts_with('.')
        || folder.ends_with('.')
        || folder.ends_with(' ')
    {
        return Err(format!(
            "{label} has an unusable folder name \"{folder}\". Folder names cannot contain < > : \" / \\ | ? * or end with a dot or space."
        ));
    }
    if !SUBFOLDERS.contains(&rule.subfolder.as_str()) {
        return Err(format!(
            "{label} has an unknown subfolder pattern \"{}\". Use one of: none, year, month, sender.",
            rule.subfolder
        ));
    }
    Ok(())
}

pub fn validate_rules(rules: &[UserRule]) -> Result<(), String> {
    for rule in rules {
        validate_rule(rule)?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct RuleMatch {
    pub folder: String,
    /// Relative destination under the sorted root, e.g. "Receipts/2025".
    pub rel_path: String,
    pub reason: String,
}

fn subfolder_name(
    pattern: &str,
    date: Option<&str>,
    sender: Option<&str>,
    modified_ms: u64,
) -> Option<String> {
    match pattern {
        "year" => {
            if let Some(d) = date {
                if d.len() >= 4 {
                    return Some(d[..4].to_string());
                }
            }
            year_of(modified_ms).map(|y| y.to_string())
        }
        "month" => {
            if let Some(d) = date {
                if d.len() >= 7 {
                    return Some(d[..7].to_string());
                }
            }
            year_of(modified_ms).map(|y| format!("{y}-01"))
        }
        "sender" => {
            let sender = sender?;
            let clean = super::namer::sanitize(sender);
            (!clean.is_empty()).then_some(clean)
        }
        _ => None,
    }
}

fn year_of(modified_ms: u64) -> Option<i32> {
    if modified_ms == 0 {
        return None;
    }
    let secs = (modified_ms / 1000) as i64;
    // Days since epoch to a year without pulling chrono's NaiveDate in here:
    // 365.2425-day years are exact enough for a folder name.
    let years = secs / 31_557_600;
    Some((1970 + years) as i32)
}

/// First matching rule wins. `doc_type` is the built-in classification id.
pub fn apply_rules(
    rules: &[UserRule],
    file_name: &str,
    text: Option<&str>,
    doc_type: DocType,
    date: Option<&str>,
    sender: Option<&str>,
    modified_ms: u64,
) -> Option<RuleMatch> {
    let name_lower = file_name.to_lowercase();
    let text_lower = text.unwrap_or("").to_lowercase();
    for rule in rules {
        if validate_rule(rule).is_err() {
            continue;
        }
        if !rule.doc_type.is_empty() && rule.doc_type != doc_type.as_str() {
            continue;
        }
        let keyword = rule.keyword.trim().to_lowercase();
        let keyword_hit = keyword.is_empty()
            || name_lower.contains(&keyword)
            || text_lower.contains(&keyword);
        if !keyword_hit {
            continue;
        }
        let folder = rule.folder.trim().to_string();
        let sub = subfolder_name(&rule.subfolder, date, sender, modified_ms);
        let rel_path = match &sub {
            Some(sub) => format!("{folder}/{sub}"),
            None => folder.clone(),
        };
        let label = if rule.name.trim().is_empty() {
            "Your rule".to_string()
        } else {
            rule.name.trim().to_string()
        };
        return Some(RuleMatch {
            folder: folder.clone(),
            rel_path,
            reason: format!("{label} matched"),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sorter::classify::DocType;

    fn rule(
        keyword: &str,
        doc_type: &str,
        folder: &str,
        subfolder: &str,
    ) -> UserRule {
        UserRule {
            id: "r1".into(),
            name: "Cafe receipts".into(),
            keyword: keyword.into(),
            doc_type: doc_type.into(),
            folder: folder.into(),
            subfolder: subfolder.into(),
        }
    }

    #[test]
    fn keyword_rule_beats_builtin_folder() {
        let rules = vec![rule("cafe mocha", "", "Food Receipts", "none")];
        let m = apply_rules(
            &rules,
            "receipt-cafe.pdf",
            Some("Cafe Mocha\nReceipt\nTotal $18.50"),
            DocType::Receipt,
            Some("2025-01-20"),
            Some("Cafe Mocha"),
            0,
        )
        .unwrap();
        assert_eq!(m.rel_path, "Food Receipts");
    }

    #[test]
    fn doc_type_rule_requires_both_to_match() {
        let rules = vec![rule("invoice", "bank_statement", "Bank Stuff", "none")];
        // Built-in says invoice, rule wants bank statements: no match.
        assert!(apply_rules(
            &rules,
            "invoice.pdf",
            Some("invoice total"),
            DocType::Invoice,
            None,
            None,
            0,
        )
        .is_none());
    }

    #[test]
    fn subfolder_patterns_use_date_and_sender() {
        let by_year = vec![rule("invoice", "", "Invoices", "year")];
        let m = apply_rules(
            &by_year,
            "a.pdf",
            Some("invoice"),
            DocType::Invoice,
            Some("2025-01-12"),
            Some("Amazon"),
            0,
        )
        .unwrap();
        assert_eq!(m.rel_path, "Invoices/2025");

        let by_month = vec![rule("invoice", "", "Invoices", "month")];
        let m = apply_rules(
            &by_month,
            "a.pdf",
            Some("invoice"),
            DocType::Invoice,
            Some("2025-01-12"),
            Some("Amazon"),
            0,
        )
        .unwrap();
        assert_eq!(m.rel_path, "Invoices/2025-01");

        let by_sender = vec![rule("receipt", "", "Receipts", "sender")];
        let m = apply_rules(
            &by_sender,
            "r.pdf",
            Some("receipt"),
            DocType::Receipt,
            None,
            Some("Cafe: Mocha"),
            0,
        )
        .unwrap();
        assert_eq!(m.rel_path, "Receipts/Cafe Mocha");
    }

    #[test]
    fn invalid_rules_are_rejected_with_a_reason() {
        // Nothing to match.
        let err = validate_rule(&rule("", "", "Invoices", "none")).unwrap_err();
        assert!(err.contains("needs something to match"), "{err}");
        // Illegal folder characters.
        let err = validate_rule(&rule("x", "", "Bad/Name", "none")).unwrap_err();
        assert!(err.contains("unusable folder"), "{err}");
        // Unknown subfolder pattern.
        let err = validate_rule(&rule("x", "", "Invoices", "weekly")).unwrap_err();
        assert!(err.contains("subfolder"), "{err}");
        // Unknown document type.
        let err = validate_rule(&rule("x", "banana", "Invoices", "none")).unwrap_err();
        assert!(err.contains("document type"), "{err}");
    }
}
