//! Reads identifiers out of text without a model (`shared/spec/research.md` 6.6, Identifiers.cs):
//! emails, phone numbers, web domains, LEIs, IBANs, IMO numbers, EINs, company numbers and
//! crypto wallets. Exact matches of these join parties that go by different names. Patterns use
//! no look-around and only ASCII classes, so every platform's regex engine reads them the same way.

use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// One identifier: its kind (`email`, `phone`, …) and its value in one written form.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mention {
    pub kind: String,
    pub value: String,
}

const TLDS: &str = "com|org|net|gov|edu|io|info|biz|co|us|uk|ca|au|nz|in|eu|de|fr|ch|ru|cn|hk|sg|ae|ky|vg|pa|cy|lu|li|me|tv|ly|ai";

static PATTERNS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    let p = |kind: &'static str, pattern: &str| (kind, Regex::new(pattern).unwrap());
    vec![
        p("email", r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"),
        p("phone", r"\+[1-9][0-9 ().-]{6,18}[0-9]"),
        p("phone", r"\([0-9]{3}\) ?[0-9]{3}[-.][0-9]{4}\b"),
        p("phone", r"\b[0-9]{3}[-.][0-9]{3}[-.][0-9]{4}\b"),
        p("web domain", r"https?://([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+)"),
        p("web domain", &format!(r"\b([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.(?:{TLDS}))\b")),
        p("lei", r"\b[A-Z0-9]{18}[0-9]{2}\b"),
        p("iban", r"\b[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,3})?\b"),
        p("vessel imo", r"\bIMO(?: [Nn]umber| [Nn]o\.?)?[: ]*([0-9]{7})\b"),
        p("tax number", r"\b(?:EIN|Employer Identification Number)\b[^0-9\n]{0,12}([0-9]{2}-?[0-9]{7})\b"),
        p("company number", r"\b[Cc]ompany (?:[Nn]umber|[Nn]o\.?|[Rr]egistration [Nn]umber)[: ]*([A-Z]{2}[0-9]{6}|[0-9]{8})\b"),
        p("crypto wallet", r"\b0x[0-9a-fA-F]{40}\b"),
        p("crypto wallet", r"\bbc1[02-9ac-hj-np-z]{11,71}\b"),
    ]
});

/// Every identifier in the text, each once, ordered by kind then value (ordinal).
pub fn read(text: &str) -> Vec<Mention> {
    let mut found = BTreeSet::new();
    for (kind, pattern) in PATTERNS.iter() {
        for m in pattern.captures_iter(text) {
            let raw = m.get(1).unwrap_or_else(|| m.get(0).unwrap()).as_str();
            let value = clean(kind, raw);
            if !value.is_empty() {
                found.insert(Mention { kind: kind.to_string(), value });
            }
        }
    }
    // Kinds and values are ASCII, so byte order is ordinal order.
    found.into_iter().collect()
}

/// The identifier in one written form, or "" when it does not check out.
fn clean(kind: &str, raw: &str) -> String {
    match kind {
        "email" | "crypto wallet" => raw.to_ascii_lowercase(),
        "phone" => {
            let mut digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            if !raw.starts_with('+') {
                digits.insert(0, '1');
            }
            if (8..=15).contains(&digits.len()) { format!("+{digits}") } else { String::new() }
        }
        "web domain" => {
            let host = raw.to_ascii_lowercase();
            host.strip_prefix("www.").map_or(host.clone(), str::to_string)
        }
        "lei" => {
            if mod97(raw) == 1 { raw.to_string() } else { String::new() }
        }
        "iban" => {
            let iban = raw.replace(' ', "");
            if (15..=34).contains(&iban.len()) && mod97(&format!("{}{}", &iban[4..], &iban[..4])) == 1 { iban } else { String::new() }
        }
        "vessel imo" => {
            let d: Vec<i32> = raw.bytes().map(|b| (b - b'0') as i32).collect();
            let sum: i32 = (0..6).map(|i| d[i] * (7 - i as i32)).sum();
            if sum % 10 == d[6] { raw.to_string() } else { String::new() }
        }
        "tax number" => {
            let ein = raw.replace('-', "");
            format!("{}-{}", &ein[..2], &ein[2..])
        }
        _ => raw.to_string(),
    }
}

/// ISO 7064 MOD 97-10 over digits and letters (A = 10 … Z = 35); any other character gives -1.
pub fn mod97(s: &str) -> i32 {
    let mut r: i32 = 0;
    for c in s.chars() {
        let v = match c {
            '0'..='9' => c as i32 - '0' as i32,
            'A'..='Z' => c as i32 - 'A' as i32 + 10,
            _ => return -1,
        };
        r = if v >= 10 { (r * 100 + v) % 97 } else { (r * 10 + v) % 97 };
    }
    r
}
