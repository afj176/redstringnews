//! Unusual shapes (Shapes.cs, `shared/spec/generate.md` 1): small connected groups of facts
//! around a case that no pattern describes, kept when parties like these rarely have ties like
//! these together. Nobody has to think of a shape for it to surface; an editor can name one,
//! which makes it a pattern.

use crate::connections;
use crate::memory::{Fact, Link};
use crate::patterns::{param_f64, param_int, Context, Pattern};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};

fn party_fact(f: &Fact) -> bool {
    f.object > 0 && f.object != f.subject
}

/// How a fact looks from one of its parties: its direction, its relation's family and the other
/// party's kind.
fn type_of(c: &Context, f: &Fact, from: i64) -> String {
    format!(
        "{}{}:{}",
        if f.subject == from { "out:" } else { "in:" },
        crate::facts::family(&f.relation),
        c.kind(if f.subject == from { f.object } else { f.subject })
    )
}

/// .NET `Math.Round(x, 6)` (half to even).
fn round6(x: f64) -> f64 {
    (x * 1e6).round_ties_even() / 1e6
}

/// How often parties of each kind have ties of each type: what is ordinary in this memory. Types
/// are numbered in ordinal order of their text, so sorting numbers sorts the text.
struct Rates<'r, 'c> {
    c: &'r Context<'c>,
    profile: HashMap<i64, HashMap<usize, u32>>,
    with_type: Vec<Vec<i64>>,
    /// Each party fact's types (as its subject and as its object), by fact index.
    types: HashMap<usize, (usize, usize)>,
    having: RefCell<HashMap<(String, usize), Vec<i64>>>,
    shares: RefCell<HashMap<(String, usize, usize), f64>>,
}

impl<'r, 'c> Rates<'r, 'c> {
    fn new(c: &'r Context<'c>) -> Self {
        let mut text: Vec<(usize, String, String)> = Vec::new();
        let mut all: BTreeSet<String> = BTreeSet::new();
        for (i, f) in c.graph.facts.iter().enumerate() {
            if !party_fact(f) {
                continue;
            }
            let t = (type_of(c, f, f.subject), type_of(c, f, f.object));
            all.insert(t.0.clone());
            all.insert(t.1.clone());
            text.push((i, t.0, t.1));
        }
        let number: HashMap<String, usize> = all.into_iter().enumerate().map(|(i, t)| (t, i)).collect();
        let mut with_type: Vec<Vec<i64>> = vec![Vec::new(); number.len()];
        let mut profile: HashMap<i64, HashMap<usize, u32>> = HashMap::new();
        let mut types = HashMap::new();
        for (i, out, inn) in text {
            let f = &c.graph.facts[i];
            let (o, n) = (number[&out], number[&inn]);
            types.insert(i, (o, n));
            for (x, t) in [(f.subject, o), (f.object, n)] {
                let p = profile.entry(x).or_default();
                if !p.contains_key(&t) {
                    with_type[t].push(x);
                }
                *p.entry(t).or_default() += 1;
            }
        }
        Rates { c, profile, with_type, types, having: RefCell::new(HashMap::new()), shares: RefCell::new(HashMap::new()) }
    }

    /// Of parties of this kind with a tie of type `a`, the share that also have one of type `b`.
    fn share(&self, kind: &str, a: usize, b: usize) -> f64 {
        let key = (kind.to_string(), a, b);
        if let Some(&known) = self.shares.borrow().get(&key) {
            return known;
        }
        let mut having = self.having.borrow_mut();
        let with = having.entry((kind.to_string(), a)).or_insert_with(|| self.with_type[a].iter().copied().filter(|&x| self.c.kind(x) == kind).collect());
        let need = if a == b { 2 } else { 1 };
        let n = with.iter().filter(|x| self.profile[x].get(&b).copied().unwrap_or(0) >= need).count();
        let share = (n as f64 + 0.5) / (with.len() + 1) as f64;
        self.shares.borrow_mut().insert(key, share);
        share
    }
}

/// How surprising a group of facts is, in bits: for each party two or more of them share, in
/// ascending id, and each of its ties' types after the first (sorted), the rarity of that type
/// alongside the first among parties of its kind.
fn surprise(c: &Context, rates: &Rates, shape: &[usize]) -> f64 {
    let mut ends: Vec<(i64, usize)> = Vec::with_capacity(shape.len() * 2);
    for &i in shape {
        let f = &c.graph.facts[i];
        let (o, n) = rates.types[&i];
        ends.push((f.subject, o));
        ends.push((f.object, n));
    }
    ends.sort_unstable();
    let mut bits = 0.0;
    let mut start = 0;
    while start < ends.len() {
        let mut end = start + 1;
        while end < ends.len() && ends[end].0 == ends[start].0 {
            end += 1;
        }
        if end - start >= 2 {
            let kind = c.kind(ends[start].0);
            for e in &ends[start + 1..end] {
                bits -= rates.share(kind, ends[start].1, e.1).log2();
            }
        }
        start = end;
    }
    bits
}

/// True when the facts form one group through the parties they share.
fn joined(facts: &[&Fact]) -> bool {
    let mut reached: HashSet<i64> = HashSet::from([facts[0].subject, facts[0].object]);
    let mut left: Vec<&Fact> = facts[1..].to_vec();
    let mut grew = true;
    while grew && !left.is_empty() {
        grew = false;
        let mut keep = Vec::new();
        for f in left {
            if reached.contains(&f.subject) || reached.contains(&f.object) {
                reached.insert(f.subject);
                reached.insert(f.object);
                grew = true;
            } else {
                keep.push(f);
            }
        }
        left = keep;
    }
    left.is_empty()
}

fn key_of(ids: impl Iterator<Item = i64>) -> String {
    let mut ids: Vec<i64> = ids.collect();
    ids.sort_unstable();
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join("-")
}

/// A number with a comma between each group of three digits (.NET `N0`, invariant).
fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn run(kind: &str, p: &Pattern, c: &Context) -> Vec<Link> {
    let size = param_int(p, "size", 4).max(0) as usize;
    let least = param_int(p, "least", 3).max(0) as usize;
    let hub = param_int(p, "hub", 60);
    let max = param_int(p, "max", 20000).max(0) as usize;
    let floor = param_f64(p, "bits", 8.0);
    let gain = param_f64(p, "gain", 2.0);

    // Shapes grow only through the case's parties and their circles, and not through parties
    // tied to everything.
    let mut region: HashSet<i64> = c.actors.iter().copied().collect();
    for &a in &c.actors {
        region.extend(c.circle(a).iter().copied());
    }
    let through = |x: i64| region.contains(&x) && c.graph.degree.get(&x).copied().unwrap_or(0) <= hub;

    // Shapes are lists of indexes into the usable facts.
    let index: HashMap<i64, usize> = {
        let mut m = HashMap::new();
        for (i, f) in c.graph.facts.iter().enumerate() {
            m.entry(f.id).or_insert(i);
        }
        m
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut level: Vec<Vec<usize>> = Vec::new();
    for f in c.in_case.iter().filter(|f| party_fact(f)) {
        if seen.insert(f.id.to_string()) {
            if let Some(&i) = index.get(&f.id) {
                level.push(vec![i]);
            }
        }
    }
    let mut shapes: Vec<Vec<usize>> = Vec::new();
    let mut made = 0usize;
    let mut n = 2;
    while n <= size && made < max {
        let mut next: Vec<Vec<usize>> = Vec::new();
        for s in &level {
            let mut parties: Vec<i64> = Vec::new();
            for &i in s {
                let f = &c.graph.facts[i];
                for x in [f.subject, f.object] {
                    if !parties.contains(&x) {
                        parties.push(x);
                    }
                }
            }
            for &x in parties.iter().filter(|&&x| through(x)) {
                for &fi in c.touching_at(x) {
                    let f = &c.graph.facts[fi];
                    if !party_fact(f) || made >= max || s.iter().any(|&g| c.graph.facts[g].id == f.id) {
                        continue;
                    }
                    let mut grown = s.clone();
                    grown.push(fi);
                    if !seen.insert(key_of(grown.iter().map(|&g| c.graph.facts[g].id))) {
                        continue;
                    }
                    next.push(grown);
                    made += 1;
                }
            }
        }
        if n >= least {
            shapes.extend(next.iter().cloned());
        }
        level = next;
        n += 1;
    }

    let rates = Rates::new(c);
    let taken = c.taken.borrow();
    let mut scored: Vec<(Vec<usize>, f64, String)> = Vec::new();
    for s in &shapes {
        let facts: Vec<&Fact> = s.iter().map(|&i| &c.graph.facts[i]).collect();
        // Two sources at least, the same fact never twice, and nothing a pattern already showed.
        if crate::text::distinct(facts.iter().map(|f| f.source)).len() < 2
            || crate::text::distinct(facts.iter().map(|f| (f.subject, f.relation.as_str(), f.object))).len() < facts.len()
            || taken.iter().any(|t| facts.iter().all(|f| t.contains(&f.id)))
        {
            continue;
        }
        let bits = round6(surprise(c, &rates, s));
        if bits < floor {
            continue;
        }
        // Every fact must earn its place: a shape is dropped when leaving one fact out keeps it
        // connected and costs less than `gain` bits.
        let padded = s.len() > least
            && (0..s.len()).any(|k| {
                let rest: Vec<usize> = s.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, &i)| i).collect();
                let rest_facts: Vec<&Fact> = rest.iter().map(|&i| &c.graph.facts[i]).collect();
                joined(&rest_facts) && round6(surprise(c, &rates, &rest)) > bits - gain
            });
        if !padded {
            let mut ordered = s.clone();
            ordered.sort_by_key(|&i| c.graph.facts[i].id);
            let ids = key_of(s.iter().map(|&i| c.graph.facts[i].id));
            scored.push((ordered, bits, ids));
        }
    }
    drop(taken);
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    let mut kept: Vec<Vec<i64>> = Vec::new();
    let mut out = Vec::new();
    for (shape, bits, ids) in scored {
        let facts: Vec<&Fact> = shape.iter().map(|&i| &c.graph.facts[i]).collect();
        if kept.iter().any(|k| facts.iter().filter(|f| k.contains(&f.id)).count() + 1 >= facts.len()) {
            continue;
        }
        kept.push(facts.iter().map(|f| f.id).collect());
        let odds: i64 = 1i64 << (bits.floor() as i64).min(62);
        out.push(Link {
            id: 0,
            case: 0,
            kind: kind.to_string(),
            signature: format!("{kind}:{}:{ids}", p.name),
            title: format!(
                "Unusual shape: {}",
                facts.iter().map(|f| format!("{} {} {}", f.subject_name, crate::facts::phrase(&f.relation), f.object_name)).collect::<Vec<_>>().join("; ")
            ),
            detail: std::iter::once(format!(
                "No pattern describes this, but parties like these rarely have ties like these together (rarer than 1 in {}). Unusual is a reason to look, not a finding.",
                thousands(odds)
            ))
            .chain(facts.iter().map(|f| connections::line(f, &c.titles)))
            .collect::<Vec<_>>()
            .join("\n"),
            facts: facts.iter().map(|f| f.id).collect(),
            score: connections::round3(1.5f64.min(bits / 16.0)),
            status: "new".into(),
            ..Link::default()
        });
    }
    out
}
