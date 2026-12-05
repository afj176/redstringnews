//! The structure of a case's network (Network.cs, `shared/spec/generate.md` 2): brokers,
//! linchpins, inner circles, shell stars, rising players, repeated playbooks, deliberate distance,
//! factions and their go-betweens, unusual pairings, introductions, networks that change after an
//! event, and the gaps between what the records show and what the reporting says. Every link
//! rests on sourced facts.

use crate::connections;
use crate::memory::{Fact, Link};
use crate::patterns::{param_f64, param_int, Context, Pattern};
use crate::{Error, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// The case network: the case's parties, every party one fact away from them with at most `hub`
/// facts, and every party fact between two of those parties (as indexes into the usable facts).
pub struct Net {
    pub nodes: Vec<i64>,
    pub adj: HashMap<i64, Vec<i64>>,
    pub ties: HashMap<(i64, i64), Vec<usize>>,
}

impl Net {
    pub fn near(&self, p: i64) -> &[i64] {
        self.adj.get(&p).map(Vec::as_slice).unwrap_or(&[])
    }

    fn between<'c>(&self, c: &'c Context, a: i64, b: i64) -> Vec<&'c Fact> {
        self.ties.get(&(a.min(b), a.max(b))).map(|l| l.iter().map(|&i| &c.graph.facts[i]).collect()).unwrap_or_default()
    }

    fn first<'c>(&self, c: &'c Context, a: i64, b: i64) -> &'c Fact {
        &c.graph.facts[self.ties[&(a.min(b), a.max(b))][0]]
    }

    fn tied(&self, a: i64, b: i64) -> bool {
        self.ties.get(&(a.min(b), a.max(b))).is_some_and(|l| !l.is_empty())
    }
}

fn party_fact(f: &Fact) -> bool {
    f.object > 0 && f.object != f.subject
}

/// The case network, worked out once per context.
pub fn of(c: &Context, hub: i32) -> Rc<Net> {
    let key = format!("net:{hub}");
    if let Some(had) = c.cache.borrow().get(&key).cloned() {
        if let Ok(net) = had.downcast::<Net>() {
            return net;
        }
    }
    let mut nodes: HashSet<i64> = c.actors.iter().copied().collect();
    for &a in &c.actors {
        for f in c.touching(a).filter(|f| party_fact(f)) {
            let other = if f.subject == a { f.object } else { f.subject };
            if c.is_actor(other) || c.graph.degree.get(&other).copied().unwrap_or(0) <= hub {
                nodes.insert(other);
            }
        }
    }
    let mut ties: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut adj: HashMap<i64, BTreeSet<i64>> = HashMap::new();
    for (i, f) in c.graph.facts.iter().enumerate() {
        if !party_fact(f) || !nodes.contains(&f.subject) || !nodes.contains(&f.object) {
            continue;
        }
        ties.entry((f.subject.min(f.object), f.subject.max(f.object))).or_default().push(i);
        adj.entry(f.subject).or_default().insert(f.object);
        adj.entry(f.object).or_default().insert(f.subject);
    }
    let mut nodes: Vec<i64> = nodes.into_iter().collect();
    nodes.sort_unstable();
    let net = Rc::new(Net { nodes, adj: adj.into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect(), ties });
    c.cache.borrow_mut().insert(key, net.clone());
    net
}

fn name(c: &Context, id: i64) -> String {
    c.graph.names.get(&id).cloned().unwrap_or_else(|| "?".into())
}

fn degree(c: &Context, id: i64) -> i32 {
    c.graph.degree.get(&id).copied().unwrap_or(0)
}

fn make(kind: &str, p: &Pattern, ids: &[i64], title: String, facts: &[&Fact], score: f64, c: &Context) -> Link {
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    Link {
        id: 0,
        case: 0,
        kind: kind.to_string(),
        signature: format!("{kind}:{}:{}", p.name, ids.iter().map(i64::to_string).collect::<Vec<_>>().join("-")),
        title,
        detail: std::iter::once(p.why.clone()).chain(facts.iter().map(|f| connections::line(f, &c.titles))).collect::<Vec<_>>().join("\n"),
        facts: facts.iter().map(|f| f.id).collect(),
        score: connections::round3(score),
        status: "new".into(),
        ..Link::default()
    }
}

/// The links one network measure makes: its `most` best, by score, ties by signature.
pub fn run(kind: &str, p: &Pattern, c: &Context) -> Result<Vec<Link>> {
    let hub = param_int(p, "hub", 60);
    let net = of(c, hub);
    let mut actors = c.actors.clone();
    actors.sort_unstable();
    let measure = p.params.get("measure").map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
    let mut links = match measure.as_str() {
        "cut-point" => cut_points(kind, p, c, &net, &actors),
        "bridge" => bridges(kind, p, c, &net),
        "clique" => cliques(kind, p, c, &net),
        "star-of-shells" => stars(kind, p, c, &net),
        "hub-new" => rising(kind, p, c, &actors),
        "mirror" => mirrors(kind, p, c, &actors, hub),
        "structural-hole" => holes(kind, p, c, &net, &actors),
        "community" => go_betweens(kind, p, c, &net),
        "homophily-break" => pairings(kind, p, c, &net),
        "triangle-closure" => introductions(kind, p, c, &net, hub),
        "ego-change" => changes(kind, p, c, &actors),
        "centrality-gap" => records_only(kind, p, c, &actors),
        "coverage-gap" => coverage_only(kind, p, c, &actors),
        m => return Err(Error::InvalidData(format!("Unknown network measure {m}"))),
    };
    links.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.signature.cmp(&b.signature)));
    links.truncate(param_int(p, "most", 10).max(0) as usize);
    Ok(links)
}

/// The groups left when `cut` is taken out, from its neighbours in order.
fn parts(cut: i64, near: &dyn Fn(i64) -> Vec<i64>) -> Vec<Vec<i64>> {
    let mut seen = HashSet::from([cut]);
    let mut parts = Vec::new();
    for start in near(cut) {
        if !seen.insert(start) {
            continue;
        }
        let mut part = vec![start];
        let mut i = 0;
        while i < part.len() {
            for n in near(part[i]) {
                if seen.insert(n) {
                    part.push(n);
                }
            }
            i += 1;
        }
        parts.push(part);
    }
    parts
}

// net.cut-point: a case party whose removal splits the case's own network.
fn cut_points(kind: &str, p: &Pattern, c: &Context, net: &Net, actors: &[i64]) -> Vec<Link> {
    let min = param_int(p, "min", 2) as usize;
    let near = |x: i64| -> Vec<i64> { net.near(x).iter().copied().filter(|&n| c.is_actor(n)).collect() };
    let mut out = Vec::new();
    for &a in actors {
        let around = near(a);
        if around.len() < 2 {
            continue;
        }
        let big = parts(a, &near).into_iter().filter(|g| g.len() >= min).count();
        if big < 2 {
            continue;
        }
        let facts: Vec<&Fact> = around.iter().map(|&n| net.first(c, a, n)).take(9).collect();
        out.push(make(
            kind,
            p,
            &[a],
            format!("Without {}, the case's parties fall into {big} separate groups", name(c, a)),
            &facts,
            0.5 * big as f64 * c.graph.rarity(a),
            c,
        ));
    }
    out
}

// net.bridge: a party outside the case that alone joins groups of the case's parties.
fn bridges(kind: &str, p: &Pattern, c: &Context, net: &Net) -> Vec<Link> {
    let min = param_int(p, "min", 1) as usize;
    let near = |x: i64| -> Vec<i64> { net.near(x).to_vec() };
    let mut out = Vec::new();
    for &q in &net.nodes {
        if c.is_actor(q) || net.near(q).iter().filter(|&&n| c.is_actor(n)).count() < 2 {
            continue;
        }
        let groups: Vec<Vec<i64>> = parts(q, &near).into_iter().filter(|g| g.iter().filter(|&&n| c.is_actor(n)).count() >= min).collect();
        if groups.len() < 2 {
            continue;
        }
        let facts: Vec<&Fact> =
            groups.iter().map(|g| net.first(c, q, *net.near(q).iter().find(|n| g.contains(n)).expect("a neighbour in the group"))).take(9).collect();
        let lowest = |g: &Vec<i64>| g.iter().copied().filter(|&n| c.is_actor(n)).min().unwrap_or(0);
        let (x, y) = (lowest(&groups[0]), lowest(&groups[1]));
        let more = if groups.len() > 2 { format!(" and {} more group{}", groups.len() - 2, if groups.len() == 3 { "" } else { "s" }) } else { String::new() };
        out.push(make(
            kind,
            p,
            &[q],
            format!("{}, outside the case, alone joins {} and {}{more}", name(c, q), name(c, x), name(c, y)),
            &facts,
            groups.len() as f64 * c.graph.rarity(q),
            c,
        ));
    }
    out
}

// net.clique: maximal groups of at least `size` parties all tied to one another.
fn cliques(kind: &str, p: &Pattern, c: &Context, net: &Net) -> Vec<Link> {
    let size = param_int(p, "size", 4).max(0) as usize;
    let limit = param_int(p, "max", 200).max(0) as usize;
    let keep: HashSet<i64> = net.nodes.iter().copied().filter(|&v| net.near(v).len() + 1 >= size).collect();
    struct Grower<'g> {
        net: &'g Net,
        keep: &'g HashSet<i64>,
        size: usize,
        limit: usize,
        c: &'g Context<'g>,
        found: Vec<Vec<i64>>,
    }
    impl Grower<'_> {
        fn grow(&mut self, r: Vec<i64>, mut pool: Vec<i64>, mut done: Vec<i64>) {
            if self.found.len() >= self.limit {
                return;
            }
            if pool.is_empty() && done.is_empty() {
                if r.len() >= self.size && r.iter().any(|&m| self.c.is_actor(m)) {
                    let mut members = r;
                    members.sort_unstable();
                    self.found.push(members);
                }
                return;
            }
            for v in pool.clone() {
                let near: HashSet<i64> = self.net.near(v).iter().copied().filter(|n| self.keep.contains(n)).collect();
                let mut with = r.clone();
                with.push(v);
                self.grow(with, pool.iter().copied().filter(|n| near.contains(n)).collect(), done.iter().copied().filter(|n| near.contains(n)).collect());
                if let Some(i) = pool.iter().position(|&x| x == v) {
                    pool.remove(i);
                }
                done.push(v);
            }
        }
    }
    let mut g = Grower { net, keep: &keep, size, limit, c, found: Vec::new() };
    let start: Vec<i64> = net.nodes.iter().copied().filter(|v| keep.contains(v)).collect();
    g.grow(Vec::new(), start, Vec::new());
    let mut out = Vec::new();
    for members in g.found {
        let mut facts = Vec::new();
        for i in 0..members.len() {
            for j in i + 1..members.len() {
                facts.push(net.first(c, members[i], members[j]));
            }
        }
        facts.truncate(9);
        let names = members.iter().map(|&m| name(c, m)).collect::<Vec<_>>().join(", ");
        out.push(make(kind, p, &members, format!("{} parties all tied to one another: {names}", members.len()), &facts, 0.2 * members.len() as f64, c));
    }
    out
}

// net.star-of-shells: one party at the centre of many organizations tied to little else.
fn stars(kind: &str, p: &Pattern, c: &Context, net: &Net) -> Vec<Link> {
    let min = param_int(p, "min", 4) as usize;
    let thin = param_int(p, "thin", 3);
    let mut out = Vec::new();
    for &centre in &net.nodes {
        let shells: Vec<i64> = net.near(centre).iter().copied().filter(|&s| c.kind(s) == "organization" && degree(c, s) <= thin).collect();
        if shells.len() < min || !(c.is_actor(centre) || shells.iter().any(|&s| c.is_actor(s))) {
            continue;
        }
        let facts: Vec<&Fact> = shells.iter().map(|&s| net.first(c, centre, s)).take(9).collect();
        out.push(make(
            kind,
            p,
            &[centre],
            format!("{} is at the centre of {} organizations tied to little else", name(c, centre), shells.len()),
            &facts,
            1.5f64.min(0.25 * shells.len() as f64),
            c,
        ));
    }
    out
}

fn year(f: &Fact) -> Option<i32> {
    connections::when(&f.date).map(|w| w.0)
}

// net.hub-new: a case party whose facts crowd into its last two years.
fn rising(kind: &str, p: &Pattern, c: &Context, actors: &[i64]) -> Vec<Link> {
    let min = param_int(p, "min", 5) as usize;
    let ratio = param_f64(p, "ratio", 3.0);
    let mut out = Vec::new();
    for &a in actors {
        let dated: Vec<&Fact> = c.touching(a).filter(|f| year(f).is_some()).collect();
        let Some(last) = dated.iter().filter_map(|f| year(f)).max() else { continue };
        let recent: Vec<&Fact> = dated.iter().copied().filter(|f| year(f).is_some_and(|y| y >= last - 1)).collect();
        let earlier = dated.len() - recent.len();
        if recent.len() < min || earlier < 1 || (recent.len() as f64) < ratio * earlier as f64 {
            continue;
        }
        let facts: Vec<&Fact> = recent.iter().copied().take(9).collect();
        out.push(make(
            kind,
            p,
            &[a],
            format!("{} has {} facts in {}–{last}, after {earlier} before", name(c, a), recent.len(), last - 1),
            &facts,
            recent.len() as f64 / dated.len() as f64,
            c,
        ));
    }
    out
}

// net.mirror: two parties that made the same moves in the same order with different others.
fn mirrors(kind: &str, p: &Pattern, c: &Context, actors: &[i64], hub: i32) -> Vec<Link> {
    let steps = param_int(p, "steps", 3).max(0) as usize;
    let mut moves: HashMap<i64, Vec<&Fact>> = HashMap::new();
    for f in &c.graph.facts {
        if party_fact(f) && connections::when(&f.date).is_some() {
            moves.entry(f.subject).or_default().push(f);
        }
    }
    for l in moves.values_mut() {
        // A stable sort keeps fact order among equal dates.
        l.sort_by_key(|f| connections::when(&f.date).expect("a dated move"));
    }
    let step = |f: &Fact| format!("{}>{}", f.relation, c.kind(f.object));
    let key = |l: &[&Fact], at: usize| l.iter().skip(at).take(steps).map(|f| step(f)).collect::<Vec<_>>().join("|");
    let mut index: HashMap<String, Vec<(i64, usize)>> = HashMap::new();
    let mut parties: Vec<i64> = moves.keys().copied().collect();
    parties.sort_unstable();
    for &party in &parties {
        if degree(c, party) > hub {
            continue;
        }
        let l = &moves[&party];
        let mut at = 0;
        while at + steps <= l.len() {
            index.entry(key(l, at)).or_default().push((party, at));
            at += 1;
        }
    }
    let mut done: HashSet<(i64, i64)> = HashSet::new();
    let mut out = Vec::new();
    for &a in actors {
        let Some(mine) = moves.get(&a) else { continue };
        let mut at = 0;
        while at + steps <= mine.len() {
            let own: Vec<&Fact> = mine.iter().copied().skip(at).take(steps).collect();
            let others: HashSet<i64> = own.iter().map(|f| f.object).chain(std::iter::once(a)).collect();
            for &(q, at2) in index.get(&key(mine, at)).map(Vec::as_slice).unwrap_or(&[]) {
                if q == a || done.contains(&(a.min(q), a.max(q))) {
                    continue;
                }
                let theirs: Vec<&Fact> = moves[&q].iter().copied().skip(at2).take(steps).collect();
                if others.contains(&q) || theirs.iter().any(|f| others.contains(&f.object)) {
                    continue;
                }
                done.insert((a.min(q), a.max(q)));
                let phrases = own.iter().map(|f| crate::facts::phrase(&f.relation)).collect::<Vec<_>>().join(", ");
                let facts: Vec<&Fact> = own.iter().chain(theirs.iter()).copied().collect();
                out.push(make(
                    kind,
                    p,
                    &[a, q],
                    format!("{} and {} made the same {steps} moves in the same order: {phrases}", name(c, a), name(c, q)),
                    &facts,
                    c.graph.rarity(a) + c.graph.rarity(q),
                    c,
                ));
            }
            at += 1;
        }
    }
    out
}

// net.structural-hole: two case parties with many contacts in common and no tie of their own.
fn holes(kind: &str, p: &Pattern, c: &Context, net: &Net, actors: &[i64]) -> Vec<Link> {
    let shared = param_int(p, "shared", 3) as usize;
    let mut out = Vec::new();
    for i in 0..actors.len() {
        for j in i + 1..actors.len() {
            let (a, b) = (actors[i], actors[j]);
            if net.tied(a, b) {
                continue;
            }
            let theirs: HashSet<i64> = net.near(b).iter().copied().collect();
            let common: Vec<i64> = net.near(a).iter().copied().filter(|m| theirs.contains(m)).collect();
            if common.len() < shared {
                continue;
            }
            let facts: Vec<&Fact> = common.iter().take(4).flat_map(|&m| [net.first(c, a, m), net.first(c, b, m)]).collect();
            out.push(make(
                kind,
                p,
                &[a, b],
                format!("{} and {} share {} contacts but are not tied to each other", name(c, a), name(c, b), common.len()),
                &facts,
                1.5f64.min(0.25 * common.len() as f64),
                c,
            ));
        }
    }
    out
}

/// Groups by label propagation: in rounds, each party takes the label most of its neighbours
/// have (ties: the smallest).
fn labels(c: &Context, net: &Net, rounds: i32) -> Rc<HashMap<i64, i64>> {
    let key = format!("labels:{rounds}");
    if let Some(had) = c.cache.borrow().get(&key).cloned() {
        if let Ok(known) = had.downcast::<HashMap<i64, i64>>() {
            return known;
        }
    }
    let mut label: HashMap<i64, i64> = net.nodes.iter().map(|&v| (v, v)).collect();
    for _ in 0..rounds {
        let mut changed = false;
        for &v in &net.nodes {
            let near = net.near(v);
            if near.is_empty() {
                continue;
            }
            let mut counts: HashMap<i64, usize> = HashMap::new();
            for n in near {
                *counts.entry(label[n]).or_default() += 1;
            }
            let best = counts.into_iter().max_by(|x, y| x.1.cmp(&y.1).then_with(|| y.0.cmp(&x.0))).map(|x| x.0).expect("a neighbour");
            if best != label[&v] {
                label.insert(v, best);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let label = Rc::new(label);
    c.cache.borrow_mut().insert(key, label.clone());
    label
}

fn sizes(label: &HashMap<i64, i64>) -> HashMap<i64, usize> {
    let mut sizes = HashMap::new();
    for &l in label.values() {
        *sizes.entry(l).or_default() += 1;
    }
    sizes
}

// net.community: case parties whose ties reach into two or more of the case's groups.
fn go_betweens(kind: &str, p: &Pattern, c: &Context, net: &Net) -> Vec<Link> {
    let min = param_int(p, "min", 3) as usize;
    let label = labels(c, net, param_int(p, "rounds", 20));
    let sizes = sizes(&label);
    let mut out = Vec::new();
    for &v in net.nodes.iter().filter(|&&v| c.is_actor(v)) {
        let mut reach: Vec<i64> = net.near(v).iter().map(|n| label[n]).filter(|l| sizes[l] >= min).collect();
        reach.sort_unstable();
        reach.dedup();
        if reach.len() < 2 {
            continue;
        }
        let facts: Vec<&Fact> =
            reach.iter().map(|&l| net.first(c, v, *net.near(v).iter().find(|n| label[*n] == l).expect("a neighbour with the label"))).take(9).collect();
        out.push(make(kind, p, &[v], format!("{} moves between {} groups in the case", name(c, v), reach.len()), &facts, 1.5f64.min(0.3 * reach.len() as f64), c));
    }
    out
}

// net.homophily-break: the one tie between two groups that otherwise never mix.
fn pairings(kind: &str, p: &Pattern, c: &Context, net: &Net) -> Vec<Link> {
    let min = param_int(p, "min", 3) as usize;
    let label = labels(c, net, param_int(p, "rounds", 20));
    let sizes = sizes(&label);
    let mut across: HashMap<(i64, i64), usize> = HashMap::new();
    for &(a, b) in net.ties.keys() {
        let (la, lb) = (label[&a], label[&b]);
        if la != lb {
            *across.entry((la.min(lb), la.max(lb))).or_default() += 1;
        }
    }
    let mut pairs: Vec<(i64, i64)> = net.ties.keys().copied().collect();
    pairs.sort_unstable();
    let mut out = Vec::new();
    for (a, b) in pairs {
        let (la, lb) = (label[&a], label[&b]);
        if la == lb || sizes[&la] < min || sizes[&lb] < min || across[&(la.min(lb), la.max(lb))] != 1 {
            continue;
        }
        if !c.is_actor(a) && !c.is_actor(b) {
            continue;
        }
        let facts: Vec<&Fact> = net.between(c, a, b).into_iter().take(9).collect();
        out.push(make(
            kind,
            p,
            &[a, b],
            format!("{} and {} are tied, though their groups otherwise never mix", name(c, a), name(c, b)),
            &facts,
            c.graph.rarity(a) + c.graph.rarity(b),
            c,
        ));
    }
    out
}

// net.triangle-closure: two parties tied to a third, and only later to each other.
fn introductions(kind: &str, p: &Pattern, c: &Context, net: &Net, hub: i32) -> Vec<Link> {
    let mut out = Vec::new();
    for &b in &net.nodes {
        if degree(c, b) > hub {
            continue;
        }
        let near: Vec<(i64, &Fact)> =
            net.near(b).iter().filter_map(|&x| net.between(c, b, x).into_iter().find(|f| connections::when(&f.date).is_some()).map(|f| (x, f))).collect();
        for i in 0..near.len() {
            for j in i + 1..near.len() {
                let (x, f1) = near[i];
                let (z, f2) = near[j];
                let later = net.between(c, x, z);
                if later.is_empty() || !later.iter().all(|t| connections::before(&f1.date, &t.date) && connections::before(&f2.date, &t.date)) {
                    continue;
                }
                if !c.is_actor(x) && !c.is_actor(z) && !c.is_actor(b) {
                    continue;
                }
                let f3 = later[0];
                let facts = [f1, f2, f3];
                out.push(make(
                    kind,
                    p,
                    &facts.iter().map(|f| f.id).collect::<Vec<_>>(),
                    format!("{} and {} were both tied to {} before they were tied to each other ({})", name(c, x), name(c, z), name(c, b), f3.date),
                    &facts,
                    2.0 * c.graph.rarity(b),
                    c,
                ));
            }
        }
    }
    out
}

const EVENTS: [&str; 3] = ["scrutiny", "harm", "power"];

// net.ego-change: a case party whose ties after an event are mostly new.
fn changes(kind: &str, p: &Pattern, c: &Context, actors: &[i64]) -> Vec<Link> {
    let min = param_int(p, "min", 3) as usize;
    let overlap = param_f64(p, "overlap", 0.2);
    let mut out = Vec::new();
    for &a in actors {
        let ties: Vec<&Fact> = c.touching(a).filter(|f| party_fact(f) && connections::when(&f.date).is_some()).collect();
        let other = |f: &Fact| if f.subject == a { f.object } else { f.subject };
        for &e in ties.iter().filter(|f| EVENTS.contains(&crate::facts::family(&f.relation))) {
            let before: Vec<&Fact> = ties.iter().copied().filter(|f| connections::before(&f.date, &e.date)).collect();
            let after: Vec<&Fact> = ties.iter().copied().filter(|f| connections::before(&e.date, &f.date)).collect();
            let was: HashSet<i64> = before.iter().map(|f| other(f)).collect();
            let now: HashSet<i64> = after.iter().map(|f| other(f)).collect();
            if was.len() < min || now.len() < min {
                continue;
            }
            let both = was.iter().filter(|x| now.contains(x)).count();
            let share = both as f64 / (was.len() + now.len() - both) as f64;
            if share > overlap {
                continue;
            }
            let facts: Vec<&Fact> = std::iter::once(e).chain(before.iter().copied().take(4)).chain(after.iter().copied().take(4)).collect();
            out.push(make(
                kind,
                p,
                &[a],
                format!("{}'s ties changed after {}: {} parties before, {} after, {both} in both", name(c, a), e.sentence(), was.len(), now.len()),
                &facts,
                1.0 - share,
                c,
            ));
            break;
        }
    }
    out
}

// net.centrality-gap: a case party that is mostly in the records and barely in the reporting.
fn records_only(kind: &str, p: &Pattern, c: &Context, actors: &[i64]) -> Vec<Link> {
    let min = param_int(p, "min", 4) as usize;
    let share = param_f64(p, "share", 0.75);
    let mut out = Vec::new();
    for &a in actors {
        let facts: Vec<&Fact> = c.touching(a).collect();
        let records: Vec<&Fact> = facts.iter().copied().filter(|f| f.status == "record").collect();
        let reported = crate::text::distinct(facts.iter().filter(|f| f.status != "record").map(|f| f.source)).len();
        if facts.len() < min || (records.len() as f64) < share * facts.len() as f64 || reported > 1 {
            continue;
        }
        let shown: Vec<&Fact> = records.iter().copied().take(9).collect();
        out.push(make(
            kind,
            p,
            &[a],
            format!("{} is in {} record lines but barely in the reporting", name(c, a), records.len()),
            &shown,
            1.5f64.min(records.len() as f64 / 8.0),
            c,
        ));
    }
    out
}

// net.coverage-gap: a case party in many sources that say very little about it.
fn coverage_only(kind: &str, p: &Pattern, c: &Context, actors: &[i64]) -> Vec<Link> {
    let min = param_int(p, "min", 5) as usize;
    let most = param_int(p, "facts", 2) as usize;
    let mut out = Vec::new();
    for &a in actors {
        let facts: Vec<&Fact> = c.touching(a).collect();
        let sources = crate::text::distinct(facts.iter().map(|f| f.source)).len();
        let mut seen = HashSet::new();
        let said: Vec<&Fact> = facts.iter().copied().filter(|f| seen.insert((f.subject, f.relation.as_str(), f.object, f.value.as_str()))).collect();
        if sources < min || said.len() > most {
            continue;
        }
        let shown: Vec<&Fact> = said.iter().copied().take(9).collect();
        out.push(make(
            kind,
            p,
            &[a],
            format!("{} is in {sources} sources, which say only {} thing{} about it", name(c, a), said.len(), if said.len() == 1 { "" } else { "s" }),
            &shown,
            1.0f64.min(sources as f64 / 10.0),
            c,
        ));
    }
    out
}
