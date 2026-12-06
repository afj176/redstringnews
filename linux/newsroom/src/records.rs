//! Public records reporters search (Records.cs, `shared/spec/research.md` section 4): courts,
//! government money, campaign donations, lobbying, companies and their owners, securities
//! filings, offshore leaks, sanctions, nonprofits, federal rules, congressional and
//! government publications, documents, papers, historic newspapers and documented
//! relationships. Everything here goes through the research client ([`crate::research`]).

use crate::desk::Desk;
use crate::facts::RecordFact;
use crate::research::{self, e, items, json, s, Request};
use crate::text::{self, re};
use crate::{Cancel, Error, Result};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// What a records search found. A finding with a body is a record in its own right: it is
/// stored as a citable source with its facts. One without is a pointer to a document.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Finding {
    pub title: String,
    pub url: String,
    pub summary: String,
    pub date: String,
    pub origin: String,
    pub body: String,
    pub facts: Vec<RecordFact>,
}

impl Finding {
    pub fn new(title: &str, url: &str, summary: &str, date: &str, origin: &str) -> Finding {
        Finding { title: title.into(), url: url.into(), summary: summary.into(), date: date.into(), origin: origin.into(), ..Default::default() }
    }

    fn with_body(mut self, body: &str) -> Finding {
        self.body = body.into();
        self
    }
}

/// api.data.gov's public key: about 30 requests an hour per address, no signup.
pub const DEMO_KEY: &str = "DEMO_KEY";

fn key(editor: &str) -> String {
    if editor.trim().is_empty() { DEMO_KEY.into() } else { editor.trim().into() }
}

/// en-US currency with no decimals: `$1,234`, `-$1,234`; "" when the value is not a number.
pub fn money(n: &Value) -> String {
    let t = s(n);
    let t = t.trim();
    if t.is_empty() || t.chars().any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        return String::new();
    }
    let Ok(v) = t.parse::<f64>() else { return String::new() };
    if !v.is_finite() {
        return String::new();
    }
    let r = v.abs();
    let whole = r.floor() + if r - r.floor() >= 0.5 { 1.0 } else { 0.0 };
    let digits = format!("{whole:.0}");
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if v < 0.0 || (v == 0.0 && v.is_sign_negative()) { format!("-${grouped}") } else { format!("${grouped}") }
}

/// `Short(s, n)`: cut to `n` units, trailing space trimmed, with `…`.
pub fn short(s_: &str, n: usize) -> String {
    if text::len16(s_) <= n { s_.to_string() } else { format!("{}…", text::left16(s_, n).trim_end()) }
}

/// All-capitals records read in ordinary capitals, keeping short acronyms.
pub fn title(s_: &str) -> String {
    if s_ != text::upper(s_) {
        return s_.to_string();
    }
    let cased = text::title_case(&text::lower(s_));
    re!(r"\b(Llc|Inc|Lp|Llp|Usa|Us|Pac|Na|Ii|Iii|Iv)\b").replace_all(&cased, |c: &regex::Captures| text::upper(&c[0])).into_owned()
}

/// "SNYDER, RICHARD D." reads as "Richard D. Snyder".
pub fn natural(name: &str) -> String {
    let mut name = name.trim().to_string();
    if let Some((a, b)) = name.split_once(',') {
        let (a, b) = (a.trim(), b.trim());
        if !b.is_empty() && !re!(r"(?i)^(inc|llc|ltd|jr|sr|corp|co|lp)\.?$").is_match(b) {
            name = format!("{b} {a}");
        }
    }
    title(&name)
}

type Row = (String, Vec<RecordFact>);

/// A record page made of lines, each of which can be quoted by a fact.
fn sheet(title_: &str, url: &str, summary: &str, origin: &str, rows: Vec<Row>, note: &str) -> Finding {
    let body = std::iter::once(note.to_string()).chain(rows.iter().map(|r| r.0.clone())).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    Finding {
        title: title_.into(),
        url: url.into(),
        summary: summary.into(),
        date: chrono::Utc::now().format("%Y-%m-%d").to_string(),
        origin: origin.into(),
        body,
        facts: rows.into_iter().flat_map(|r| r.1).collect(),
    }
}

fn fact(subject: &str, sk: &str, relation: &str, object: &str, ok: &str, date: &str, line: &str) -> RecordFact {
    RecordFact::new(subject, sk, relation, object, ok, date, line)
}

fn first10(t: &str) -> String {
    text::left16(t, 10)
}

fn skip_http<T>(r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(Error::Http(..)) => Ok(None),
        Err(other) => Err(other),
    }
}

// ---- Government money ---------------------------------------------------------------------

/// Federal contracts and grants from USAspending.gov, largest first.
pub fn spending(query: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    use crate::dotnet_json::Json;
    let mut rows: Vec<Row> = Vec::new();
    for (codes, grant) in [(vec!["A", "B", "C", "D"], false), (vec!["02", "03", "04", "05"], true)] {
        let body = Json::object()
            .with("filters", Json::object().with("keywords", vec![query]).with("award_type_codes", codes))
            .with(
                "fields",
                vec!["Award ID", "Recipient Name", "Award Amount", "Awarding Agency", "Awarding Sub Agency", "Start Date", "Description", "generated_internal_id"],
            )
            .with("limit", 8)
            .with("sort", "Award Amount")
            .with("order", "desc");
        let v = research::post_json("https://api.usaspending.gov/api/v2/search/spending_by_award/", body.to_compact(), cancel)?;
        for r in items(&v["results"]) {
            let agency = title(&s(&r["Awarding Agency"]));
            let recipient = title(&s(&r["Recipient Name"]));
            if agency.is_empty() || recipient.is_empty() {
                continue;
            }
            let date = s(&r["Start Date"]);
            let sub = s(&r["Awarding Sub Agency"]);
            let sub_part = if !sub.is_empty() && sub != s(&r["Awarding Agency"]) { format!(" ({})", title(&sub)) } else { String::new() };
            let line = format!(
                "{agency}{sub_part} {} {recipient}: {} from {date}. {} Award {}, usaspending.gov/award/{}",
                if grant { "granted" } else { "awarded a contract to" },
                money(&r["Award Amount"]),
                short(&title(&s(&r["Description"])), 220),
                s(&r["Award ID"]),
                s(&r["generated_internal_id"])
            );
            let f = fact(&agency, "organization", if grant { "funded" } else { "contracted_with" }, &recipient, "organization", &date, &line);
            rows.push((line, vec![f]));
        }
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Federal contracts and grants: {query}"),
        &format!("https://www.usaspending.gov/search/?keywords={}", e(query)),
        &format!("{n} awards"),
        "USAspending.gov",
        rows,
        "",
    )])
}

/// Individual campaign contributions reported to the FEC, by donor or employer.
pub fn donations(name: &str, api_key: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut rows: Vec<Row> = Vec::new();
    let company = !name.trim().contains(' ') || re!(r"(?i)\b(inc|llc|ltd|corp|corporation|company|co|group|holdings|partners|lp|bank|associates)\b\.?").is_match(name);
    let fields = if company { ["contributor_employer", "contributor_name"] } else { ["contributor_name", "contributor_employer"] };
    for field in fields {
        let v = json(
            &format!("https://api.open.fec.gov/v1/schedules/schedule_a/?{field}={}&per_page=20&sort=-contribution_receipt_date&api_key={}", e(name), key(api_key)),
            cancel,
        )?;
        for r in items(&v["results"]) {
            let donor = natural(&s(&r["contributor_name"]));
            let place = [title(&s(&r["contributor_city"])), s(&r["contributor_state"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            let committee = title(&s(&r["committee"]["name"]));
            let date = s(&r["contribution_receipt_date"]);
            if donor.is_empty() || committee.is_empty() {
                continue;
            }
            let work = [title(&s(&r["contributor_employer"])), title(&s(&r["contributor_occupation"]))]
                .into_iter()
                .filter(|x| !x.is_empty() && !text::contains_ignore_case(x, "Not Employed"))
                .collect::<Vec<_>>()
                .join(", ");
            let who = if place.is_empty() { donor } else { format!("{donor} of {place}") };
            let work_part = if work.is_empty() { String::new() } else { format!(" ({work})") };
            let line = format!("{who}{work_part} gave {} to {committee} on {}.", money(&r["contribution_receipt_amount"]), first10(&date));
            let f = fact(&who, "person", "donated_to", &committee, "organization", &date, &line);
            rows.push((line, vec![f]));
        }
        if rows.len() >= 5 {
            break;
        }
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Campaign contributions (FEC): {name}"),
        &format!("https://www.fec.gov/data/receipts/individual-contributions/?contributor_name={}", e(name)),
        &format!("{n} contributions"),
        "Federal Election Commission",
        rows,
        "Donors who share a name may be different people; check the town and employer.",
    )])
}

/// Federal lobbying disclosures (lda.gov), by client or lobbying firm.
pub fn lobbying(name: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut rows: Vec<Row> = Vec::new();
    for field in ["client_name", "registrant_name"] {
        let v = json(&format!("https://lda.gov/api/v1/filings/?{field}={}&page_size=15&ordering=-dt_posted", e(name)), cancel)?;
        for r in items(&v["results"]) {
            let client = title(&s(&r["client"]["name"]));
            let firm = title(&s(&r["registrant"]["name"]));
            let year = s(&r["filing_year"]);
            let mut issues = Vec::new();
            let mut offices = Vec::new();
            let mut people = Vec::new();
            for a in items(&r["lobbying_activities"]) {
                issues.push(s(&a["general_issue_code_display"]));
                offices.extend(items(&a["government_entities"]).iter().map(|g| s(&g["name"])));
                people.extend(
                    items(&a["lobbyists"]).iter().map(|l| title(format!("{} {}", s(&l["lobbyist"]["first_name"]), s(&l["lobbyist"]["last_name"])).trim())),
                );
            }
            let offices: Vec<String> = text::distinct(offices.into_iter().filter(|o| !o.is_empty())).into_iter().take(6).collect();
            let income = money(&r["income"]);
            let own = Desk::name_key(&firm) == Desk::name_key(&client);
            let mut line = if own { format!("{client} lobbied on its own behalf") } else { format!("{firm} lobbied for {client}") };
            line.push_str(&format!(" in {year} ({})", s(&r["filing_period_display"])));
            if !income.is_empty() {
                line.push_str(&format!(", paid {income}"));
            }
            if issues.iter().any(|i| !i.is_empty()) {
                let list: Vec<String> = text::distinct(issues.into_iter().filter(|i| !i.is_empty())).into_iter().take(4).collect();
                line.push_str(&format!("; issues: {}", list.join(", ")));
            }
            if !offices.is_empty() {
                line.push_str(&format!("; contacted: {}", offices.join(", ")));
            }
            if people.iter().any(|p| !p.is_empty()) {
                let list: Vec<String> = text::distinct(people.into_iter().filter(|p| !p.is_empty())).into_iter().take(5).collect();
                line.push_str(&format!("; lobbyists: {}", list.join(", ")));
            }
            line.push('.');
            let mut facts = Vec::new();
            if !firm.is_empty() && !client.is_empty() {
                facts.push(fact(&client, "organization", if own { "lobbied" } else { "paid" }, if own { "Congress" } else { &firm }, "organization", &year, &line));
            }
            for o in &offices {
                facts.push(fact(&client, "organization", "lobbied", &title(o), "organization", &year, &line));
            }
            rows.push((line, facts));
        }
        if !rows.is_empty() {
            break;
        }
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Lobbying disclosures: {name}"),
        &format!("https://lda.gov/filings/public/filing/search/?client={}", e(name)),
        &format!("{n} filings"),
        "Lobbying Disclosure Act filings (lda.gov)",
        rows,
        "",
    )])
}

// ---- Companies ----------------------------------------------------------------------------

/// Legal entities worldwide from GLEIF with the parents they report, and SEC registrants.
pub fn companies(name: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut rows: Vec<Row> = Vec::new();
    let wanted = text::term_set(name);
    let v = json(&format!("https://api.gleif.org/api/v1/lei-records?page%5Bsize%5D=10&filter%5Bfulltext%5D={}", e(name)), cancel)?;
    let legal_name = |d: &Value| s(&d["attributes"]["entity"]["legalName"]["name"]);
    let mut picked: Vec<&Value> = items(&v["data"]).iter().filter(|d| wanted.is_subset(&text::term_set(&legal_name(d)))).collect();
    picked.sort_by_key(|d| text::len16(&legal_name(d)));
    for d in picked.into_iter().take(5) {
        let entity = &d["attributes"]["entity"];
        let legal = title(&s(&entity["legalName"]["name"]));
        let lei = s(&d["id"]);
        let address = &entity["legalAddress"];
        let category = s(&entity["category"]);
        let kind = if category == "GENERAL" || category.is_empty() { "an entity".to_string() } else { format!("a {}", text::lower(&category).replace('_', " ")) };
        let mut line = format!(
            "{legal} (LEI {lei}) is {kind} registered in {}, {}, with its legal address in {}, {}.",
            s(&entity["jurisdiction"]),
            text::lower(&s(&entity["status"])),
            title(&s(&address["city"])),
            s(&address["country"])
        );
        let mut facts = Vec::new();
        for (relation, label) in [("direct-parent", "direct parent"), ("ultimate-parent", "ultimate parent")] {
            let link = s(&d["relationships"][relation]["links"]["related"]);
            if link.is_empty() {
                continue;
            }
            let Some(parent) = skip_http(json(&link, cancel))? else { continue };
            let parent_name = title(&s(&parent["data"]["attributes"]["entity"]["legalName"]["name"]));
            if parent_name.is_empty() || parent_name == legal {
                continue;
            }
            let sentence = format!("{legal} reports {parent_name} (LEI {}) as its {label}.", s(&parent["data"]["id"]));
            line.push(' ');
            line.push_str(&sentence);
            facts.push(fact(&parent_name, "organization", "owns", &legal, "organization", "", &sentence));
        }
        rows.push((line, facts));
    }
    if let Some(sec) = skip_http(json(&format!("https://efts.sec.gov/LATEST/search-index?keysTyped={}", e(name)), cancel))? {
        for h in items(&sec["hits"]["hits"]).iter().take(5) {
            let company = title(&s(&h["_source"]["entity"]));
            if !company.is_empty() {
                rows.push((format!("{company} files with the US Securities and Exchange Commission (CIK {}).", s(&h["_id"])), Vec::new()));
            }
        }
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Company registers: {name}"),
        &format!("https://search.gleif.org/#/search/simpleSearch={}", e(name)),
        &format!("{n} entities"),
        "GLEIF and SEC EDGAR",
        rows,
        "",
    )])
}

/// Full-text search of SEC filings, for documents to open.
pub fn filings(query: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let q = if query.contains('"') { query.to_string() } else { format!("\"{query}\"") };
    let v = json(&format!("https://efts.sec.gov/LATEST/search-index?q={}", e(&q)), cancel)?;
    let mut found = Vec::new();
    for h in items(&v["hits"]["hits"]).iter().take(10) {
        let src = &h["_source"];
        let id_text = s(&h["_id"]);
        let id: Vec<&str> = id_text.split(':').collect();
        let cik = s(&src["ciks"][0]).trim_start_matches('0').to_string();
        if id.len() != 2 || cik.is_empty() {
            continue;
        }
        let url = format!("https://www.sec.gov/Archives/edgar/data/{cik}/{}/{}", id[0].replace('-', ""), id[1]);
        found.push(Finding::new(&format!("{}: {}", s(&src["form"]), s(&src["display_names"][0])), &url, &s(&src["file_description"]), &s(&src["file_date"]), "SEC EDGAR"));
    }
    Ok(found)
}

/// Names in the ICIJ Offshore Leaks database.
pub fn offshore(name: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let queries = format!("{{\"q0\":{{\"query\":{},\"limit\":8}}}}", crate::dotnet_json::escape(name));
    let res = research::send(&Request::form(research::uri("https://offshoreleaks.icij.org/api/v1/reconcile")?, &[("queries", &queries)]), cancel)?;
    let v = research::parse_json(&res.text())?;
    let mut rows: Vec<Row> = Vec::new();
    for r in items(&v["q0"]["result"]) {
        if r["score"].as_f64().unwrap_or(0.0) < 55.0 {
            continue;
        }
        rows.push((format!("{}: {} offshoreleaks.icij.org/nodes/{}", title(&s(&r["name"])), s(&r["description"]), s(&r["id"])), Vec::new()));
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Offshore Leaks names: {name}"),
        &format!("https://offshoreleaks.icij.org/search?q={}", e(name)),
        &format!("{n} similar names"),
        "ICIJ Offshore Leaks",
        rows,
        "These are name matches only. A shared name is not proof that this is the same party; open the record to check addresses, dates and connections.",
    )])
}

// ---- Sanctions ----------------------------------------------------------------------------

static SANCTIONS: LazyLock<Mutex<Option<(Instant, Vec<(String, String)>)>>> = LazyLock::new(|| Mutex::new(None));

/// The US Treasury's Specially Designated Nationals list with alternative names, downloaded
/// once a week and searched on this computer.
pub fn sanctions(name: &str, root: &Path, cancel: &Cancel) -> Result<Vec<Finding>> {
    let list = {
        let mut held = SANCTIONS.lock().unwrap_or_else(|e| e.into_inner());
        if held.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(86_400)) {
            *held = Some((Instant::now(), sanction_rows(root, cancel)?));
        }
        held.as_ref().map(|h| h.1.clone()).unwrap_or_default()
    };
    let words = |k: String| k.split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect::<HashSet<String>>();
    let wanted = words(Desk::name_key(name));
    let lines: Vec<String> = text::distinct(list.iter().filter(|r| !wanted.is_empty() && wanted.is_subset(&words(Desk::name_key(&r.0)))).map(|r| r.1.clone()))
        .into_iter()
        .take(12)
        .collect();
    let stamp = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let none = format!("No name matching {name} is on the OFAC Specially Designated Nationals list as checked on {stamp}.");
    let n = lines.len();
    let rows: Vec<Row> = if n == 0 { vec![(none, Vec::new())] } else { lines.into_iter().map(|l| (l, Vec::new())).collect() };
    Ok(vec![sheet(
        &format!("Sanctions check (OFAC): {name}"),
        &format!("https://sanctionssearch.ofac.treas.gov/?name={}", e(name)),
        &if n == 0 { "no match".to_string() } else { format!("{n} possible matches") },
        "US Treasury OFAC",
        rows,
        if n == 0 { "" } else { "A listed name can belong to someone else; compare dates of birth, places and identifiers." },
    )])
}

fn sanction_rows(root: &Path, cancel: &Cancel) -> Result<Vec<(String, String)>> {
    let folder = root.join("records");
    std::fs::create_dir_all(&folder)?;
    let cached = |file: &str, url: &str| -> Result<String> {
        let path = folder.join(file);
        let stale = std::fs::metadata(&path).and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(7 * 86_400)).unwrap_or(true);
        if stale {
            match research::bytes(url, cancel) {
                Ok(b) => std::fs::write(&path, b)?,
                Err(Error::Http(..)) if path.exists() => {}
                Err(other) => return Err(other),
            }
        }
        Ok(std::fs::read(&path)?.iter().map(|&b| b as char).collect())
    };
    const SERVICE: &str = "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/";
    let sdn = csv(&cached("sdn.csv", &format!("{SERVICE}SDN.CSV"))?);
    let alt = csv(&cached("alt.csv", &format!("{SERVICE}ALT.CSV"))?);
    let f = |r: &[String], i: usize| -> String { r.get(i).map(|x| x.trim()).filter(|x| *x != "-0-").unwrap_or("").to_string() };
    let mut lines: HashMap<String, String> = HashMap::new();
    let mut rows = Vec::new();
    for r in &sdn {
        if r.len() < 4 {
            continue;
        }
        let listed = f(r, 1);
        let kind = if f(r, 2).is_empty() { "entity".to_string() } else { f(r, 2) };
        let remark = if f(r, 11).is_empty() { String::new() } else { format!(" {}", short(&f(r, 11), 300)) };
        let line = format!("{listed} is on the OFAC Specially Designated Nationals list ({kind}; program {}).{remark}", f(r, 3));
        lines.insert(f(r, 0), line.clone());
        rows.push((listed, line));
    }
    for r in &alt {
        if r.len() >= 4 {
            if let Some(line) = lines.get(&f(r, 0)) {
                rows.push((f(r, 3), format!("{line} Also known as {}.", f(r, 3))));
            }
        }
    }
    Ok(rows)
}

fn csv(t: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for raw in t.split('\n') {
        let mut fields = Vec::new();
        let mut cell = String::new();
        let mut quoted = false;
        for ch in raw.trim_end_matches('\r').chars() {
            if ch == '"' {
                quoted = !quoted;
            } else if ch == ',' && !quoted {
                fields.push(std::mem::take(&mut cell));
            } else {
                cell.push(ch);
            }
        }
        fields.push(cell);
        if fields.len() > 1 {
            rows.push(fields);
        }
    }
    rows
}

// ---- Nonprofits ---------------------------------------------------------------------------

/// US nonprofits and their IRS Form 990 finances, from ProPublica's Nonprofit Explorer.
pub fn nonprofits(name: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let v = match json(&format!("https://projects.propublica.org/nonprofits/api/v2/search.json?q={}", e(name)), cancel) {
        Ok(v) => v,
        Err(Error::Http(m, _)) if m.contains("404") => return Ok(Vec::new()),
        Err(other) => return Err(other),
    };
    let mut rows: Vec<Row> = Vec::new();
    for o in items(&v["organizations"]).iter().take(5) {
        let org = title(&s(&o["name"]));
        let ein = s(&o["ein"]);
        let mut line = format!(
            "{org} (EIN {}) is a nonprofit in {}, {}. projects.propublica.org/nonprofits/organizations/{ein}",
            s(&o["strein"]),
            title(&s(&o["city"])),
            s(&o["state"])
        );
        if rows.len() < 2 {
            if let Some(detail) = skip_http(json(&format!("https://projects.propublica.org/nonprofits/api/v2/organizations/{ein}.json"), cancel))? {
                for f in items(&detail["filings_with_data"]).iter().take(3) {
                    line.push_str(&format!(
                        " Tax year {}: revenue {}, expenses {}, assets {}.",
                        s(&f["tax_prd_yr"]),
                        money(&f["totrevenue"]),
                        money(&f["totfuncexpns"]),
                        money(&f["totassetsend"])
                    ));
                }
            }
        }
        rows.push((line, Vec::new()));
    }
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let n = rows.len();
    Ok(vec![sheet(
        &format!("Nonprofit filings: {name}"),
        &format!("https://projects.propublica.org/nonprofits/search?q={}", e(name)),
        &format!("{n} organizations"),
        "ProPublica Nonprofit Explorer (IRS Form 990)",
        rows,
        "",
    )])
}

// ---- Government ---------------------------------------------------------------------------

/// Federal Register rules and notices, and regulations.gov dockets.
pub fn rules(query: &str, api_key: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut found = Vec::new();
    let fr = json(
        &format!(
            "https://www.federalregister.gov/api/v1/documents.json?per_page=6&order=relevance&fields%5B%5D=title&fields%5B%5D=type&fields%5B%5D=abstract&fields%5B%5D=html_url&fields%5B%5D=publication_date&fields%5B%5D=agencies&conditions%5Bterm%5D={}",
            e(query)
        ),
        cancel,
    )?;
    for d in items(&fr["results"]) {
        let agencies = items(&d["agencies"]).iter().map(|a| s(&a["name"])).filter(|a| !a.is_empty()).collect::<Vec<_>>().join(", ");
        let body = format!("{} published in the Federal Register on {} by {agencies}.\n{}", s(&d["type"]), s(&d["publication_date"]), s(&d["abstract"]));
        found.push(Finding::new(&s(&d["title"]), &s(&d["html_url"]), &short(&s(&d["abstract"]), 200), &s(&d["publication_date"]), "Federal Register").with_body(&body));
    }
    let regs = json(
        &format!("https://api.regulations.gov/v4/documents?filter%5BsearchTerm%5D={}&page%5Bsize%5D=5&sort=-postedDate&api_key={}", e(query), key(api_key)),
        cancel,
    );
    if let Some(regs) = skip_http(regs)? {
        for d in items(&regs["data"]) {
            let a = &d["attributes"];
            let posted = s(&a["postedDate"]);
            found.push(Finding::new(
                &s(&a["title"]),
                &format!("https://www.regulations.gov/document/{}", s(&d["id"])),
                &format!("{} in docket {} ({})", s(&a["documentType"]), s(&a["docketId"]), s(&a["agencyId"])),
                &if text::len16(&posted) >= 10 { first10(&posted) } else { String::new() },
                "regulations.gov",
            ));
        }
    }
    Ok(found)
}

/// GovInfo: court opinions (`courts`) or congressional and government publications.
pub fn gov_info(query: &str, courts: bool, api_key: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    use crate::dotnet_json::Json;
    let q = if courts { format!("{query} collection:USCOURTS") } else { query.to_string() };
    let body = Json::object()
        .with("query", q)
        .with("pageSize", 10)
        .with("offsetMark", "*")
        .with("sorts", Json::Array(vec![Json::object().with("field", "score").with("sortOrder", "DESC")]));
    let v = research::post_json(&format!("https://api.govinfo.gov/search?api_key={}", key(api_key)), body.to_compact(), cancel)?;
    let mut found = Vec::new();
    for r in items(&v["results"]) {
        let collection = s(&r["collectionCode"]);
        if !courts && collection == "USCOURTS" {
            continue;
        }
        let package = s(&r["packageId"]);
        let granule = s(&r["granuleId"]);
        let url = format!("https://www.govinfo.gov/content/pkg/{package}/pdf/{}.pdf", if granule.is_empty() { &package } else { &granule });
        let author = items(&r["governmentAuthor"]).iter().map(s).collect::<Vec<_>>().join(", ");
        let summary = format!("{}{}", collection_name(&collection), if author.is_empty() { String::new() } else { format!(" · {author}") });
        found.push(Finding::new(&s(&r["title"]), &url, &summary, &s(&r["dateIssued"]), "GovInfo"));
    }
    Ok(found)
}

fn collection_name(code: &str) -> String {
    match code {
        "USCOURTS" => "Federal court opinion",
        "CHRG" => "Congressional hearing",
        "CRPT" => "Congressional report",
        "CREC" => "Congressional Record",
        "BILLS" => "Bill",
        "PLAW" => "Public law",
        "GAOREPORTS" => "GAO report",
        "FR" => "Federal Register",
        "CFR" => "Code of Federal Regulations",
        "CPRT" => "Committee print",
        other => other,
    }
    .to_string()
}

// ---- Documents, papers and history --------------------------------------------------------

/// Public documents on DocumentCloud and texts in the Internet Archive.
pub fn documents(query: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut found = Vec::new();
    if let Some(dc) = skip_http(json(&format!("https://api.www.documentcloud.org/api/documents/search/?per_page=8&q={}", e(query)), cancel))? {
        for d in items(&dc["results"]) {
            let source = s(&d["source"]);
            let created = s(&d["created_at"]);
            found.push(Finding::new(
                &s(&d["title"]),
                &s(&d["canonical_url"]),
                &format!("{} pages{}. {}", s(&d["page_count"]), if source.is_empty() { String::new() } else { format!(" · {source}") }, short(&s(&d["description"]), 220)),
                &if text::len16(&created) >= 10 { first10(&created) } else { String::new() },
                "DocumentCloud",
            ));
        }
    }
    let ia = json(
        &format!(
            "https://archive.org/advancedsearch.php?rows=6&output=json&fl%5B%5D=identifier&fl%5B%5D=title&fl%5B%5D=date&fl%5B%5D=description&q={}",
            e(&format!("({query}) AND mediatype:texts"))
        ),
        cancel,
    );
    if let Some(ia) = skip_http(ia)? {
        for d in items(&ia["response"]["docs"]) {
            let description = if d["description"].is_array() { s(&d["description"][0]) } else { s(&d["description"]) };
            let date = s(&d["date"]);
            found.push(Finding::new(
                &s(&d["title"]),
                &format!("https://archive.org/details/{}", s(&d["identifier"])),
                &short(&text::plain(&description), 220),
                &if text::len16(&date) >= 10 { first10(&date) } else { String::new() },
                "Internet Archive",
            ));
        }
    }
    Ok(found)
}

/// Research papers from OpenAlex (abstracts kept as sources), plus PubMed and arXiv titles.
pub fn papers(query: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut found = Vec::new();
    let oa = json(
        &format!(
            "https://api.openalex.org/works?per-page=6&select=id,doi,title,publication_date,authorships,primary_location,abstract_inverted_index&search={}",
            e(query)
        ),
        cancel,
    );
    if let Some(oa) = skip_http(oa)? {
        for w in items(&oa["results"]) {
            let authors: Vec<String> = items(&w["authorships"]).iter().take(4).map(|a| s(&a["author"]["display_name"])).filter(|a| !a.is_empty()).collect();
            let venue = s(&w["primary_location"]["source"]["display_name"]);
            let doi = s(&w["doi"]);
            let abstract_text = rebuild_abstract(&w["abstract_inverted_index"]);
            let body = format!(
                "{}{}{}{}.\n{abstract_text}",
                authors.join(", "),
                if authors.is_empty() { "" } else { ". " },
                if venue.is_empty() { String::new() } else { format!("{venue}, ") },
                s(&w["publication_date"])
            );
            let f = Finding::new(&s(&w["title"]), &if doi.starts_with("http") { doi.clone() } else { s(&w["id"]) }, &short(&abstract_text, 200), &s(&w["publication_date"]), "OpenAlex");
            found.push(if abstract_text.is_empty() { f } else { f.with_body(&body) });
        }
    }
    let pubmed = (|| -> Result<Vec<Finding>> {
        let ids = json(&format!("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esearch.fcgi?db=pubmed&retmode=json&retmax=5&term={}", e(query)), cancel)?;
        let list: Vec<String> = items(&ids["esearchresult"]["idlist"]).iter().map(s).filter(|x| !x.is_empty()).collect();
        let mut out = Vec::new();
        if !list.is_empty() {
            let sum = json(&format!("https://eutils.ncbi.nlm.nih.gov/entrez/eutils/esummary.fcgi?db=pubmed&retmode=json&id={}", list.join(",")), cancel)?;
            for id in &list {
                let d = &sum["result"][id.as_str()];
                let p = s(&d["sortpubdate"]);
                out.push(Finding::new(
                    &s(&d["title"]),
                    &format!("https://pubmed.ncbi.nlm.nih.gov/{id}/"),
                    &format!("{} · {}", s(&d["fulljournalname"]), s(&d["sortfirstauthor"])),
                    &if text::len16(&p) >= 10 { first10(&p).replace('/', "-") } else { String::new() },
                    "PubMed",
                ));
            }
        }
        Ok(out)
    })();
    if let Some(p) = skip_http(pubmed)? {
        found.extend(p);
    }
    let arxiv = (|| -> Result<Vec<Finding>> {
        let xml = research::get(&format!("https://export.arxiv.org/api/query?max_results=4&search_query={}", e(&format!("all:{query}"))), cancel)?;
        let doc = roxmltree::Document::parse_with_options(&xml, roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(|e| Error::Other(e.to_string()))?;
        const ATOM: &str = "http://www.w3.org/2005/Atom";
        let mut out = Vec::new();
        for entry in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "entry" && n.tag_name().namespace() == Some(ATOM)) {
            let child = |name: &str| {
                entry
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == name && c.tag_name().namespace() == Some(ATOM))
                    .map(|c| c.descendants().filter(|d| d.is_text()).map(|d| d.text().unwrap_or("")).collect::<String>())
                    .unwrap_or_default()
            };
            let published = child("published");
            out.push(Finding::new(
                &text::squash(&child("title")),
                &child("id"),
                &short(&text::squash(&child("summary")), 200),
                &if text::len16(&published) >= 10 { first10(&published) } else { String::new() },
                "arXiv",
            ));
        }
        Ok(out)
    })();
    match arxiv {
        Ok(a) => found.extend(a),
        Err(Error::Http(..) | Error::Other(_)) => {}
        Err(other) => return Err(other),
    }
    Ok(found.into_iter().filter(|f| !f.title.is_empty() && f.url.starts_with("http")).collect())
}

fn rebuild_abstract(index: &Value) -> String {
    let Some(words) = index.as_object() else { return String::new() };
    let mut placed: std::collections::BTreeMap<i64, &str> = std::collections::BTreeMap::new();
    for (word, at) in words {
        for p in items(at) {
            placed.insert(p.as_i64().unwrap_or(0), word);
        }
    }
    placed.into_values().collect::<Vec<_>>().join(" ")
}

/// Historic American newspapers, 1756–1963, from the Library of Congress.
pub fn history(query: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let v = json(&format!("https://www.loc.gov/collections/chronicling-america/?fo=json&c=8&at=results&q={}", e(query)), cancel)?;
    let mut found = Vec::new();
    for r in items(&v["results"]) {
        let t = text::squash(&s(&r["description"][0]));
        let part = s(&r["partof_title"][0]);
        let paper = if part.is_empty() { s(&r["title"]) } else { part };
        let url = s(&r["id"]);
        if url.is_empty() {
            continue;
        }
        let named = text::title_case(&paper);
        let date = s(&r["date"]);
        let f = Finding::new(&format!("{named}, {date}"), &url, &short(&t, 220), &date, "Library of Congress, Chronicling America");
        found.push(if text::len16(&t) > 80 { f.with_body(&format!("{named}, {date} (newspaper page text, read by machine):\n{t}")) } else { f });
    }
    Ok(found)
}

// ---- Relationships ------------------------------------------------------------------------

fn little_sis(category: i64) -> &'static str {
    match category {
        1 => "works_for",
        2 | 3 => "member_of",
        4 => "related_to",
        5 => "donated_to",
        6 => "paid",
        7 => "lobbied",
        8 | 9 => "associate_of",
        10 => "owns",
        11 => "part_of",
        _ => "other",
    }
}

/// Wikidata properties that tie parties together: property, relation, reverse, from, to.
pub const WIKI_TIES: [(&str, &str, bool, &str, &str); 19] = [
    ("P108", "works_for", false, "person", "organization"),
    ("P39", "works_for", false, "person", "thing"),
    ("P463", "member_of", false, "thing", "organization"),
    ("P102", "member_of", false, "person", "organization"),
    ("P127", "owns", true, "thing", "thing"),
    ("P1830", "owns", false, "thing", "thing"),
    ("P749", "owns", true, "organization", "organization"),
    ("P355", "owns", false, "organization", "organization"),
    ("P112", "founded", true, "person", "organization"),
    ("P169", "leads", true, "person", "organization"),
    ("P488", "leads", true, "person", "organization"),
    ("P3320", "member_of", true, "person", "organization"),
    ("P26", "related_to", false, "person", "person"),
    ("P40", "related_to", false, "person", "person"),
    ("P22", "related_to", false, "person", "person"),
    ("P25", "related_to", false, "person", "person"),
    ("P3373", "related_to", false, "person", "person"),
    ("P1038", "related_to", false, "person", "person"),
    ("P69", "member_of", false, "person", "organization"),
];

fn party(url: &str) -> (String, &'static str) {
    match re!(r"/(person|org)/[0-9]+-([^/?#]+)").captures(url) {
        Some(m) => (crate::desk::unescape_data_string(&m[2]).replace('_', " "), if &m[1] == "person" { "person" } else { "organization" }),
        None => (String::new(), ""),
    }
}

/// Documented relationships of a person or organization: LittleSis and Wikidata.
pub fn ties(name: &str, context: &str, cancel: &Cancel) -> Result<Vec<Finding>> {
    let mut found = Vec::new();
    let littlesis = (|| -> Result<Option<Finding>> {
        let search = json(&format!("https://littlesis.org/api/entities/search?q={}", e(name)), cancel)?;
        let wanted = Desk::name_key(name);
        let Some(entity) = items(&search["data"]).iter().find(|x| Desk::name_key(&s(&x["attributes"]["name"])) == wanted) else { return Ok(None) };
        let id = s(&entity["id"]);
        let label = s(&entity["attributes"]["name"]);
        let rel = json(&format!("https://littlesis.org/api/entities/{id}/relationships"), cancel)?;
        let mut rows: Vec<Row> = Vec::new();
        for r in items(&rel["data"]).iter().take(60) {
            let a = &r["attributes"];
            let first = party(&s(&r["entity"]));
            let second = party(&s(&r["related"]));
            if first.0.is_empty() || second.0.is_empty() {
                continue;
            }
            let when = [s(&a["start_date"]), s(&a["end_date"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("–");
            let amount = money(&a["amount"]);
            let line = format!(
                "{}{}{}.",
                text::squash(&s(&a["description"])).trim_end_matches('.'),
                if amount.is_empty() { String::new() } else { format!(", {amount}") },
                if when.is_empty() { String::new() } else { format!(" ({when})") }
            );
            let relation = little_sis(a["category_id"].as_i64().unwrap_or(12));
            let f = fact(&first.0, first.1, relation, &second.0, second.1, &s(&a["start_date"]), &line);
            rows.push((line, vec![f]));
        }
        if rows.is_empty() {
            return Ok(None);
        }
        let n = rows.len();
        Ok(Some(sheet(
            &format!("Relationships on LittleSis: {label}"),
            &format!("https://littlesis.org/entities/{id}"),
            &format!("{n} relationships"),
            "LittleSis (CC BY-SA 4.0)",
            rows,
            &s(&entity["attributes"]["blurb"]),
        )))
    })();
    if let Some(Some(f)) = skip_http(littlesis)? {
        found.push(f);
    }
    let wikidata = (|| -> Result<Option<Finding>> {
        let Some(who) = research::match_entity(name, context, cancel)? else { return Ok(None) };
        let values = text::distinct(WIKI_TIES.iter().map(|t| format!("wdt:{}", t.0))).join(" ");
        let q = &who.id;
        let sparql = format!(
            "SELECT ?p ?s ?sLabel ?o ?oLabel WHERE {{ VALUES ?p {{ {values} }} {{ wd:{q} ?p ?o . BIND(wd:{q} AS ?s) }} UNION {{ ?s ?p wd:{q} . BIND(wd:{q} AS ?o) }} SERVICE wikibase:label {{ bd:serviceParam wikibase:language \"en\". }} }} LIMIT 80"
        );
        let v = json(&format!("https://query.wikidata.org/sparql?format=json&query={}", e(&sparql)), cancel)?;
        let mut rows: Vec<Row> = Vec::new();
        for b in items(&v["results"]["bindings"]) {
            let p = s(&b["p"]["value"]);
            let property = p.rsplit('/').next().unwrap_or("").to_string();
            let Some(tie) = WIKI_TIES.iter().find(|t| t.0 == property) else { continue };
            let (sl, ol) = (s(&b["sLabel"]["value"]), s(&b["oLabel"]["value"]));
            if sl.is_empty() || ol.is_empty() || re!(r"^Q[0-9]+|\bQ[0-9]+$").is_match(&format!("{sl}{ol}")) {
                continue;
            }
            let (from, to) = if tie.2 { (ol, sl) } else { (sl, ol) };
            let line = format!("{from} {} {to} (Wikidata {property}).", crate::facts::phrase(tie.1));
            let f = fact(&from, tie.3, tie.1, &to, tie.4, "", &line);
            rows.push((line, vec![f]));
        }
        if rows.is_empty() {
            return Ok(None);
        }
        let n = rows.len();
        let mut seen = HashSet::new();
        let rows: Vec<Row> = rows.into_iter().filter(|r| seen.insert(r.0.clone())).collect();
        Ok(Some(sheet(&format!("Relationships on Wikidata: {}", who.label), &who.url(), &format!("{n} relationships"), "Wikidata (CC0)", rows, &who.description)))
    })();
    match wikidata {
        Ok(Some(f)) => found.push(f),
        Ok(None) | Err(Error::Http(..) | Error::InvalidData(_)) => {}
        Err(other) => return Err(other),
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(money(&serde_json::json!(1234.5)), "$1,235");
        assert_eq!(money(&serde_json::json!("-25000")), "-$25,000");
        assert_eq!(money(&serde_json::json!(null)), "");
        assert_eq!(natural("SNYDER, RICHARD D."), "Richard D. Snyder");
        assert_eq!(title("ACME BUILDERS LLC"), "Acme Builders LLC");
        assert_eq!(title("Acme"), "Acme");
        assert_eq!(short("abc def", 4), "abc…");
    }
}
