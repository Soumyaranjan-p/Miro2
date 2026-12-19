//! Rule-based classification: keyword scoring over extracted text plus the
//! file name. No network, no model. Returns a document type and a confidence
//! in 0..=1; low confidence is signalled honestly so the namer keeps the
//! original name and the UI marks the row "needs review".

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocType {
    Invoice,
    BankStatement,
    Receipt,
    TravelTicket,
    Resume,
    Screenshot,
    Installer,
    Other,
}

impl DocType {
    pub fn label(self) -> &'static str {
        match self {
            DocType::Invoice => "Invoice",
            DocType::BankStatement => "Bank Statement",
            DocType::Receipt => "Receipt",
            DocType::TravelTicket => "Travel Ticket",
            DocType::Resume => "Resume",
            DocType::Screenshot => "Screenshot",
            DocType::Installer => "Installer",
            DocType::Other => "Other",
        }
    }

    /// The category folder a sorted file lands in.
    pub fn folder(self) -> &'static str {
        match self {
            DocType::Invoice => "Invoices",
            DocType::BankStatement => "Bank Statements",
            DocType::Receipt => "Receipts",
            DocType::TravelTicket => "Travel",
            DocType::Resume => "Resumes",
            DocType::Screenshot => "Screenshots",
            DocType::Installer => "Installers",
            DocType::Other => "Other",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            DocType::Invoice => "invoice",
            DocType::BankStatement => "bank_statement",
            DocType::Receipt => "receipt",
            DocType::TravelTicket => "travel_ticket",
            DocType::Resume => "resume",
            DocType::Screenshot => "screenshot",
            DocType::Installer => "installer",
            DocType::Other => "other",
        }
    }
}

pub const HIGH_CONFIDENCE: f64 = 0.8;
pub const LOW_CONFIDENCE: f64 = 0.6;

#[derive(Clone, Debug)]
pub struct Classification {
    pub doc_type: DocType,
    pub confidence: f64,
    pub sender: Option<String>,
    pub amount: Option<String>,
    pub date: Option<String>,
}

/// Companies recognised when they appear in the first lines of a document.
/// Users can extend this list in sorter settings (plain JSON).
pub const KNOWN_COMPANIES: &[&str] = &[
    "Amazon", "Google", "Microsoft", "Apple", "Netflix", "Spotify", "Uber",
    "Airbnb", "PayPal", "Stripe", "GitHub", "OpenAI", "HDFC Bank", "ICICI Bank",
    "State Bank of India", "Axis Bank", "Kotak", "IRCTC", "Indian Railways",
    "IndiGo", "Air India", "Zomato", "Swiggy", "Flipkart", "Adobe", "Zoom",
    "Dropbox", "Slack", "Notion", "Figma",
];

const INSTALLER_EXTS: &[&str] = &[
    "msi", "dmg", "pkg", "apk", "deb", "rpm", "appimage", "iso",
];

pub fn is_installer_ext(ext: &str) -> bool {
    INSTALLER_EXTS.contains(&ext.to_lowercase().as_str())
}

pub fn classify(file_name: &str, text: Option<&str>, companies: &[String]) -> Classification {
    let name_lower = file_name.to_lowercase();
    let body = text.unwrap_or("");
    let lower = body.to_lowercase();
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_lowercase();

    let mut scores: Vec<(DocType, i32)> = vec![
        (DocType::Invoice, 0),
        (DocType::BankStatement, 0),
        (DocType::Receipt, 0),
        (DocType::TravelTicket, 0),
        (DocType::Resume, 0),
    ];
    let add = |scores: &mut Vec<(DocType, i32)>, t: DocType, pts: i32| {
        for s in scores.iter_mut() {
            if s.0 == t {
                s.1 += pts;
            }
        }
    };
    let has = |needle: &str| lower.contains(needle);
    let name_has = |needle: &str| name_lower.contains(needle);

    // Invoice / Bill
    for kw in ["invoice", "tax invoice", "bill to", "amount due", "invoice no", "invoice number", "bill from"] {
        if has(kw) { add(&mut scores, DocType::Invoice, 2); }
    }
    if name_has("invoice") || name_has("inv-") || name_has("_inv") || name_has("bill") {
        add(&mut scores, DocType::Invoice, 2);
    }

    // Bank statement
    for kw in ["statement of account", "account statement", "bank statement", "opening balance", "closing balance", "available balance", "account no"] {
        if has(kw) { add(&mut scores, DocType::BankStatement, 2); }
    }
    if name_has("statement") || name_has("bank") {
        add(&mut scores, DocType::BankStatement, 2);
    }

    // Receipt
    for kw in ["receipt", "payment received", "cashier", "thank you for your purchase", "order id", "transaction id"] {
        if has(kw) { add(&mut scores, DocType::Receipt, 2); }
    }
    if name_has("receipt") {
        add(&mut scores, DocType::Receipt, 2);
    }

    // Travel ticket / boarding pass
    for kw in ["boarding pass", "e-ticket", "pnr", "passenger", "flight", "gate", "seat", "departure", "ticket"] {
        if has(kw) { add(&mut scores, DocType::TravelTicket, 1); }
    }
    if name_has("boarding") || name_has("ticket") || name_has("flight") || name_has("pnr") {
        add(&mut scores, DocType::TravelTicket, 2);
    }

    // Resume
    for kw in ["curriculum vitae", "work experience", "professional summary", "technical skills"] {
        if has(kw) { add(&mut scores, DocType::Resume, 2); }
    }
    if has("resume") || has("cv") && lower.contains("experience") {
        add(&mut scores, DocType::Resume, 1);
    }
    if name_has("resume") || name_has("cv") || name_has("curriculum") {
        add(&mut scores, DocType::Resume, 3);
    }

    scores.sort_by(|a, b| b.1.cmp(&a.1));
    let (best_type, best_score) = scores[0];
    let second = scores.get(1).map(|s| s.1).unwrap_or(0);

    let sender = extract_sender(body, companies);
    let amount = extract_amount(body);
    let date = extract_date(body).or_else(|| extract_date(file_name));

    // Installer by extension: direct evidence, high confidence.
    if is_installer_ext(&ext) {
        return Classification {
            doc_type: DocType::Installer,
            confidence: 0.95,
            sender,
            amount: None,
            date,
        };
    }

    // Screenshot by file-name pattern: direct evidence.
    if name_has("screenshot") || name_has("screen shot") || name_has("snip") || name_has("screen-capture") || name_has("screencapture") {
        return Classification {
            doc_type: DocType::Screenshot,
            confidence: 0.9,
            sender: None,
            amount: None,
            date,
        };
    }

    let confidence = if best_score <= 0 {
        0.3
    } else if best_score >= 4 && best_score > second {
        0.9
    } else if best_score >= 2 && best_score > second {
        0.75
    } else if best_score >= 2 {
        0.55
    } else {
        0.5
    };

    Classification {
        doc_type: if best_score <= 0 { DocType::Other } else { best_type },
        confidence,
        sender,
        amount,
        date,
    }
}

/// Sender from the first lines of the document, preferring a known company,
/// else the first plausible company-like line.
pub fn extract_sender(text: &str, companies: &[String]) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    let head: String = text.lines().take(25).collect::<Vec<_>>().join("\n");
    let head_lower = head.to_lowercase();

    let mut known: Vec<&str> = KNOWN_COMPANIES.to_vec();
    for c in companies {
        known.push(c.as_str());
    }
    for company in &known {
        if head_lower.contains(&company.to_lowercase()) {
            return Some(company.to_string());
        }
    }

    for line in text.lines().take(10) {
        let line = line.trim();
        if line.len() < 3 || line.len() > 60 {
            continue;
        }
        let lower = line.to_lowercase();
        if lower.contains('@') || lower.starts_with("http") || lower.starts_with("www.") {
            continue;
        }
        if line.chars().all(|c| c.is_ascii_digit() || c.is_ascii_punctuation() || c.is_whitespace()) {
            continue;
        }
        // Skip obvious document boilerplate lines.
        if ["invoice", "receipt", "statement", "bill", "ticket", "tax"]
            .iter()
            .any(|w| lower == *w || lower.starts_with(&format!("{w} ")) && lower.len() <= 12)
        {
            continue;
        }
        return Some(line.to_string());
    }
    None
}

/// Amount near "total", "amount due" or "grand total", with a currency
/// symbol ($, euro, pound, rupee). Returns e.g. "₹1,234.00" / "$42.50".
pub fn extract_amount(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let labels = ["grand total", "total amount", "amount due", "balance due", "total"];
    for line in text.lines() {
        let lower = line.to_lowercase();
        if !labels.iter().any(|l| lower.contains(l)) {
            continue;
        }
        if let Some(found) = parse_amount_in(line) {
            return Some(found);
        }
    }
    // Fallback: a currency number anywhere in the first chunk of text.
    for line in text.lines().take(60) {
        if let Some(found) = parse_amount_in(line) {
            return Some(found);
        }
    }
    None
}

fn parse_amount_in(line: &str) -> Option<String> {
    let symbols = ['$', '\u{20AC}', '\u{00A3}', '\u{20B9}'];
    let chars: Vec<char> = line.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !symbols.contains(&c) {
            continue;
        }
        // Number right after the symbol: digits, commas, one dot.
        let mut num = String::new();
        let mut j = i + 1;
        while j < chars.len() && (chars[j].is_ascii_digit() || chars[j] == ',' || chars[j] == '.') {
            num.push(chars[j]);
            j += 1;
        }
        let cleaned: String = num.chars().filter(|c| *c != ',').collect();
        if let Ok(value) = cleaned.parse::<f64>() {
            if value > 0.0 {
                return Some(format!("{c}{value:.2}"));
            }
        }
    }
    None
}

/// Dates: 2025-01-12, 12/01/2025, 12-01-2025, 12 Jan 2025 / Jan 12, 2025.
/// Normalised to YYYY-MM-DD. Numeric dates are read day-first (the common
/// case outside the US, and what file names in the wild mostly use).
pub fn extract_date(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    find_iso_date(text)
        .or_else(|| find_numeric_date(text))
        .or_else(|| find_month_name_date(text))
}

fn valid_date(y: i32, m: u32, d: u32) -> bool {
    (1970..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

fn format_date(y: i32, m: u32, d: u32) -> Option<String> {
    if valid_date(y, m, d) {
        Some(format!("{y:04}-{m:02}-{d:02}"))
    } else {
        None
    }
}

fn find_iso_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 10 <= bytes.len() {
        let candidates = [
            (bytes[i].is_ascii_digit(), bytes[i + 4] == b'-' && bytes[i + 7] == b'-'),
        ];
        if candidates[0].0 && candidates[0].1 {
            let s = &text[i..i + 10];
            let parts: Vec<&str> = s.split('-').collect();
            if parts.len() == 3 {
                if let (Ok(y), Ok(m), Ok(d)) = (
                    parts[0].parse::<i32>(),
                    parts[1].parse::<u32>(),
                    parts[2].parse::<u32>(),
                ) {
                    if let Some(out) = format_date(y, m, d) {
                        return Some(out);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn find_numeric_date(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i + 10 <= bytes.len() {
        let sep = bytes[i + 2];
        if (sep == b'/' || sep == b'-')
            && bytes[i].is_ascii_digit()
            && bytes[i + 1].is_ascii_digit()
            && bytes[i + 5] == sep
            && bytes[i].is_ascii_digit()
            && bytes[i + 3].is_ascii_digit()
            && bytes[i + 4].is_ascii_digit()
            && bytes[i + 6..i + 10].iter().all(|b| b.is_ascii_digit())
            && bytes[i + 5] == sep
        {
            let s = &text[i..i + 10];
            let parts: Vec<&str> = s.split(|c| c == '/' || c == '-').collect();
            if parts.len() == 3 {
                if let (Ok(d), Ok(m), Ok(y)) = (
                    parts[0].parse::<u32>(),
                    parts[1].parse::<u32>(),
                    parts[2].parse::<i32>(),
                ) {
                    if let Some(out) = format_date(y, m, d) {
                        return Some(out);
                    }
                    // Month first, for 01/12/2025 style stamps.
                    if let Some(out) = format_date(y, d, m) {
                        return Some(out);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

const MONTHS: &[(&str, u32)] = &[
    ("jan", 1), ("feb", 2), ("mar", 3), ("apr", 4), ("may", 5), ("jun", 6),
    ("jul", 7), ("aug", 8), ("sep", 9), ("oct", 10), ("nov", 11), ("dec", 12),
];

fn find_month_name_date(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    for (name, month) in MONTHS {
        // "12 Jan 2025"
        if let Some(pos) = lower.find(name) {
            let before = lower[..pos].trim_end();
            let day_digits: String = before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            let after = &lower[pos + name.len()..];
            let year_digits: String = after
                .trim_start_matches(|c: char| !c.is_ascii_digit() && c != ',' )
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if day_digits.len() >= 1 && year_digits.len() == 4 {
                if let (Ok(d), Ok(y)) = (day_digits.parse::<u32>(), year_digits.parse::<i32>()) {
                    if let Some(out) = format_date(y, *month, d) {
                        return Some(out);
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_invoice_with_amount_and_date() {
        let text = "Amazon Web Services\nTax Invoice\nInvoice No: 123\nGrand Total: $1,234.00\nDate: 12/01/2025";
        let c = classify("aws-invoice.pdf", Some(text), &[]);
        assert_eq!(c.doc_type, DocType::Invoice);
        assert!(c.confidence >= HIGH_CONFIDENCE, "{}", c.confidence);
        assert_eq!(c.sender.as_deref(), Some("Amazon"));
        assert_eq!(c.amount.as_deref(), Some("$1234.00"));
        assert_eq!(c.date.as_deref(), Some("2025-01-12"));
    }

    #[test]
    fn classifies_bank_statement_by_filename_and_text() {
        let text = "State Bank of India\nAccount Statement\nOpening Balance 1000\nClosing Balance 2000";
        let c = classify("statement-jan.pdf", Some(text), &[]);
        assert_eq!(c.doc_type, DocType::BankStatement);
        assert!(c.confidence >= 0.6);
    }

    #[test]
    fn classifies_boarding_pass() {
        let text = "Boarding Pass\nPassenger: Jane Doe\nFlight AI202\nGate 4 Seat 12A\nPNR ABC123";
        let c = classify("boarding-pass.pdf", Some(text), &[]);
        assert_eq!(c.doc_type, DocType::TravelTicket);
    }

    #[test]
    fn screenshot_by_filename_pattern() {
        let c = classify("Screenshot 2025-01-01 120000.png", None, &[]);
        assert_eq!(c.doc_type, DocType::Screenshot);
        assert_eq!(c.date.as_deref(), Some("2025-01-01"));
    }

    #[test]
    fn installer_by_extension() {
        let c = classify("setup.msi", None, &[]);
        assert_eq!(c.doc_type, DocType::Installer);
        assert!(c.confidence >= HIGH_CONFIDENCE);
    }

    #[test]
    fn unknown_file_is_low_confidence_other() {
        let c = classify("notes.txt", Some("random thoughts about lunch"), &[]);
        assert_eq!(c.doc_type, DocType::Other);
        assert!(c.confidence < LOW_CONFIDENCE);
    }

    #[test]
    fn extracts_rupee_amount() {
        assert_eq!(
            extract_amount("Total payable \u{20B9}2,500.00").as_deref(),
            Some("\u{20B9}2500.00")
        );
    }

    #[test]
    fn extracts_month_name_date() {
        assert_eq!(extract_date("Issued 5 Mar 2024").as_deref(), Some("2024-03-05"));
    }

    #[test]
    fn custom_company_is_preferred_sender() {
        let c = classify(
            "bill.pdf",
            Some("Acme Widgets Ltd\nInvoice\nTotal $10.00"),
            &["Acme Widgets Ltd".to_string()],
        );
        assert_eq!(c.sender.as_deref(), Some("Acme Widgets Ltd"));
    }

    #[test]
    fn utf8_date_edge_does_not_panic() {
        let r = std::panic::catch_unwind(|| extract_date("2025-01-1\u{20B9}"));
        assert!(r.is_ok(), "extract_date panicked on UTF-8 boundary");
    }
}
