//! Web research for investigators (Research.cs, `shared/spec/research.md` sections 2 and 3):
//! the guarded HTTP client, web search, opening pages, reference works and freely licensed
//! pictures. Every request goes to the public internet only; addresses on this computer or
//! the local network are refused, so a page cannot steer the model inward.
//!
//! The public-records tools (Records.cs, also `partial class Research` on Windows) are in
//! [`crate::records`].
//!
//! Errors follow the .NET exception types: `HttpRequestException` is [`Error::Http`], a
//! request timeout (`TaskCanceledException`) is [`Error::Timeout`], `InvalidDataException` is
//! [`Error::InvalidData`] and a JSON parse error (`JsonException`) is [`Error::Other`] (see
//! [`is_json_error`]).

use crate::desk::{self, Article, Desk, Picture};
use crate::text::{self, re};
use crate::{Cancel, Error, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::{LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};
use url::Url;

pub use crate::desk::{best, ranked};
pub use crate::text::bare;

/// The User-Agent research sends.
pub const AGENT: &str = "RedStringNews/1.0 (desktop investigative newsroom)";

/// A web search result.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct WebHit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub date: String,
    pub site: String,
}

impl WebHit {
    pub fn new(title: &str, url: &str, snippet: &str, date: &str, site: &str) -> WebHit {
        WebHit { title: title.into(), url: url.into(), snippet: snippet.into(), date: date.into(), site: site.into() }
    }
}

/// Structured facts about a person, place or organization from Wikidata.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Entity {
    pub id: String,
    pub label: String,
    pub description: String,
    pub facts: String,
    pub image: String,
    pub logo: String,
}

impl Entity {
    pub fn url(&self) -> String {
        format!("https://www.wikidata.org/wiki/{}", self.id)
    }
}

/// A page read for research.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub body: String,
    pub date: String,
    pub image: String,
}

// ---- Small .NET helpers ---------------------------------------------------------------------

/// `Uri.EscapeDataString(s)`: UTF-8, everything but `A–Z a–z 0–9 - _ . ~` percent-encoded.
pub fn escape_data(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `E(s)`: `Uri.EscapeDataString(s.Trim())`.
pub fn e(s: &str) -> String {
    escape_data(s.trim())
}

/// `S(node)`: `JsonNode.ToString()`; "" for a missing or null node.
pub fn s(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(t) => t.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        other => serde_json::to_string_pretty(other).unwrap_or_default(),
    }
}

/// The elements of a JSON array, or none.
pub fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// A JSON parse error as research reports it (.NET `JsonException`).
pub fn json_error(e: serde_json::Error) -> Error {
    Error::Other(format!("The answer is not valid JSON: {e}"))
}

/// True for errors that .NET reports as `JsonException` (and, in research, XML parse errors).
pub fn is_json_error(e: &Error) -> bool {
    matches!(e, Error::Other(_))
}

/// Parses JSON text (`JsonNode.Parse`).
pub fn parse_json(t: &str) -> Result<Value> {
    serde_json::from_str(t).map_err(json_error)
}

/// `s.Length <= n ? s : s[..n]`.
pub(crate) fn cut(s: &str, n: usize) -> String {
    if text::len16(s) <= n { s.to_string() } else { text::left16(s, n) }
}

/// The current UTC time in .NET "O" format.
fn now_o() -> String {
    crate::iso_now()
}

/// Local short time, en-US `t` (`3:05 PM`).
pub(crate) fn short_time(t: chrono::DateTime<chrono::Local>) -> String {
    t.format("%-I:%M %p").to_string()
}

/// Waits, waking early when cancelled.
pub(crate) fn sleep(d: Duration, cancel: &Cancel) -> Result<()> {
    let end = Instant::now() + d;
    loop {
        cancel.check()?;
        let now = Instant::now();
        if now >= end {
            return Ok(());
        }
        std::thread::sleep((end - now).min(Duration::from_millis(50)));
    }
}

// ---- Date parsing ---------------------------------------------------------------------------

/// `DateTimeOffset.TryParse(s)` for the forms feeds and pages use: RFC 822/1123
/// (`Tue, 03 Jun 2008 11:05:30 GMT`, `+0000`), ISO 8601 with or without an offset, and a bare
/// date. A value without an offset is local time. Returns the UTC instant.
pub fn parse_date_offset(value: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
    let v = value.trim();
    if v.is_empty() {
        return None;
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(v) {
        return Some(d.with_timezone(&Utc));
    }
    // ISO 8601 with an offset but without seconds or with a space separator.
    for f in ["%Y-%m-%dT%H:%M%:z", "%Y-%m-%d %H:%M:%S%:z", "%Y-%m-%d %H:%M:%S%.f%:z", "%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%dT%H:%M%z"] {
        if let Ok(d) = DateTime::parse_from_str(v, f) {
            return Some(d.with_timezone(&Utc));
        }
    }
    if let Some(d) = rfc822(v) {
        return Some(d);
    }
    let local = |n: NaiveDateTime| Local.from_local_datetime(&n).earliest().map(|d| d.with_timezone(&Utc));
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(n) = NaiveDateTime::parse_from_str(v, f) {
            return local(n);
        }
    }
    for f in ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(v, f) {
            return local(d.and_hms_opt(0, 0, 0)?);
        }
    }
    None
}

/// RFC 822 / 1123 dates: optional weekday, day, month name, year, time, and a zone that is
/// `GMT`, `UT`, `UTC`, `Z` or a numeric offset (named US zones are not .NET's and fail).
fn rfc822(v: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    use chrono::{Local, NaiveDate, TimeZone, Utc};
    let c = re!(r"^(?:[A-Za-z]{3,9},?\s+)?(\d{1,2})\s+([A-Za-z]{3,9})\.?\s+(\d{2,4})(?:\s+(\d{1,2}):(\d{2})(?::(\d{2}))?)?\s*(GMT|UTC|UT|Z|[+-]\d{2}:?\d{2})?$")
        .captures(v)?;
    let months = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let m = c[2].to_ascii_lowercase();
    let month = months.iter().position(|x| m.starts_with(x))? as u32 + 1;
    let mut year: i32 = c[3].parse().ok()?;
    if c[3].len() == 2 {
        year += if year < 50 { 2000 } else { 1900 };
    }
    let day: u32 = c[1].parse().ok()?;
    let num = |i: usize| c.get(i).and_then(|x| x.as_str().parse::<u32>().ok()).unwrap_or(0);
    let naive = NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(num(4), num(5), num(6))?;
    match c.get(7).map(|z| z.as_str()) {
        None => Local.from_local_datetime(&naive).earliest().map(|d| d.with_timezone(&Utc)),
        Some("GMT" | "UTC" | "UT" | "Z") => Some(Utc.from_utc_datetime(&naive)),
        Some(z) => {
            let digits: String = z[1..].chars().filter(char::is_ascii_digit).collect();
            let minutes = digits[..2].parse::<i64>().ok()? * 60 + digits[2..].parse::<i64>().ok()?;
            let minutes = if z.starts_with('-') { -minutes } else { minutes };
            Some(Utc.from_utc_datetime(&(naive - chrono::Duration::minutes(minutes))))
        }
    }
}

// ---- The address guard ----------------------------------------------------------------------

/// True for addresses on the public internet (`Research.Public`).
pub fn public(a: IpAddr) -> bool {
    let a = match a {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
        v4 => v4,
    };
    if a.is_loopback() {
        return false;
    }
    match a {
        IpAddr::V4(v4) => {
            let b = v4.octets();
            !(b[0] == 0
                || b[0] == 10
                || b[0] == 127
                || b[0] >= 224
                || (b[0] == 169 && b[1] == 254)
                || (b[0] == 172 && (16..32).contains(&b[1]))
                || (b[0] == 192 && b[1] == 168)
                || (b[0] == 100 && (64..128).contains(&b[1]))
                || (b[0] == 198 && (b[1] == 18 || b[1] == 19)))
        }
        IpAddr::V6(v6) => {
            let b = v6.octets();
            !(v6.is_unspecified()
                || (b[0] == 0xFE && (b[1] & 0xC0) == 0x80)
                || (b[0] == 0xFE && (b[1] & 0xC0) == 0xC0)
                || b[0] == 0xFF
                || (b[0] & 0xFE) == 0xFC)
        }
    }
}

/// A connection the guard refused.
#[derive(Debug)]
pub(crate) struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is on a private or local network, which research may not reach.", self.0)
    }
}

impl std::error::Error for Refused {}

struct Guard;

impl reqwest::dns::Resolve for Guard {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let found: Vec<SocketAddr> = (host.as_str(), 0).to_socket_addrs().map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?.collect();
            if found.is_empty() || found.iter().any(|a| !public(a.ip())) {
                return Err(Box::new(Refused(host)) as Box<dyn std::error::Error + Send + Sync>);
            }
            Ok(Box::new(found.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// The literal IP address of a URL's host, if it is one (DNS is not asked for those).
fn literal(u: &Url) -> Option<IpAddr> {
    match u.host()? {
        url::Host::Ipv4(a) => Some(IpAddr::V4(a)),
        url::Host::Ipv6(a) => Some(IpAddr::V6(a)),
        url::Host::Domain(_) => None,
    }
}

/// .NET's `Uri.Host` for messages: IPv6 in brackets.
fn host_of(u: &Url) -> String {
    u.host_str().unwrap_or("").to_string()
}

// ---- The HTTP clients -----------------------------------------------------------------------

/// How a client behaves (one for research, one for the wire).
pub(crate) struct Profile {
    pub agent: &'static str,
    pub timeout: u64,
    pub max: usize,
    pub guard: bool,
}

pub(crate) const RESEARCH: Profile = Profile { agent: AGENT, timeout: 45, max: 10_000_000, guard: true };

fn build(p: &Profile, redirects: usize, decompress: bool) -> std::result::Result<reqwest::blocking::Client, String> {
    let guard = p.guard;
    let policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > redirects {
            return attempt.stop();
        }
        // .NET never follows a redirect from HTTPS to HTTP; the 3xx comes back as the answer.
        if attempt.previous().last().is_some_and(|p| p.scheme() == "https") && attempt.url().scheme() == "http" {
            return attempt.stop();
        }
        if guard {
            if let Some(ip) = literal(attempt.url()) {
                if !public(ip) {
                    let host = host_of(attempt.url());
                    return attempt.error(Refused(host.trim_matches(['[', ']']).to_string()));
                }
            }
        }
        attempt.follow()
    });
    let mut headers = reqwest::header::HeaderMap::new();
    if guard {
        headers.insert(reqwest::header::ACCEPT_LANGUAGE, reqwest::header::HeaderValue::from_static("en"));
    }
    let mut b = reqwest::blocking::Client::builder()
        .user_agent(p.agent)
        .default_headers(headers)
        .timeout(Duration::from_secs(p.timeout))
        .redirect(policy)
        .pool_idle_timeout(Duration::from_secs(300));
    if guard {
        b = b.no_proxy().dns_resolver(std::sync::Arc::new(Guard));
    }
    if !decompress {
        b = b.no_gzip().no_deflate().no_brotli();
    }
    b.build().map_err(|e| e.to_string())
}

static RESEARCH_CLIENT: LazyLock<std::result::Result<reqwest::blocking::Client, String>> = LazyLock::new(|| build(&RESEARCH, 6, true));

pub(crate) fn wire_client(p: &Profile) -> std::result::Result<reqwest::blocking::Client, String> {
    build(p, 50, false)
}

/// A request to send.
pub(crate) struct Request {
    pub url: Url,
    pub body: Option<(Vec<u8>, &'static str)>,
    pub headers: Vec<(&'static str, String)>,
}

impl Request {
    pub fn get(url: Url) -> Request {
        Request { url, body: None, headers: Vec::new() }
    }

    pub fn form(url: Url, fields: &[(&str, &str)]) -> Request {
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields.iter()).finish();
        Request { url, body: Some((body.into_bytes(), "application/x-www-form-urlencoded")), headers: Vec::new() }
    }

    pub fn json(url: Url, body: String) -> Request {
        Request { url, body: Some((body.into_bytes(), "application/json; charset=utf-8")), headers: Vec::new() }
    }
}

/// A whole response.
pub(crate) struct Answer {
    pub status: u16,
    /// The URL after redirects.
    pub url: Url,
    /// Content-Type without parameters ("" when absent).
    pub media: String,
    pub charset: Option<String>,
    pub retry_after: Option<f64>,
    pub bytes: Vec<u8>,
}

impl Answer {
    pub fn success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// `ReadAsStringAsync`: the Content-Type charset, else a byte-order mark, else UTF-8.
    pub fn text(&self) -> String {
        decode(&self.bytes, self.charset.as_deref())
    }
}

/// Decodes a response body as .NET's `ReadAsStringAsync` does.
pub(crate) fn decode(bytes: &[u8], charset: Option<&str>) -> String {
    if let Some(label) = charset.map(|c| c.trim().trim_matches('"')).filter(|c| !c.is_empty()) {
        if let Some(enc) = encoding_rs::Encoding::for_label(label.as_bytes()).filter(|e| *e != encoding_rs::REPLACEMENT) {
            return enc.decode_with_bom_removal(bytes).0.into_owned();
        }
    }
    if let Some((enc, len)) = encoding_rs::Encoding::for_bom(bytes) {
        return enc.decode_without_bom_handling(&bytes[len..]).0.into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// The message of a network failure, with the .NET-style ` ({host}:{port})` for connections.
fn failure(e: reqwest::Error, url: &Url, p: &Profile) -> Error {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(&e);
    let mut innermost = e.to_string();
    while let Some(err) = source {
        if let Some(r) = err.downcast_ref::<Refused>() {
            let port = if host_of(url).trim_matches(['[', ']']) == r.0 { url.port_or_known_default().unwrap_or(0) } else { 443 };
            return Error::http(format!("{r} ({}:{port})", r.0));
        }
        innermost = err.to_string();
        source = err.source();
    }
    if e.is_timeout() {
        return Error::Timeout(format!("The request was canceled due to the configured HttpClient.Timeout of {} seconds elapsing.", p.timeout));
    }
    if e.is_connect() {
        return Error::http(format!("{innermost} ({}:{})", host_of(url), url.port_or_known_default().unwrap_or(0)));
    }
    Error::http(innermost)
}

/// Sends one request with a client and reads the whole body (size-capped).
pub(crate) fn execute(client: &reqwest::blocking::Client, p: &Profile, req: &Request, cancel: &Cancel) -> Result<Answer> {
    use std::io::Read;
    cancel.check()?;
    if p.guard {
        if let Some(ip) = literal(&req.url) {
            if !public(ip) {
                let h = host_of(&req.url).trim_matches(['[', ']']).to_string();
                return Err(Error::http(format!("{} ({h}:{})", Refused(h.clone()), req.url.port_or_known_default().unwrap_or(0))));
            }
        }
    }
    let mut builder = match &req.body {
        Some((body, kind)) => client.post(req.url.clone()).header(reqwest::header::CONTENT_TYPE, *kind).body(body.clone()),
        None => client.get(req.url.clone()),
    };
    for (name, value) in &req.headers {
        builder = builder.header(*name, value.as_str());
    }
    let res = builder.send().map_err(|e| failure(e, &req.url, p))?;
    let status = res.status().as_u16();
    let url = res.url().clone();
    let content_type = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let media = content_type.split(';').next().unwrap_or("").trim().to_string();
    let charset = content_type
        .split(';')
        .skip(1)
        .filter_map(|part| part.trim().split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("charset"))
        .map(|(_, v)| v.trim().to_string());
    let retry_after = res.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(retry_seconds);
    if res.content_length().is_some_and(|n| n > p.max as u64) {
        return Err(too_big(p));
    }
    let mut bytes = Vec::new();
    res.take(p.max as u64 + 1).read_to_end(&mut bytes).map_err(|e| {
        let inner = e.get_ref().and_then(|x| x.downcast_ref::<reqwest::Error>()).is_some_and(|x| x.is_timeout());
        if inner || e.kind() == std::io::ErrorKind::TimedOut {
            Error::Timeout(format!("The request was canceled due to the configured HttpClient.Timeout of {} seconds elapsing.", p.timeout))
        } else {
            Error::http(format!("Error while copying content to a stream. {e}"))
        }
    })?;
    if bytes.len() > p.max {
        return Err(too_big(p));
    }
    cancel.check()?;
    Ok(Answer { status, url, media, charset, retry_after, bytes })
}

fn too_big(p: &Profile) -> Error {
    Error::http(format!("Cannot write more bytes to the buffer than the configured maximum buffer size: {}.", p.max))
}

/// `Retry-After` as seconds: delta seconds, or an HTTP date minus now.
fn retry_seconds(v: &str) -> Option<f64> {
    let v = v.trim();
    if let Ok(n) = v.parse::<i64>() {
        return Some(n as f64);
    }
    let d = chrono::DateTime::parse_from_rfc2822(v).ok()?;
    Some((d.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_milliseconds() as f64 / 1000.0)
}

// ---- Pacing and resting ---------------------------------------------------------------------

/// Services that publish a request rate get it; everything else is unthrottled.
pub const SPACING: [(&str, f64); 10] = [
    ("api.gdeltproject.org", 5.5),
    ("nominatim.openstreetmap.org", 1.1),
    ("html.duckduckgo.com", 2.0),
    ("lite.duckduckgo.com", 2.0),
    ("api.openverse.org", 1.0),
    ("www.wikidata.org", 1.0),
    ("commons.wikimedia.org", 0.35),
    ("en.wikipedia.org", 0.35),
    ("upload.wikimedia.org", 0.5),
    ("web.archive.org", 1.0),
];

static PACE: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// GDELT goes one request at a time (`research.md` 2.3).
static SINGLE: Mutex<()> = Mutex::new(());

/// Waits until the host may be asked again. One lock for every paced host, held while waiting.
fn wait(host: &str, cancel: &Cancel) -> Result<()> {
    let Some(&(_, gap)) = SPACING.iter().find(|(h, _)| *h == host) else { return Ok(()) };
    let mut last = PACE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = last.get(host) {
        let due = *at + Duration::from_secs_f64(gap);
        let now = Instant::now();
        if due > now {
            sleep(due - now, cancel)?;
        }
    }
    last.insert(host.to_string(), Instant::now());
    Ok(())
}

static RESTING: LazyLock<Mutex<HashMap<String, chrono::DateTime<chrono::Utc>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Leaves a service alone for a while.
pub fn rest(host: &str, span: Duration) {
    let until = chrono::Utc::now() + chrono::Duration::milliseconds(span.as_millis() as i64);
    RESTING.lock().unwrap_or_else(|e| e.into_inner()).insert(host.to_string(), until);
}

/// True while a service is being left alone.
pub fn resting(host: &str) -> bool {
    RESTING.lock().unwrap_or_else(|e| e.into_inner()).get(host).is_some_and(|u| *u > chrono::Utc::now())
}

static SEC_CONTACT: RwLock<String> = RwLock::new(String::new());

/// The contact the editor gave for SEC's fair-access policy (setting `sec-contact`).
pub fn set_sec_contact(contact: &str) {
    *SEC_CONTACT.write().unwrap_or_else(|e| e.into_inner()) = contact.to_string();
}

pub fn sec_contact() -> String {
    SEC_CONTACT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Sends a request through the research client with retries and back-off (`Send`).
pub(crate) fn send(req: &Request, cancel: &Cancel) -> Result<Answer> {
    let client = RESEARCH_CLIENT.as_ref().map_err(|e| Error::http(e.clone()))?;
    let mut attempt = 0u32;
    loop {
        let host = host_of(&req.url);
        if resting(&host) {
            let until = RESTING.lock().unwrap_or_else(|e| e.into_inner()).get(&host).copied().unwrap_or_else(chrono::Utc::now);
            return Err(Error::Http(format!("{host} asked us to slow down. It will be tried again after {}.", short_time(until.with_timezone(&chrono::Local))), Some(429)));
        }
        let contact = sec_contact();
        let mut message = Request { url: req.url.clone(), body: req.body.clone(), headers: req.headers.clone() };
        if !contact.is_empty() && host.ends_with("sec.gov") {
            message.headers.push(("User-Agent", format!("RedStringNews/1.0 {contact}")));
        }
        // GDELT counts its interval from the previous answer, and answers can take many
        // seconds: one request at a time, and the interval starts when the answer is in.
        let res = if host == "api.gdeltproject.org" {
            let _alone = SINGLE.lock().unwrap_or_else(|e| e.into_inner());
            let res = wait(&host, cancel).and_then(|_| execute(client, &RESEARCH, &message, cancel));
            PACE.lock().unwrap_or_else(|e| e.into_inner()).insert(host.clone(), Instant::now());
            res?
        } else {
            wait(&host, cancel)?;
            execute(client, &RESEARCH, &message, cancel)?
        };
        if attempt < 2 && (res.status == 429 || res.status >= 500) {
            let after = res.retry_after.unwrap_or(if host.contains("gdelt") { 6.5 } else { 2.0 + attempt as f64 * 3.0 });
            sleep(Duration::from_secs_f64(after.clamp(1.0, 12.0)), cancel)?;
            attempt += 1;
            continue;
        }
        if !res.success() {
            if res.status == 429 {
                let asked = res.retry_after.unwrap_or(120.0);
                rest(&host, Duration::from_secs_f64(asked.clamp(60.0, 600.0)));
            }
            return Err(Error::Http(format!("{host} answered {}.", res.status), Some(res.status)));
        }
        return Ok(res);
    }
}

/// Parses an absolute URL as `new Uri(url)` would, for requests.
pub(crate) fn uri(url: &str) -> Result<Url> {
    Url::parse(url).map_err(|_| Error::Other(format!("Invalid URI: The format of the URI could not be determined. ({url})")))
}

// ---- The one-hour cache ---------------------------------------------------------------------

static ANSWERS: LazyLock<Mutex<HashMap<String, (Instant, String)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn remembered(key: &str) -> Option<String> {
    let a = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    a.get(key).filter(|(at, _)| at.elapsed() < Duration::from_secs(3600)).map(|(_, t)| t.clone())
}

fn remember(key: &str, value: &str) {
    let mut a = ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    if a.len() >= 400 {
        let mut old: Vec<(String, Instant)> = a.iter().map(|(k, v)| (k.clone(), v.0)).collect();
        old.sort_by_key(|x| x.1);
        for (k, _) in old.into_iter().take(100) {
            a.remove(&k);
        }
    }
    a.insert(key.to_string(), (Instant::now(), value.to_string()));
}

fn forget(key: &str) {
    ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
}

/// GET returning text, cached for an hour when not blank.
pub(crate) fn get(url: &str, cancel: &Cancel) -> Result<String> {
    if let Some(known) = remembered(url) {
        return Ok(known);
    }
    let res = send(&Request::get(uri(url)?), cancel)?;
    let t = res.text();
    if !t.trim().is_empty() {
        remember(url, &t);
    }
    Ok(t)
}

/// GET returning JSON, asked twice when the first answer is blank or not JSON.
pub(crate) fn json(url: &str, cancel: &Cancel) -> Result<Value> {
    let mut attempt = 0;
    loop {
        let t = get(url, cancel)?;
        if !t.trim().is_empty() {
            match serde_json::from_str::<Value>(&t) {
                Ok(v) if !v.is_null() => return Ok(v),
                Ok(_) => {}
                Err(e) if attempt > 0 => return Err(json_error(e)),
                Err(_) => {}
            }
        }
        forget(url);
        if attempt > 0 {
            return Err(Error::InvalidData(format!("No usable answer from {}.", uri(url).map(|u| host_of(&u)).unwrap_or_default())));
        }
        sleep(Duration::from_millis(1500), cancel)?;
        attempt += 1;
    }
}

/// POST a JSON body, returning JSON (not cached).
pub(crate) fn post_json(url: &str, body: String, cancel: &Cancel) -> Result<Value> {
    let res = send(&Request::json(uri(url)?, body), cancel)?;
    let v = parse_json(&res.text())?;
    if v.is_null() {
        return Err(Error::InvalidData(format!("No usable answer from {}.", uri(url).map(|u| host_of(&u)).unwrap_or_default())));
    }
    Ok(v)
}

// ---- Search ---------------------------------------------------------------------------------

fn hit_json(h: &WebHit) -> crate::dotnet_json::Json {
    crate::dotnet_json::Json::object()
        .with("Title", &h.title)
        .with("Url", &h.url)
        .with("Snippet", &h.snippet)
        .with("Date", &h.date)
        .with("Site", &h.site)
}

/// General web search: the Brave Search API when the editor added a key, DuckDuckGo otherwise.
pub fn web(query: &str, brave_key: &str, cancel: &Cancel) -> Result<Vec<WebHit>> {
    let key = format!("web:{}", text::lower(query.trim()));
    if let Some(known) = remembered(&key) {
        let v = parse_json(&known)?;
        return Ok(items(&v).iter().map(|h| WebHit::new(&s(&h["Title"]), &s(&h["Url"]), &s(&h["Snippet"]), &s(&h["Date"]), &s(&h["Site"]))).collect());
    }
    let found = search(query, brave_key, cancel)?;
    if !found.is_empty() {
        remember(&key, &crate::dotnet_json::Json::Array(found.iter().map(hit_json).collect()).to_compact());
    }
    Ok(found)
}

fn search(query: &str, brave_key: &str, cancel: &Cancel) -> Result<Vec<WebHit>> {
    if !brave_key.is_empty() {
        let mut req = Request::get(uri(&format!("https://api.search.brave.com/res/v1/web/search?count=10&q={}", e(query)))?);
        req.headers.push(("X-Subscription-Token", brave_key.to_string()));
        req.headers.push(("Accept", "application/json".to_string()));
        match send(&req, cancel) {
            Ok(res) => {
                let v = parse_json(&res.text())?;
                let hits: Vec<WebHit> = items(&v["web"]["results"])
                    .iter()
                    .map(|r| WebHit::new(&text::plain(&s(&r["title"])), &s(&r["url"]), &text::plain(&s(&r["description"])), &s(&r["page_age"]), &s(&r["meta_url"]["hostname"])))
                    .filter(|h| h.url.starts_with("http"))
                    .collect();
                if !hits.is_empty() {
                    return Ok(hits);
                }
            }
            Err(Error::Http(..)) => {}
            Err(other) => return Err(other),
        }
    }
    let mut refused: Option<String> = None;
    let fronts: [(&str, fn(&str) -> Vec<WebHit>); 2] = [("html.duckduckgo.com", parse_duck_duck_go), ("lite.duckduckgo.com", parse_duck_duck_go_lite)];
    for (host, parse) in fronts {
        let path = if host.starts_with("lite") { "lite" } else { "html" };
        let req = Request::form(uri(&format!("https://{host}/{path}/"))?, &[("q", query), ("kl", "wt-wt")]);
        match send(&req, cancel) {
            Ok(answer) => {
                let html = answer.text();
                let found = parse(&html);
                if !found.is_empty() || !challenged(&html) {
                    return Ok(found);
                }
                rest(host, Duration::from_secs(30 * 60));
                refused = Some("DuckDuckGo asked for a human check.".into());
            }
            Err(Error::Http(m, _)) => refused = Some(m),
            Err(other) => return Err(other),
        }
    }
    Err(Error::http(format!(
        "{} Searching again later should work, or add a Brave Search key under Source wire → Web research.",
        refused.unwrap_or_else(|| "Web search failed.".into())
    )))
}

fn challenged(html: &str) -> bool {
    text::contains_ignore_case(html, "anomaly") || text::contains_ignore_case(html, "challenge-form")
}

/// `Regex.Split(html, "(?=start)").Skip(1)`: the pieces that begin where `start` matches.
fn blocks_from<'a>(html: &'a str, start: &regex::Regex) -> Vec<&'a str> {
    let mut cuts = Vec::new();
    let mut from = 0;
    while let Some(at) = html[from..].find("<a") {
        let p = from + at;
        if start.is_match(&html[p..]) {
            cuts.push(p);
        }
        from = p + 2;
    }
    (0..cuts.len()).map(|i| &html[cuts[i]..if i + 1 < cuts.len() { cuts[i + 1] } else { html.len() }]).collect()
}

fn duck_hit(href: &str, title: &str, snippet: &str) -> Option<WebHit> {
    let mut href = text::html_decode(href);
    if href.starts_with("//") {
        href = format!("https:{href}");
    }
    if let Some(c) = re!(r"[?&]uddg=([^&]+)").captures(&href) {
        href = desk::unescape_data_string(&c[1]);
    }
    let url = Url::parse(&href).ok()?;
    if !(url.scheme() == "http" || url.scheme() == "https") {
        return None;
    }
    let host = url.host_str().unwrap_or("").to_string();
    if host.ends_with("duckduckgo.com") {
        return None;
    }
    Some(WebHit::new(&text::plain(title), url.as_str(), &text::plain(snippet), "", &host.replace("www.", "")))
}

fn first_ten(hits: Vec<WebHit>) -> Vec<WebHit> {
    let mut seen = HashSet::new();
    hits.into_iter().filter(|h| seen.insert(h.url.clone())).take(10).collect()
}

/// Results from DuckDuckGo's HTML front end.
pub fn parse_duck_duck_go(html: &str) -> Vec<WebHit> {
    let mut hits = Vec::new();
    for block in blocks_from(html, re!(r#"^<a[^>]*class="result__a""#)) {
        let Some(link) = re!(r#"(?s)class="result__a"[^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).captures(block) else { continue };
        let snippet = re!(r#"(?s)class="result__snippet"[^>]*>(.*?)</a>"#).captures(block).map(|c| c[1].to_string()).unwrap_or_default();
        if let Some(h) = duck_hit(&link[1], &link[2], &snippet) {
            hits.push(h);
        }
    }
    first_ten(hits)
}

/// Results from DuckDuckGo's Lite front end.
pub fn parse_duck_duck_go_lite(html: &str) -> Vec<WebHit> {
    let mut hits = Vec::new();
    for block in blocks_from(html, re!(r#"^<a[^>]*class=['"]result-link['"]"#)) {
        let link = re!(r#"(?s)href="([^"]+)"[^>]*class=['"]result-link['"][^>]*>(.*?)</a>"#)
            .captures(block)
            .or_else(|| re!(r#"(?s)class=['"]result-link['"][^>]*href="([^"]+)"[^>]*>(.*?)</a>"#).captures(block));
        let Some(link) = link else { continue };
        let snippet = re!(r#"(?s)class=['"]result-snippet['"][^>]*>(.*?)</td>"#).captures(block).map(|c| c[1].to_string()).unwrap_or_default();
        if let Some(h) = duck_hit(&link[1], &link[2], &snippet) {
            hits.push(h);
        }
    }
    first_ten(hits)
}

/// Encyclopedia articles matching a query, for when general search is unavailable.
pub fn encyclopedia(query: &str, cancel: &Cancel) -> Result<Vec<WebHit>> {
    let v = json(&format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=8&srprop=snippet|timestamp&format=json&srsearch={}", e(query)), cancel)?;
    Ok(items(&v["query"]["search"])
        .iter()
        .map(|r| {
            let title = s(&r["title"]);
            let stamp = s(&r["timestamp"]);
            WebHit::new(
                &title,
                &format!("https://en.wikipedia.org/wiki/{}", escape_data(&title.replace(' ', "_"))),
                &text::plain(&s(&r["snippet"])),
                &if text::len16(&stamp) >= 10 { text::left16(&stamp, 10) } else { String::new() },
                "en.wikipedia.org",
            )
        })
        .collect())
}

/// Worldwide news coverage from the GDELT index, newest first.
pub fn news(query: &str, cancel: &Cancel) -> Result<Vec<WebHit>> {
    let cleaned = re!(r"[^\p{L}\p{N}\s'-]").replace_all(query, " ");
    let words: Vec<&str> = cleaned.split(' ').filter(|w| !w.is_empty()).collect();
    let terms = if query.contains('"') {
        query.to_string()
    } else if words.len() > 1 && words.len() <= 3 {
        format!("\"{}\"", words.join(" "))
    } else {
        words.iter().take(8).copied().collect::<Vec<_>>().join(" ")
    };
    let v = json(
        &format!(
            "https://api.gdeltproject.org/api/v2/doc/doc?mode=artlist&format=json&maxrecords=15&sort=datedesc&timespan=3m&query={}",
            e(&format!("{terms} sourcelang:english"))
        ),
        cancel,
    )?;
    Ok(items(&v["articles"])
        .iter()
        .map(|a| WebHit::new(&text::plain(&s(&a["title"])), &s(&a["url"]), &s(&a["sourcecountry"]), &stamp(&s(&a["seendate"])), &s(&a["domain"])))
        .filter(|h| h.url.starts_with("http"))
        .collect())
}

fn stamp(gdelt: &str) -> String {
    if text::len16(gdelt) >= 8 {
        format!("{}-{}-{}", text::slice16(gdelt, 0, 4), text::slice16(gdelt, 4, 2), text::slice16(gdelt, 6, 2))
    } else {
        gdelt.to_string()
    }
}

// ---- Pages ----------------------------------------------------------------------------------

/// Reads a public web page as plain article text.
pub fn open(address: &str, cancel: &Cancel) -> Result<Page> {
    let url = Desk::web_url(address.trim())?;
    if let Some(d) = document(&url, cancel)? {
        return Ok(d);
    }
    let host = url.host_str().unwrap_or("");
    if (host == "en.wikipedia.org" || host == "en.m.wikipedia.org") && url.path().starts_with("/wiki/") {
        let title = desk::unescape_data_string(&url.path()[6..]).replace('_', " ");
        if let Some(article) = wikipedia_page(&title, cancel)? {
            return Ok(article);
        }
    }
    let refused = match send(&Request::get(url.clone()), cancel) {
        Ok(res) => return read(&res, &url),
        Err(Error::Http(m, _)) if re!("answered (401|403|429|451)|slow down").is_match(&m) => m,
        Err(other) => return Err(other),
    };
    // Many publishers turn away anything that is not a browser. The Wayback Machine's copy of
    // the same page is a fair stand-in, and is labelled as one.
    let copy = format!("https://web.archive.org/web/{}id_/{}", chrono::Utc::now().format("%Y"), url.as_str());
    let attempt = uri(&copy).and_then(|u| send(&Request::get(u), cancel)).and_then(|res| read(&res, &url));
    match attempt {
        Ok(page) => Ok(Page { title: format!("{} (Wayback Machine copy)", page.title), url: url.as_str().to_string(), ..page }),
        Err(Error::Http(..) | Error::InvalidData(_)) if !cancel.is_cancelled() => Err(Error::http(format!("{refused} No archived copy could be read either."))),
        Err(other) => Err(other),
    }
}

/// The full text behind document viewers: DocumentCloud's text layer and the Internet
/// Archive's OCR text.
fn document(url: &Url, cancel: &Cancel) -> Result<Option<Page>> {
    let attempt = (|| -> Result<Option<Page>> {
        let absolute = url.as_str();
        if let Some(c) = re!(r"documentcloud\.org/documents/([0-9]+)").captures(absolute) {
            let id = &c[1];
            let meta = json(&format!("https://api.www.documentcloud.org/api/documents/{id}/"), cancel)?;
            let t = get(&format!("{}documents/{id}/{}.txt", s(&meta["asset_url"]), s(&meta["slug"])), cancel)?;
            return Ok(Some(Page { title: s(&meta["title"]), url: absolute.to_string(), body: clean(&t), date: s(&meta["created_at"]), image: String::new() }));
        }
        if let Some(c) = re!(r"archive\.org/details/([^/?#]+)").captures(absolute) {
            let id = c[1].to_string();
            let meta = json(&format!("https://archive.org/metadata/{id}"), cancel)?;
            let names: Vec<String> = items(&meta["files"]).iter().map(|f| s(&f["name"])).filter(|n| text::lower(n).ends_with(".txt")).collect();
            // OrderByDescending(n => n.EndsWith("_djvu.txt")) is stable: the first djvu text, else the first text.
            let file = names.iter().find(|n| n.ends_with("_djvu.txt")).or_else(|| names.first()).cloned();
            let title = s(&meta["metadata"]["title"]);
            let description = text::plain(&s(&meta["metadata"]["description"]));
            let t = match &file {
                None => description,
                Some(f) => get(&format!("https://archive.org/download/{id}/{}", escape_data(f)), cancel)?,
            };
            if text::len16(t.trim()) < 50 {
                return Ok(None);
            }
            return Ok(Some(Page {
                title: if title.is_empty() { id.clone() } else { title },
                url: absolute.to_string(),
                body: clean(&t),
                date: s(&meta["metadata"]["date"]),
                image: String::new(),
            }));
        }
        Ok(None)
    })();
    match attempt {
        Err(Error::Http(..) | Error::InvalidData(_)) if !cancel.is_cancelled() => Ok(None),
        other => other,
    }
}

fn clean(t: &str) -> String {
    let t = re!(r"[ \t]+").replace_all(&t.replace('\r', ""), " ").into_owned();
    let t = re!(r"\n{3,}").replace_all(&t, "\n\n").trim().to_string();
    cut(&t, 60000)
}

/// Reads a response as a page (`Read`).
pub(crate) fn read(res: &Answer, url: &Url) -> Result<Page> {
    let kind = res.media.as_str();
    let fin = if res.url.host_str() == Some("web.archive.org") { url.clone() } else { res.url.clone() };
    if kind == "application/pdf" || res.bytes.starts_with(b"%PDF") {
        return pdf(&res.bytes, &fin);
    }
    if !kind.is_empty() && !kind.contains("html") && !kind.contains("xml") && !kind.starts_with("text/") {
        return Err(Error::InvalidData(format!("That address is {kind}, not a readable page.")));
    }
    let html = String::from_utf8_lossy(&res.bytes).into_owned();
    let meta = |names: &[&str]| -> String {
        for name in names {
            let pattern = format!(r#"(?i)<meta[^>]+(?:property|name|itemprop)=["']{}["'][^>]*>"#, regex::escape(name));
            let Ok(r) = regex::Regex::new(&pattern) else { continue };
            let tag = r.find(&html).map(|m| m.as_str()).unwrap_or("");
            if let Some(c) = re!(r#"(?i)content=["']([^"']*)["']"#).captures(tag) {
                if !c[1].trim().is_empty() {
                    return text::html_decode(c[1].trim());
                }
            }
        }
        String::new()
    };
    let mut title = meta(&["og:title", "twitter:title"]);
    if title.is_empty() {
        title = text::plain(re!(r"(?is)<title[^>]*>(.*?)</title>").captures(&html).map(|c| c.get(1).map_or("", |m| m.as_str())).unwrap_or(""));
    }
    let date = parse_date_offset(&meta(&["article:published_time", "datePublished", "date", "dc.date", "pubdate"])).map(crate::iso).unwrap_or_else(now_o);
    let mut image = meta(&["og:image", "twitter:image"]);
    if !image.is_empty() {
        if let Ok(absolute) = fin.join(&image) {
            image = absolute.to_string();
        }
    }
    let mut body = text::readable(&html);
    if text::len16(&body) < 50 {
        let description = meta(&["og:description", "description"]);
        if text::len16(&description) >= 50 {
            body = description;
        } else {
            return Err(Error::InvalidData("This page has no readable text.".into()));
        }
    }
    Ok(Page { title: if title.is_empty() { host_of(&fin) } else { title }, url: fin.to_string(), body, date, image })
}

fn pdf_info_title(bytes: &[u8]) -> String {
    let Ok(doc) = pdf_extract::Document::load_mem(bytes) else { return String::new() };
    let info = doc.trailer.get(b"Info").ok().and_then(|o| match o {
        pdf_extract::Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    });
    let Some(pdf_extract::Object::Dictionary(info)) = info else { return String::new() };
    match info.get(b"Title") {
        Ok(pdf_extract::Object::String(b, _)) => {
            if b.starts_with(&[0xFE, 0xFF]) {
                encoding_rs::UTF_16BE.decode_without_bom_handling(&b[2..]).0.into_owned()
            } else if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
                String::from_utf8_lossy(&b[3..]).into_owned()
            } else {
                b.iter().map(|&c| c as char).collect()
            }
        }
        _ => String::new(),
    }
}

/// The text of a PDF (`Research.Pdf`): the first 60 pages, each line-ended with `\r\n` as
/// Windows' `AppendLine` does.
pub fn pdf(bytes: &[u8], url: &Url) -> Result<Page> {
    let owned = bytes.to_vec();
    let pages = match std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem_by_pages(&owned)) {
        Ok(Ok(p)) => p,
        Ok(Err(e)) => return Err(Error::InvalidData(format!("This PDF could not be read ({e})."))),
        Err(_) => return Err(Error::InvalidData("This PDF could not be read.".into())),
    };
    let mut t = String::new();
    for page in pages.iter().take(60) {
        t.push_str(re!(r"[ \t]+").replace_all(page, " ").trim());
        t.push_str("\r\n");
        if text::len16(&t) > 18000 {
            break;
        }
    }
    let body = re!(r"\n{3,}").replace_all(&t, "\n\n").trim().to_string();
    if text::len16(&body) < 50 {
        return Err(Error::InvalidData("This PDF has no text layer. It may be a scan.".into()));
    }
    let mut title = pdf_info_title(bytes);
    if title.trim().is_empty() {
        let path = url.path();
        let name = path.rsplit(['/', '\\']).next().unwrap_or("");
        let stem = match name.rfind('.') {
            Some(i) => &name[..i],
            None => name,
        };
        title = desk::unescape_data_string(stem).replace(['_', '-'], " ");
    }
    Ok(Page { title: format!("{} (PDF)", title.trim()), url: url.to_string(), body: cut(&body, 18000), date: now_o(), image: String::new() })
}

// ---- Reference works ------------------------------------------------------------------------

/// The best-matching English Wikipedia article as plain text.
pub fn wikipedia(subject: &str, cancel: &Cancel) -> Result<Option<Page>> {
    let found = json(&format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=1&format=json&srsearch={}", e(subject)), cancel)?;
    let title = s(&found["query"]["search"][0]["title"]);
    if title.is_empty() { Ok(None) } else { wikipedia_page(&title, cancel) }
}

/// One English Wikipedia article by title, as clean plain text.
pub fn wikipedia_page(title: &str, cancel: &Cancel) -> Result<Option<Page>> {
    let v = json(
        &format!(
            "https://en.wikipedia.org/w/api.php?action=query&prop=extracts|pageimages&explaintext=1&exsectionformat=plain&redirects=1&piprop=original&format=json&titles={}",
            e(title)
        ),
        cancel,
    )?;
    let page = v["query"]["pages"].as_object().and_then(|o| o.values().next()).cloned().unwrap_or(Value::Null);
    let extract = s(&page["extract"]);
    if extract.is_empty() {
        return Ok(None);
    }
    let body = re!(r"\n{2,}").replace_all(&extract, "\n").into_owned();
    let resolved = s(&page["title"]);
    let title = if resolved.is_empty() { title.to_string() } else { resolved };
    Ok(Some(Page {
        title: format!("{title} — Wikipedia"),
        url: format!("https://en.wikipedia.org/wiki/{}", escape_data(&title.replace(' ', "_"))),
        body: cut(&body, 18000),
        date: now_o(),
        image: s(&page["original"]["source"]),
    }))
}

/// The Wikidata properties a profile lists, in order, with their names.
pub const FACTS: [(&str, &str); 33] = [
    ("P31", "Is a"),
    ("P106", "Occupation"),
    ("P39", "Position held"),
    ("P108", "Employer"),
    ("P102", "Political party"),
    ("P463", "Member of"),
    ("P27", "Citizenship"),
    ("P569", "Born"),
    ("P19", "Birthplace"),
    ("P570", "Died"),
    ("P69", "Educated at"),
    ("P26", "Spouse"),
    ("P22", "Father"),
    ("P25", "Mother"),
    ("P17", "Country"),
    ("P131", "Located in"),
    ("P159", "Headquarters"),
    ("P571", "Founded"),
    ("P576", "Dissolved"),
    ("P112", "Founded by"),
    ("P169", "Chief executive"),
    ("P488", "Chair"),
    ("P35", "Head of state"),
    ("P6", "Head of government"),
    ("P127", "Owned by"),
    ("P749", "Parent organization"),
    ("P355", "Subsidiary"),
    ("P452", "Industry"),
    ("P1128", "Employees"),
    ("P2139", "Revenue"),
    ("P1082", "Population"),
    ("P625", "Coordinates"),
    ("P856", "Website"),
];

/// Structured facts for the best Wikidata match.
pub fn profile(subject: &str, cancel: &Cancel) -> Result<Option<Entity>> {
    let found = json(&format!("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=1&format=json&search={}", e(subject)), cancel)?;
    let id = s(&found["search"][0]["id"]);
    if id.is_empty() { Ok(None) } else { describe(&id, cancel).map(Some) }
}

fn wikidata_date(t: &str) -> String {
    let Some(m) = re!(r"^[+-]?([0-9]{4})-([0-9]{2})-([0-9]{2})").captures(t) else { return String::new() };
    if &m[2] == "00" {
        m[1].to_string()
    } else if &m[3] == "00" {
        format!("{}-{}", &m[1], &m[2])
    } else {
        format!("{}-{}-{}", &m[1], &m[2], &m[3])
    }
}

/// One Wikidata entity's facts (`Describe`).
pub fn describe(id: &str, cancel: &Cancel) -> Result<Entity> {
    let v = json(&format!("https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels|descriptions|claims&languages=en&format=json&ids={id}"), cancel)?;
    let entity = &v["entities"][id];
    if entity.is_null() {
        return Err(Error::Other("Object reference not set to an instance of an object.".into()));
    }
    let claims = &entity["claims"];
    let mut rows: Vec<(&str, Vec<String>)> = Vec::new();
    let mut wanted: Vec<String> = Vec::new();
    for (pid, name) in FACTS {
        let Some(list) = claims[pid].as_array() else { continue };
        let mut values = Vec::new();
        for claim in list.iter().filter(|c| s(&c["rank"]) != "deprecated").take(6) {
            let data = &claim["mainsnak"]["datavalue"];
            let value = &data["value"];
            let mut t = match s(&data["type"]).as_str() {
                "wikibase-entityid" => format!("@{}", s(&value["id"])),
                "time" => wikidata_date(&s(&value["time"])),
                "quantity" => {
                    let unit = s(&value["unit"]);
                    let amount = s(&value["amount"]).trim_start_matches('+').to_string();
                    if unit.contains("/entity/Q") { format!("{amount} @{}", &unit[unit.rfind('/').map_or(0, |i| i + 1)..]) } else { amount }
                }
                "globecoordinate" => format!("{}, {}", s(&value["latitude"]), s(&value["longitude"])),
                "monolingualtext" => s(&value["text"]),
                "string" => s(value),
                _ => String::new(),
            };
            let qualifiers = &claim["qualifiers"];
            let from = wikidata_date(&s(&qualifiers["P580"][0]["datavalue"]["value"]["time"]));
            let to = wikidata_date(&s(&qualifiers["P582"][0]["datavalue"]["value"]["time"]));
            if !from.is_empty() || !to.is_empty() {
                t.push_str(&format!(" ({from}–{to})"));
            }
            for m in re!(r"@(Q[0-9]+)").captures_iter(&t) {
                if !wanted.contains(&m[1].to_string()) {
                    wanted.push(m[1].to_string());
                }
            }
            if !t.is_empty() {
                values.push(t);
            }
        }
        if !values.is_empty() {
            rows.push((name, values));
        }
    }
    let labels = labels(&wanted, cancel)?;
    let label = s(&entity["labels"]["en"]["value"]);
    let description = s(&entity["descriptions"]["en"]["value"]);
    let mut lines = format!("{label}: {description}.\n");
    for (name, values) in rows {
        let joined: Vec<String> = values
            .iter()
            .map(|v| re!(r"@(Q[0-9]+)").replace_all(v, |c: &regex::Captures| labels.get(&c[1]).cloned().unwrap_or_else(|| c[1].to_string())).into_owned())
            .collect();
        // StringBuilder.AppendLine on Windows ends each line with "\r\n".
        lines.push_str(&format!("{name}: {}\r\n", joined.join("; ")));
    }
    let file = |pid: &str| s(&claims[pid][0]["mainsnak"]["datavalue"]["value"]);
    Ok(Entity { id: id.to_string(), label, description, facts: lines.trim().to_string(), image: file("P18"), logo: file("P154") })
}

fn labels(ids: &[String], cancel: &Cancel) -> Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    for batch in ids.chunks(50) {
        let v = json(&format!("https://www.wikidata.org/w/api.php?action=wbgetentities&props=labels&languages=en&format=json&ids={}", batch.join("|")), cancel)?;
        if let Some(o) = v["entities"].as_object() {
            for (key, value) in o {
                let l = s(&value["labels"]["en"]["value"]);
                if !l.is_empty() {
                    found.insert(key.clone(), l);
                }
            }
        }
    }
    Ok(found)
}

/// Where a place is, according to OpenStreetMap.
pub fn place(name: &str, cancel: &Cancel) -> Result<String> {
    let v = json(&format!("https://nominatim.openstreetmap.org/search?format=jsonv2&limit=3&q={}", e(name)), cancel)?;
    let rows: Vec<String> = items(&v)
        .iter()
        .map(|p| format!("{} ({}, {}) at {}, {}", s(&p["display_name"]), s(&p["addresstype"]), s(&p["type"]), s(&p["lat"]), s(&p["lon"])))
        .collect();
    Ok(if rows.is_empty() { "No place found by that name.".into() } else { rows.join("\n") + "\nMap data © OpenStreetMap contributors." })
}

/// Registration record for a domain name (RDAP).
pub fn domain(address: &str, cancel: &Cancel) -> Result<Page> {
    let mut host = address.trim().to_string();
    if let Ok(u) = Url::parse(&host) {
        host = u.host_str().unwrap_or("").to_string();
    }
    host = text::lower(host.trim_matches('/'));
    if let Some(rest) = host.strip_prefix("www.") {
        host = rest.to_string();
    }
    if !re!(r"^[a-z0-9-]+(\.[a-z0-9-]+)+$").is_match(&host) {
        return Err(Error::Argument("Give a domain name such as example.com.".into()));
    }
    let v = json(&format!("https://rdap.org/domain/{host}"), cancel)?;
    let mut lines = vec![format!("Domain: {host}")];
    for ev in items(&v["events"]) {
        let action = s(&ev["eventAction"]);
        let when = s(&ev["eventDate"]);
        if !action.is_empty() && text::len16(&when) >= 10 {
            let mut chars = action.chars();
            let first = chars.next().map(text::upper_char).unwrap_or_default();
            lines.push(format!("{first}{}: {}", chars.as_str(), text::left16(&when, 10)));
        }
    }
    for entity in items(&v["entities"]) {
        let roles: Vec<String> = items(&entity["roles"]).iter().map(s).collect();
        let card = &entity["vcardArray"][1];
        let field = items(card).iter().find(|f| matches!(s(&f[0]).as_str(), "fn" | "org"));
        let name = field.map(|f| s(&f[3])).unwrap_or_default();
        if !name.is_empty() && !text::contains_ignore_case(&name, "REDACTED") {
            lines.push(format!("{}: {name}", roles.join(", ")));
        }
    }
    let status: Vec<String> = items(&v["status"]).iter().map(s).collect();
    if !status.is_empty() {
        lines.push(format!("Status: {}", status.join(", ")));
    }
    let ns: Vec<String> = items(&v["nameservers"]).iter().map(|n| text::lower(&s(&n["ldhName"]))).collect();
    if !ns.is_empty() {
        lines.push(format!("Name servers: {}", ns.join(", ")));
    }
    Ok(Page {
        title: format!("Domain registration record for {host}"),
        url: format!("https://rdap.org/domain/{host}"),
        body: lines.join("\n"),
        date: now_o(),
        image: String::new(),
    })
}

/// The bytes of a public page as served now, with its media type, through the guarded client
/// (`Research.Raw`). This is the fetch function snapshots take.
pub fn raw(url: &str, cancel: &Cancel) -> Result<(Vec<u8>, String)> {
    let res = send(&Request::get(uri(url)?), cancel)?;
    Ok((res.bytes, res.media))
}

/// When the Internet Archive first and last saw an address.
pub fn archive(address: &str, cancel: &Cancel) -> Result<String> {
    let target = address.trim();
    let cdx = |limit: i32| {
        format!("https://web.archive.org/cdx/search/cdx?output=json&fl=timestamp,original,statuscode&filter=statuscode:200&limit={limit}&url={}", e(target))
    };
    let first = parse_json(&get(&cdx(1), cancel)?)?;
    let last = parse_json(&get(&cdx(-1), cancel)?)?;
    let first = items(&first);
    let last = items(&last);
    if first.len() <= 1 {
        return Ok("The Internet Archive has no capture of that address.".into());
    }
    let when = |row: &Value| {
        let t = s(&row[0]);
        if text::len16(&t) >= 8 { format!("{}-{}-{}", text::slice16(&t, 0, 4), text::slice16(&t, 4, 2), text::slice16(&t, 6, 2)) } else { t }
    };
    let link = |row: &Value| format!("https://web.archive.org/web/{}/{}", s(&row[0]), s(&row[1]));
    let mut lines = vec![format!("First capture: {} · {}", when(&first[1]), link(&first[1]))];
    if last.len() > 1 {
        let l = &last[last.len() - 1];
        lines.push(format!("Latest capture: {} · {}", when(l), link(l)));
    }
    lines.push("Open a capture link to read the page as it was then.".into());
    Ok(lines.join("\n"))
}

// ---- Pictures -------------------------------------------------------------------------------

fn picture_problem(e: &Error) -> bool {
    matches!(e, Error::Http(..) | Error::InvalidData(_) | Error::Timeout(_)) || is_json_error(e)
}

/// Freely licensed candidate pictures of a subject: Wikidata's own image first, then Wikimedia
/// Commons, then Openverse (not for people). Problems are added to `problems`.
pub fn pictures(subject: &str, kind: &str, context: &str, cancel: &Cancel, mut problems: Option<&mut Vec<String>>) -> Result<Vec<Picture>> {
    let mut found: Vec<Picture> = Vec::new();
    let attempt = |found: &mut Vec<Picture>, problems: &mut Option<&mut Vec<String>>, r: Result<Vec<Picture>>| -> Result<()> {
        match r {
            Ok(p) => found.extend(p),
            Err(e) if picture_problem(&e) && !cancel.is_cancelled() => {
                if let Some(list) = problems.as_deref_mut() {
                    list.push(e.to_string());
                }
            }
            Err(e) => return Err(e),
        }
        Ok(())
    };
    let first = (|| -> Result<Vec<Picture>> {
        let entity = match match_entity(subject, context, cancel) {
            Ok(x) => x,
            Err(Error::Http(busy, _)) if !cancel.is_cancelled() => {
                if let Some(list) = problems.as_deref_mut() {
                    list.push(busy);
                }
                return wikipedia_lead(subject, context, cancel);
            }
            Err(e) => return Err(e),
        };
        let Some(entity) = entity else { return Ok(Vec::new()) };
        let file = if !entity.image.is_empty() {
            entity.image.clone()
        } else if kind == "organization" {
            entity.logo.clone()
        } else {
            String::new()
        };
        if file.is_empty() {
            return Ok(Vec::new());
        }
        Ok(commons(&format!("titles={}", e(&format!("File:{file}"))), cancel)?
            .into_iter()
            .map(|p| Picture { origin: format!("Wikidata · {}", entity.description), ..p })
            .collect())
    })();
    attempt(&mut found, &mut problems, first)?;
    let subject = bare(subject);
    let r = commons(&format!("generator=search&gsrnamespace=6&gsrlimit=10&gsrsearch={}", e(&format!("{subject} filetype:bitmap"))), cancel);
    attempt(&mut found, &mut problems, r)?;
    if kind != "person" {
        let r = openverse(&subject, cancel);
        attempt(&mut found, &mut problems, r)?;
    }
    let mut seen = HashSet::new();
    Ok(found.into_iter().filter(|p| seen.insert(p.url.clone())).take(18).collect())
}

/// The Wikidata entity this story means, rejecting namesakes (`Research.Match`).
pub fn match_entity(subject: &str, context: &str, cancel: &Cancel) -> Result<Option<Entity>> {
    let subject = bare(subject);
    let found = json(&format!("https://www.wikidata.org/w/api.php?action=wbsearchentities&language=en&uselang=en&limit=5&format=json&search={}", e(&subject)), cancel)?;
    let mut checked = 0;
    for hit in items(&found["search"]) {
        let label = s(&hit["label"]);
        let description = s(&hit["description"]);
        if !covers(&label, &description, &subject) {
            continue;
        }
        if fits(&label, &description, &subject, context) {
            return describe(&s(&hit["id"]), cancel).map(Some);
        }
        let check = checked < 3;
        checked += 1;
        if check {
            let entity = describe(&s(&hit["id"]), cancel)?;
            if fits(&label, &entity.facts, &subject, context) {
                return Ok(Some(entity));
            }
        }
    }
    Ok(None)
}

fn wikipedia_lead(subject: &str, context: &str, cancel: &Cancel) -> Result<Vec<Picture>> {
    let subject = bare(subject);
    let v = json(
        &format!(
            "https://en.wikipedia.org/w/api.php?action=query&format=json&redirects=1&generator=search&gsrlimit=5&prop=pageimages|description|extracts&piprop=name&exintro=1&explaintext=1&exsentences=3&exlimit=5&gsrsearch={}",
            e(&subject)
        ),
        cancel,
    )?;
    let mut pages: Vec<&Value> = v["query"]["pages"].as_object().map(|o| o.values().collect()).unwrap_or_default();
    pages.sort_by_key(|p| p["index"].as_i64().unwrap_or(99));
    for page in pages {
        let label = s(&page["title"]);
        let description = s(&page["description"]);
        let image = s(&page["pageimage"]);
        if !covers(&label, &description, &subject) {
            continue;
        }
        if !fits(&label, &description, &subject, context) && !fits(&label, &format!("{description} {}", s(&page["extract"])), &subject, context) {
            continue;
        }
        if image.is_empty() {
            return Ok(Vec::new());
        }
        let origin = format!("Wikipedia · {}", if description.is_empty() { &label } else { &description });
        return Ok(commons(&format!("titles={}", e(&format!("File:{image}"))), cancel)?.into_iter().map(|p| Picture { origin: origin.clone(), ..p }).collect());
    }
    Ok(Vec::new())
}

fn generic() -> HashSet<&'static str> {
    desk::GENERIC.split(' ').collect()
}

/// The label and description cover the whole name, and the label shares part of it.
pub fn covers(label: &str, description: &str, subject: &str) -> bool {
    let name = text::term_set(&bare(subject));
    let titled = text::term_set(label);
    let described = text::term_set(description);
    !name.is_empty() && titled.iter().any(|t| name.contains(t)) && name.iter().all(|t| titled.contains(t) || described.contains(t))
}

/// The namesake check: when the label alone is the name, the description must share a word
/// with the story.
pub fn fits(label: &str, description: &str, subject: &str, context: &str) -> bool {
    if !covers(label, description, subject) {
        return false;
    }
    let name = text::term_set(&bare(subject));
    let titled = text::term_set(label);
    if context.trim().is_empty() || !name.iter().all(|t| titled.contains(t)) {
        return true;
    }
    let g = generic();
    let story: HashSet<String> = text::term_set(context).into_iter().filter(|t| !name.contains(t) && !g.contains(t.as_str())).collect();
    text::terms(description).iter().filter(|t| !name.contains(*t)).any(|t| story.contains(t))
}

fn file_stem(title: &str) -> String {
    let name = title.rsplit(['/', '\\']).next().unwrap_or("");
    match name.rfind('.') {
        Some(i) => name[..i].to_string(),
        None => name.to_string(),
    }
}

fn commons(selector: &str, cancel: &Cancel) -> Result<Vec<Picture>> {
    let v = json(
        &format!(
            "https://commons.wikimedia.org/w/api.php?action=query&format=json&prop=imageinfo&iiprop=url|mime|extmetadata&iiurlwidth=960&iiextmetadatafilter=Artist|LicenseShortName|ObjectName&{selector}"
        ),
        cancel,
    )?;
    let Some(pages) = v["query"]["pages"].as_object() else { return Ok(Vec::new()) };
    let mut list: Vec<(i64, Picture)> = Vec::new();
    for page in pages.values() {
        let info = &page["imageinfo"][0];
        let mime = s(&info["mime"]);
        if info.is_null() || !mime.starts_with("image/") {
            continue;
        }
        let meta = &info["extmetadata"];
        let m = |key: &str| text::plain(&s(&meta[key]["value"]));
        let mut title = m("ObjectName");
        if title.is_empty() {
            title = file_stem(&s(&page["title"]).replace("File:", ""));
        }
        let thumb = s(&info["thumburl"]);
        let url = s(&info["url"]);
        list.push((
            page["index"].as_i64().unwrap_or(0),
            Picture::new(&url, if thumb.is_empty() { &url } else { &thumb }, &title, &m("Artist"), &m("LicenseShortName"), &s(&info["descriptionurl"]), "Wikimedia Commons"),
        ));
    }
    list.sort_by_key(|p| p.0);
    Ok(list.into_iter().map(|p| p.1).collect())
}

fn openverse(subject: &str, cancel: &Cancel) -> Result<Vec<Picture>> {
    let v = json(&format!("https://api.openverse.org/v1/images/?page_size=10&mature=false&license_type=commercial&q={}", e(subject)), cancel)?;
    Ok(items(&v["results"])
        .iter()
        .map(|r| {
            let url = s(&r["url"]);
            let thumb = s(&r["thumbnail"]);
            let license = format!("CC {} {}", text::upper(&s(&r["license"])), s(&r["license_version"])).replace("CC PDM", "Public domain").replace("CC CC0", "CC0");
            Picture::new(
                &url,
                if thumb.is_empty() { &url } else { &thumb },
                &text::plain(&s(&r["title"])),
                &s(&r["creator"]),
                license.trim(),
                &s(&r["foreign_landing_url"]),
                &format!("Openverse · {}", s(&r["source"])),
            )
        })
        .filter(|p| p.url.starts_with("http"))
        .collect())
}

/// The lead image a publisher set for one of its pages. Rights stay with them.
pub fn lead_image(source: &Article, cancel: &Cancel) -> Result<Option<Picture>> {
    let page = open(&source.url, cancel)?;
    let domain = source.domain();
    Ok(page.image.starts_with("http").then(|| Picture::new(&page.image, &page.image, &source.title, &domain, "Publisher's image, rights reserved", &source.url, &domain)))
}

/// Saves a picture under `media/` by content hash. Only real image files are kept.
pub fn download(picture: &Picture, root: &std::path::Path, cancel: &Cancel) -> Result<String> {
    let got = match bytes(&picture.thumb, cancel) {
        Err(Error::Http(..)) if !picture.url.is_empty() && picture.url != picture.thumb => bytes(&picture.url, cancel)?,
        other => other?,
    };
    let ext = sniff(&got).ok_or_else(|| Error::InvalidData("That address did not return a picture.".into()))?;
    let folder = root.join("media");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{}{ext}", crate::sha256_hex(&got).to_ascii_uppercase()));
    if !path.exists() {
        crate::protection::write_file(root, &path, &got)?;
    }
    Ok(path.to_string_lossy().into_owned())
}

/// Raw bytes of a picture or file, through the same public-internet-only client.
pub fn bytes(url: &str, cancel: &Cancel) -> Result<Vec<u8>> {
    Ok(send(&Request::get(Desk::web_url(url)?), cancel)?.bytes)
}

/// The file type of picture bytes, or `None` when they are not a picture.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.len() < 12 {
        None
    } else if b[0] == 0xFF && b[1] == 0xD8 {
        Some(".jpg")
    } else if b[..4] == [0x89, 0x50, 0x4E, 0x47] {
        Some(".png")
    } else if &b[..3] == b"GIF" {
        Some(".gif")
    } else if &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some(".webp")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard() {
        for a in ["127.0.0.1", "192.168.1.10", "10.2.3.4", "169.254.169.254", "::1", "fd00::1", "::ffff:127.0.0.1", "100.64.0.1", "fe80::1"] {
            assert!(!public(a.parse().unwrap()), "{a}");
        }
        assert!(public("93.184.216.34".parse().unwrap()));
        assert!(public("2606:2800:220:1::1".parse().unwrap()));
    }

    #[test]
    fn escaping() {
        assert_eq!(e(" a b/é~ "), "a%20b%2F%C3%A9~");
    }

    #[test]
    fn dates() {
        assert_eq!(crate::iso(parse_date_offset("Tue, 03 Jun 2008 11:05:30 GMT").unwrap()), "2008-06-03T11:05:30.0000000Z");
        assert_eq!(crate::iso(parse_date_offset("2024-01-05T10:00:00+02:00").unwrap()), "2024-01-05T08:00:00.0000000Z");
        assert!(parse_date_offset("Tue, 03 Jun 2008 11:05:30 EST").is_none());
        assert_eq!(crate::iso(parse_date_offset("Mon, 5 Feb 2024 10:00:00 +0100").unwrap()), "2024-02-05T09:00:00.0000000Z");
    }
}
