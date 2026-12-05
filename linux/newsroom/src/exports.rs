//! Taking things out of the memory (Exports.cs, `shared/spec/data.md` section 15): dossiers,
//! spreadsheets, JSON, GraphML and evidence packs.
//!
//! Dates use English month names on every OS (decision "Dates in exports"), and the evidence-pack
//! README lists the checksum commands for all three systems (decision "Checksum instructions").

use crate::desk::{Article, Desk};
use crate::dotnet_json::Json;
use crate::facts;
use crate::holdings::{PartyRow, source_kinds};
use crate::memory::{Fact, Link, Passage};
use crate::text::{self, re};
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

/// How much to take out, and what to leave behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportOptions {
    /// Include a copy of each source's text (evidence packs).
    pub source_text: bool,
    /// Only facts an editor checked, or that come straight from a record.
    pub trusted_only: bool,
    /// Include sources marked confidential. Off unless asked for.
    pub confidential: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions { source_text: true, trusted_only: false, confidential: false }
    }
}

/// Everything an export draws on, with sources numbered for citation.
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    pub title: String,
    pub sources: Vec<Article>,
    pub facts: Vec<Fact>,
    pub passages: Vec<(Passage, String)>,
    pub parties: Vec<PartyRow>,
    pub links: Vec<Link>,
    /// Notes by (kind, ref).
    pub notes: HashMap<(String, i64), String>,
    pub left_out: i32,
}

impl Bundle {
    /// The 1-based citation number of a source, or 0 when it is not in the bundle.
    pub fn number(&self, source: i64) -> usize {
        self.sources.iter().position(|a| a.id == source).map_or(0, |i| i + 1)
    }

    fn note(&self, kind: &str, id: i64) -> Option<&String> {
        self.notes.get(&(kind.to_string(), id))
    }
}

/// One export format: key, name, what it is, file extension.
pub struct Format {
    pub key: &'static str,
    pub name: &'static str,
    pub what: &'static str,
    pub extension: &'static str,
}

/// The formats, in menu order.
pub const FORMATS: [Format; 7] = [
    Format {
        key: "pack",
        name: "Evidence pack",
        what: "A readable dossier with numbered citations, the facts as a spreadsheet, a timeline, and a copy of every source, with checksums so anyone can confirm nothing changed.",
        extension: ".zip",
    },
    Format { key: "dossier", name: "Dossier", what: "One readable document: parties, dated facts with their quotes, and numbered sources.", extension: ".md" },
    Format {
        key: "facts",
        name: "Spreadsheet of facts",
        what: "One row per fact: who, what, whom, when, the exact quote, the source and how it was checked.",
        extension: ".csv",
    },
    Format { key: "timeline", name: "Timeline", what: "Dated events in order, ready for a graphic or a calendar.", extension: ".csv" },
    Format { key: "citations", name: "Citations", what: "A numbered list of sources with when they were kept and archive links.", extension: ".md" },
    Format { key: "json", name: "Data", what: "Parties, facts, sources and links as JSON for other tools.", extension: ".json" },
    Format { key: "graph", name: "Network", what: "Parties and their ties as GraphML for Gephi, yEd or similar.", extension: ".graphml" },
];

/// Gathers what the chosen things stand for: a party brings its facts, a source its facts too.
/// `things` are (kind, ref, note) with kinds `source`, `passage`, `fact`, `party`, `link`.
pub fn gather(desk: &Desk, title: &str, things: &[(&str, i64, &str)], o: &ExportOptions) -> Result<Bundle> {
    let mut b = Bundle { title: title.to_string(), ..Default::default() };
    let secret = desk.confidential()?;
    let mut facts: Vec<Fact> = Vec::new();
    let mut fact_ids: HashSet<i64> = HashSet::new();
    let mut sources: Vec<i64> = Vec::new();
    let add_source = |sources: &mut Vec<i64>, id: i64| {
        if !sources.contains(&id) {
            sources.push(id);
        }
    };
    let mut add_facts = |facts: &mut Vec<Fact>, found: Vec<Fact>| {
        for f in found {
            if fact_ids.insert(f.id) {
                facts.push(f);
            }
        }
    };
    for &(kind, id, note) in things {
        if !note.is_empty() {
            b.notes.insert((kind.to_string(), id), note.to_string());
        }
        match kind {
            "source" => {
                add_source(&mut sources, id);
                add_facts(&mut facts, desk.facts_from(&[id])?);
            }
            "passage" => {
                if let Some(p) = desk.passages_of(&[id])?.into_iter().next() {
                    add_source(&mut sources, p.article);
                    b.passages.push((p, note.to_string()));
                }
            }
            "fact" => add_facts(&mut facts, desk.facts_by_ids(&[id])?),
            "party" => {
                if let Some(party) = desk.party(id)? {
                    b.parties.push(party);
                }
                add_facts(&mut facts, desk.facts_about(id)?);
            }
            "link" => {
                if let Some(link) = desk.link_by_id(id)? {
                    let linked = desk.facts_by_ids(&link.facts)?;
                    b.links.push(link);
                    add_facts(&mut facts, linked);
                }
            }
            _ => {}
        }
    }
    // Undated last, then by date (ordinal), stable.
    facts.sort_by(|x, y| (x.date.is_empty(), &x.date).cmp(&(y.date.is_empty(), &y.date)));
    for f in facts {
        if o.trusted_only && f.status != "accepted" && f.status != "record" {
            continue;
        }
        if !o.confidential && secret.contains(&f.source) {
            b.left_out += 1;
            continue;
        }
        add_source(&mut sources, f.source);
        b.facts.push(f);
    }
    for id in sources {
        if !o.confidential && secret.contains(&id) {
            b.left_out += 1;
            continue;
        }
        if let Some(a) = desk.article_by_id(id)? {
            b.sources.push(a);
        }
    }
    let numbered: HashSet<i64> = b.sources.iter().map(|a| a.id).collect();
    b.passages.retain(|(p, _)| numbered.contains(&p.article));
    // Parties named by the facts, when the selection did not name them itself.
    let mut named: HashSet<i64> = b.parties.iter().map(|p| p.id).collect();
    let ids = text::distinct(b.facts.iter().flat_map(|f| [f.subject, f.object]).filter(|&id| id > 0));
    for id in ids {
        if named.insert(id) {
            if let Some(p) = desk.party(id)? {
                b.parties.push(p);
            }
        }
    }
    Ok(b)
}

/// How a fact was checked, in words.
pub fn trust(f: &Fact) -> &'static str {
    match f.status.as_str() {
        "accepted" => "checked by an editor",
        "record" => "from an official record",
        _ if f.origin == "editor" => "added by an editor",
        _ => "read by the model, not yet checked",
    }
}

// ---- Formats ----------------------------------------------------------------------------

const NL: &str = "\r\n";

/// The local date in English, `d MMMM yyyy`.
fn today() -> String {
    chrono::Local::now().format("%-d %B %Y").to_string()
}

/// `dossier.md`.
pub fn dossier(desk: &Desk, b: &Bundle) -> Result<String> {
    let mut md = String::new();
    let _ = write!(md, "# {}{NL}", b.title);
    md.push_str(NL);
    let _ = write!(
        md,
        "Prepared {} from the Red String News memory. {} facts from {} sources. Every fact quotes its source; numbers in brackets refer to the sources at the end.{NL}",
        today(),
        b.facts.len(),
        b.sources.len()
    );
    if b.left_out > 0 {
        let _ = write!(md, "\n{} confidential items were left out.{NL}", b.left_out);
    }
    if !b.parties.is_empty() {
        let _ = write!(md, "\n## Parties\n{NL}");
        let mut parties: Vec<&PartyRow> = b.parties.iter().collect();
        parties.sort_by(|x, y| y.facts.cmp(&x.facts));
        for p in parties {
            let note = b.note("party", p.id).map(|n| format!(" — {n}")).unwrap_or_default();
            let _ = write!(md, "- **{}** ({}){note}{NL}", p.name, p.kind);
        }
    }
    if !b.links.is_empty() {
        let _ = write!(md, "\n## Possible links (leads, not findings)\n{NL}");
        for l in &b.links {
            let note = b.note("link", l.id).map(|n| format!(" — {n}")).unwrap_or_default();
            let _ = write!(md, "- {}{note}{NL}", l.title);
        }
    }
    if !b.facts.is_empty() {
        let _ = write!(md, "\n## What is on file, in order\n{NL}");
        for f in &b.facts {
            let date = if f.date.is_empty() { "Undated" } else { f.date.as_str() };
            let _ = write!(md, "- **{date}** — {}. “{}” [{}] _({})_{NL}", f.sentence(), f.quote, b.number(f.source), trust(f));
            if let Some(n) = b.note("fact", f.id) {
                let _ = write!(md, "  - Note: {n}{NL}");
            }
        }
    }
    if !b.passages.is_empty() {
        let _ = write!(md, "\n## Passages\n{NL}");
        for (p, note) in &b.passages {
            let flat = re!(r"\s+").replace_all(&p.text, " ");
            let _ = write!(md, "> {} [{}]\n{NL}", flat.trim(), b.number(p.article));
            if !note.is_empty() {
                let _ = write!(md, "Note: {note}\n{NL}");
            }
        }
    }
    let _ = write!(md, "\n## Sources\n{NL}");
    md.push_str(&citations(desk, b, false)?);
    Ok(md)
}

/// `citations.md`: the numbered sources (`heading` adds the title line).
pub fn citations(desk: &Desk, b: &Bundle, heading: bool) -> Result<String> {
    let mut md = String::new();
    if heading {
        let _ = write!(md, "# Sources: {}\n{NL}", b.title);
    }
    for (i, a) in b.sources.iter().enumerate() {
        let place = if a.url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) { format!("Your file: {}", local_path(&a.url)) } else { a.url.clone() };
        let _ = write!(md, "[{}] {}. {}. {}. {place}", i + 1, a.title, a.domain(), day(&a.date));
        if let Some(copy) = desk.snapshots(a.id)?.into_iter().next() {
            let _ = write!(md, " Copy kept {}, SHA-256 {}…", day(&copy.taken), text::left16(&copy.sha256, 16));
        }
        if desk.is_confidential(a.id)? {
            md.push_str(" CONFIDENTIAL.");
        }
        md.push_str(NL);
        if let Some(n) = b.note("source", a.id) {
            let _ = write!(md, "    Note: {n}{NL}");
        }
    }
    Ok(md)
}

/// The local path of a `file:` URL, unescaped (`Uri.UnescapeDataString(new Uri(url).LocalPath)`).
fn local_path(file_url: &str) -> String {
    match url::Url::parse(file_url).ok().and_then(|u| u.to_file_path().ok()) {
        Some(p) => crate::desk::unescape_data_string(&p.to_string_lossy()),
        None => {
            let rest = file_url.get(5..).unwrap_or("");
            crate::desk::unescape_data_string(rest.trim_start_matches("//"))
        }
    }
}

/// `Exports.Day`: a date as `yyyy-MM-dd` when it reads as one (a time with a zone is taken to
/// UTC), else the text unchanged.
pub fn day(date: &str) -> String {
    use chrono::{DateTime, NaiveDate, NaiveDateTime};
    let s = date.trim();
    if s.is_empty() {
        return date.to_string();
    }
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return t.naive_utc().format("%Y-%m-%d").to_string();
    }
    if let Ok(t) = DateTime::parse_from_rfc2822(s) {
        return t.naive_utc().format("%Y-%m-%d").to_string();
    }
    for f in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return t.format("%Y-%m-%d").to_string();
        }
    }
    for f in ["%Y-%m-%d", "%Y/%m/%d", "%d %B %Y", "%d %b %Y", "%B %d, %Y", "%b %d, %Y", "%B %d %Y", "%b %d %Y", "%m/%d/%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return d.format("%Y-%m-%d").to_string();
        }
    }
    for f in ["%Y-%m", "%Y/%m", "%B %Y", "%b %Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(&format!("{s} 1"), &format!("{f} %d")) {
            return d.format("%Y-%m-%d").to_string();
        }
    }
    date.to_string()
}

fn csv(cells: &[&str]) -> String {
    cells
        .iter()
        .map(|c| if c.contains([',', '"', '\n', '\r']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.to_string() })
        .collect::<Vec<_>>()
        .join(",")
}

/// `facts.csv`.
pub fn facts_csv(b: &Bundle) -> String {
    let mut out = String::new();
    out.push_str(&csv(&["date", "subject", "relation", "object", "quote", "source_number", "source_title", "source_url", "status", "note"]));
    out.push_str(NL);
    for f in &b.facts {
        let a = b.sources.iter().find(|x| x.id == f.source);
        let number = b.number(f.source).to_string();
        let note = b.note("fact", f.id).map(String::as_str).unwrap_or("");
        out.push_str(&csv(&[
            &f.date,
            &f.subject_name,
            &facts::phrase(&f.relation),
            f.target(),
            &f.quote,
            &number,
            a.map_or("", |a| a.title.as_str()),
            a.map_or("", |a| a.url.as_str()),
            trust(f),
            note,
        ]));
        out.push_str(NL);
    }
    out
}

/// `timeline.csv`: dated facts in order.
pub fn timeline_csv(b: &Bundle) -> String {
    let mut out = String::new();
    out.push_str(&csv(&["date", "event", "quote", "source_number", "source_url", "status"]));
    out.push_str(NL);
    for f in b.facts.iter().filter(|f| !f.date.is_empty()) {
        let number = b.number(f.source).to_string();
        let url = b.sources.iter().find(|x| x.id == f.source).map_or("", |a| a.url.as_str());
        out.push_str(&csv(&[&f.date, &f.sentence(), &f.quote, &number, url, trust(f)]));
        out.push_str(NL);
    }
    out
}

/// `data.json`: indented, CRLF, .NET escaping.
pub fn json(desk: &Desk, b: &Bundle) -> Result<String> {
    let mut parties = Vec::new();
    for p in &b.parties {
        let names: Vec<Json> = desk.aliases(p.id)?.into_iter().map(Json::from).collect();
        parties.push(Json::object().with("id", p.id).with("name", p.name.as_str()).with("kind", p.kind.as_str()).with("names", Json::Array(names)));
    }
    let facts: Vec<Json> = b
        .facts
        .iter()
        .map(|f| {
            Json::object()
                .with("id", f.id)
                .with("subject", f.subject_name.as_str())
                .with("subject_id", f.subject)
                .with("relation", f.relation.as_str())
                .with("object", f.target())
                .with("object_id", f.object)
                .with("date", f.date.as_str())
                .with("quote", f.quote.as_str())
                .with("source", b.number(f.source))
                .with("status", f.status.as_str())
                .with("note", b.note("fact", f.id).map(String::as_str).unwrap_or(""))
        })
        .collect();
    let links: Vec<Json> = b
        .links
        .iter()
        .map(|l| {
            Json::object()
                .with("kind", l.kind.as_str())
                .with("title", l.title.as_str())
                .with("facts", Json::Array(l.facts.iter().map(|&i| Json::Int(i)).collect()))
                .with("status", l.status.as_str())
        })
        .collect();
    let sources: Vec<Json> = b
        .sources
        .iter()
        .enumerate()
        .map(|(i, a)| {
            Json::object()
                .with("number", i + 1)
                .with("title", a.title.as_str())
                .with("url", a.url.as_str())
                .with("date", a.date.as_str())
                .with("kind", source_kinds::of(a))
        })
        .collect();
    Ok(Json::object()
        .with("title", b.title.as_str())
        .with("exported", crate::iso_now())
        .with("parties", Json::Array(parties))
        .with("facts", Json::Array(facts))
        .with("links", Json::Array(links))
        .with("sources", Json::Array(sources))
        .to_indented())
}

/// XML text content as `XmlWriter` writes it: `&`, `<`, `>` escaped, line breaks as CRLF.
/// Characters XML cannot hold are refused, as .NET refuses them.
fn xml_text(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str(NL);
            }
            '\n' => out.push_str(NL),
            '\t' => out.push('\t'),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {
                return Err(Error::Argument(format!("'{}', hexadecimal value 0x{:02X}, is an invalid character.", c.escape_unicode(), c as u32)));
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// `network.graphml` (no XML declaration, two-space indent, CRLF, ` />` for empty elements).
pub fn graph_ml(b: &Bundle) -> Result<String> {
    let mut x = String::new();
    x.push_str("<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">");
    for (id, owner, ty) in [("label", "node", "string"), ("kind", "node", "string"), ("relation", "edge", "string"), ("date", "edge", "string"), ("quote", "edge", "string"), ("source", "edge", "int")] {
        let _ = write!(x, "{NL}  <key id=\"{id}\" for=\"{owner}\" attr.name=\"{id}\" attr.type=\"{ty}\" />");
    }
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    for f in &b.facts {
        for (id, name, kind) in [(f.subject, &f.subject_name, &f.subject_kind), (f.object, &f.object_name, &f.object_kind)] {
            if id > 0 && seen.insert(id) {
                nodes.push((id, name, kind));
            }
        }
    }
    let edges: Vec<&Fact> = b.facts.iter().filter(|f| f.object > 0).collect();
    if nodes.is_empty() && edges.is_empty() {
        let _ = write!(x, "{NL}  <graph edgedefault=\"directed\" />");
    } else {
        let _ = write!(x, "{NL}  <graph edgedefault=\"directed\">");
        for (id, name, kind) in nodes {
            let _ = write!(x, "{NL}    <node id=\"p{id}\">");
            let _ = write!(x, "{NL}      <data key=\"label\">{}</data>", xml_text(name)?);
            let _ = write!(x, "{NL}      <data key=\"kind\">{}</data>", xml_text(kind)?);
            let _ = write!(x, "{NL}    </node>");
        }
        for f in edges {
            let _ = write!(x, "{NL}    <edge source=\"p{}\" target=\"p{}\">", f.subject, f.object);
            let _ = write!(x, "{NL}      <data key=\"relation\">{}</data>", xml_text(&facts::phrase(&f.relation))?);
            let _ = write!(x, "{NL}      <data key=\"date\">{}</data>", xml_text(&f.date)?);
            let _ = write!(x, "{NL}      <data key=\"quote\">{}</data>", xml_text(&f.quote)?);
            let _ = write!(x, "{NL}      <data key=\"source\">{}</data>", b.number(f.source));
            let _ = write!(x, "{NL}    </edge>");
        }
        let _ = write!(x, "{NL}  </graph>");
    }
    let _ = write!(x, "{NL}</graphml>");
    Ok(x)
}

/// The README written into evidence packs (LF only).
pub fn readme(title: &str) -> String {
    format!(
        "{title}\nExported {} by Red String News.\n\ndossier.md — the readable file, with numbered sources.\nfacts.csv, timeline.csv — the same facts as spreadsheets.\ndata.json, network.graphml — for other tools.\nsources/ — the text of each numbered source, and the copy kept when it was cited.\nchecksums.sha256 — SHA-256 of every file here. Check with: certutil -hashfile <file> SHA256 (Windows), shasum -a 256 <file> (macOS) or sha256sum <file> (Linux)\n",
        chrono::Local::now().format("%-d %B %Y %H:%M")
    )
}

/// The text of one non-pack format.
pub fn render(desk: &Desk, b: &Bundle, format: &str) -> Result<String> {
    match format {
        "dossier" => dossier(desk, b),
        "facts" => Ok(facts_csv(b)),
        "timeline" => Ok(timeline_csv(b)),
        "citations" => citations(desk, b, true),
        "json" => json(desk, b),
        "graph" => graph_ml(b),
        _ => Err(Error::Argument("Unknown format.".into())),
    }
}

/// Writes one format to a file (UTF-8 with BOM). An evidence pack (`pack`) is a zip of all of
/// them plus the sources, with checksums.
pub fn write(desk: &Desk, b: &Bundle, format: &str, path: &Path, o: &ExportOptions) -> Result<()> {
    if format != "pack" {
        let text_ = render(desk, b, format)?;
        let mut bytes = b"\xEF\xBB\xBF".to_vec();
        bytes.extend_from_slice(text_.as_bytes());
        std::fs::write(path, bytes)?;
        return Ok(());
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".partial");
    let temp = std::path::PathBuf::from(temp);
    let result = (|| -> Result<()> {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&temp)?);
        let now = crate::backup::zip_now();
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(now);
        let mut sums = String::new();
        let mut add = |zip: &mut zip::ZipWriter<std::fs::File>, name: &str, bytes: &[u8]| -> Result<()> {
            zip.start_file(name, options)?;
            zip.write_all(bytes)?;
            let _ = write!(sums, "{}  {name}{NL}", crate::sha256_hex(bytes));
            Ok(())
        };
        add(&mut zip, "dossier.md", dossier(desk, b)?.as_bytes())?;
        add(&mut zip, "facts.csv", facts_csv(b).as_bytes())?;
        add(&mut zip, "timeline.csv", timeline_csv(b).as_bytes())?;
        add(&mut zip, "citations.md", citations(desk, b, true)?.as_bytes())?;
        add(&mut zip, "data.json", json(desk, b)?.as_bytes())?;
        add(&mut zip, "network.graphml", graph_ml(b)?.as_bytes())?;
        if o.source_text {
            for (i, a) in b.sources.iter().enumerate() {
                let stem = format!("sources/{:03}-{}", i + 1, slug(&a.title));
                add(&mut zip, &format!("{stem}.txt"), format!("{}\n{}\nDated: {}\n\n{}", a.title, a.url, a.date, a.body).as_bytes())?;
                if let Some(copy) = desk.snapshots(a.id)?.into_iter().next() {
                    let file = Path::new(&copy.file);
                    if file.is_file() {
                        add(&mut zip, &format!("{stem}-as-cited{}", crate::imports::extension(&copy.file)), &desk.read_file(file)?)?;
                    }
                }
            }
        }
        add(&mut zip, "README.txt", readme(&b.title).as_bytes())?;
        zip.start_file("checksums.sha256", options)?;
        zip.write_all(sums.as_bytes())?;
        zip.finish()?;
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if temp.exists() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// A file-name piece from a title: lower case, runs of anything but letters and digits as `-`,
/// at most 48 units, `source` when nothing is left.
pub fn slug(title: &str) -> String {
    let lowered = text::lower(title);
    let s = re!(r"[^\p{L}\p{Nd}]+").replace_all(&lowered, "-");
    let s = s.trim_matches('-');
    if text::len16(s) > 48 {
        text::left16(s, 48).trim_end_matches('-').to_string()
    } else if s.is_empty() {
        "source".to_string()
    } else {
        s.to_string()
    }
}

/// The suggested file name for an export: characters Windows refuses become spaces, at most 60
/// units, `Red String News` when nothing is left. The same set is used on every OS.
pub fn safe_name(title: &str) -> String {
    let replaced: String = title.chars().map(|c| if "\"<>|:*?\\/".contains(c) || (c as u32) < 32 { ' ' } else { c }).collect();
    let s = replaced.trim();
    if s.is_empty() {
        "Red String News".to_string()
    } else if text::len16(s) > 60 {
        text::left16(s, 60).trim().to_string()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days() {
        assert_eq!(day("2026-12-04T09:15:02.1234567Z"), "2026-12-04");
        assert_eq!(day("2026-12-04T01:00:00+05:00"), "2026-12-03");
        assert_eq!(day("2020-06"), "2020-06-01");
        assert_eq!(day("2019"), "2019");
        assert_eq!(day("Tue, 03 Mar 2020 10:00:00 GMT"), "2020-03-03");
        assert_eq!(day("soon"), "soon");
    }

    #[test]
    fn names() {
        assert_eq!(slug("Acme & the Mayor: 2019!"), "acme-the-mayor-2019");
        assert_eq!(slug("!!!"), "source");
        assert_eq!(safe_name("a/b:c?"), "a b c");
        assert_eq!(safe_name("  "), "Red String News");
    }

    #[test]
    fn empty_graph() {
        let g = graph_ml(&Bundle::default()).unwrap();
        assert!(g.starts_with("<graphml xmlns=\"http://graphml.graphdrawing.org/xmlns\">\r\n  <key id=\"label\" for=\"node\" attr.name=\"label\" attr.type=\"string\" />"));
        assert!(g.ends_with("\r\n  <graph edgedefault=\"directed\" />\r\n</graphml>"));
    }
}
