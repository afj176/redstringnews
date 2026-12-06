//! Text rules shared by every module, written to behave like the .NET calls the Windows app
//! makes (`shared/spec/data.md` sections 0 and 8).
//!
//! * Lengths and cuts count UTF-16 code units, as .NET `string` does ([`len16`], [`left16`],
//!   [`slice16`]). Where .NET would cut through a surrogate pair and leave a lone surrogate,
//!   these functions write U+FFFD instead (Rust strings cannot hold a lone surrogate). Text
//!   with only BMP characters is unaffected.
//! * `OrdinalIgnoreCase` compares after a per-character simple upper-case mapping that never
//!   changes lengths ([`find_ignore_case`]).
//! * `ToLowerInvariant` / `ToUpperInvariant` are per-character simple mappings ([`lower`], [`upper`]).
//!
//! The web-page helpers `Wire.Plain`, `Wire.Readable`, `Index.Terms` and `Research.Bare` live here
//! because the data layer needs them; the `wire` and `research` modules re-export them.

use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

/// Builds a regex once. Patterns are constants, so a bad pattern is a programming error.
macro_rules! re {
    ($pattern:expr) => {{
        static RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new($pattern).unwrap());
        &*RE
    }};
}
pub(crate) use re;

// ---- UTF-16 lengths and cuts ------------------------------------------------------------

/// .NET `string.Length`: the number of UTF-16 code units.
pub fn len16(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// .NET `s[..n]` / `s.Substring(0, n)`, counted in UTF-16 units (clamped to the length).
pub fn left16(s: &str, n: usize) -> String {
    slice16(s, 0, n)
}

/// .NET `s.Substring(start, len)`, counted in UTF-16 units (clamped to the string). A
/// surrogate pair cut in half becomes U+FFFD.
pub fn slice16(s: &str, start: usize, len: usize) -> String {
    let end = start.saturating_add(len);
    let mut out = String::new();
    let mut at = 0usize;
    for c in s.chars() {
        let w = c.len_utf16();
        let next = at + w;
        if next <= start {
            at = next;
            continue;
        }
        if at >= end {
            break;
        }
        if at >= start && next <= end {
            out.push(c);
        } else {
            // Only one half of a surrogate pair falls inside the cut.
            out.push('\u{FFFD}');
        }
        at = next;
    }
    out
}

/// Byte offset in `s` of the UTF-16 offset `n` (clamped). Used to turn .NET indexes into Rust ones.
pub fn byte_at16(s: &str, n: usize) -> usize {
    let mut at = 0usize;
    for (i, c) in s.char_indices() {
        if at >= n {
            return i;
        }
        at += c.len_utf16();
    }
    s.len()
}

/// UTF-16 offset of byte offset `b` in `s`.
pub fn units_before(s: &str, b: usize) -> usize {
    len16(&s[..b])
}

// ---- Case -----------------------------------------------------------------------------

/// Simple invariant upper case of one character (one character to one character).
pub fn upper_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_uppercase();
    }
    let mut it = c.to_uppercase();
    match (it.next(), it.next()) {
        (Some(u), None) if u.len_utf16() == c.len_utf16() => u,
        _ => c,
    }
}

/// Simple invariant lower case of one character (one character to one character).
pub fn lower_char(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    if c == '\u{130}' {
        return 'i';
    }
    let mut it = c.to_lowercase();
    match (it.next(), it.next()) {
        (Some(l), None) if l.len_utf16() == c.len_utf16() => l,
        _ => c,
    }
}

/// .NET `ToLowerInvariant()`.
pub fn lower(s: &str) -> String {
    s.chars().map(lower_char).collect()
}

/// .NET `ToUpperInvariant()`.
pub fn upper(s: &str) -> String {
    s.chars().map(upper_char).collect()
}

/// .NET `StringComparer.OrdinalIgnoreCase.Compare`: UTF-16 code units compared after upper-casing
/// each, so `_` sorts after letters.
pub fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    let a = a.chars().map(upper_char).flat_map(|c| {
        let mut buf = [0u16; 2];
        let n = c.encode_utf16(&mut buf).len();
        buf.into_iter().take(n)
    });
    let b = b.chars().map(upper_char).flat_map(|c| {
        let mut buf = [0u16; 2];
        let n = c.encode_utf16(&mut buf).len();
        buf.into_iter().take(n)
    });
    a.cmp(b)
}

/// .NET `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)`.
pub fn eq_ignore_case(a: &str, b: &str) -> bool {
    cmp_ignore_case(a, b) == std::cmp::Ordering::Equal
}

/// `hay.IndexOf(needle, StringComparison.OrdinalIgnoreCase)` as a byte range of `hay`, so the
/// matched text can be taken in the source's own capitalisation. An empty needle matches at 0.
pub fn find_ignore_case(hay: &str, needle: &str) -> Option<(usize, usize)> {
    find_ignore_case_from(hay, needle, 0)
}

/// Like [`find_ignore_case`], starting at byte offset `from`.
pub fn find_ignore_case_from(hay: &str, needle: &str, from: usize) -> Option<(usize, usize)> {
    let n: Vec<char> = needle.chars().map(upper_char).collect();
    if n.is_empty() {
        return Some((from, from));
    }
    let h: Vec<(usize, char)> = hay[from..].char_indices().map(|(i, c)| (i + from, upper_char(c))).collect();
    if h.len() < n.len() {
        return None;
    }
    'outer: for start in 0..=h.len() - n.len() {
        if h[start].1 != n[0] {
            continue;
        }
        for k in 1..n.len() {
            if h[start + k].1 != n[k] {
                continue 'outer;
            }
        }
        let b = h[start].0;
        let e = if start + n.len() < h.len() { h[start + n.len()].0 } else { hay.len() };
        return Some((b, e));
    }
    None
}

/// `hay.Contains(needle, StringComparison.OrdinalIgnoreCase)`.
pub fn contains_ignore_case(hay: &str, needle: &str) -> bool {
    find_ignore_case(hay, needle).is_some()
}

/// Invariant `TextInfo.ToTitleCase`: each word gets an upper-case first letter and lower-case
/// rest; a word written entirely in capitals is left as it is.
pub fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphabetic() {
            let start = i;
            while i < chars.len() && (chars[i].is_alphabetic() || chars[i] == '\'' || chars[i] == '’') {
                i += 1;
            }
            let word = &chars[start..i];
            let letters: Vec<&char> = word.iter().filter(|c| c.is_alphabetic()).collect();
            if letters.iter().all(|c| c.is_uppercase()) {
                out.extend(word.iter());
            } else {
                out.push(upper_char(word[0]));
                out.extend(word[1..].iter().map(|&c| lower_char(c)));
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

// ---- Whitespace -------------------------------------------------------------------------

/// `Regex.Replace(s, @"\s+", " ")`.
pub fn collapse(s: &str) -> String {
    re!(r"\s+").replace_all(s, " ").into_owned()
}

/// `Regex.Replace(s, @"\s+", " ").Trim()`.
pub fn squash(s: &str) -> String {
    collapse(s).trim().to_string()
}

/// `s.Trim(chars)`: removes any of `chars` from both ends.
pub fn trim_chars<'a>(s: &'a str, chars: &[char]) -> &'a str {
    s.trim_matches(|c| chars.contains(&c))
}

/// Shortens a source body for a list: whitespace collapsed, at most 320 units then `…`.
pub fn lead(body: &str) -> String {
    let text = squash(body);
    if len16(&text) > 320 { left16(&text, 320) + "…" } else { text }
}

/// Distinct items keeping the first occurrence.
pub fn distinct<T: Clone + Eq + std::hash::Hash>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|x| seen.insert(x.clone())).collect()
}

/// Splits `text` where a run of whitespace follows one of `after` and precedes a character
/// accepted by `before`: the C# `Regex.Split(text, @"(?<=[after])\s+(?=[before])")`. The
/// whitespace is dropped.
pub fn split_sentences(text: &str, after: &[char], before: impl Fn(char) -> bool) -> Vec<String> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i].1.is_whitespace() && i > 0 && after.contains(&chars[i - 1].1) {
            let mut j = i;
            while j < chars.len() && chars[j].1.is_whitespace() {
                j += 1;
            }
            if j < chars.len() && before(chars[j].1) {
                parts.push(text[start..chars[i].0].to_string());
                start = chars[j].0;
            }
            i = j;
            continue;
        }
        i += 1;
    }
    parts.push(text[start..].to_string());
    parts
}

// ---- Search words ---------------------------------------------------------------------------

const STOP: &str = "about after again against all also amid and any are around article back been before being but can could did does down each first for former friday from had has have her his how into its just latest like made make many may monday more most much new news not now off one only other our out over people report reports said says she should since some still such sunday than that the their them then there these they this those through thursday today too tuesday under update very was way wednesday were what when where which while who why will with world would year years yet you your saturday";

static STOP_WORDS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| STOP.split(' ').collect());

/// `Index.Terms(s)`: search words in first-occurrence order (lower-cased, at least 3 units,
/// starting with a letter or digit, stop words dropped, deduplicated).
pub fn terms(s: &str) -> Vec<String> {
    let low = lower(s);
    distinct(
        re!(r"[\p{L}\p{N}][\p{L}\p{N}-]{2,}")
            .find_iter(&low)
            .map(|m| m.as_str().to_string())
            .filter(|t| !STOP_WORDS.contains(t.as_str())),
    )
}

/// `Index.Terms(s)` as a set.
pub fn term_set(s: &str) -> HashSet<String> {
    terms(s).into_iter().collect()
}

/// `Research.Bare(name)`: a name without parenthesised parts ("Agency (EPA)" is "Agency").
pub fn bare(name: &str) -> String {
    re!(r"\s*\([^)]*\)").replace_all(name, "").trim().to_string()
}

// ---- HTML -----------------------------------------------------------------------------------

/// `Wire.Plain(html)`: tags to spaces, entities decoded, whitespace collapsed and trimmed.
pub fn plain(html: &str) -> String {
    let spaced = re!(r"<[^>]+>").replace_all(html, " ");
    squash(&html_decode(&spaced))
}

/// A match of `<(names)\b[^>]*>(.*?)</\1>` (ignore case, singleline), found without
/// back-references: the tag name, the whole match and the inner text, as byte ranges.
pub(crate) struct Block {
    pub start: usize,
    pub inner: (usize, usize),
    pub end: usize,
}

/// Every non-overlapping `<(names)\b[^>]*>(.*?)</\1>` (ignore case, singleline) in `html`, in
/// order, with .NET's leftmost-match behaviour. `open` must match `<(names)\b[^>]*>` with the
/// name as group 1.
pub(crate) fn blocks(html: &str, open: &Regex) -> Vec<Block> {
    let mut found = Vec::new();
    let mut from = 0usize;
    while from <= html.len() {
        let Some(c) = open.captures_at(html, from) else { break };
        let m = c.get(0).unwrap();
        let name = c.get(1).unwrap().as_str();
        let close = format!("</{name}>");
        match find_ascii_ignore_case(html, &close, m.end()) {
            Some(at) => {
                found.push(Block { start: m.start(), inner: (m.end(), at), end: at + close.len() });
                from = at + close.len();
            }
            None => {
                // No closing tag: no match here; try from the next character.
                from = m.start() + html[m.start()..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    found
}

fn find_ascii_ignore_case(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// Replaces every block found by [`blocks`] with `with`.
pub(crate) fn remove_blocks(html: &str, open: &Regex, with: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    for b in blocks(html, open) {
        out.push_str(&html[at..b.start]);
        out.push_str(with);
        at = b.end;
    }
    out.push_str(&html[at..]);
    out
}

/// `Wire.Readable(html)`: the paragraphs of a page, inside its article element when it has one.
pub fn readable(html: &str) -> String {
    let html = remove_blocks(html, re!(r"(?i)<(script|style|header|footer|nav|aside|form)\b[^>]*>"), " ");
    let article = re!(r"(?is)<article\b[^>]*>(.*?)</article>").captures(&html);
    let scope = match article.and_then(|c| c.get(1)) {
        Some(inner) if len16(inner.as_str()) > 500 => inner.as_str().to_string(),
        _ => html.clone(),
    };
    let paragraphs = blocks(&scope, re!(r"(?i)<(p|li|h[1-4]|td|blockquote)\b[^>]*>"))
        .into_iter()
        .map(|b| {
            let text = plain(&scope[b.inner.0..b.inner.1]);
            re!(r"\[\s*(\d+|[a-z]|edit|citation needed)\s*\]").replace_all(&text, "").into_owned()
        })
        .filter(|s| len16(s) > 35 && !s.contains("{{") && !s.contains("[["));
    let body = distinct(paragraphs).join("\n");
    left16(&body, 18000)
}

/// `WebUtility.HtmlDecode`: named HTML 4 entities (case-sensitive, `;` required) and numeric
/// references `&#N;` / `&#xH;`. Anything else is left as written.
pub fn html_decode(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let semi = rest[1..].find(|c: char| c == ';' || c == '&').map(|i| i + 1);
        let mut done = false;
        if let Some(semi) = semi.filter(|&i| rest.as_bytes()[i] == b';') {
            let name = &rest[1..semi];
            if let Some(num) = name.strip_prefix('#') {
                let value = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                    if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) { u32::from_str_radix(hex, 16).ok() } else { None }
                } else if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                    num.parse::<u32>().ok()
                } else {
                    None
                };
                if let Some(c) = value.and_then(char::from_u32) {
                    out.push(c);
                    done = true;
                } else if let Some(v) = value.filter(|v| (0xD800..=0xDFFF).contains(v)) {
                    let _ = v;
                    out.push('\u{FFFD}');
                    done = true;
                }
            } else if let Some(c) = entity(name) {
                out.push(c);
                done = true;
            }
            if done {
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    let code = ENTITIES.binary_search_by(|(n, _)| n.cmp(&name)).ok().map(|i| ENTITIES[i].1)?;
    char::from_u32(code)
}

/// The HTML 4 entity names .NET `WebUtility` knows, plus `apos`, sorted by name (ordinal).
static ENTITIES: &[(&str, u32)] = &[
    ("AElig", 198), ("Aacute", 193), ("Acirc", 194), ("Agrave", 192), ("Alpha", 913), ("Aring", 197), ("Atilde", 195), ("Auml", 196),
    ("Beta", 914), ("Ccedil", 199), ("Chi", 935), ("Dagger", 8225), ("Delta", 916), ("ETH", 208), ("Eacute", 201), ("Ecirc", 202),
    ("Egrave", 200), ("Epsilon", 917), ("Eta", 919), ("Euml", 203), ("Gamma", 915), ("Iacute", 205), ("Icirc", 206), ("Igrave", 204),
    ("Iota", 921), ("Iuml", 207), ("Kappa", 922), ("Lambda", 923), ("Mu", 924), ("Ntilde", 209), ("Nu", 925), ("OElig", 338),
    ("Oacute", 211), ("Ocirc", 212), ("Ograve", 210), ("Omega", 937), ("Omicron", 927), ("Oslash", 216), ("Otilde", 213), ("Ouml", 214),
    ("Phi", 934), ("Pi", 928), ("Prime", 8243), ("Psi", 936), ("Rho", 929), ("Scaron", 352), ("Sigma", 931), ("THORN", 222),
    ("Tau", 932), ("Theta", 920), ("Uacute", 218), ("Ucirc", 219), ("Ugrave", 217), ("Upsilon", 933), ("Uuml", 220), ("Xi", 926),
    ("Yacute", 221), ("Yuml", 376), ("Zeta", 918), ("aacute", 225), ("acirc", 226), ("acute", 180), ("aelig", 230), ("agrave", 224),
    ("alefsym", 8501), ("alpha", 945), ("amp", 38), ("and", 8743), ("ang", 8736), ("apos", 39), ("aring", 229), ("asymp", 8776),
    ("atilde", 227), ("auml", 228), ("bdquo", 8222), ("beta", 946), ("brvbar", 166), ("bull", 8226), ("cap", 8745), ("ccedil", 231),
    ("cedil", 184), ("cent", 162), ("chi", 967), ("circ", 710), ("clubs", 9827), ("cong", 8773), ("copy", 169), ("crarr", 8629),
    ("cup", 8746), ("curren", 164), ("dArr", 8659), ("dagger", 8224), ("darr", 8595), ("deg", 176), ("delta", 948), ("diams", 9830),
    ("divide", 247), ("eacute", 233), ("ecirc", 234), ("egrave", 232), ("empty", 8709), ("emsp", 8195), ("ensp", 8194), ("epsilon", 949),
    ("equiv", 8801), ("eta", 951), ("eth", 240), ("euml", 235), ("euro", 8364), ("exist", 8707), ("fnof", 402), ("forall", 8704),
    ("frac12", 189), ("frac14", 188), ("frac34", 190), ("frasl", 8260), ("gamma", 947), ("ge", 8805), ("gt", 62), ("hArr", 8660),
    ("harr", 8596), ("hearts", 9829), ("hellip", 8230), ("iacute", 237), ("icirc", 238), ("iexcl", 161), ("igrave", 236), ("image", 8465),
    ("infin", 8734), ("int", 8747), ("iota", 953), ("iquest", 191), ("isin", 8712), ("iuml", 239), ("kappa", 954), ("lArr", 8656),
    ("lambda", 955), ("lang", 9001), ("laquo", 171), ("larr", 8592), ("lceil", 8968), ("ldquo", 8220), ("le", 8804), ("lfloor", 8970),
    ("lowast", 8727), ("loz", 9674), ("lrm", 8206), ("lsaquo", 8249), ("lsquo", 8216), ("lt", 60), ("macr", 175), ("mdash", 8212),
    ("micro", 181), ("middot", 183), ("minus", 8722), ("mu", 956), ("nabla", 8711), ("nbsp", 160), ("ndash", 8211), ("ne", 8800),
    ("ni", 8715), ("not", 172), ("notin", 8713), ("nsub", 8836), ("ntilde", 241), ("nu", 957), ("oacute", 243), ("ocirc", 244),
    ("oelig", 339), ("ograve", 242), ("oline", 8254), ("omega", 969), ("omicron", 959), ("oplus", 8853), ("or", 8744), ("ordf", 170),
    ("ordm", 186), ("oslash", 248), ("otilde", 245), ("otimes", 8855), ("ouml", 246), ("para", 182), ("part", 8706), ("permil", 8240),
    ("perp", 8869), ("phi", 966), ("pi", 960), ("piv", 982), ("plusmn", 177), ("pound", 163), ("prime", 8242), ("prod", 8719),
    ("prop", 8733), ("psi", 968), ("quot", 34), ("rArr", 8658), ("radic", 8730), ("rang", 9002), ("raquo", 187), ("rarr", 8594),
    ("rceil", 8969), ("rdquo", 8221), ("real", 8476), ("reg", 174), ("rfloor", 8971), ("rho", 961), ("rlm", 8207), ("rsaquo", 8250),
    ("rsquo", 8217), ("sbquo", 8218), ("scaron", 353), ("sdot", 8901), ("sect", 167), ("shy", 173), ("sigma", 963), ("sigmaf", 962),
    ("sim", 8764), ("spades", 9824), ("sub", 8834), ("sube", 8838), ("sum", 8721), ("sup", 8835), ("sup1", 185), ("sup2", 178),
    ("sup3", 179), ("supe", 8839), ("szlig", 223), ("tau", 964), ("there4", 8756), ("theta", 952), ("thetasym", 977), ("thinsp", 8201),
    ("thorn", 254), ("tilde", 732), ("times", 215), ("trade", 8482), ("uArr", 8657), ("uacute", 250), ("uarr", 8593), ("ucirc", 251),
    ("ugrave", 249), ("uml", 168), ("upsih", 978), ("upsilon", 965), ("uuml", 252), ("weierp", 8472), ("xi", 958), ("yacute", 253),
    ("yen", 165), ("yuml", 255), ("zeta", 950), ("zwj", 8205), ("zwnj", 8204),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_sorted() {
        for w in ENTITIES.windows(2) {
            assert!(w[0].0 < w[1].0, "{} !< {}", w[0].0, w[1].0);
        }
        assert_eq!(html_decode("a &amp; b &lt;c&gt; &#39; &#x41; &nope; &amp"), "a & b <c> ' A &nope; &amp");
    }

    #[test]
    fn cuts() {
        assert_eq!(left16("héllo", 2), "hé");
        assert_eq!(slice16("a😀b", 1, 1), "\u{FFFD}");
        assert_eq!(slice16("a😀b", 1, 2), "😀");
        assert_eq!(terms("The Rivergate bridge, the RIVERGATE"), vec!["rivergate", "bridge"]);
        assert_eq!(title_case("jon pike"), "Jon Pike");
        assert_eq!(find_ignore_case("Hello World", "WORLD"), Some((6, 11)));
    }

    #[test]
    fn split() {
        let parts = split_sentences("One. Two!  three. (Four)", &['.', '!', '?'], |c| c.is_uppercase() || c == '(');
        assert_eq!(parts, vec!["One.", "Two!  three.", "(Four)"]);
    }
}
