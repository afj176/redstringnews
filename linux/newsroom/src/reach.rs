//! The path operators of patterns.md 7.1: every shortest route between two ends, a case party's
//! routes into parties only other cases know, and, for board parties nothing joins, the one source
//! that names a party on each side.

use crate::connections::{Graph, line, round3};
use crate::memory::Link;
use crate::patterns::Context;
use crate::views::{DEPTH, HUB, shortest};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

/// How many facts each party is from a, up to max, never passing through a party with more than
/// [`HUB`] facts other than a.
pub fn distances(c: &Context, a: i64, max: usize) -> HashMap<i64, usize> {
    let g = &c.graph;
    let mut depth = HashMap::from([(a, 0)]);
    let mut frontier = vec![a];
    let mut d = 1;
    while d <= max && !frontier.is_empty() {
        let mut next = Vec::new();
        for &p in &frontier {
            if p != a && g.degree.get(&p).copied().unwrap_or(0) > HUB {
                continue;
            }
            let near: BTreeSet<i64> = g.around(p).iter().map(|f| if f.subject == p { f.object } else { f.subject }).filter(|&q| q != p).collect();
            for q in near {
                if let std::collections::hash_map::Entry::Vacant(e) = depth.entry(q) {
                    e.insert(d);
                    next.push(q);
                }
            }
        }
        frontier = next;
        d += 1;
    }
    depth
}

/// The parties a fact names: its subject, and its object when there is one.
fn parties(f: &crate::memory::Fact) -> Vec<i64> {
    if f.object > 0 { vec![f.subject, f.object] } else { vec![f.subject] }
}

/// chain.all-short: for each pair of ends with two or more shortest routes of 2 to 4 facts, one link naming them.
pub fn routes(kind: &str, c: &Context, most: usize) -> Vec<Link> {
    let g = &c.graph;
    let mut links = Vec::new();
    for i in 0..c.ends.len() {
        for j in i + 1..c.ends.len() {
            let (a, b) = (c.ends[i], c.ends[j]);
            let paths: Vec<_> = shortest(c, a, b, false).into_iter().filter(|p| p.1.len() >= 2).collect();
            if paths.len() < 2 {
                continue;
            }
            let shown = &paths[..paths.len().min(most)];
            let through = shown
                .iter()
                .map(|p| p.0[1..p.0.len() - 1].iter().map(|&m| name(g, m)).collect::<Vec<_>>().join(" and "))
                .collect::<Vec<_>>()
                .join("; ");
            let more = if paths.len() > most { format!("; and {} more", paths.len() - most) } else { String::new() };
            let facts = crate::text::distinct(shown.iter().flat_map(|p| p.1.iter().copied()));
            let len = paths[0].1.len();
            links.push(link(
                kind,
                format!("{kind}:routes:{}-{}", a.min(b), a.max(b)),
                format!("{} ↔ {}: {} routes of {len} facts, through {through}{more}", name(g, a), name(g, b), paths.len()),
                format!("Every shortest route between them:\n{}", lines(c, &facts)),
                facts,
                paths.len().min(most) as f64 / (2.0 * len as f64),
            ));
        }
    }
    links
}

/// chain.cross-case: for each end, the nearest parties that only other cases' sources name: no
/// fact from the case or from a source of no case.
pub fn cross_case(kind: &str, c: &Context, most: usize) -> Vec<Link> {
    let g = &c.graph;
    let mut elsewhere = HashSet::new();
    let mut label: HashMap<i64, String> = HashMap::new();
    for f in &g.facts {
        for p in parties(f) {
            match c.case_of.get(&f.source) {
                Some(l) if !c.case_sources.contains(&f.source) => {
                    label.entry(p).or_insert_with(|| l.clone());
                }
                _ => {
                    elsewhere.insert(p);
                }
            }
        }
    }
    let mut links = Vec::new();
    for &a in &c.ends {
        let mut found: Vec<(usize, i64)> = distances(c, a, DEPTH)
            .into_iter()
            .filter(|&(p, d)| d > 0 && !elsewhere.contains(&p) && label.contains_key(&p))
            .map(|(p, d)| (d, p))
            .collect();
        found.sort_unstable();
        for (_, b) in found.into_iter().take(most) {
            let (path, facts) = shortest(c, a, b, false).swap_remove(0);
            let middle = path[1..path.len() - 1].iter().map(|&m| name(g, m)).collect::<Vec<_>>().join(", ");
            let title = if facts.len() == 1 {
                format!("{} is tied directly to {}, of {}", name(g, a), name(g, b), label[&b])
            } else {
                format!("{} reaches {}, of {}, through {middle}", name(g, a), name(g, b), label[&b])
            };
            let score = 1.5 * g.rarity(b) / facts.len() as f64;
            links.push(link(
                kind,
                format!("{kind}:cross-case:{a}-{b}"),
                title,
                format!("Only other cases' sources name {}, first {}:\n{}", name(g, b), label[&b], lines(c, &facts)),
                facts,
                score,
            ));
        }
    }
    links
}

/// chain.board-closure: for board parties no path joins, a party near each that one source names,
/// with no fact between them.
pub fn closure(kind: &str, c: &Context, most: usize) -> Vec<Link> {
    let g = &c.graph;
    let mut named: HashMap<i64, BTreeMap<i64, i64>> = HashMap::new();
    let mut sources_of: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for f in &g.facts {
        for p in parties(f) {
            let at = named.entry(f.source).or_default();
            if at.get(&p).is_none_or(|&id| f.id < id) {
                at.insert(p, f.id);
            }
            sources_of.entry(p).or_default().insert(f.source);
        }
    }
    let mut board: Vec<i64> = c.board.iter().copied().filter(|p| g.names.contains_key(p)).collect();
    board.sort_unstable();
    let mut links = Vec::new();
    'pairs: for i in 0..board.len() {
        for j in i + 1..board.len() {
            if links.len() >= most {
                break 'pairs;
            }
            let (a, b) = (board[i], board[j]);
            if !shortest(c, a, b, false).is_empty() {
                continue;
            }
            let (da, db) = (distances(c, a, 2), distances(c, b, 2));
            let mut xs: Vec<(i64, usize)> = da.into_iter().collect();
            xs.sort_unstable();
            let mut best: Option<(usize, i64, i64, i64)> = None;
            for (x, dx) in xs {
                for &s in sources_of.get(&x).into_iter().flatten() {
                    for &y in named[&s].keys() {
                        let Some(&dy) = db.get(&y) else { continue };
                        if y == x || dx + dy + 1 > DEPTH || g.around(x).iter().any(|f| f.subject == y || f.object == y) {
                            continue;
                        }
                        let here = (dx + dy, s, x, y);
                        if best.is_none_or(|w| here < w) {
                            best = Some(here);
                        }
                    }
                }
            }
            let Some((gap, s, x, y)) = best else { continue };
            let mut all = Vec::new();
            if x != a {
                all.extend(shortest(c, a, x, false).swap_remove(0).1);
            }
            all.push(named[&s][&x]);
            all.push(named[&s][&y]);
            if y != b {
                all.extend(shortest(c, y, b, false).swap_remove(0).1);
            }
            let facts = crate::text::distinct(all);
            let title = c.titles.get(&s).cloned().unwrap_or_else(|| format!("source {s}"));
            links.push(link(
                kind,
                format!("{kind}:closure:{a}-{b}"),
                format!(
                    "No sourced path joins {} and {}; {} and {} are both named in {title}, and a tie between them would close the gap",
                    name(g, a),
                    name(g, b),
                    name(g, x),
                    name(g, y)
                ),
                format!("Read {title} for a tie between {} and {}; nothing on file joins them yet.\n{}", name(g, x), name(g, y), lines(c, &facts)),
                facts,
                0.6 / (1.0 + gap as f64),
            ));
        }
    }
    links
}
