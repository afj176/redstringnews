//! Two operators over what people leave behind besides facts (patterns.md 7.2): one picture pinned
//! to two parties (`identity.same-photo`), and one misspelling in documents from separate sites
//! (`share.typo`) (Traces.cs).

use crate::Result;
use crate::connections::{Graph, line, round3};
use crate::desk::Desk;
use crate::memory::Link;
use crate::ontology;
use crate::patterns::Context;
use crate::text::re;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// A picture pinned to a party: its SHA-256 (lower-case hex) and the page it came from ("" when the editor added it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Portrait {
    pub party: i64,
    pub sha: String,
    pub page: String,
}

impl Portrait {
    pub fn new(party: i64, sha: &str, page: &str) -> Portrait {
        Portrait { party, sha: sha.to_string(), page: page.to_string() }
    }
}

fn name(g: &Graph, p: i64) -> String {
    g.names.get(&p).cloned().unwrap_or_else(|| "?".into())
}

fn lines(c: &Context, facts: &[i64]) -> String {
    let by_id: HashMap<i64, &crate::memory::Fact> = c.graph.facts.iter().map(|f| (f.id, f)).collect();
    facts.iter().map(|id| line(by_id[id], &c.titles)).collect::<Vec<_>>().join("\n")
}

fn link(kind: &str, signature: String, title: String, detail: String, facts: Vec<i64>, score: f64) -> Link {
    Link { id: 0, case: 0, kind: kind.into(), signature, title, detail, facts, score: round3(score), status: "new".into(), ..Link::default() }
}

/// The lowest fact id that names each party, as subject or object.
fn lowest_by_party(g: &Graph) -> HashMap<i64, i64> {
    let mut lowest: HashMap<i64, i64> = HashMap::new();
    for f in &g.facts {
        let parties = if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] };
        for p in parties {
            let at = lowest.entry(p).or_insert(f.id);
            if f.id < *at {
                *at = f.id;
            }
        }
    }
    lowest
}

/// identity.same-photo: two parties with the same picture, at least one of them the case's, whose
/// names are not one name written two ways.
pub fn same_photo(kind: &str, c: &Context) -> Vec<Link> {
    let g = &c.graph;
    let lowest = lowest_by_party(g);
    let mut groups: BTreeMap<&str, Vec<&Portrait>> = BTreeMap::new();
    for p in c.portraits().iter().filter(|p| lowest.contains_key(&p.party)) {
        groups.entry(p.sha.as_str()).or_default().push(p);
    }
    let mut links = Vec::new();
    for group in groups.values() {
        let mut first: BTreeMap<i64, &Portrait> = BTreeMap::new();
        for &p in group {
            first.entry(p.party).or_insert(p);
        }
        let parties: Vec<i64> = first.keys().copied().collect();
        for i in 0..parties.len() {
            for j in i + 1..parties.len() {
                let (a, b) = (parties[i], parties[j]);
                let (na, nb) = (name(g, a), name(g, b));
                if !c.actors.contains(&a) && !c.actors.contains(&b) || ontology::norm(&na) == ontology::norm(&nb) || ontology::names_fit(&na, &nb) {
                    continue;
                }
                let place = |p: &Portrait| {
                    let short: String = p.sha.chars().take(12).collect();
                    format!("picture {short}") + &if p.page.is_empty() { ", added by the editor".to_string() } else { format!(", from {}", p.page) }
                };
                let facts = if lowest[&a] == lowest[&b] { vec![lowest[&a]] } else { vec![lowest[&a], lowest[&b]] };
                links.push(link(
                    kind,
                    format!("{kind}:same-photo:{a}-{b}"),
                    format!("{na} and {nb} are shown with the same picture"),
                    format!(
                        "One picture under two names: either it is pinned to the wrong subject, or one persona goes by both. Compare where each came from.\n{na}: {}\n{nb}: {}\n{}",
                        place(first[&a]),
                        place(first[&b]),
                        lines(c, &facts)
                    ),
                    facts,
                    1.2 * g.rarity(a).min(g.rarity(b)),
                ));
            }
        }
    }
    links
}

/// The site a source came from: the URL's host, lower-cased, without `www.`; `your files` for
/// files; "" when unknown.
pub fn site(url: &str) -> String {
    if url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) {
        return "your files".into();
    }
    let Some(m) = re!(r"^[A-Za-z][A-Za-z0-9+.-]*://([^/:?#]+)").captures(url) else { return String::new() };
    let host = crate::text::lower(&m[1]);
    match host.strip_prefix("www.") {
        Some(rest) => rest.to_string(),
        None => host,
    }
}

/// share.typo: a case source and another source, from a different site, that contain the same
/// known misspellings, each found in 2 to `rare` sources on file.
pub fn typo(kind: &str, c: &Context, rare: usize) -> Vec<Link> {
    let g = &c.graph;
    let misspelt = c.misspelt();
    let mut count: HashMap<&str, usize> = HashMap::new();
    for words in misspelt.values() {
        for w in crate::text::distinct(words.iter().map(String::as_str)) {
            *count.entry(w).or_default() += 1;
        }
    }
    let mut lowest: HashMap<i64, i64> = HashMap::new();
    for f in &g.facts {
        let at = lowest.entry(f.source).or_insert(f.id);
        if f.id < *at {
            *at = f.id;
        }
    }
    let title = |id: i64| c.titles.get(&id).cloned().unwrap_or_else(|| format!("source {id}"));
    let site_of = |id: i64| c.article_of(id).map(|a| site(&a.url)).unwrap_or_default();
    let mut others: Vec<i64> = misspelt.keys().copied().collect();
    others.sort_unstable();
    let mut mine_order: Vec<i64> = c.case_sources.iter().copied().collect();
    mine_order.sort_unstable();
    let mut links = Vec::new();
    for s in mine_order {
        let Some(mine) = misspelt.get(&s) else { continue };
        if !lowest.contains_key(&s) || site_of(s).is_empty() {
            continue;
        }
        let telling: HashSet<&str> = mine.iter().map(String::as_str).filter(|w| (2..=rare).contains(&count[w])).collect();
        if telling.is_empty() {
            continue;
        }
        for &o in &others {
            if o == s || c.case_sources.contains(&o) && o < s || !lowest.contains_key(&o) {
                continue;
            }
            let shared: Vec<&str> = misspelt[&o].iter().map(String::as_str).filter(|w| telling.contains(w)).collect::<BTreeSet<_>>().into_iter().collect();
            if shared.is_empty() || site_of(o).is_empty() || site_of(o) == site_of(s) {
                continue;
            }
            let quoted = shared.iter().map(|w| format!("“{w}”")).collect::<Vec<_>>().join(", ");
            let facts = vec![lowest[&s], lowest[&o]];
            let mut score = 0.0;
            for w in &shared {
                score += 1.0 / (count[w] - 1) as f64;
            }
            let meant = shared.iter().map(|w| format!("“{w}” for “{}”, in {} sources on file", ontology::meant_for(w), count[w])).collect::<Vec<_>>().join("\n");
            links.push(link(
                kind,
                format!("{kind}:typo:{s}-{o}"),
                format!("{} and {} share the misspelling{} {quoted}", title(s), title(o), if shared.len() == 1 { "" } else { "s" }),
                format!(
                    "The same misspelling in documents from separate sites: one hand may have written both, or one copied the other.\n{meant}\n{}",
                    lines(c, &facts)
                ),
                facts,
                1.2 * score.min(1.0),
            ));
        }
    }
    links
}

impl Desk {
    /// Every picture pinned to a board subject, in any case, as the party it shows and its SHA-256.
    pub fn portraits(&self) -> Result<Vec<Portrait>> {
        let pinned = self.read("SELECT name,file,page FROM figures WHERE file<>'' ORDER BY id", &[], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })?;
        let mut found = Vec::new();
        for (name, file, page) in pinned {
            let path = std::path::Path::new(&file);
            if !path.is_file() {
                continue;
            }
            let Some(party) = self.known(&name)? else { continue };
            let bytes = std::fs::read(path)?;
            found.push(Portrait { party: party.id, sha: crate::sha256_hex(&bytes), page });
        }
        Ok(found)
    }

    /// For each source on file, the known misspellings it contains (kept when the source is stored).
    pub fn misspelt(&self) -> Result<HashMap<i64, Vec<String>>> {
        let mut map: HashMap<i64, Vec<String>> = HashMap::new();
        for (source, word) in self.read("SELECT source,word FROM misspellings ORDER BY source,word", &[], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
            map.entry(source).or_default().push(word);
        }
        Ok(map)
    }
}
