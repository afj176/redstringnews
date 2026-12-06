//! The source atlas (Atlas.cs, `shared/spec/sources.md` §3): news outlets from Wikidata with
//! their websites, places and languages, shipped with the app (`shared/atlas/`) so a beat can be
//! turned into a wire without telling anyone what the beat is.

use crate::text;
use crate::{Error, Result};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A news outlet in the atlas (sources.md 3.1).
#[derive(Clone, Debug, PartialEq)]
pub struct Outlet {
    pub id: String,
    pub name: String,
    pub site: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub place: String,
    pub country: String,
    pub languages: Vec<String>,
    pub kind: String,
    pub owner: String,
    pub links: i32,
    /// Where the coordinates come from: `published`, `headquarters`, `in` or empty.
    pub located: String,
    /// The outlet's web feed from Wikidata, or empty.
    pub feed: String,
}

impl Outlet {
    /// Whether it can be someone's local or regional news: not a wire service or a TV channel,
    /// and a site that is only headquartered in a place is not that place's news.
    pub fn covers(&self) -> bool {
        !matches!(self.kind.as_str(), "wire" | "channel") && !(matches!(self.kind.as_str(), "online" | "magazine") && self.located == "headquarters")
    }

    /// The number of the Wikidata id (`Q1234` → 1234), 0 when it has none.
    pub fn number(&self) -> i64 {
        self.id.get(1..).and_then(|s| s.parse().ok()).unwrap_or(0)
    }
}

/// A place a beat can cover: a town from the atlas, or a whole country (no coordinates).
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub name: String,
    pub country: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub outlets: i32,
}

impl Area {
    pub fn new(name: &str, country: &str, lat: Option<f64>, lon: Option<f64>) -> Area {
        Area { name: name.into(), country: country.into(), lat, lon, outlets: 0 }
    }

    pub fn is_country(&self) -> bool {
        self.lat.is_none()
    }
}

/// An outlet proposed for a beat, with the scope it was picked for (sources.md 3.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub outlet: Outlet,
    pub scope: String,
    pub distance: Option<f64>,
}

/// A topic a beat can follow (`shared/atlas/topics.json`).
#[derive(Clone, Debug, PartialEq)]
pub struct Topic {
    pub key: String,
    pub label: String,
    pub terms: Vec<String>,
    pub watch: String,
    pub federal: Vec<String>,
    pub courts: bool,
    pub govuk: String,
}

/// The country names in file order, with a lookup by ISO code.
#[derive(Clone, Debug, Default)]
pub struct Countries {
    pub list: Vec<(String, String)>,
    index: HashMap<String, usize>,
}

impl Countries {
    pub fn get(&self, iso: &str) -> Option<&str> {
        self.index.get(iso).map(|&i| self.list[i].1.as_str())
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The name, or `fallback` when the code is unknown.
    pub fn name_or<'a>(&'a self, iso: &str, fallback: &'a str) -> &'a str {
        self.get(iso).unwrap_or(fallback)
    }
}

struct Data {
    outlets: Vec<Outlet>,
    countries: Countries,
    topics: Vec<Topic>,
    places: Vec<Area>,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        let load = |name: &str| crate::shared::text(&format!("atlas/{name}")).unwrap_or_default();
        let (outlets, countries) = read(&load("outlets.tsv"), &load("countries.tsv"));
        let topics = read_topics(&load("topics.json")).unwrap_or_default();
        let places = make_places(&outlets, &countries);
        Data { outlets, countries, topics, places }
    })
}

pub fn outlets() -> &'static [Outlet] {
    &data().outlets
}

pub fn countries() -> &'static Countries {
    &data().countries
}

pub fn topics() -> &'static [Topic] {
    &data().topics
}

pub fn places() -> &'static [Area] {
    &data().places
}

/// `double.TryParse(s, Float, Invariant)`.
fn number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("nan") || t.contains("inf") {
        return None;
    }
    t.parse::<f64>().ok()
}

/// Reads `outlets.tsv` and `countries.tsv` (rows with fewer than 11 fields are skipped).
pub fn read(outlets: &str, countries: &str) -> (Vec<Outlet>, Countries) {
    let mut list = Vec::new();
    for line in outlets.split('\n').skip(1) {
        let f: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        if f.len() < 11 {
            continue;
        }
        let lat = number(f[3]);
        let lon = number(f[4]);
        let both = lat.is_some() && lon.is_some();
        list.push(Outlet {
            id: f[0].into(),
            name: f[1].into(),
            site: f[2].into(),
            lat: if both { lat } else { None },
            lon: if both { lon } else { None },
            place: f[5].into(),
            country: f[6].into(),
            languages: if f[7].is_empty() { Vec::new() } else { f[7].split(',').map(String::from).collect() },
            kind: f[8].into(),
            owner: f[9].into(),
            links: f[10].trim().parse().unwrap_or(0),
            located: f.get(11).map(|s| s.to_string()).unwrap_or_default(),
            feed: f.get(12).filter(|s| s.starts_with("http")).map(|s| s.to_string()).unwrap_or_default(),
        });
    }
    let mut names = Countries::default();
    for line in countries.split('\n').skip(1) {
        let f: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
        if f.len() >= 2 && !f[0].is_empty() && !names.index.contains_key(f[0]) {
            names.index.insert(f[0].to_string(), names.list.len());
            names.list.push((f[0].to_string(), f[1].to_string()));
        }
    }
    (list, names)
}

/// Reads `topics.json`.
pub fn read_topics(json: &str) -> Result<Vec<Topic>> {
    let v: serde_json::Value = serde_json::from_str(json)?;
    let strings = |x: &serde_json::Value| -> Vec<String> { x.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default() };
    let s = |x: &serde_json::Value| x.as_str().map(String::from).ok_or_else(|| Error::InvalidData("A topic is missing a field.".into()));
    v.as_array()
        .ok_or_else(|| Error::InvalidData("topics.json is not a list.".into()))?
        .iter()
        .map(|t| {
            Ok(Topic {
                key: s(&t["key"])?,
                label: s(&t["label"])?,
                terms: strings(&t["terms"]),
                watch: s(&t["watch"])?,
                federal: strings(&t["federal"]),
                courts: t["courts"].as_bool().unwrap_or(false),
                govuk: s(&t["govuk"])?,
            })
        })
        .collect()
}

/// One entry per distinct (place, country) among outlets with coordinates, then one per country
/// that has an outlet (sources.md 3.2).
pub fn make_places(outlets: &[Outlet], countries: &Countries) -> Vec<Area> {
    let mut towns: Vec<Area> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    for o in outlets {
        if o.lat.is_none() || o.place.is_empty() {
            continue;
        }
        let key = (o.place.clone(), o.country.clone());
        if let Some(&at) = index.get(&key) {
            towns[at].outlets += 1;
        } else {
            index.insert(key, towns.len());
            towns.push(Area { name: o.place.clone(), country: o.country.clone(), lat: o.lat, lon: o.lon, outlets: 1 });
        }
    }
    let present: HashSet<&str> = outlets.iter().map(|o| o.country.as_str()).filter(|c| !c.is_empty()).collect();
    let mut per: HashMap<&str, i32> = HashMap::new();
    for o in outlets {
        *per.entry(o.country.as_str()).or_insert(0) += 1;
    }
    for (iso, name) in &countries.list {
        if present.contains(iso.as_str()) {
            towns.push(Area { name: name.clone(), country: iso.clone(), lat: None, lon: None, outlets: per.get(iso.as_str()).copied().unwrap_or(0) });
        }
    }
    towns
}

/// How a place is shown: "Northbrook, United States", or a country's name.
pub fn show(s: &Area) -> String {
    if s.is_country() { s.name.clone() } else { format!("{}, {}", s.name, countries().name_or(&s.country, &s.country)) }
}

pub fn find_places(query: &str) -> Vec<Area> {
    find_places_in(places(), query)
}

fn starts_ignore_case(s: &str, q: &str) -> bool {
    text::upper(s).starts_with(&text::upper(q))
}

/// Places whose name starts with the query, then those that contain it; at most 8.
pub fn find_places_in(all: &[Area], query: &str) -> Vec<Area> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    fn rank(mut v: Vec<&Area>) -> Vec<&Area> {
        v.sort_by(|a, b| (!a.is_country()).cmp(&!b.is_country()).then(b.outlets.cmp(&a.outlets)).then_with(|| a.name.cmp(&b.name)));
        v
    }
    let starts: Vec<&Area> = all.iter().filter(|p| starts_ignore_case(&p.name, q)).collect();
    let inside: Vec<&Area> = all.iter().filter(|p| !starts_ignore_case(&p.name, q) && text::contains_ignore_case(&p.name, q)).collect();
    rank(starts).into_iter().chain(rank(inside)).take(8).cloned().collect()
}

/// The whole-country place for an ISO 3166 alpha-2 region code.
pub fn home(region: &str) -> Option<Area> {
    places().iter().find(|p| p.is_country() && p.country.eq_ignore_ascii_case(region)).cloned()
}

/// Haversine distance in km (Earth radius 6371.0088 km).
pub fn distance(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = |d: f64| d * std::f64::consts::PI / 180.0;
    let d_lat = r(lat2 - lat1);
    let d_lon = r(lon2 - lon1);
    let a = (d_lat / 2.0).sin() * (d_lat / 2.0).sin() + r(lat1).cos() * r(lat2).cos() * (d_lon / 2.0).sin() * (d_lon / 2.0).sin();
    2.0 * 6371.0088 * a.sqrt().min(1.0).asin()
}

fn kind_order(kind: &str) -> i32 {
    match kind {
        "paper" => 0,
        "online" => 1,
        "magazine" => 2,
        _ => 3,
    }
}

pub fn propose(places: &[Area], languages: &[String]) -> Vec<Pick> {
    propose_from(outlets(), places, languages)
}

fn cmp_f(a: f64, b: f64) -> std::cmp::Ordering {
    a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal)
}

/// Outlets for a beat: local, regional, national and one wire service (sources.md 3.4).
/// An outlet's site is its own when it is an absolute address with no query whose path is not
/// one page or one numbered item (3.4): those are lists and archives, not the outlet.
pub fn own_site(site: &str) -> bool {
    match url::Url::parse(site) {
        Ok(u) => {
            static PAGE: std::sync::LazyLock<regex::Regex> =
                std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)(\.(html?|php|aspx?|cfm|jsp)|/\d+/?)$").expect("page pattern"));
            u.query().is_none() && !PAGE.is_match(u.path())
        }
        Err(_) => false,
    }
}

pub fn propose_from(outlets: &[Outlet], places: &[Area], languages: &[String]) -> Vec<Pick> {
    let speaks = |o: &Outlet| languages.is_empty() || o.languages.is_empty() || o.languages.iter().any(|l| languages.contains(l));
    let speaking: Vec<&Outlet> = outlets.iter().filter(|o| speaks(o) && own_site(&o.site)).collect();
    let mut taken: HashSet<String> = HashSet::new();
    let mut local: Vec<Pick> = Vec::new();
    let mut regional: Vec<Pick> = Vec::new();
    let mut national: Vec<Pick> = Vec::new();
    let mut wire: Vec<Pick> = Vec::new();
    let take = |into: &mut Vec<Pick>, taken: &mut HashSet<String>, ranked: Vec<(&Outlet, Option<f64>)>, scope: &str, max: usize| {
        let mut owners: HashSet<String> = into.iter().map(|p| text::upper(&p.outlet.owner)).filter(|o| !o.is_empty()).collect();
        let mut n = 0;
        for (o, d) in ranked {
            if n == max {
                break;
            }
            if taken.contains(&o.id) || (!o.owner.is_empty() && owners.contains(&text::upper(&o.owner))) {
                continue;
            }
            taken.insert(o.id.clone());
            if !o.owner.is_empty() {
                owners.insert(text::upper(&o.owner));
            }
            into.push(Pick { outlet: o.clone(), scope: scope.into(), distance: d });
            n += 1;
        }
    };
    for p in places.iter().filter(|p| !p.is_country()) {
        let (plat, plon) = (p.lat.unwrap_or(0.0), p.lon.unwrap_or(0.0));
        let near: Vec<(&Outlet, f64)> = speaking
            .iter()
            .filter(|o| o.covers() && o.lat.is_some())
            .map(|o| (*o, distance(plat, plon, o.lat.unwrap_or(0.0), o.lon.unwrap_or(0.0))))
            .collect();
        let mut l: Vec<(&Outlet, f64)> = near.iter().filter(|x| x.1 <= 40.0).cloned().collect();
        l.sort_by(|a, b| kind_order(&a.0.kind).cmp(&kind_order(&b.0.kind)).then(cmp_f(a.1, b.1)).then(b.0.links.cmp(&a.0.links)).then(a.0.number().cmp(&b.0.number())));
        take(&mut local, &mut taken, l.into_iter().map(|(o, d)| (o, Some(d))).collect(), "local", 12);
        let mut r: Vec<(&Outlet, f64)> = near.iter().filter(|x| x.1 > 40.0 && x.1 <= 250.0).cloned().collect();
        r.sort_by(|a, b| b.0.links.cmp(&a.0.links).then(cmp_f(a.1, b.1)).then(a.0.number().cmp(&b.0.number())));
        take(&mut regional, &mut taken, r.into_iter().map(|(o, d)| (o, Some(d))).collect(), "regional", 6);
    }
    let countries: Vec<String> = text::distinct(places.iter().map(|p| p.country.clone()).filter(|c| !c.is_empty()));
    for country in countries {
        let mut n: Vec<&Outlet> = speaking.iter().filter(|o| o.kind != "wire" && o.country == country && o.links >= 8).cloned().collect();
        n.sort_by(|a, b| b.links.cmp(&a.links).then(a.number().cmp(&b.number())));
        take(&mut national, &mut taken, n.into_iter().map(|o| (o, None)).collect(), "national", 5);
        let mut w: Vec<&Outlet> = speaking.iter().filter(|o| o.kind == "wire" && o.country == country).cloned().collect();
        w.sort_by(|a, b| b.links.cmp(&a.links).then(a.number().cmp(&b.number())));
        take(&mut wire, &mut taken, w.into_iter().map(|o| (o, None)).collect(), "wire", 1);
    }
    local.into_iter().chain(regional).chain(national).chain(wire).collect()
}

fn bare(host: &str) -> String {
    let h = text::lower(host);
    h.strip_prefix("www.").map(String::from).unwrap_or(h)
}

/// The atlas outlet whose website is on this host, if any.
pub fn by_host(host: &str) -> Option<&'static Outlet> {
    let h = bare(host);
    outlets().iter().find(|o| url::Url::parse(&o.site).ok().and_then(|u| u.host_str().map(bare)).is_some_and(|x| x == h))
}
