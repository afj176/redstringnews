//! Finds what a reporter might not notice (Connections.cs, `shared/spec/research.md` section 7):
//! chains of sourced facts that tie two subjects together through others, telling orders of
//! events (written as patterns, [`crate::patterns`]), subjects that turn up in other cases and older reporting, and similar findings
//! elsewhere in the newsroom. Everything is built only from stored facts and is a lead for an
//! editor to check, never a finding.

use crate::breakers;
use crate::desk::Desk;
use crate::patterns;
use crate::memory::{Fact, Link};
use crate::Result;
use std::collections::{HashMap, HashSet};

/// .NET `Math.Round(x, 3)` (half to even).
pub fn round3(x: f64) -> f64 {
    (x * 1000.0).round_ties_even() / 1000.0
}

/// The fact graph.
pub struct Graph {
    pub facts: Vec<Fact>,
    pub degree: HashMap<i64, i32>,
    pub edges: HashMap<i64, Vec<Fact>>,
    pub names: HashMap<i64, String>,
}

impl Graph {
    pub fn of(facts: Vec<Fact>) -> Graph {
        let mut degree: HashMap<i64, i32> = HashMap::new();
        let mut edges: HashMap<i64, Vec<Fact>> = HashMap::new();
        let mut names = HashMap::new();
        for f in &facts {
            names.insert(f.subject, f.subject_name.clone());
            *degree.entry(f.subject).or_default() += 1;
            if f.object == 0 {
                continue;
            }
            names.insert(f.object, f.object_name.clone());
            *degree.entry(f.object).or_default() += 1;
            edges.entry(f.subject).or_default().push(f.clone());
            edges.entry(f.object).or_default().push(f.clone());
        }
        Graph { facts, degree, edges, names }
    }

    fn degree_of(&self, actor: i64) -> i32 {
        self.degree.get(&actor).copied().unwrap_or(0)
    }

    /// How much a tie through this party tells: little for parties tied to everything.
    pub fn rarity(&self, actor: i64) -> f64 {
        1.0 / (2.0 + self.degree_of(actor) as f64).log2()
    }

    pub fn around(&self, actor: i64) -> &[Fact] {
        self.edges.get(&actor).map(Vec::as_slice).unwrap_or(&[])
    }

    fn name(&self, actor: i64) -> String {
        self.names.get(&actor).cloned().unwrap_or_else(|| "?".into())
    }
}

fn link(kind: &str, signature: String, title: String, detail: String, facts: Vec<i64>, score: f64) -> Link {
    Link { id: 0, case: 0, kind: kind.into(), signature, title, detail, facts, score: round3(score), status: "new".into(), ..Link::default() }
}

/// The facts connections are made from: all but rejected ones, and those the source says did
/// not happen.
pub fn usable(desk: &Desk) -> Result<Vec<Fact>> {
    Ok(desk.all_facts()?.into_iter().filter(|f| f.modality != "not").collect())
}

/// Everything worth showing for a case: every set of `shared/patterns`, in index order, each
/// best first (or as found) and limited (`shared/spec/patterns.md`).
pub fn find(desk: &Desk, case_id: i64) -> Result<Vec<Link>> {
    let all = usable(desk)?;
    let mut board = Vec::new();
    for f in desk.figures(case_id)? {
        if let Some(a) = desk.known(&f.name)? {
            if a.id > 0 && !board.contains(&a.id) {
                board.push(a.id);
            }
        }
    }
    let sources: HashSet<i64> = desk.case_sources(case_id)?.into_iter().collect();
    let titles = source_titles(desk, &all)?;
    let case_of = case_of_source(desk, case_id)?;
    let mut c = context(all, sources, &board, titles, case_of, Some(desk));
    // What the breakers weigh links by (breakers.md 2): every stored fact, the sources, the
    // parties' finer kinds (looked up when asked) and the editors' rulings.
    let stored = desk.all_facts()?;
    let confidential = desk.confidential()?;
    let mut described = HashMap::new();
    for id in crate::text::distinct(stored.iter().map(|f| f.source)) {
        let source = match desk.article_by_id(id)? {
            Some(a) => breakers::Source { id, title: a.title, url: a.url, date: crate::text::left16(&a.date, 10), confidential: confidential.contains(&id) },
            None => breakers::Source { id, title: format!("source {id}"), url: String::new(), date: String::new(), confidential: confidential.contains(&id) },
        };
        described.insert(id, source);
    }
    // One lookup of finer kinds, shared by the patterns and the breakers.
    let fine = std::rc::Rc::new(breakers::cached_fine(move |id| desk.fine(id).unwrap_or_default()));
    let shared = fine.clone();
    c.fine = Box::new(move |id| shared(id));
    c.evidence = Some(breakers::Evidence::new(stored, described, move |id| fine(id), desk.rulings()?));
    // The newsroom's named patterns run first (generate.md 3), then the learned ones (learn.md 2),
    // the domain packs' (packs.md 4), the harvested schemes (harvest.md 6) and the library; last,
    // the brainstormed ideas the facts bear out (learn.md 4).
    let named = desk.named_patterns()?;
    let own = if named.is_empty() { None } else { Some(patterns::named(&named)?) };
    let learned_patterns = desk.learned_patterns()?;
    let learned = if learned_patterns.is_empty() { None } else { Some(patterns::named(&learned_patterns)?) };
    let packs = desk.all_packs()?;
    let harvested = desk.harvest_library()?;
    let schemes = if harvested.is_empty() { None } else { Some(crate::harvest::set(&harvested)?) };
    c.breaker_set = Some(breakers::all()?.iter().chain(packs.iter().flat_map(|p| p.breakers.iter())).cloned().collect());
    let sets = own
        .iter()
        .chain(learned.iter())
        .chain(packs.iter().flat_map(|p| p.sets.iter()))
        .chain(schemes.iter())
        .chain(patterns::sets()?.iter());
    let mut sets_found = run_sets(sets, &c)?;
    if learned.is_some() {
        // A learned pattern finding a link editors already ruled on in this case is not news.
        let sorted = |v: &[i64]| {
            let mut v = v.to_vec();
            v.sort_unstable();
            v
        };
        let ruled: Vec<Vec<i64>> = desk.ruled_links(case_id)?.iter().map(|l| sorted(&l.facts)).collect();
        let at = usize::from(own.is_some());
        sets_found[at].retain(|l| !ruled.contains(&sorted(&l.facts)));
    }
    let ideas = desk.ideas(case_id)?;
    if !ideas.is_empty() {
        sets_found.push(crate::learn::links(&ideas, &c)?);
    }
    let mut found = capped(sets_found);
    for l in &mut found {
        l.case = case_id;
    }
    Ok(found)
}

/// Every set's links, set by set; each set's links are known to the sets after it, so a shape a
/// pattern already showed is not shown again (generate.md 1).
pub fn run_sets<'s>(sets: impl IntoIterator<Item = &'s patterns::Set>, c: &patterns::Context) -> Result<Vec<Vec<Link>>> {
    let mut all = Vec::new();
    for set in sets {
        let links = patterns::run_set(set, c)?;
        c.taken.borrow_mut().extend(links.iter().map(|l| l.facts.iter().copied().collect::<HashSet<i64>>()));
        all.push(links);
    }
    Ok(all)
}

/// At most this many links are shown for a case (patterns.md 1).
pub const CAP: usize = 60;

/// Keeps at most [`CAP`] links: each set's first, then each set's second, and so on, sets in
/// index order; the kept links stay in set order, each set in its own order.
pub fn capped(sets: Vec<Vec<Link>>) -> Vec<Link> {
    let mut keep: HashSet<(usize, usize)> = HashSet::new();
    let mut round = 0;
    while keep.len() < CAP && sets.iter().any(|s| round < s.len()) {
        for (i, s) in sets.iter().enumerate() {
            if keep.len() >= CAP {
                break;
            }
            if round < s.len() {
                keep.insert((i, round));
            }
        }
        round += 1;
    }
    sets.into_iter().enumerate().flat_map(|(i, s)| s.into_iter().enumerate().filter(|(j, _)| keep.contains(&(i, *j))).map(|(_, l)| l).collect::<Vec<_>>()).collect()
}

/// What the pattern engine works from: the usable facts, the case's sources, and its board.
pub fn context<'a>(
    usable: Vec<Fact>,
    case_sources: HashSet<i64>,
    board: &[i64],
    titles: HashMap<i64, String>,
    case_of: HashMap<i64, String>,
    desk: Option<&'a Desk>,
) -> patterns::Context<'a> {
    let in_case: Vec<Fact> = usable.iter().filter(|f| case_sources.contains(&f.source)).cloned().collect();
    let graph = Graph::of(usable);
    let actors = crate::text::distinct(
        in_case.iter().flat_map(|f| if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] }).chain(board.iter().copied()),
    );
    let ends = ends(&graph, &in_case, board);
    let mut c = patterns::Context::new(graph, actors, ends, case_sources, titles, case_of, in_case, desk);
    c.board = board.iter().copied().collect();
    c
}

fn source_titles(desk: &Desk, facts: &[Fact]) -> Result<HashMap<i64, String>> {
    let mut map = HashMap::new();
    for id in crate::text::distinct(facts.iter().map(|f| f.source)) {
        let t = match desk.article_by_id(id)? {
            Some(a) => format!("{} ({})", a.title, a.domain()),
            None => format!("source {id}"),
        };
        map.insert(id, t);
    }
    Ok(map)
}

/// For each source used by another case, that case's file number.
fn case_of_source(desk: &Desk, case_id: i64) -> Result<HashMap<i64, String>> {
    let mut map = HashMap::new();
    for c in desk.cases()?.into_iter().filter(|c| c.id != case_id) {
        for s in desk.case_sources(c.id)? {
            map.entry(s).or_insert_with(|| format!("case RSN-{:03} “{}”", c.id, c.draft.title));
        }
    }
    Ok(map)
}

/// The subjects chains should join: the board's, then the case's most-mentioned.
pub fn ends(graph: &Graph, in_case: &[Fact], board: &[i64]) -> Vec<i64> {
    let mut counts: Vec<(i64, usize)> = Vec::new();
    for a in in_case.iter().flat_map(|f| if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] }) {
        match counts.iter_mut().find(|c| c.0 == a) {
            Some(c) => c.1 += 1,
            None => counts.push((a, 1)),
        }
    }
    counts.sort_by(|x, y| y.1.cmp(&x.1));
    crate::text::distinct(board.iter().copied().chain(counts.into_iter().map(|c| c.0))).into_iter().filter(|a| graph.edges.contains_key(a)).take(14).collect()
}

pub fn line(f: &Fact, titles: &HashMap<i64, String>) -> String {
    let title = titles.get(&f.source).cloned().unwrap_or_else(|| format!("source {}", f.source));
    format!("{}. “{}” — {title} [fact {}]", f.sentence(), f.quote, f.id)
}

// ---- Chains -------------------------------------------------------------------------------

/// Paths of two to four facts between subjects that no single fact connects.
/// Paths are at most `depth_limit` facts long and do not pass through parties with more than
/// `hub` facts.
pub fn chains(graph: &Graph, ends: &[i64], case_sources: &HashSet<i64>, titles: &HashMap<i64, String>, depth_limit: i32, hub: i32) -> Vec<Link> {
    let mut results: Vec<Link> = Vec::new();
    for &start in ends {
        let mut reached: HashMap<i64, Vec<Fact>> = HashMap::from([(start, Vec::new())]);
        let mut frontier = vec![start];
        let mut depth = 0;
        while depth < depth_limit && !frontier.is_empty() {
            let mut next = Vec::new();
            for &node in &frontier {
                if node != start && graph.degree_of(node) > hub {
                    continue;
                }
                for f in graph.around(node).iter().take(200) {
                    let other = if f.subject == node { f.object } else { f.subject };
                    if reached.contains_key(&other) {
                        continue;
                    }
                    let mut path = reached[&node].clone();
                    path.push(f.clone());
                    reached.insert(other, path);
                    next.push(other);
                }
            }
            frontier = next;
            depth += 1;
        }
        for &end in ends.iter().filter(|&&e| e > start && reached.contains_key(&e)) {
            let path = &reached[&end];
            if path.len() < 2 {
                continue;
            }
            let mut middle = Vec::new();
            let mut at = start;
            for f in path {
                at = if f.subject == at { f.object } else { f.subject };
                if at != end {
                    middle.push(at);
                }
            }
            let sources = crate::text::distinct(path.iter().map(|f| f.source)).len();
            if sources == 1 && path.len() == 2 {
                continue;
            }
            let outside = path.iter().any(|f| !case_sources.contains(&f.source));
            let n = path.len() as f64;
            let score = middle.iter().fold(1.0, |s, &m| s * graph.rarity(m) * 1.6)
                * (0.5 + 0.5 * sources as f64 / n)
                * if outside { 1.3 } else { 1.0 }
                * (path.iter().map(|f| if f.status == "accepted" || f.status == "record" { 1.2 } else { 1.0 }).sum::<f64>() / n)
                / (n - 1.0).sqrt();
            let names: Vec<String> = middle.iter().map(|&m| graph.name(m)).collect();
            let ids: Vec<String> = middle.iter().map(|m| m.to_string()).collect();
            results.push(link(
                "chain",
                format!("chain:{}-{}:{}", start.min(end), start.max(end), ids.join(",")),
                format!("{} ↔ {} through {}", graph.names[&start], graph.names[&end], names.join(", ")),
                format!(
                    "{} sourced facts from {sources} source{}{}:\n{}",
                    path.len(),
                    if sources == 1 { "" } else { "s" },
                    if outside { ", some from outside this case" } else { "" },
                    path.iter().map(|f| line(f, titles)).collect::<Vec<_>>().join("\n")
                ),
                path.iter().map(|f| f.id).collect(),
                score,
            ));
        }
    }
    // A party tied to everything would otherwise link every pair it touches: keep its best few.
    results.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut groups: Vec<(String, Vec<Link>)> = Vec::new();
    for l in results {
        let key = l.signature.split(':').nth(2).unwrap_or("").to_string();
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(l),
            None => groups.push((key, vec![l])),
        }
    }
    let mut kept: Vec<Link> = groups.into_iter().flat_map(|g| g.1.into_iter().take(3)).collect();
    kept.sort_by(|a, b| b.score.total_cmp(&a.score));
    kept
}

// ---- Dates and circles (used by the timing patterns) -------------------------------------

/// A date as comparable parts; `None` when there is none.
pub fn when(date: &str) -> Option<(i32, i32, i32)> {
    let p: Vec<&str> = date.split('-').collect();
    let y = dotnet_int(p[0])?;
    if y < 1700 {
        return None;
    }
    let m = p.get(1).and_then(|x| dotnet_int(x)).unwrap_or(0);
    let d = p.get(2).and_then(|x| dotnet_int(x)).unwrap_or(0);
    Some((y, m, d))
}

/// `int.TryParse` (invariant): optional surrounding whitespace and sign.
fn dotnet_int(s: &str) -> Option<i32> {
    let t = s.trim();
    let t = t.strip_prefix('+').unwrap_or(t);
    t.parse::<i32>().ok()
}

/// True only when the first date is clearly before the second.
pub fn before(first: &str, second: &str) -> bool {
    let (Some(a), Some(b)) = (when(first), when(second)) else { return false };
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if a.1 == 0 || b.1 == 0 || a.1 != b.1 {
        return a.1 > 0 && b.1 > 0 && a.1 < b.1;
    }
    a.2 > 0 && b.2 > 0 && a.2 < b.2
}

pub fn years(first: &str, second: &str) -> f64 {
    match (when(first), when(second)) {
        (Some(a), Some(b)) => ((b.0 - a.0) as f64 + (b.1 - a.1) as f64 / 12.0).abs(),
        _ => 9.0,
    }
}

fn tie(f: &Fact) -> bool {
    matches!(f.relation.as_str(), "works_for" | "leads" | "member_of" | "owns" | "part_of" | "founded")
}

/// A party with the organizations it works for or leads, and the people working for it.
pub fn circle(graph: &Graph, actor: i64) -> HashSet<i64> {
    let mut circle = HashSet::from([actor]);
    let near: Vec<i64> = graph.around(actor).iter().filter(|f| tie(f)).map(|f| if f.subject == actor { f.object } else { f.subject }).collect();
    circle.extend(near.iter().copied());
    for &person in near.iter().filter(|&&p| graph.degree_of(p) <= 60) {
        for f in graph.around(person).iter().filter(|f| (f.relation == "works_for" || f.relation == "leads") && f.subject == person) {
            circle.insert(f.object);
        }
    }
    circle
}

/// Branches of the relation tree that put parties in one another's circle (patterns.md 4.2).
const CIRCLE_BRANCHES: [&str; 6] = ["identity", "kinship", "governance", "ownership", "employment", "membership"];

/// True when a tie held at the date: it did not certainly begin after it or end before it.
pub fn held(tie: &Fact, date: &str) -> bool {
    date.is_empty() || (!(!tie.date.is_empty() && before(date, &tie.date)) && !(!tie.until.is_empty() && before(&tie.until, date)))
}

/// The time-aware circle: the party, every party tied to it at the date through identity,
/// kinship, governance, ownership, employment or membership (either direction), and from each
/// of those one step further through identity and ownership. Parties with more than 60 facts
/// are not followed.
pub fn wide_circle(graph: &Graph, actor: i64, date: &str) -> HashSet<i64> {
    let mut circle = HashSet::from([actor]);
    let mut further = Vec::new();
    for f in graph.around(actor) {
        if !CIRCLE_BRANCHES.iter().any(|b| crate::ontology::under(&f.relation, b)) || !held(f, date) {
            continue;
        }
        let other = if f.subject == actor { f.object } else { f.subject };
        if circle.insert(other) {
            further.push(other);
        }
    }
    for &near in further.iter().filter(|&&p| graph.degree_of(p) <= 60) {
        for f in graph.around(near) {
            if (crate::ontology::under(&f.relation, "identity") || crate::ontology::under(&f.relation, "ownership")) && held(f, date) {
                circle.insert(if f.subject == near { f.object } else { f.subject });
            }
        }
    }
    circle
}

// ---- Elsewhere ----------------------------------------------------------------------------

/// Subjects of this case that turn up in other cases or in reporting the case never used.
pub fn elsewhere(graph: &Graph, actors: &[i64], case_sources: &HashSet<i64>, titles: &HashMap<i64, String>, case_of: &HashMap<i64, String>) -> Vec<Link> {
    let mut out = Vec::new();
    for &actor in actors {
        let outside: Vec<&Fact> = graph.facts.iter().filter(|f| (f.subject == actor || f.object == actor) && !case_sources.contains(&f.source)).collect();
        if outside.is_empty() || !graph.names.contains_key(&actor) {
            continue;
        }
        let cases: Vec<String> = crate::text::distinct(outside.iter().filter_map(|f| case_of.get(&f.source).cloned()));
        // Windows writes these lines with AppendLine: each ends in CRLF.
        let mut detail = String::new();
        if !cases.is_empty() {
            detail.push_str(&format!("Also in {}.\r\n", cases.join("; ")));
        }
        let mut ordered = outside.clone();
        ordered.sort_by(|a, b| case_of.contains_key(&b.source).cmp(&case_of.contains_key(&a.source)).then_with(|| b.date.cmp(&a.date)));
        for f in ordered.iter().take(8) {
            detail.push_str(&line(f, titles));
            detail.push_str("\r\n");
        }
        let score = outside.len().min(8) as f64 * graph.rarity(actor) * if cases.is_empty() { 1.0 } else { 1.5 } / 4.0;
        let n = crate::text::distinct(outside.iter().map(|f| f.source)).len();
        out.push(link(
            "elsewhere",
            format!("elsewhere:{actor}"),
            format!(
                "{} also appears in {n} other source{}{}",
                graph.names[&actor],
                if n == 1 { "" } else { "s" },
                if cases.is_empty() { String::new() } else { format!(", including {} other case{}", cases.len(), if cases.len() == 1 { "" } else { "s" }) }
            ),
            detail.trim_end().to_string(),
            outside.iter().take(8).map(|f| f.id).collect(),
            score,
        ));
    }
    out
}

// ---- Similar ------------------------------------------------------------------------------

/// Facts elsewhere in the newsroom that say nearly the same thing as this case's facts.
pub fn similar(desk: &Desk, in_case: &[Fact], case_sources: &HashSet<i64>, titles: &HashMap<i64, String>, case_of: &HashMap<i64, String>, distance: f64) -> Result<Vec<Link>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for f in in_case {
        let Some(vector) = desk.vector_of(true, f.id)? else { continue };
        let near: Vec<i64> = desk.nearest(true, &vector, 10)?.into_iter().filter(|n| n.1 < distance && n.0 != f.id).map(|n| n.0).collect();
        let others: Vec<Fact> = desk.facts_by_ids(&near)?.into_iter().filter(|o| o.modality != "not" && !case_sources.contains(&o.source) && seen.insert(o.id)).collect();
        if others.is_empty() {
            continue;
        }
        let where_: Vec<String> = crate::text::distinct(others.iter().filter_map(|o| case_of.get(&o.source).cloned()));
        let detail = format!(
            "{}This case: {}\n{}",
            if where_.is_empty() { String::new() } else { format!("In {}.\n", where_.join("; ")) },
            line(f, titles),
            others.iter().take(4).map(|o| format!("Elsewhere: {}", line(o, titles))).collect::<Vec<_>>().join("\n")
        );
        out.push(link(
            "similar",
            format!("similar:{}", f.id),
            format!("Similar finding elsewhere: {}", f.sentence()),
            detail,
            std::iter::once(f.id).chain(others.iter().take(4).map(|o| o.id)).collect(),
            0.4 + 0.2 * others.len() as f64 + if where_.is_empty() { 0.0 } else { 0.5 },
        ));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert!(before("2019-03", "2020-06"));
        assert!(!before("2019", "2019-06"));
        assert!(!before("", "2020"));
        assert!(before("2019-03-01", "2019-03-02"));
        assert!(!before("2019-03", "2019-03-02"));
    }
}
