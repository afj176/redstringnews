//! Formatting helpers from spec/ui.md 1.6. English names and en-US grouping on every OS.

use crate::shared::{t, tf};
use gtk::glib;

pub const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Round half away from zero to `d` decimals (.NET custom format rounding).
pub fn round_away(x: f64, d: i32) -> f64 {
    let p = 10f64.powi(d);
    (x * p).round() / p
}

/// `N0`: en-US thousands separators.
pub fn n0(n: i64) -> String {
    let neg = n < 0;
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if neg { format!("-{out}") } else { out }
}

/// `000`.
pub fn id000(n: i64) -> String {
    format!("{n:03}")
}

/// `00`.
pub fn nn(n: i64) -> String {
    format!("{n:02}")
}

pub fn rsn(id: i64) -> String {
    tf("common.rsnId", &[("id000", &id000(id))])
}

/// Bytes (binary units): GB with one decimal, MB and KB whole.
pub fn bytes(n: i64) -> String {
    let n = n as f64;
    if n >= (1u64 << 30) as f64 {
        tf("bytes.gb", &[("n", &format!("{:.1}", round_away(n / (1u64 << 30) as f64, 1)))])
    } else if n >= (1u64 << 20) as f64 {
        tf("bytes.mb", &[("n", &format!("{:.0}", round_away(n / (1u64 << 20) as f64, 0)))])
    } else {
        tf("bytes.kb", &[("n", &format!("{:.0}", round_away(n / 1024.0, 0)))])
    }
}

/// `0.#`: at most one decimal, trailing zero dropped.
fn one_dec(x: f64) -> String {
    let r = round_away(x, 1);
    if (r - r.trunc()).abs() < 1e-9 { format!("{:.0}", r) } else { format!("{:.1}", r) }
}

pub fn short(n: i64) -> String {
    if n >= 1_000_000 {
        tf("number.million", &[("n", &one_dec(n as f64 / 1e6))])
    } else if n >= 1_000 {
        tf("number.thousand", &[("n", &one_dec(n as f64 / 1e3))])
    } else {
        n.to_string()
    }
}

/// Plural(n, noun): `1 noun`, else `{n:N0} nouns`.
pub fn plural(n: i64, one: &str, other: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {other}", n0(n)) }
}

/// Clip(s, n): longer than n UTF-16 units → first n−1 + `…`.
pub fn clip(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return s.to_string();
    }
    let mut cut = n.saturating_sub(1);
    // Do not split a surrogate pair.
    if cut > 0 && (0xD800..0xDC00).contains(&units[cut - 1]) {
        cut -= 1;
    }
    format!("{}…", String::from_utf16_lossy(&units[..cut]))
}

/// First n UTF-16 units of s (no ellipsis).
pub fn take(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return s.to_string();
    }
    let mut cut = n;
    if cut > 0 && (0xD800..0xDC00).contains(&units[cut - 1]) {
        cut -= 1;
    }
    String::from_utf16_lossy(&units[..cut])
}

pub fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// FNV-1a over UTF-16 code units (board tilt and lane jitter).
pub fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for c in s.encode_utf16() {
        h = (h ^ c as u32).wrapping_mul(16777619);
    }
    h
}

fn month_index(name: &str) -> Option<i32> {
    let l = name.to_ascii_lowercase();
    MONTHS.iter().position(|m| l.starts_with(&m.to_ascii_lowercase())).map(|i| i as i32 + 1)
}

/// Parses a stored date as UTC (ISO 8601 forms, `YYYY-MM-DD`, `YYYY-MM-DD HH:MM:SS`, RFC 1123).
pub fn parse_utc(s: &str) -> Option<glib::DateTime> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let utc = glib::TimeZone::utc();
    if let Ok(d) = glib::DateTime::from_iso8601(s, Some(&utc)) {
        return Some(d);
    }
    let fixed = s.replacen(' ', "T", 1);
    if let Ok(d) = glib::DateTime::from_iso8601(&fixed, Some(&utc)) {
        return Some(d);
    }
    if s.len() == 10 {
        if let Ok(d) = glib::DateTime::from_iso8601(&format!("{s}T00:00:00"), Some(&utc)) {
            return Some(d);
        }
    }
    // RFC 1123: "Fri, 04 Dec 2026 10:00:00 GMT" (or with a numeric offset).
    let body = s.split_once(',').map(|(_, b)| b.trim()).unwrap_or(s);
    let parts: Vec<&str> = body.split_whitespace().collect();
    if parts.len() >= 3 {
        let day: i32 = parts[0].parse().ok()?;
        let month = month_index(parts[1])?;
        let year: i32 = parts[2].parse().ok()?;
        let (mut h, mut m, mut sec) = (0, 0, 0.0);
        if parts.len() >= 4 {
            let hms: Vec<&str> = parts[3].split(':').collect();
            h = hms.first().and_then(|x| x.parse().ok()).unwrap_or(0);
            m = hms.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
            sec = hms.get(2).and_then(|x| x.parse().ok()).unwrap_or(0.0);
        }
        let d = glib::DateTime::new(&utc, year, month, day, h, m, sec).ok()?;
        if let Some(off) = parts.get(4) {
            if (off.starts_with('+') || off.starts_with('-')) && off.len() == 5 {
                let sign = if off.starts_with('-') { -1 } else { 1 };
                let hh: i64 = off[1..3].parse().unwrap_or(0);
                let mm: i64 = off[3..5].parse().unwrap_or(0);
                return d.add_seconds(-(sign * (hh * 3600 + mm * 60)) as f64).ok();
            }
        }
        return Some(d);
    }
    None
}

/// `d MMM yyyy` with English month names, local time.
pub fn day_month_year(d: &glib::DateTime) -> String {
    let l = d.to_local().unwrap_or_else(|_| d.clone());
    format!("{} {} {}", l.day_of_month(), MONTHS[(l.month() - 1) as usize], l.year())
}

/// Ago(date) from spec 1.6.
pub fn ago(s: &str) -> String {
    let Some(d) = parse_utc(s) else { return s.to_string() };
    let now = glib::DateTime::now_utc().unwrap();
    let secs = now.difference(&d).as_seconds();
    if secs < 60 {
        t("time.justNow")
    } else if secs < 3600 {
        tf("time.minutesAgo", &[("n", &(secs / 60).to_string())])
    } else if secs < 86400 {
        tf("time.hoursAgo", &[("n", &(secs / 3600).to_string())])
    } else if secs < 30 * 86400 {
        tf("time.daysAgo", &[("n", &(secs / 86400).to_string())])
    } else {
        day_month_year(&d)
    }
}

/// Title-bar date `ddd d MMM yyyy`, e.g. `Fri 4 Dec 2026` (drawn upper-case by the label style).
pub fn title_date() -> String {
    let l = glib::DateTime::now_local().unwrap();
    format!(
        "{} {} {} {}",
        DAYS[(l.day_of_week() - 1) as usize],
        l.day_of_month(),
        MONTHS[(l.month() - 1) as usize],
        l.year()
    )
}

/// Today as `yyyy-MM-dd` (local).
pub fn today() -> String {
    let l = glib::DateTime::now_local().unwrap();
    format!("{:04}-{:02}-{:02}", l.year(), l.month(), l.day_of_month())
}

/// Now as ISO 8601 UTC (`2026-12-04T10:00:00.0000000Z`, the .NET "o" format).
pub fn now_iso() -> String {
    let d = glib::DateTime::now_utc().unwrap();
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:07}Z",
        d.year(),
        d.month(),
        d.day_of_month(),
        d.hour(),
        d.minute(),
        d.second(),
        d.microsecond() * 10
    )
}

/// Now in local time, ISO 8601 to seconds (crash log).
pub fn now_local_iso() -> String {
    let d = glib::DateTime::now_local().unwrap();
    d.format("%Y-%m-%dT%H:%M:%S").map(|s| s.to_string()).unwrap_or_default()
}

/// A date for sorting: ISO, else a leading 4-digit year means 1 January of that year.
pub fn sort_date(s: &str) -> Option<i64> {
    if let Some(d) = parse_utc(s) {
        return Some(d.to_unix());
    }
    let y: String = s.chars().take(4).collect();
    if y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) {
        let y: i32 = y.parse().ok()?;
        return glib::DateTime::new(&glib::TimeZone::utc(), y, 1, 1, 0, 0, 0.0).ok().map(|d| d.to_unix());
    }
    None
}

/// The publish year of a stored date (0 if unknown).
pub fn year_of(s: &str) -> i32 {
    if let Some(d) = parse_utc(s) {
        return d.year();
    }
    let y: String = s.chars().take(4).collect();
    if y.len() == 4 { y.parse().unwrap_or(0) } else { 0 }
}

pub fn current_year() -> i32 {
    glib::DateTime::now_local().unwrap().year()
}

/// Host of a URL with `www.` removed (Article.Domain).
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let h = rest.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit_once('@').map(|(_, h)| h).unwrap_or(h);
    let h = h.split(':').next().unwrap_or("");
    h.to_ascii_lowercase()
}

pub fn domain(url: &str) -> String {
    if url.to_ascii_lowercase().starts_with("file:") {
        return "your files".into();
    }
    host(url).replace("www.", "")
}

/// File name without extension and without a trailing `-00001-of-00003` split suffix.
pub fn clean_model_name(path: &str) -> String {
    let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let re = regex::Regex::new(r"-\d{5}-of-\d{5}$").unwrap();
    re.replace(&name, "").to_string()
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Upper-case with invariant rules.
pub fn upper(s: &str) -> String {
    s.to_uppercase()
}

/// C# `s.Length > n ? s[..n] + "…" : s`: the first n UTF-16 units, then one ellipsis.
pub fn cut(s: &str, n: usize) -> String {
    if utf16_len(s) <= n {
        return s.to_string();
    }
    format!("{}\u{2026}", String::from_utf16_lossy(&s.encode_utf16().take(n).collect::<Vec<u16>>()))
}
