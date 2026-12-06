//! The behavioural checks every app must pass (`shared/spec/checks.md`), Linux runner.
//!
//! Runner contract (checks.md section 1): a fresh data root `<temp>/redstring-check-<guid>`,
//! `PASS <name>` on standard output for each passing check, in order; the first failure prints
//! `FAIL <name>` on standard error, cleans up and exits 1. A step that must be refused and is not
//! fails with `FAIL Expected rejection`. Any other error prints its message and exits 1.
//!
//! A check whose module is not written yet is listed as `TODO <name>` on standard error and
//! never prints PASS; a run that leaves any TODO exits with status 2 (all pass: 0, a failure: 1).
//! Live modes (section 4): `--machine`, `--embedding`, `--trial`, `--advisor` and `--media` are in
//! `live_models.rs`; `--pictures`, `--records`, `--open`, `--research`, `--online`, `--model` and
//! `--followup-case` in `live_research.rs`.

use newsroom::desk::{Article, CaseMeta, Claim, Desk, Draft, Person, Picture, Subject};
use newsroom::research::{self, WebHit};
use newsroom::{connections, investigator};
use newsroom::exports::{self, ExportOptions};
use newsroom::facts::{self, Found, RecordFact};
use newsroom::holdings::Narrow;
use newsroom::{Cancel, backup, imports, shared};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

mod live_models;
mod live_research;
mod learning_checks;
mod guide_checks;
mod piece_checks;
mod score_checks;
mod source_checks;
mod store_checks;
mod update_checks;

/// Set when a check was listed as TODO: the run then exits with status 2.
static TODO_LEFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

enum Stop {
    /// A check's assertion failed.
    Check(String),
    /// Something else went wrong (including `Expected rejection`).
    Error(String),
}

impl From<newsroom::Error> for Stop {
    fn from(e: newsroom::Error) -> Stop {
        Stop::Error(e.to_string())
    }
}

impl From<std::io::Error> for Stop {
    fn from(e: std::io::Error) -> Stop {
        Stop::Error(e.to_string())
    }
}

type Run<T> = Result<T, Stop>;

fn pass(name: &str, ok: bool) -> Run<()> {
    if ok {
        println!("PASS {name}");
        Ok(())
    } else {
        Err(Stop::Check(name.to_string()))
    }
}

/// A check whose module is not ported yet: listed, never passed.
#[allow(dead_code)]
fn todo(name: &str) {
    TODO_LEFT.store(true, std::sync::atomic::Ordering::SeqCst);
    eprintln!("TODO {name}");
}

/// A step that must be refused with a validation error.
fn reject<T>(r: newsroom::Result<T>) -> Run<()> {
    match r {
        Ok(_) => Err(Stop::Error("Expected rejection".into())),
        Err(e) if e.is_rejection() => Ok(()),
        Err(e) => Err(Stop::Error(e.to_string())),
    }
}

/// Deletes a temporary file or folder when the check that made it ends.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = std::fs::remove_dir_all(&self.0);
        } else {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

fn temp(prefix: &str, suffix: &str) -> Temp {
    Temp(std::env::temp_dir().join(format!("{prefix}{}{suffix}", newsroom::guid_n())))
}

fn fixture(name: &str) -> Run<Value> {
    Ok(shared::fixture_json(&format!("checks/{name}"))?)
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// Replaces `{src}`-style placeholders with stored ids.
fn id_of(v: &Value, ids: &[(&str, i64)]) -> i64 {
    match v {
        Value::Number(n) => n.as_i64().unwrap_or(0),
        Value::String(t) => ids.iter().find(|(k, _)| t == k).map(|(_, id)| *id).unwrap_or(0),
        _ => 0,
    }
}

fn claims(v: &Value, ids: &[(&str, i64)]) -> Vec<Claim> {
    v.as_array().map(|a| a.iter().map(|c| Claim::new(s(c, "Text"), id_of(&c["Source"], ids), s(c, "Quote"))).collect()).unwrap_or_default()
}

fn draft(v: &Value, ids: &[(&str, i64)]) -> Draft {
    Draft::new(s(v, "Title"), s(v, "Summary"), claims(&v["Claims"], ids), s(v, "OpenQuestion"))
}

fn meta(v: &Value) -> CaseMeta {
    CaseMeta {
        states: v["States"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default(),
        people: v["People"].as_array().map(|a| a.iter().map(|p| Person::new(s(p, "Name"), s(p, "Role"), s(p, "Legal"))).collect()).unwrap_or_default(),
        layout: Vec::new(),
    }
}

fn picture(v: &Value) -> Picture {
    Picture::new(s(v, "Url"), s(v, "Thumb"), s(v, "Title"), s(v, "Credit"), s(v, "License"), s(v, "Page"), s(v, "Origin"))
}

fn found(v: &Value) -> Vec<Found> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|f| Found::new(s(f, "Subject"), s(f, "SubjectKind"), s(f, "Relation"), s(f, "Object"), s(f, "ObjectKind"), s(f, "Date"), s(f, "Quote")))
                .collect()
        })
        .unwrap_or_default()
}

fn records(v: &Value) -> Vec<RecordFact> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|f| RecordFact::new(s(f, "Subject"), s(f, "SubjectKind"), s(f, "Relation"), s(f, "Object"), s(f, "ObjectKind"), s(f, "Date"), s(f, "Line")))
                .collect()
        })
        .unwrap_or_default()
}

fn single<T>(mut items: Vec<T>) -> Run<T> {
    if items.len() == 1 { Ok(items.remove(0)) } else { Err(Stop::Error("Sequence contains more than one element or none.".into())) }
}

fn checks(root: &Path, args: &[String]) -> Run<()> {
    let wire = fixture("wire.json")?;
    let case = fixture("case.json")?;
    let memory = fixture("memory.json")?;
    let holdings = fixture("holdings.json")?;
    let imports_fx = fixture("imports.json")?;
    let quiet: &dyn Fn(&str) = &newsroom::quiet;
    let cancel = Cancel::none();

    let mut db = Desk::open(root)?;

    let a: Article = single(newsroom::wire::parse(s(&wire["rss"], "xml"), s(&wire["rss"], "feedUrl"))?)?;

    // 1. Quantization names (gguf).
    {
        use newsroom::gguf::quant;
        let cases = fixture("research.json")?["quantizations"].as_array().cloned().unwrap_or_default();
        pass("Quantization names", !cases.is_empty() && cases.iter().all(|c| quant(s(c, "file")) == s(c, "expected")))?;
    }

    // 2.
    pass("RSS ingest", db.add_article(&a.title, &a.url, &a.body, &a.date)?)?;

    // 3.
    pass("Canonical URL deduplication", !db.add_article(&a.title, &format!("{}{}", a.url, s(&wire, "duplicateUrlSuffix")), &a.body, &a.date)?)?;

    // 4.
    let atom = single(newsroom::wire::parse(s(&wire["atom"], "xml"), s(&wire["atom"], "feedUrl"))?)?;
    db.add_article(&atom.title, &atom.url, &atom.body, &atom.date)?;
    pass("Cross-publisher lead", newsroom::wire::leads(&db.articles()?).iter().any(|l| l.sources.len() == 2))?;

    // Setup before check 5.
    let src = single(db.articles()?.into_iter().filter(|r| r.url == a.url).collect())?;
    let ids = [("{src}", src.id)];
    let draft0 = draft(&case["draft"], &ids);
    let model = s(&case, "model");
    let mut unsupported = draft0.clone();
    unsupported.claims = claims(&case["unsupportedClaims"], &ids);
    reject(db.save_draft(&unsupported, model, std::slice::from_ref(&src)))?;
    let id = db.save_draft(&draft0, model, std::slice::from_ref(&src))?;
    reject(db.transition(id, "Published"))?;
    let notes = s(&case, "reviewNotes");
    let done = case["checklistDone"].as_i64().unwrap_or(0) as i32;
    db.review(id, notes, done)?;
    db.save_meta(id, &meta(&case["metaPending"]))?;
    reject(db.transition(id, "Published"))?;
    db.save_meta(id, &meta(&case["metaCleared"]))?;

    // 5.
    pass("Claim rulings persist", single(db.cases()?)?.fact_check() == 100)?;

    // 6.
    let r = &case["revise"];
    let revised_claims: Vec<&str> = r["claims"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    db.revise(&single(db.cases()?)?, s(r, "title"), s(r, "summary"), s(r, "question"), &revised_claims)?;
    let c = single(db.cases()?)?;
    pass("Revision clears rulings and checks, keeps people", c.fact_check() == 0 && c.checks == 0 && c.meta.people.len() == 1)?;

    // 7.
    db.review(id, notes, done)?;
    db.transition(id, "Published")?;
    pass("Editorial publication gate", single(db.cases()?)?.status == "Published")?;

    // 8.
    let legacy = Draft::from_json(s(&case, "legacyDraftJson"))?;
    pass("Drafts saved before subjects still open", legacy.subjects.is_none())?;

    // 9.
    let subject_list = |v: &Value| -> Vec<Subject> {
        v.as_array().map(|a| a.iter().map(|x| Subject::new(s(x, "Name"), s(x, "Kind"), s(x, "Role"))).collect()).unwrap_or_default()
    };
    let mut with_subjects = draft0.clone();
    with_subjects.subjects = Some(subject_list(&case["subjects"]));
    let named = investigator::subjects(&with_subjects, std::slice::from_ref(&src));
    pass("Subjects must be named in the evidence", named == subject_list(&case["subjectsExpected"]))?;

    // 10.
    let mut to_ground = draft0.clone();
    to_ground.claims = claims(&case["groundClaims"], &ids);
    let grounded = investigator::ground(&to_ground, std::slice::from_ref(&src));
    pass(
        "Quotations are held to the sources word for word",
        grounded.claims == claims(&case["groundExpected"], &ids) && db.save_draft(&grounded, model, std::slice::from_ref(&src))? > 0,
    )?;

    // 11.
    let bf = &case["boardFigure"];
    db.add_figure(id, s(bf, "name"), s(bf, "kind"), s(bf, "role"))?;
    db.add_figure(id, s(bf, "name"), s(bf, "kind"), s(bf, "secondRole"))?;
    db.set_picture(id, s(bf, "name"), s(bf, "file"), Some(&picture(&bf["picture"])), bf["confirmed"].as_bool().unwrap_or(false))?;
    let pinned = single(db.figures(id)?)?;
    db.confirm_figure(id, s(bf, "name"))?;
    let confirmed = single(db.figures(id)?)?.confirmed;
    pass("Board subjects keep picture credits", pinned.role == "The crossing" && pinned.credit == "A. Photographer" && !pinned.confirmed && confirmed)?;
    db.remove_figure(id, s(bf, "name"))?;

    // 12.
    let k = &case["keep"];
    let kept = db.keep(s(&k[0], "title"), s(&k[0], "url"), s(&k[0], "body"), s(&k[0], "date"))?;
    let again = db.keep(s(&k[1], "title"), s(&k[1], "url"), s(&k[1], "body"), s(&k[1], "date"))?;
    pass("Researched pages become citable sources", kept.id == again.id && again.body.starts_with("a much"))?;

    // 13-18.
    let rx = fixture("research.json")?;
    let hits_match = |got: &[WebHit], want: &Value| -> bool {
        let want = want.as_array().cloned().unwrap_or_default();
        got.len() == want.len()
            && got.iter().zip(&want).all(|(h, w)| {
                h.title == s(w, "Title") && h.url == s(w, "Url") && h.snippet == s(w, "Snippet") && h.date == s(w, "Date") && h.site == s(w, "Site")
            })
    };
    pass("Web search results parse", hits_match(&research::parse_duck_duck_go(s(&rx, "duckDuckGoHtml")), &rx["duckDuckGoExpected"]))?;
    let addresses = |key: &str| -> Vec<std::net::IpAddr> {
        rx["addresses"][key].as_array().map(|a| a.iter().filter_map(|x| x.as_str()?.parse().ok()).collect()).unwrap_or_default()
    };
    pass(
        "Research cannot reach this PC or the local network",
        addresses("notPublic").len() == 6 && addresses("notPublic").into_iter().all(|ip| !research::public(ip)) && addresses("public").into_iter().all(research::public),
    )?;
    let sniffs = rx["sniff"].as_array().cloned().unwrap_or_default();
    pass(
        "Only real pictures are saved",
        !sniffs.is_empty()
            && sniffs.iter().all(|c| {
                let bytes: Vec<u8> = match c["bytes"].as_array() {
                    Some(b) => b.iter().map(|n| n.as_u64().unwrap_or(0) as u8).collect(),
                    None => s(c, "ascii").as_bytes().to_vec(),
                };
                research::sniff(&bytes) == c["expected"].as_str()
            }),
    )?;
    let fits = rx["fits"].as_array().cloned().unwrap_or_default();
    pass(
        "Pictures must be of the subject in the story, not a namesake",
        !fits.is_empty() && fits.iter().all(|c| research::fits(s(c, "label"), s(c, "description"), s(c, "subject"), s(c, "context")) == c["expected"].as_bool().unwrap_or(false)),
    )?;
    pass("Backup web search results parse", hits_match(&research::parse_duck_duck_go_lite(s(&rx, "duckDuckGoLiteHtml")), &rx["duckDuckGoLiteExpected"]))?;
    let reps = rx["repeats"].as_array().cloned().unwrap_or_default();
    pass(
        "Reworded repeat searches are caught",
        !reps.is_empty()
            && reps.iter().all(|c| {
                let done: Vec<String> = c["done"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                investigator::repeats(s(c, "key"), &done) == c["expected"].as_bool().unwrap_or(false)
            }),
    )?;

    // 19.
    let figures = case["recheckFigures"].as_array().cloned().unwrap_or_default();
    for f in &figures {
        db.add_figure(id, s(f, "name"), s(f, "kind"), s(f, "role"))?;
        db.set_picture(id, s(f, "name"), s(f, "file"), Some(&picture(&f["picture"])), f["confirmed"].as_bool().unwrap_or(false))?;
    }
    let cleared = db.recheck_pictures()?;
    let now = db.figures(id)?;
    let file_of = |name: &str| now.iter().find(|f| f.name == name).map(|f| f.file.clone()).unwrap_or_default();
    pass(
        "Old automatic pictures are held to the current rules",
        cleared == 1 && file_of("Harbor Authority").is_empty() && !file_of("Mara Quist").is_empty() && !file_of("Old Mill").is_empty(),
    )?;
    for f in &figures {
        db.remove_figure(id, s(f, "name"))?;
    }

    // 20.
    pass(
        "Follow-up lookups get one name, and searches a short query",
        Desk::follow_up_argument("lobbying", "Purdue Frederick Company, 1952") == "Purdue Frederick Company"
            && Desk::follow_up_argument("spending", "Purdue Pharma | Sackler family") == "Purdue Pharma"
            && Desk::follow_up_argument("filings", "Purdue Pharma (1996)") == "Purdue Pharma"
            && Desk::follow_up_argument("web", "a, b | c d e f g h i j k l") == "a b c d e f g h i j",
    )?;

    // 21.
    let hits = db.find(s(&memory, "wordSearch"), None, 20)?;
    pass(
        "Every source is split into passages and searchable by words",
        !db.passages_of_article(src.id)?.is_empty() && hits.iter().any(|(p, _)| p.article == src.id),
    )?;

    // 22.
    pass("The vector search extension loads", db.can_search_vectors())?;

    // 23.
    let v = &memory["vectors"];
    db.prepare_vectors(s(v, "stamp"), v["dimensions"].as_u64().unwrap_or(3) as usize)?;
    let passage = db.passages_of_article(src.id)?[0].id;
    let hit_ids: Vec<i64> = db.find(s(v, "otherPassageQuery"), None, 20)?.iter().map(|(p, _)| p.id).collect();
    let other_passage = db.passages_of(&hit_ids)?.into_iter().map(|p| p.id).find(|&p| p != passage).ok_or_else(|| Stop::Error("No second passage.".into()))?;
    let vec_of = |x: &Value| -> Vec<f32> { x.as_array().map(|a| a.iter().map(|n| n.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default() };
    db.put_vectors(false, &[(passage, vec_of(&v["put"][0]["vector"])), (other_passage, vec_of(&v["put"][1]["vector"]))])?;
    let near = db.nearest(false, &vec_of(&v["query"]), v["k"].as_i64().unwrap_or(2))?;
    pass("Vectors are stored and searched by meaning", near.len() == 2 && near[0].0 == passage && near[0].1 < near[1].1)?;

    // 24.
    let rs = &memory["resolve"];
    let mut made: Vec<(String, i64)> = Vec::new();
    for c in rs["create"].as_array().cloned().unwrap_or_default() {
        made.push((s(&c, "as").to_string(), db.resolve(s(&c, "name"), s(&c, "kind"), 0)?));
    }
    let made_id = |k: &str| made.iter().find(|(n, _)| n == k).map(|(_, i)| *i).unwrap_or(-1);
    let mut ok = true;
    for c in rs["same"].as_array().cloned().unwrap_or_default() {
        ok &= db.resolve(s(&c, "name"), s(&c, "kind"), 0)? == made_id(s(&c, "expected"));
    }
    for c in rs["different"].as_array().cloned().unwrap_or_default() {
        ok &= db.resolve(s(&c, "name"), s(&c, "kind"), 0)? != made_id(s(&c, "notExpected"));
    }
    pass("Names, titles and acronyms resolve to one party", ok)?;

    // 25.
    let m = &memory["memo"];
    let memo = db.keep(s(m, "title"), s(m, "url"), s(m, "body"), s(m, "date"))?;
    let stored = facts::store(&db, &memo, &found(&memory["memoFound"]))?;
    let memo_facts = db.facts_from(&[memo.id])?;
    pass(
        "Facts are kept only when the source names both parties and states them",
        stored == 2
            && memo_facts.iter().any(|f| f.relation == "paid" && f.object_name == "Veolia" && f.date == "2015-02")
            && memo_facts.iter().any(|f| f.subject_name == "Dayne Walling" && f.quote == "Mayor Dayne Walling praised the review."),
    )?;

    // Setup before check 26.
    let t = &memory["tip"];
    let tip = db.keep(s(t, "title"), s(t, "url"), s(t, "body"), s(t, "date"))?;
    let o = &memory["other"];
    let other = db.keep(s(o, "title"), s(o, "url"), s(o, "body"), s(o, "date"))?;
    facts::store_records(&db, &tip, &records(&memory["tipRecordFacts"]))?;
    facts::store_records(&db, &other, &records(&memory["otherRecordFacts"]))?;
    let ids2 = [("{tip}", tip.id), ("{other}", other.id), ("{src}", src.id)];
    let case_id = db.save_draft(&draft(&memory["connectedDraft"], &ids2), "fixture", std::slice::from_ref(&tip))?;
    db.add_case_sources(case_id, &[tip.id])?;
    for f in memory["connectedFigures"].as_array().cloned().unwrap_or_default() {
        db.add_figure(case_id, s(&f, "name"), s(&f, "kind"), s(&f, "role"))?;
    }
    let links = connections::find(&db, case_id)?;

    // 26.
    pass(
        "Chains of sourced facts join subjects no single fact connects",
        links.iter().any(|l| l.kind == "chain" && l.title.contains("Friends of Jane Roe") && l.facts.len() == 2),
    )?;

    // 27.
    pass(
        "Money followed by a favor between the same circles is flagged",
        links.iter().any(|l| l.kind == "timing" && l.title.contains("then Harbor Authority had a contract with Acme Builders")),
    )?;

    // 28.
    pass("Subjects found in reporting outside the case resurface", links.iter().any(|l| l.kind == "elsewhere" && l.title.starts_with("Jane Roe also appears")))?;

    // 29.
    let saved = db.save_links(case_id, &links)?;
    for chain in saved.iter().filter(|l| l.kind == "chain") {
        db.judge_link(chain.id, "dismissed", "")?;
    }
    let again = db.save_links(case_id, &connections::find(&db, case_id)?)?;
    pass("Editors' rulings on links survive a new search", again.is_empty() && db.links(case_id)?.iter().all(|l| l.kind != "chain"))?;

    // 30.
    let befores = memory["before"].as_array().cloned().unwrap_or_default();
    pass(
        "Dates are only ordered when the order is certain",
        !befores.is_empty() && befores.iter().all(|c| connections::before(s(c, "first"), s(c, "second")) == c["expected"].as_bool().unwrap_or(false)),
    )?;

    // 31.
    let all = db.search(s(&holdings, "searchEverything"), None, "everything", &Narrow::default(), 60)?;
    pass(
        "The memory finds parties, facts and sources in one search",
        all.iter().any(|h| h.kind == "party" && h.title.contains("Acme")) && all.iter().any(|h| h.kind == "fact") && all.iter().any(|h| h.kind == "source"),
    )?;

    // 32.
    pass("Facts outside a case about its parties come back into view", db.resurfaced(10)?.iter().any(|(c, f)| c.id == case_id && f.source == other.id))?;

    // 33.
    db.set_confidential(other.id, true)?;
    let acme = db.known("Acme Builders")?.ok_or_else(|| Stop::Error("Acme Builders is not known.".into()))?.id;
    let b = exports::gather(&db, "Acme", &[("party", acme, "")], &ExportOptions::default())?;
    let dredging = s(&holdings, "confidentialSearch");
    let open_only = Narrow { confidential: false, ..Narrow::default() };
    pass(
        "Confidential sources stay out of research and exports unless asked for",
        !db.shareable()?.iter().any(|x| x.id == other.id)
            && db.search(dredging, None, "sources", &open_only, 60)?.is_empty()
            && !db.search(dredging, None, "sources", &Narrow::default(), 60)?.is_empty()
            && b.left_out > 0
            && !b.sources.iter().any(|x| x.id == other.id),
    )?;
    db.set_confidential(other.id, false)?;

    // 34.
    let col = db.add_collection(s(&holdings, "collectionName"))?;
    let fact = db.facts_from(&[tip.id])?.into_iter().next().ok_or_else(|| Stop::Error("The tip has no fact.".into()))?;
    let first_add = db.add_to_collection(col, &[("party", acme), ("fact", fact.id), ("source", other.id)])?;
    let second_add = db.add_to_collection(col, &[("fact", fact.id)])?;
    pass("Collections keep each thing once", first_add == 3 && second_add == 0)?;

    // 35.
    let items = db.items(col)?;
    db.move_item(items[2].id, -2)?;
    db.note_item(items[0].id, s(&holdings, "collectionNote"))?;
    let items = db.items(col)?;
    pass("Collection items reorder and keep notes", items[0].kind == "source" && items[1].note.starts_with("Ask the clerk"))?;

    // 36.
    let things: Vec<(&str, i64, &str)> = items.iter().map(|k| (k.kind.as_str(), k.reference, k.note.as_str())).collect();
    let bundle = exports::gather(&db, s(&holdings, "collectionName"), &things, &ExportOptions::default())?;
    let dossier = exports::dossier(&db, &bundle)?;
    let csv = exports::facts_csv(&bundle);
    serde_json::from_str::<Value>(&exports::json(&db, &bundle)?).map_err(|e| Stop::Error(e.to_string()))?;
    let graph = exports::graph_ml(&bundle)?;
    roxmltree::Document::parse(&graph).map_err(|e| Stop::Error(e.to_string()))?;
    pass(
        "Exports cite numbered sources with exact quotes",
        dossier.contains("[1]") && dossier.contains("Acme Builders donated $25,000") && csv.split('\n').next().unwrap_or("").starts_with("date,subject,relation"),
    )?;

    // 37.
    {
        let pack = temp("rsn-pack-", ".zip");
        exports::write(&db, &bundle, "pack", &pack.0, &ExportOptions::default())?;
        pass("Evidence packs carry their sources and checksums that match", pack_ok(&pack.0)?)?;
    }

    // 38.
    let roe = db.known("Jane Roe")?.ok_or_else(|| Stop::Error("Jane Roe is not known.".into()))?.id;
    let mn = &holdings["mergeName"];
    let walling = db.resolve(s(mn, "name"), s(mn, "kind"), other.id)?;
    db.merge(roe, walling)?;
    let alias = s(mn, "alias");
    pass("Two names merge into one party", db.aliases(roe)?.iter().any(|x| x == alias) && db.actor_by_id(walling)?.is_none())?;

    // 39.
    let back = db.split(roe, alias)?;
    pass(
        "A wrongly merged name splits back off",
        back != roe && db.aliases(back)?.iter().any(|x| x == alias) && !db.aliases(roe)?.iter().any(|x| x == alias),
    )?;

    // Setup before check 40.
    let rf = &holdings["rejectedEditorFact"];
    reject(db.add_editor_fact(s(rf, "subject"), s(rf, "subjectKind"), s(rf, "relation"), s(rf, "other"), s(rf, "otherKind"), s(rf, "date"), &tip, s(rf, "quote")))?;
    let ef = &holdings["editorFact"];
    let mine = db.add_editor_fact(s(ef, "subject"), s(ef, "subjectKind"), s(ef, "relation"), s(ef, "other"), s(ef, "otherKind"), s(ef, "date"), &tip, s(ef, "quote"))?;
    let fe = &holdings["factEdit"];
    db.edit_fact(fact.id, s(fe, "relation"), s(fe, "other"), s(fe, "otherKind"), s(fe, "date"))?;
    let after = db.facts_by_ids(&[fact.id])?.into_iter().next().ok_or_else(|| Stop::Error("The edited fact is gone.".into()))?;

    // 40, 41.
    pass("Editors correct facts, and corrections count as checked", after.relation == "funded" && after.date == "2019-03-15" && after.status == "accepted")?;
    pass("Editors add facts only with a quotation the source contains", mine >= 0)?;

    // 42.
    db.add_watch(s(&holdings, "watch"))?;
    let seen = single(db.watches()?)?;
    pass("A new watch starts with nothing new", db.fresh(&seen)? == 0)?;

    // 43.
    let p = &holdings["permit"];
    db.keep(s(p, "title"), s(p, "url"), s(p, "body"), s(p, "date"))?;
    pass("Watched searches count new sources that match", db.fresh(&single(db.watches()?)?)? == 1)?;

    // 44.
    let ts = &holdings["trialScoreArgs"];
    let score = newsroom::trial::score(s(ts, "model"), &found(&holdings["trialFound"]), ts["seconds"].as_f64().unwrap_or(1.0))?;
    pass("The test story counts facts found and facts invented", score.found == 4 && score.invented == 1 && score.exact_quotes >= 3)?;

    // 45.
    let loaded = newsroom::trial::TrialResult::load(holdings["trialLoadModel"].as_str().unwrap_or("x"), &score.save());
    pass("Test story results are kept", loaded.is_some_and(|r| r.found == 4 && r.invented == 1))?;

    // 46.
    {
        use newsroom::advisor::{estimate, pick};
        let gb = 1i64 << 30;
        let big = pick(24 * gb, 64 * gb, true);
        let cpu = pick(0, 16 * gb, false);
        pass(
            "Model picks fit the PC and differ by tier",
            big.quick.billions < big.balanced.billions
                && big.balanced.billions < big.best.billions
                && big.balanced.billions >= 20.0
                && estimate(big.best) <= 24 * gb
                && cpu.best.billions <= 15.0
                && cpu.quick.billions <= cpu.balanced.billions,
        )?;
    }

    // 46a.
    {
        use newsroom::advisor::{needed, tune, Setup};
        use newsroom::gguf::Gguf;
        let gb = 1i64 << 30;
        let gguf = |architecture: &str, size_label: &str, context_length, layers, embedding, heads, kv_heads| Gguf {
            architecture: architecture.into(),
            name: String::new(),
            size_label: size_label.into(),
            context_length,
            layers,
            embedding,
            heads,
            kv_heads,
            has_pooling: false,
            has_chat_template: true,
            family: String::new(),
            tokenizer: String::new(),
            pretokenizer: String::new(),
        };
        let mistral = gguf("llama", "24B", 131072, 40, 5120, 32, 8);
        let qwen = gguf("qwen3", "8B", 40960, 36, 4096, 32, 8);
        let setup = |context, gpu_layers, pictures| Setup { context, gpu_layers, pictures };
        pass(
            "Settings are recommended for the model and the PC",
            tune(14_300_000_000, Some(&mistral), 900_000_000, true, 24 * gb, 64 * gb) == setup(32768, Some(999), true)
                && tune(14_300_000_000, Some(&mistral), 900_000_000, false, 0, 16 * gb) == setup(4096, None, false)
                && tune(5_400_000_000, Some(&qwen), 0, true, 8 * gb, 32 * gb) == setup(8192, Some(999), false)
                && tune(5_400_000_000, Some(&qwen), 0, false, 0, 32 * gb) == setup(16384, None, false)
                && tune(5_400_000_000, None, 0, true, 24 * gb, 64 * gb) == setup(65536, Some(999), false)
                && needed(1 << 30, None, 8192, 1 << 20) == (1i64 << 30) + (1i64 << 30) / 12 + (700i64 << 20) + (1i64 << 20),
        )?;
    }

    // 47.
    pass(
        "A model tuned for code is pointed out",
        newsroom::advisor::caution("Qwen2.5-Coder-7B-Instruct-Q5_K_M.gguf", None).contains("code") && newsroom::advisor::caution("Qwen3-14B-Q4_K_M.gguf", None).is_empty(),
    )?;

    // Setup before check 48.
    let files = temp("rsn-files-", "");
    std::fs::create_dir_all(&files.0)?;
    let fx = &imports_fx["files"];
    std::fs::write(files.0.join("notes.txt"), s(fx, "notes.txt"))?;
    std::fs::write(files.0.join("tip.eml"), s(fx, "tip.eml"))?;
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(files.0.join("memo.docx"))?);
        zip.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).map_err(|e| Stop::Error(e.to_string()))?;
        zip.write_all(s(&fx["memo.docx"]["zipEntries"], "word/document.xml").as_bytes())?;
        zip.finish().map_err(|e| Stop::Error(e.to_string()))?;
    }
    let folder = [files.0.clone()];
    let first = imports::bring(&db, &folder, true, &imports::NoReaders, quiet, &cancel)?;
    let again = imports::bring(&db, &folder, true, &imports::NoReaders, quiet, &cancel)?;
    let expected = &imports_fx["expected"];

    // 48.
    let mail = first.iter().find(|r| r.path.ends_with(".eml"));
    let mail_article = match mail {
        Some(m) => db.article_by_id(m.source)?,
        None => None,
    };
    pass(
        "Files are brought in once: text, email and Word documents",
        first.iter().filter(|r| r.added).count() == expected["addedFirstTime"].as_u64().unwrap_or(3) as usize
            && again.iter().all(|r| !r.added && r.source > 0)
            && mail_article.is_some_and(|m| m.title.contains(s(expected, "emailTitleContains")) && m.body.contains(s(expected, "emailBodyContains"))),
    )?;

    // 49.
    let mut confidential = true;
    for r in first.iter().filter(|r| r.added) {
        confidential &= db.is_confidential(r.source)?;
    }
    let bond = s(expected, "searchAfterImport");
    pass("Brought-in files are confidential and searchable", confidential && !db.search(bond, None, "sources", &Narrow::default(), 60)?.is_empty())?;

    // 50.
    let zip_path = temp("rsn-backup-", ".zip");
    let about = backup::create(&db, &zip_path.0, quiet, &cancel)?;
    pass("Backups describe and verify themselves", backup::inspect(&zip_path.0)?.sources == about.sources && about.sources > 0)?;

    // 51.
    {
        let restore = temp("rsn-restore-", "");
        std::fs::create_dir_all(&restore.0)?;
        backup::stage(&restore.0, &zip_path.0)?;
        let kept = backup::apply_pending(&restore.0)?;
        let restored = Desk::open(&restore.0)?;
        let ok = !kept.is_empty()
            && restored.articles()?.len() as i32 == about.sources
            && !restored.search(bond, None, "sources", &Narrow::default(), 60)?.is_empty();
        drop(restored);
        pass("A backup restores the whole memory on another PC", ok)?;
    }
    drop(zip_path);
    drop(files);

    // 52-57, then the patterns, the breakers and weighing (sections 3a-3c).
    threads(&db)?;

    // Live modes (checks.md section 4), in this fixed order.
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--pictures") && live_research::pictures(args, root)? {
        return Ok(());
    }
    if has("--records") {
        live_research::records_mode(root)?;
    }
    if has("--open") {
        live_research::open(args)?;
    }
    if has("--sources") || has("--propose") {
        live_research::sources_mode(args, &db)?;
    }
    if has("--research") {
        live_research::research_mode(root)?;
    }
    if has("--online") {
        live_research::online(&db)?;
    }
    if has("--machine") {
        live_models::machine(root)?;
    }
    if has("--embedding") {
        live_models::embedding(&db, root)?;
    }
    if has("--model") {
        live_research::model(args, &db, root)?;
    }
    if has("--trial") {
        live_models::trial(args, root)?;
        return Ok(());
    }
    if has("--advisor") {
        live_models::advisor(args, root)?;
        return Ok(());
    }
    if has("--followup-case") {
        live_research::followup_case(args)?;
    }
    if has("--media") {
        live_models::media(args, root)?;
    }

    // 58.
    drop(db);
    db = Desk::open(root)?;
    pass("Persistent archive", db.cases()?.iter().any(|c| c.status == "Published" && c.notes == "Reviewed copies"))?;
    db.set("projector:old.gguf", "off")?;
    db.set("projector:picked.gguf", "/models/mmproj-picked.gguf")?;
    db.set("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf", "")?;
    db.set("projector:C:\\Users\\ana\\models\\b.gguf", "")?;
    db.set("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "")?;
    db.set("projector-format", "")?;
    drop(db);
    let upgraded = Desk::open(root)?;
    pass(
        "Picture reader settings read the same on every system",
        upgraded.setting_or("projector:old.gguf", "auto")?.is_empty()
            && upgraded.setting("projector:picked.gguf")? == "/models/mmproj-picked.gguf"
            && upgraded.setting("projector:/Users/ana/Library/Application Support/RedStringNews/models/a.gguf")? == "auto"
            && upgraded.setting_or("projector:C:\\Users\\ana\\models\\b.gguf", "auto")?.is_empty()
            && upgraded.setting_or("projector:/home/ana/.local/share/RedStringNews/models/c.gguf", "auto")?.is_empty()
            && upgraded.setting("projector-format")? == "2",
    )?;
    drop(upgraded);
    source_checks::source_checks()?;
    score_checks::score_checks()?;
    store_checks::store_checks()?;
    update_checks::update_checks()?;
    piece_checks::piece_checks()?;
    learning_checks::learning_and_topic_checks()?;
    guide_checks::guide_checks()?;
    Ok(())
}

/// Checks 52-57: the relation tree, wordings, fact details and identifiers (research.md 6), then
/// a check for each pattern with a fixture.
fn threads(db: &Desk) -> Run<()> {
    use newsroom::ontology;
    let relations = ontology::relations();
    let keys: std::collections::HashSet<&str> = relations.iter().map(|r| r.key.as_str()).collect();
    // 52.
    pass(
        "The relation tree keeps every old relation and places the new ones",
        facts::COMMON.iter().all(|k| ontology::get(k).is_some())
            && facts::phrase("paid") == "paid"
            && facts::phrase("works_for") == "works or worked for"
            && facts::family("lobbied") == "money"
            && facts::family("regulates") == "power"
            && facts::family("knew_of") == "warning"
            && relations.len() >= 250
            && ontology::families().len() == 29
            && relations.iter().all(|r| r.parent.is_empty() || keys.contains(r.parent.as_str()))
            && ontology::top("awarded_contract_to") == "favor"
            && ontology::top("paid") == "money"
            && ontology::top("nonsense") == "other"
            && ontology::under("bribed", "money")
            && !ontology::under("paid", "favor")
            && ontology::fine("Organization/Shell Company", "organization") == "organization/shell company"
            && ontology::fine("asset/vessel", "thing") == "asset/vessel"
            && ontology::fine("asset/spaceship", "thing") == "asset"
            && ontology::fine("person/lobbyist", "organization").is_empty()
            && ontology::fine("", "person").is_empty(),
    )?;

    // 53.
    let wordings: [(&str, &str, &str); 13] = [
        ("steered the deal to", "favor", "awarded_contract_to"),
        ("Was told about", "knowledge", "knew_of"),
        ("went to", "movement", "travelled_to"),
        ("went to", "education", "studied_at"),
        ("went to", "", "studied_at"),
        ("has allegedly wired money to", "money", "transferred_to"),
        ("is the brother-in-law of", "kinship", "in_law_of"),
        ("Sits on the board of", "", "board_member_of"),
        ("did something unusual with", "money", "money"),
        ("", "harm", "harm"),
        ("paid", "", "paid"),
        ("awarded_contract_to", "", "awarded_contract_to"),
        ("zzz", "nonsense", "other"),
    ];
    pass("Relations in a source's own words find their place", wordings.iter().all(|w| ontology::map(w.0, w.1) == w.2))?;

    // 54.
    let deal = db.keep(
        "Harbor deal",
        "https://records.example/harbor-deal",
        "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege. Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
        "2021-06-01",
    )?;
    let stored = facts::store(
        db,
        &deal,
        &[
            Found {
                subject_type: "organization/shell company".into(),
                family: "money".into(),
                object_type: "organization/company".into(),
                amount: "$2 million".into(),
                modality: "alleged".into(),
                ..Found::new(
                    "Kestrel Holdings",
                    "organization",
                    "wired money to",
                    "Marlow Dredging",
                    "organization",
                    "2021-05",
                    "Kestrel Holdings, a shell company, wired $2 million to Marlow Dredging in May 2021, prosecutors allege.",
                )
            },
            Found {
                subject_type: "person/official".into(),
                family: "governance".into(),
                until: "2022".into(),
                role: "chair".into(),
                place: "Port Ellis".into(),
                ..Found::new(
                    "Ann Pike",
                    "person",
                    "served as chair of",
                    "Harbor Authority",
                    "organization",
                    "2016",
                    "Ann Pike served as chair of the Harbor Authority from 2016 to 2022 in Port Ellis.",
                )
            },
        ],
    )?;
    let deal_facts = db.facts_from(&[deal.id])?;
    let wire = deal_facts.iter().find(|f| f.subject_name == "Kestrel Holdings");
    let chair = deal_facts.iter().find(|f| f.subject_name == "Ann Pike");
    let ok = match (wire, chair) {
        (Some(wire), Some(chair)) => {
            stored == 2
                && wire.relation == "transferred_to"
                && wire.modality == "alleged"
                && wire.amount == "$2 million"
                && wire.phrase == "wired money to"
                && wire.sentence() == "Kestrel Holdings transferred money to Marlow Dredging (2021-05) [alleged]"
                && chair.relation == "chairs"
                && chair.role == "chair"
                && chair.place == "Port Ellis"
                && chair.until == "2022"
                && chair.date == "2016"
                && chair.modality == "stated"
                && chair.sentence() == "Ann Pike chairs Harbor Authority (2016)"
                && db.fine(wire.subject)? == "organization/shell company"
                && db.fine(wire.object)? == "organization/company"
                && db.fine(chair.subject)? == "person/official"
        }
        _ => false,
    };
    pass("Facts keep how sure the source is, sums, roles, places and end dates", ok)?;
    let wire_id = wire.map_or(0, |f| f.id);

    // 55.
    let minutes = db.keep("Meeting minutes", "https://records.example/no-meeting", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.", "2021-07-01")?;
    facts::store(
        db,
        &minutes,
        &[Found {
            family: "contact".into(),
            modality: "not".into(),
            ..Found::new("Ann Pike", "person", "met", "Kestrel Holdings", "organization", "2021", "Ann Pike did not meet Kestrel Holdings in 2021, the minutes show.")
        }],
    )?;
    let never = db.facts_from(&[minutes.id])?.into_iter().next();
    let usable = connections::usable(db)?;
    pass(
        "Facts that did not happen join nothing",
        never.is_some_and(|n| {
            n.modality == "not"
                && n.relation == "met_with"
                && n.sentence() == "Ann Pike met with Kestrel Holdings (2021) [did not happen]"
                && !usable.iter().any(|f| f.id == n.id)
                && usable.iter().any(|f| f.id == wire_id)
        }),
    )?;

    // 56.
    let text = concat!(
        "Write to Tips@Kestrel-Holdings.com or call +44 20 7946 0958. The US desk is on (212) 555-0187. ",
        "See https://www.kestrel-holdings.com/about and marlowdredging.co.uk. LEI 5493001KJTIIGC8Y1R12; ",
        "IBAN GB82 WEST 1234 5698 7654 32, not GB00 WEST 1234 5698 7654 32. The tanker IMO 9074729, not IMO 1234568. ",
        "EIN 12-3456789, company number 01234567. Payments went to 0x52908400098527886E0F7030069857D2E4169EE7 ",
        "and bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq in 2019."
    );
    let expected = [
        "company number 01234567",
        "crypto wallet 0x52908400098527886e0f7030069857d2e4169ee7",
        "crypto wallet bc1qar0srrr7xfkvy5l643lydnw9re59gtzzwf5mdq",
        "email tips@kestrel-holdings.com",
        "iban GB82WEST12345698765432",
        "lei 5493001KJTIIGC8Y1R12",
        "phone +12125550187",
        "phone +442079460958",
        "tax number 12-3456789",
        "vessel imo 9074729",
        "web domain kestrel-holdings.com",
        "web domain marlowdredging.co.uk",
    ];
    let read: Vec<String> = newsroom::identifiers::read(text).into_iter().map(|m| format!("{} {}", m.kind, m.value)).collect();
    pass("Identifiers are read exactly from text", read == expected)?;

    // 57.
    let body = "Kestrel Holdings (company number 01234567) lists tips@kestrel-holdings.com.";
    let filing = db.keep("Kestrel filing", "https://records.example/kestrel-filing", body, "2021-08-01")?;
    let again = db.keep("Kestrel filing", "https://records.example/kestrel-filing", body, "2021-08-01")?;
    let mentioned: Vec<String> = db.mentions(filing.id)?.into_iter().map(|m| format!("{} {}", m.kind, m.value)).collect();
    let sharing = db.sources_mentioning("email", "tips@kestrel-holdings.com")?;
    db.forget(filing.id)?;
    pass(
        "Sources are scanned for identifiers once",
        again.id == filing.id
            && mentioned == ["company number 01234567", "email tips@kestrel-holdings.com", "web domain kestrel-holdings.com"]
            && sharing == [filing.id]
            && db.sources_mentioning("email", "tips@kestrel-holdings.com")?.is_empty(),
    )?;
    traced()?;
    patterned()?;
    broken()?;
    let berth = weighed(db)?;
    capped()?;
    shaped()?;
    named(db, berth)?;
    packed(db, berth)?;
    refused(db)?;
    exported(db, berth)?;
    asked(db, berth)?;
    harvested(db)?;
    let dock = learnt(db, berth)?;
    told(db, dock)?;
    viewed(db, dock)?;
    quick()
}

/// The fixture names of one folder of `shared/fixtures`, without `.json`, in ordinal order.
fn fixture_names(folder: &str) -> Run<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(shared::root()?.join("fixtures").join(folder))?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".json")).map(str::to_string))
        .collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    Ok(names)
}

/// The context of a pattern fixture (patterns.md 8), without a board.
fn fixture_context(fixture: &Value) -> newsroom::patterns::Context<'static> {
    let facts: Vec<newsroom::memory::Fact> = fixture_facts(fixture).into_iter().filter(|f| f.modality != "not").collect();
    let case_sources = fixture["case"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let titles = newsroom::text::distinct(facts.iter().map(|f| f.source)).into_iter().map(|id| (id, format!("source {id}"))).collect();
    let mut context = connections::context(facts, case_sources, &[], titles, Default::default(), None);
    let fine: std::collections::HashMap<i64, String> = fixture["fine"]
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str().map_or_else(|| v.to_string(), str::to_string)))).collect())
        .unwrap_or_default();
    context.fine = Box::new(move |id| fine.get(&id).cloned().unwrap_or_default());
    context
}

/// Section 3c: predicted ties, brainstormed ideas and learned patterns (learn.md 5).
fn learnt(db: &Desk, berth: i64) -> Run<i64> {
    use newsroom::learn::{self, Act, Idea};
    let mut results = Vec::new();
    for name in fixture_names("predict")? {
        let fixture = shared::fixture_json(&format!("predict/{name}.json"))?;
        let c = fixture_context(&fixture);
        let name_of = |p: i64| c.graph.names.get(&p).cloned().unwrap_or_default();
        let got: Vec<Value> = learn::ties(&c)
            .iter()
            .map(|t| Value::String(format!("{}|{}|{:.3}|{}|{}", name_of(t.a), name_of(t.b), t.score, t.question, t.argument)))
            .collect();
        let got = Value::Array(got);
        let ok = got == fixture["expect"];
        if !ok {
            eprintln!("predict {name}: got {got}");
        }
        results.push((format!("Predict {name}"), ok));
    }
    for name in fixture_names("brainstorm")? {
        let fixture = shared::fixture_json(&format!("brainstorm/{name}.json"))?;
        let c = fixture_context(&fixture);
        let ideas = learn::read(&fixture["answer"].to_string());
        let links: Vec<Value> = learn::links(&ideas, &c)?.iter().map(|l| Value::String(format!("{}|{}|{:.3}", l.signature, l.title, l.score))).collect();
        let steps: Vec<Value> = ideas
            .iter()
            .filter(|i| learn::proof(i, &c).is_none() && !i.question.is_empty())
            .map(|i| Value::String(format!("{}|{}|{}", i.question, i.tool, Desk::follow_up_argument(&i.tool, &i.argument))))
            .collect();
        let got = serde_json::json!({ "ideas": ideas.len(), "links": links, "steps": steps });
        let round = ideas.iter().all(|i| learn::from_json(&learn::to_json(i)).map(|back| learn::to_json(&back) == learn::to_json(i)).unwrap_or(false));
        let ok = got == fixture["expect"] && round && learn::read("[]").is_empty() && learn::read("not json").is_empty() && learn::read("{\"Ideas\": 3}").is_empty();
        if !ok {
            eprintln!("brainstorm {name}: got {got}");
        }
        results.push((format!("Brainstorm {name}"), ok));
    }
    for (name, ok) in &results {
        pass(name, *ok)?;
    }

    // An accepted link becomes a pattern, which finds its twin in another case and not the link itself.
    let Some(link) = db.links(berth)?.into_iter().find(|l| l.pattern == "timing.money-then-favor") else {
        return Err(Stop::Error("Sequence contains no matching element".into()));
    };
    db.judge_link(link.id, "accepted", "")?;
    let learned = db.learned_patterns()?;
    let same = connections::find(db, berth)?.into_iter().filter(|l| l.pattern.starts_with("learned.")).count();
    let gift = db.keep("Dock fund record", "https://records.example/dock-fund", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.", "2020-04-01")?;
    let board = db.keep("Dock board minutes", "https://board.example/minutes-2021", "Ivo Lund chairs the Dock Board. The Dock Board contracted with Gannet Shipping in May 2021.", "2021-06-01")?;
    facts::store_records(
        db,
        &gift,
        &[RecordFact::new("Gannet Shipping", "organization", "donated_to", "Friends of Ivo Lund", "organization", "2020-03", "Gannet Shipping donated $25,000 to Friends of Ivo Lund in March 2020.")],
    )?;
    facts::store_records(
        db,
        &board,
        &[
            RecordFact::new("Ivo Lund", "person", "leads", "Dock Board", "organization", "2018", "Ivo Lund chairs the Dock Board."),
            RecordFact::new("Dock Board", "organization", "contracted_with", "Gannet Shipping", "organization", "2021-05", "The Dock Board contracted with Gannet Shipping in May 2021."),
            RecordFact::new("Ivo Lund", "person", "leads", "Friends of Ivo Lund", "organization", "", "Ivo Lund chairs the Dock Board."),
        ],
    )?;
    let dock = db.save_draft(
        &Draft::new("Dock board", "A shipper gave to a board chair's group.", vec![Claim::new("Donation", gift.id, "Gannet Shipping donated $25,000")], "Was the contract connected?"),
        "fixture",
        std::slice::from_ref(&gift),
    )?;
    db.add_case_sources(dock, &[gift.id])?;
    let twins: Vec<_> = connections::find(db, dock)?.into_iter().filter(|l| l.pattern == "learned.timing-money-then-favor").collect();
    let twice = db.learn(link.id)?;
    db.judge_link(link.id, "new", "")?;
    pass(
        "An accepted link becomes a pattern that finds its twin in another case",
        learned.len() == 1
            && learned[0]["id"].as_str() == Some("learned.timing-money-then-favor")
            && same == 0
            && twice.is_empty()
            && twins.len() == 1
            && twins[0].title == "Like a connection editors accepted: Gannet Shipping donated to Friends of Ivo Lund; Dock Board had a contract with Gannet Shipping"
            && db.learned_patterns()?.is_empty(),
    )?;

    // The ties the graph says are probably there become research steps, once.
    let before: std::collections::HashSet<i64> = db.follow_ups(dock)?.iter().map(|f| f.id).collect();
    let added = db.predict_ties(dock)?;
    let again = db.predict_ties(dock)?;
    let asked: Vec<String> = db.follow_ups(dock)?.into_iter().filter(|f| !before.contains(&f.id)).map(|f| format!("{}|{}|{}", f.tool, f.argument, f.question)).collect();
    pass(
        "Predicted ties become research steps",
        added == 2
            && again == 0
            && asked
                == [
                    "web|Friends of Ivo Lund Dock Board|Is there a tie between Friends of Ivo Lund and Dock Board (2018–2021)? Both are tied to Gannet Shipping and Ivo Lund.",
                    "web|Gannet Shipping Ivo Lund|Is there a tie between Gannet Shipping and Ivo Lund (2018–2021)? Both are tied to Dock Board and Friends of Ivo Lund.",
                ],
    )?;

    // Brainstormed ideas reach the board only when the facts bear them out; the rest are questions.
    let thought = [
        Idea::new(
            "The shipper gave to the chair's group and won a contract.",
            vec![Act::new("Gannet Shipping", "donated to", "Friends of Ivo Lund"), Act::new("Dock Board", "contracted with", "Gannet Shipping")],
            "Did the chair vote on the contract?",
            "documents",
            "Dock Board vote Gannet Shipping",
        ),
        Idea::new("The chair owns part of the shipper.", vec![Act::new("Ivo Lund", "owns", "Gannet Shipping")], "Does Ivo Lund own shares in Gannet Shipping?", "companies", "Gannet Shipping"),
    ];
    let steps = db.add_ideas(dock, &thought)?;
    let steps_again = db.add_ideas(dock, &thought)?;
    let shown: Vec<_> = connections::find(db, dock)?.into_iter().filter(|l| l.pattern == "brainstorm").collect();
    pass(
        "Brainstormed ideas reach the board only when the facts bear them out",
        steps == 1
            && steps_again == 0
            && db.ideas(dock)?.len() == 2
            && shown.len() == 1
            && shown[0].title == "Imagined, then found on the record: The shipper gave to the chair's group and won a contract."
            && shown[0].facts.len() == 2
            && db.follow_ups(dock)?.iter().any(|f| f.question == "Does Ivo Lund own shares in Gannet Shipping?" && f.tool == "companies"),
    )?;
    Ok(dock)
}

/// Section 3c: hypotheses, the sceptic, settle steps and watching (stories.md 8).
fn told(db: &Desk, dock: i64) -> Run<()> {
    use newsroom::stories::{self, Doubt};
    let n = |x: f64| format!("{x:.3}");
    let strings = |xs: Vec<String>| Value::Array(xs.into_iter().map(Value::String).collect());
    let ids = |xs: &[i64]| Value::Array(xs.iter().map(|&x| Value::from(x)).collect());
    let mut results = Vec::new();
    for name in fixture_names("stories")? {
        let fixture = shared::fixture_json(&format!("stories/{name}.json"))?;
        let c = fixture_context(&fixture);
        let facts: std::collections::HashMap<i64, newsroom::memory::Fact> = fixture_facts(&fixture).into_iter().map(|f| (f.id, f)).collect();
        let links: Vec<newsroom::memory::Link> = fixture["links"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .enumerate()
            .map(|(i, l)| newsroom::memory::Link {
                id: i as i64 + 1,
                case: 0,
                kind: s(l, "kind").into(),
                signature: s(l, "signature").into(),
                title: s(l, "title").into(),
                facts: l["facts"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default(),
                score: l["score"].as_f64().unwrap_or(0.0),
                status: "new".into(),
                pattern: s(l, "pattern").into(),
                against: l["against"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
                ..Default::default()
            })
            .collect();
        let hypotheses: Vec<Value> = stories::build(&links, &facts, &c)
            .iter()
            .map(|h| {
                serde_json::json!({
                    "key": h.key,
                    "account": h.account,
                    "score": n(h.score),
                    "cast": strings(h.cast.iter().map(|m| format!("{}|{}|{}", m.name, m.kind, m.links)).collect()),
                    "links": strings(h.links.iter().map(|l| l.signature.clone()).collect()),
                    "timeline": ids(&h.timeline.iter().map(|f| f.id).collect::<Vec<_>>()),
                    "money": ids(&h.money),
                    "motive": ids(&h.motive),
                    "means": ids(&h.means),
                    "opportunity": ids(&h.opportunity),
                    "innocent": strings(h.innocent.clone()),
                    "rival": strings(h.rival.clone()),
                    "matrix": strings(h.matrix.iter().map(|r| format!("{}|{}|{}|{}", r.fact, r.guilty, r.innocent, r.rival)).collect()),
                    "settle": strings(h.settle.iter().map(|st| format!("{}|{}|{}|{}", st.link, st.question, st.tool, Desk::follow_up_argument(&st.tool, &st.argument))).collect()),
                })
            })
            .collect();
        let doubts = strings(stories::doubts(&fixture["sceptic"].to_string()).iter().map(|d| format!("{}|{}|{}|{}", d.text, d.question, d.tool, d.argument)).collect());
        let got = serde_json::json!({ "hypotheses": hypotheses, "doubts": doubts });
        let ok = got == fixture["expect"] && stories::doubts("[]").is_empty() && stories::doubts("not json").is_empty() && stories::doubts("{\"Doubts\": {}}").is_empty();
        if !ok {
            eprintln!("stories {name}: got {got}");
        }
        results.push((format!("Story {name}"), ok));
    }
    for (name, ok) in &results {
        pass(name, *ok)?;
    }

    db.save_links(dock, &connections::find(db, dock)?)?;
    let hypotheses = db.hypotheses(dock)?;
    let Some(first) = hypotheses.first() else { return pass("Connections that share parties and fit in time become hypotheses", false) };
    pass(
        "Connections that share parties and fit in time become hypotheses",
        hypotheses.len() == 1
            && n(first.score) == "1.772"
            && first.links.len() == 6
            && first.account
                == "Friends of Ivo Lund and Dock Board: 6 connections, 2018–2021. Strongest: Gannet Shipping donated to Friends of Ivo Lund (2020-03), then Dock Board had a contract with Gannet Shipping (2021-05)"
            && stories::brief(first, &Default::default()).starts_with(&format!("Account: {}\nFacts:\n- ", first.account)),
    )?;

    let key = first.key.clone();
    db.watch_hypothesis(dock, &key)?;
    let quiet = db.rewatch(dock)?;
    let mut weakest = &first.links[0];
    for l in &first.links {
        if l.score < weakest.score {
            weakest = l;
        }
    }
    db.judge_link(weakest.id, "dismissed", "")?;
    let weaker = db.rewatch(dock)?;
    db.judge_link(weakest.id, "new", "")?;
    let stronger = db.rewatch(dock)?;
    db.unwatch_hypothesis(dock, &key)?;
    pass(
        "A watched hypothesis says when it grows stronger or weaker",
        quiet.is_empty()
            && weaker.len() == 1
            && weaker[0].key == key
            && weaker[0].change == "weaker"
            && n(weaker[0].before) == "1.772"
            && n(weaker[0].after) == "1.662"
            && stronger.len() == 1
            && stronger[0].change == "stronger"
            && stronger[0].after == weaker[0].before
            && db.rewatch(dock)?.is_empty(),
    )?;

    let facts_before = db.all_facts()?.len();
    let doubts = [
        Doubt::new("The contract may have been the lowest bid.", "Was Gannet Shipping the lowest bid for the Dock Board contract?", "documents", "Dock Board Gannet Shipping bids"),
        Doubt::new("Ivo Lund may have stood aside.", "Did Ivo Lund vote on the Gannet Shipping contract?", "government", "Ivo Lund Dock Board vote 2021"),
    ];
    let doubted = db.add_doubts(dock, &key, &doubts)?;
    let again = db.add_doubts(dock, &key, &doubts)?;
    pass(
        "The sceptic's doubts become research steps, never facts",
        doubted == 2 && again == 0 && db.doubted(dock, &key)? && !db.doubted(dock, "h:0")? && db.all_facts()?.len() == facts_before,
    )?;

    let settled = db.add_settle(dock, &key)?;
    let steps: Vec<_> = db.follow_ups(dock)?.into_iter().filter(|f| f.link != 0).collect();
    pass(
        "Every hypothesis says what would settle it",
        settled == 6
            && steps.len() == 6
            && steps[5].tool == "companies"
            && steps[5].argument == "Friends of Ivo Lund"
            && steps[0].question == "Ask Dock Board whether the money from Gannet Shipping was known when the decision on Gannet Shipping was taken."
            && steps.iter().all(|f| first.links.iter().any(|l| l.id == f.link))
            && db.add_settle(dock, &key)? == 0
            && db.add_settle(dock, "h:0")? == 0,
    )
}

/// Section 3c: layers, filters and why not (board.md 5).
fn viewed(db: &Desk, dock: i64) -> Run<()> {
    use newsroom::breakers::{Evidence, Source};
    use newsroom::views::{self, LinkFilter};
    use std::collections::HashMap;
    let mut results = Vec::new();
    for name in fixture_names("whynot")? {
        let fixture = shared::fixture_json(&format!("whynot/{name}.json"))?;
        let mut c = fixture_context(&fixture);
        let all = fixture_facts(&fixture);
        let sources: HashMap<i64, Source> = fixture["sources"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|n| {
                let id = n["id"].as_i64().unwrap_or(0);
                (id, Source { id, title: s(n, "title").into(), url: s(n, "url").into(), date: s(n, "date").into(), confidential: n["confidential"].as_bool().unwrap_or(false) })
            })
            .collect();
        let fine: HashMap<i64, String> = fixture["fine"]
            .as_object()
            .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str().map_or_else(|| v.to_string(), str::to_string)))).collect())
            .unwrap_or_default();
        c.evidence = Some(Evidence::new(all, sources, move |id| fine.get(&id).cloned().unwrap_or_default(), Vec::new()));
        // The first party of that name, in the order the graph met them; 0 when none.
        let id = |party: &str| {
            c.graph
                .facts
                .iter()
                .flat_map(|f| if f.object != 0 { vec![f.subject, f.object] } else { vec![f.subject] })
                .find(|p| c.graph.names[p] == party)
                .unwrap_or(0)
        };
        let mut got = Vec::new();
        for ask in fixture["ask"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
            let paths = views::why_not(&c, id(ask[0].as_str().unwrap_or("")), id(ask[1].as_str().unwrap_or("")))?;
            got.push(Value::Array(
                paths
                    .iter()
                    .map(|p| {
                        let facts = p.facts.iter().map(i64::to_string).collect::<Vec<_>>().join("-");
                        Value::String(format!("{facts}|{:.3}|{}", p.confidence, p.lines.join(" / ")))
                    })
                    .collect(),
            ));
        }
        let got = Value::Array(got);
        let ok = got == fixture["expect"];
        if !ok {
            eprintln!("whynot {name}: got {got}");
        }
        results.push((format!("Why not {name}"), ok));
    }
    for (name, ok) in &results {
        pass(name, *ok)?;
    }

    let fact = |relation: &str| newsroom::memory::Fact {
        id: 0,
        subject: 1,
        subject_name: "A".into(),
        subject_kind: "organization".into(),
        relation: relation.into(),
        object: 2,
        object_name: "B".into(),
        object_kind: "organization".into(),
        value: String::new(),
        date: String::new(),
        source: 1,
        quote: "q".into(),
        status: "found".into(),
        origin: "model".into(),
        modality: "stated".into(),
        phrase: String::new(),
        amount: String::new(),
        role: String::new(),
        place: String::new(),
        until: String::new(),
    };
    let layers = views::layers()?;
    let of = |relation: &str| views::layer_of(relation).map(|l| l.id.as_str());
    pass(
        "Strings take the colour of their layer and the weight of their confidence",
        layers.len() == 6
            && newsroom::ontology::families().iter().all(|f| layers.iter().filter(|l| l.families.iter().any(|x| x == f)).count() == 1)
            && of("paid")? == "money"
            && of("awarded_contract_to")? == "power"
            && of("related_to")? == "people"
            && of("knew_of")? == "knowledge"
            && of("located_in")? == "place"
            && of("works_for")? == "work"
            && of("nonsense")? == "work"
            && views::layer_of_facts(&[fact("works_for"), fact("paid"), fact("paid")])?.id == "money"
            && views::layer_of_facts(&[fact("works_for"), fact("paid")])?.id == "work"
            && views::width(0.0) == 1.2
            && views::width(0.5) == 2.4
            && views::width(1.0) == 3.6
            && views::width(2.0) == 3.6,
    )?;

    let links = db.all_links(dock)?;
    let ids = newsroom::text::distinct(links.iter().flat_map(|l| l.facts.iter().copied()));
    let facts: HashMap<i64, newsroom::memory::Fact> = db.facts_by_ids(&ids)?.into_iter().map(|f| (f.id, f)).collect();
    let Some(ivo) = db.known("Ivo Lund")? else { return pass("Filters show only the links an editor asks for", false) };
    let weakly = |f: LinkFilter| LinkFilter { weak: true, ..f };
    let shown = LinkFilter::default().apply(&links, &facts)?;
    let weak = weakly(LinkFilter::default()).apply(&links, &facts)?;
    let money = weakly(LinkFilter { layer: "money".into(), ..Default::default() }).apply(&links, &facts)?;
    let party = weakly(LinkFilter { party: ivo.id, ..Default::default() }).apply(&links, &facts)?;
    let years = weakly(LinkFilter { from: 2021, to: 2021, ..Default::default() }).apply(&links, &facts)?;
    let sure = weakly(LinkFilter { confidence: 0.8, ..Default::default() }).apply(&links, &facts)?;
    let pattern = weakly(LinkFilter { pattern: "brainstorm".into(), ..Default::default() }).apply(&links, &facts)?;
    let Some(first) = shown.first() else { return pass("Filters show only the links an editor asks for", false) };
    db.judge_link(first.id, "dismissed", "")?;
    let after = LinkFilter::default().apply(&db.all_links(dock)?, &facts)?;
    let dismissed = LinkFilter { dismissed: true, ..Default::default() }.apply(&db.all_links(dock)?, &facts)?;
    db.judge_link(first.id, "new", "")?;
    pass(
        "Filters show only the links an editor asks for",
        links.len() == 6
            && shown.len() == 1
            && weak.len() == 6
            && money.len() == 3
            && party.len() == 2
            && years.len() == 4
            && sure.len() == 5
            && pattern.len() == 1
            && after.is_empty()
            && dismissed.len() == 1
            && dismissed[0].id == first.id,
    )?;

    let before = db.all_facts()?.len();
    let sample = newsroom::sample::load(db)?;
    let sample_links = db.all_links(sample)?;
    let sample_stories = db.hypotheses(sample)?;
    let sample_facts = db.all_facts()?.len() as i64 - before as i64;
    newsroom::sample::remove(db)?;
    let gone = !db.cases()?.iter().any(|x| x.model == newsroom::sample::MODEL) && db.all_links(sample)?.is_empty() && db.all_facts()?.len() == before;
    pass(
        "The sample case shows its connections, and leaves nothing behind",
        sample_facts == 8
            && sample_links.len() == 13
            && sample_links[0].title == "Northbrook Water Authority is in 6 record lines but barely in the reporting"
            && sample_stories.len() == 1
            && sample_stories[0].links.len() == 13
            && gone,
    )
}

/// The facts of a pattern or breaker fixture (patterns.md 8, breakers.md 5), all of them.
fn fixture_facts(fixture: &Value) -> Vec<newsroom::memory::Fact> {
    let num = |n: &Value, key: &str| n[key].as_i64().unwrap_or(0);
    let or = |v: &str, fallback: &str| if v.is_empty() { fallback.to_string() } else { v.to_string() };
    fixture["facts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .map(|n| newsroom::memory::Fact {
            id: num(n, "id"),
            subject: num(n, "subject"),
            subject_name: s(n, "subjectName").into(),
            subject_kind: s(n, "subjectKind").into(),
            relation: s(n, "relation").into(),
            object: num(n, "object"),
            object_name: s(n, "objectName").into(),
            object_kind: s(n, "objectKind").into(),
            value: s(n, "value").into(),
            date: s(n, "date").into(),
            source: num(n, "source"),
            quote: s(n, "quote").into(),
            status: or(s(n, "status"), "proposed"),
            origin: "model".into(),
            modality: or(s(n, "modality"), "stated"),
            phrase: String::new(),
            amount: s(n, "amount").into(),
            role: s(n, "role").into(),
            place: s(n, "place").into(),
            until: s(n, "until").into(),
        })
        .collect()
}

/// Section 3b: every breaker writes exactly the lines its fixture expects (breakers.md 5).
fn broken() -> Run<()> {
    for b in newsroom::breakers::all()? {
        broke(b, &shared::fixture_json(&format!("breakers/{}.json", b.id))?)?;
    }
    for pack in newsroom::packs::builtin()? {
        for b in &pack.breakers {
            let Some(bytes) = pack.files.get(&format!("fixtures/breakers/{}.json", b.id)) else {
                return Err(Stop::Error(format!("Missing fixture for breaker {}", b.id)));
            };
            broke(b, &serde_json::from_slice(bytes).map_err(|e| Stop::Error(e.to_string()))?)?;
        }
    }
    Ok(())
}

/// One breaker on its fixture (breakers.md 7).
fn broke(b: &newsroom::breakers::Breaker, fixture: &Value) -> Run<()> {
    use newsroom::breakers::{self, Evidence, Ruling, Source};
    use newsroom::memory::Link;
    use std::collections::{HashMap, HashSet};
    let strings = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default() };
    let longs = |v: &Value| -> Vec<i64> { v.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default() };
    let all = fixture_facts(fixture);
    let usable: Vec<_> = all.iter().filter(|f| f.modality != "not").cloned().collect();
    let case_sources: HashSet<i64> = longs(&fixture["case"]).into_iter().collect();
    let titles = newsroom::text::distinct(all.iter().map(|f| f.source)).into_iter().map(|id| (id, format!("source {id}"))).collect();
    let mut context = connections::context(usable, case_sources, &[], titles, Default::default(), None);
    let sources: HashMap<i64, Source> = fixture["sources"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .map(|n| {
            let id = n["id"].as_i64().unwrap_or(0);
            (id, Source { id, title: s(n, "title").into(), url: s(n, "url").into(), date: s(n, "date").into(), confidential: n["confidential"].as_bool().unwrap_or(false) })
        })
        .collect();
    let fine: HashMap<i64, String> = fixture["fine"]
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str().unwrap_or("").to_string()))).collect())
        .unwrap_or_default();
    let rulings: Vec<Ruling> = fixture["rulings"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .map(|n| Ruling { pattern: s(n, "pattern").into(), status: s(n, "status").into(), reason: s(n, "reason").into(), facts: longs(&n["facts"]), against: strings(&n["against"]) })
        .collect();
    let fine_too = fine.clone();
    context.fine = Box::new(move |id| fine_too.get(&id).cloned().unwrap_or_default());
    let evidence = Evidence::new(all, sources, move |id| fine.get(&id).cloned().unwrap_or_default(), rulings);
    let links = fixture["links"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let expect = fixture["expect"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut ok = links.len() == expect.len();
    for (i, (l, want)) in links.iter().zip(expect).enumerate() {
        if !ok {
            break;
        }
        let ids = longs(&l["facts"]);
        let link = Link { kind: s(l, "kind").into(), signature: format!("fixture:{i}"), facts: ids.clone(), score: 1.0, status: "new".into(), pattern: s(l, "pattern").into(), ..Link::default() };
        let Some(facts) = ids.iter().map(|id| evidence.by_id.get(id)).collect::<Option<Vec<_>>>() else {
            return Err(Stop::Error(format!("The fixture for {} names a fact it does not have", b.id)));
        };
        let lines = breakers::lines(b, &link, &facts, &context, &evidence)?;
        ok = lines == strings(want);
        if !ok {
            eprintln!("{} link {i}: got [{}]", b.id, lines.join(" | "));
        }
    }
    pass(&format!("Breaker {}", b.id), ok)
}

/// Section 3c: at most 60 links show, shared out across the sets (patterns.md 1).
fn capped() -> Run<()> {
    use newsroom::memory::Link;
    let mut sets: Vec<Vec<Link>> = (0..24)
        .map(|i| (0..5).map(|j| Link { kind: "timing".into(), signature: format!("s{i}:{j}"), score: 1.0, status: "new".into(), ..Link::default() }).collect())
        .collect();
    sets[1].truncate(1);
    let kept = connections::capped(sets);
    let expected: Vec<String> = (0..24).flat_map(|i| (0..if i == 1 { 1 } else if i <= 13 { 3 } else { 2 }).map(move |j| format!("s{i}:{j}"))).collect();
    pass("No more than 60 links show, shared out across the sets", kept.len() == 60 && kept.iter().map(|l| l.signature.clone()).collect::<Vec<_>>() == expected)
}

/// Section 3c: links on a desk carry strength, confidence, for and against; dismissal reasons
/// are learned.
fn weighed(db: &Desk) -> Run<i64> {
    use newsroom::memory::Link;
    let grant = db.keep("Port grant record", "https://records.example/port-grant", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.", "2021-05-01")?;
    let minutes = db.keep(
        "Port council minutes",
        "https://council.example/minutes-2022",
        "Orrin Marsh chairs the Port Council. The Port Council awarded Tern Logistics a berth contract in January 2022. Orrin Marsh leads Friends of Orrin Marsh.",
        "2022-02-01",
    )?;
    let column = db.keep("Dock talk", "https://news.example/opinion/dock-talk", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.", "2022-03-01")?;
    facts::store_records(
        db,
        &grant,
        &[RecordFact::new("Tern Logistics", "organization", "donated_to", "Friends of Orrin Marsh", "organization", "2021-04", "Tern Logistics donated $40,000 to Friends of Orrin Marsh in April 2021.")],
    )?;
    facts::store_records(
        db,
        &minutes,
        &[
            RecordFact::new("Orrin Marsh", "person", "leads", "Port Council", "organization", "2019", "Orrin Marsh chairs the Port Council."),
            RecordFact::new("Port Council", "organization", "contracted_with", "Tern Logistics", "organization", "2022-01", "The Port Council awarded Tern Logistics a berth contract in January 2022."),
            RecordFact::new("Orrin Marsh", "person", "leads", "Friends of Orrin Marsh", "organization", "", "Orrin Marsh leads Friends of Orrin Marsh."),
        ],
    )?;
    facts::store_records(
        db,
        &column,
        &[RecordFact::new("Tern Logistics", "organization", "donated_to", "Friends of Orrin Marsh", "organization", "2021-04", "Tern Logistics donated to Friends of Orrin Marsh in April 2021, and look what happened.")],
    )?;
    let draft = Draft::new("Port berth", "A shipper gave to a council chair's group.", vec![Claim::new("Donation", grant.id, "Tern Logistics donated $40,000")], "Was the berth connected?");
    let id = db.save_draft(&draft, "fixture", std::slice::from_ref(&grant))?;
    db.add_case_sources(id, &[grant.id])?;
    db.add_figure(id, "Tern Logistics", "organization", "Donor")?;
    db.add_figure(id, "Orrin Marsh", "person", "Chair")?;
    let timed = |links: &[Link], source: i64| -> Run<Option<Link>> {
        for l in links {
            if l.pattern == "timing.money-then-favor" && db.facts_by_ids(&l.facts)?.iter().any(|f| f.source == source && f.relation == "donated_to") {
                return Ok(Some(l.clone()));
            }
        }
        Ok(None)
    };
    let found = connections::find(db, id)?;
    let plain = timed(&found, grant.id)?;
    let opinion = timed(&found, column.id)?;
    db.save_links(id, &found)?;
    let stored = timed(&db.links(id)?, grant.id)?;
    let lines = |s: &str| s.split('\n').map(str::to_string).collect::<Vec<_>>();
    let ok = match (&plain, &opinion, &stored) {
        (Some(plain), Some(opinion), Some(stored)) => {
            plain.strength > 0.0
                && plain.strength <= 1.0
                && plain.confidence > opinion.confidence
                && plain.confidence < 1.0
                && lines(&plain.support).iter().any(|l| l == "2 independent sources")
                && lines(&plain.support).iter().any(|l| l.ends_with(": also in 1 other source"))
                && lines(&opinion.against).iter().any(|l| l == "src.opinion\tDock talk is opinion, not reporting.")
                && !plain.against.contains("src.opinion")
                && stored.confidence == plain.confidence
                && stored.support == plain.support
                && stored.against == plain.against
                && stored.strength == plain.strength
        }
        _ => false,
    };
    pass("Links carry strength, confidence and the case for and against them", ok)?;
    let (Some(plain), Some(stored)) = (plain, stored) else { return Err(Stop::Check("Links carry strength, confidence and the case for and against them".into())) };
    let Some(dismissed) = timed(&db.links(id)?, column.id)? else { return Err(Stop::Error("Object reference not set to an instance of an object.".into())) };
    db.judge_link(dismissed.id, "dismissed", "identity")?;
    let again = timed(&connections::find(db, id)?, grant.id)?;
    db.judge_link(stored.id, "dismissed", "not a reason")?;
    let unknown_reason = db.link_by_id(stored.id)?.map(|l| l.reason).unwrap_or_default();
    db.judge_link(stored.id, "new", "")?;
    let reason_of = |id: i64| -> Run<String> { Ok(db.link_by_id(id)?.map(|l| l.reason).unwrap_or_default()) };
    pass(
        "Editors' reasons for dismissing teach the finder",
        reason_of(dismissed.id)? == "identity"
            && unknown_reason.is_empty()
            && reason_of(stored.id)?.is_empty()
            && again.is_some_and(|again| {
                again.confidence < plain.confidence
                    && lines(&again.against).iter().any(|l| l == "ruling.reason\tAn editor dismissed a link between Tern Logistics and Friends of Orrin Marsh and Port Council: Same name, different party.")
                    && lines(&again.against).iter().any(|l| l == "ruling.record\tEditors dismissed 1 of 1 links like this")
            }),
    )?;
    Ok(id)
}

/// Section 3c: a shape nobody wrote a pattern for is found among ordinary facts (generate.md 1).
fn shaped() -> Run<()> {
    use newsroom::patterns;
    let fixture = shared::fixture_json("patterns/shape.unusual.json")?;
    let facts = fixture_facts(&fixture);
    let case_sources = fixture["case"].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let titles = newsroom::text::distinct(facts.iter().map(|f| f.source)).into_iter().map(|id| (id, format!("source {id}"))).collect();
    let library = patterns::sets()?;
    let context = connections::context(facts, case_sources, &[], titles, Default::default(), None);
    let sets = connections::run_sets(library.iter(), &context)?;
    let shapes = &sets[sets.len() - 1];
    let planted = [1i64, 2, 3];
    let last = &library[library.len() - 1];
    pass(
        "An unusual shape is found without a pattern for it",
        last.patterns.len() == 1
            && last.patterns[0].operator == "shape"
            && !shapes.is_empty()
            && {
                let mut ids = shapes[0].facts.clone();
                ids.sort_unstable();
                ids == planted
            }
            && sets[..sets.len() - 1].iter().all(|s| s.iter().all(|l| !planted.iter().all(|id| l.facts.contains(id)))),
    )
}

/// Section 3c: an editor names a link's shape, and the library runs it first (generate.md 3).
fn named(db: &Desk, berth: i64) -> Run<()> {
    let Some(link) = db.links(berth)?.into_iter().find(|l| l.pattern == "timing.money-then-favor") else {
        return Err(Stop::Error("Sequence contains no matching element".into()));
    };
    let id = db.name_pattern(link.id, "Berth for {donations}!")?;
    let taken = db.name_pattern(link.id, "berth for donations")?;
    let empty = db.name_pattern(link.id, " !! ")?;
    let found = connections::find(db, berth)?;
    let sorted = |v: &[i64]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v
    };
    pass(
        "An editor names a shape, and the library runs it first",
        id == "named.berth-for-donations"
            && taken.is_empty()
            && empty.is_empty()
            && db.named_patterns()?.len() == 1
            && found.first().is_some_and(|first| {
                first.pattern == id
                    && first.kind == "chain"
                    && sorted(&first.facts) == sorted(&link.facts)
                    && first.title.starts_with("Berth for donations!: Tern Logistics donated to Friends of Orrin Marsh; Port Council had a contract with Tern Logistics")
            })
            && found.iter().filter(|l| l.pattern == id).count() == 2,
    )
}

/// A sample pack of `shared/fixtures/packs`, written out to a new `rsn-domain-pack-<guid>` folder
/// as an editor would have it (checks.md 3c).
fn sample_pack(name: &str) -> Run<Temp> {
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                std::fs::copy(entry.path(), &target)?;
            }
        }
        Ok(())
    }
    let folder = temp("rsn-domain-pack-", "");
    copy(&shared::root()?.join("fixtures").join("packs").join(name), &folder.0)?;
    Ok(folder)
}

/// Section 3c: a pack written as data alone, once imported, finds its cases; removed, it stops
/// (packs.md 6).
fn packed(db: &Desk, berth: i64) -> Run<()> {
    let folder = sample_pack("harbour")?;
    let pack = db.import_pack(&folder.0)?;
    drop(folder);
    let copy = db.root().join("packs").join("harbour");
    let copied = copy.join("pack.json").is_file()
        && copy.join("patterns.json").is_file()
        && copy.join("fixtures").join("patterns").join("harbour.donor-contractor.json").is_file()
        && !copy.join("notes.txt.json").exists();
    let imported = db.imported_packs()?;
    let found: Vec<_> = connections::find(db, berth)?.into_iter().filter(|l| l.pattern == "harbour.donor-contractor").collect();
    db.remove_pack("harbour")?;
    let after = connections::find(db, berth)?;
    pass(
        "A domain pack written as data alone finds its cases",
        pack.id == "harbour"
            && copied
            && imported.len() == 1
            && imported[0].author == "Harbour Desk"
            && imported[0].version == "2"
            && found.len() == 2
            && found.iter().all(|l| l.title == "Tern Logistics gave to Friends of Orrin Marsh (2021-04), then won a contract from Port Council (2022-01)")
            && after.iter().all(|l| l.pattern != "harbour.donor-contractor")
            && !copy.exists()
            && db.imported_packs()?.is_empty(),
    )
}

/// Section 3c: a pack that names code, a path or another's ids is refused whole (packs.md 3).
fn refused(db: &Desk) -> Run<()> {
    let builtin = newsroom::packs::builtin()?;
    let own = temp("rsn-domain-pack-", "");
    for (name, bytes) in &builtin[0].files {
        let file = name.split('/').fold(own.0.clone(), |p, part| p.join(part));
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&file, bytes)?;
    }
    let folders = [sample_pack("bad-reserved")?, sample_pack("bad-code")?, sample_pack("bad-path")?, sample_pack("bad-prefix")?, own];
    let mut refused = 0;
    for folder in &folders {
        match db.import_pack(&folder.0) {
            Ok(_) => {}
            Err(e) if e.is_rejection() => refused += 1,
            Err(e) => return Err(e.into()),
        }
    }
    drop(folders);
    pass(
        "A pack that would run code or break a rule is refused",
        refused == 5
            && db.imported_packs()?.is_empty()
            && !db.root().join("packs").join("bad-code").exists()
            && builtin.iter().map(|p| p.id.as_str()).collect::<Vec<_>>() == ["shells", "public-contracts", "campaign-money", "lobbying-and-influence", "charities-and-nonprofits", "markets", "buyouts", "digital-currency", "sanctions-and-trade", "tech-infrastructure", "data-and-surveillance", "energy-and-utilities", "pollution-and-permits", "land-and-housing", "farming-and-food", "drugs-and-devices", "health-billing", "work-and-supply-chains", "policing-and-courts", "schools-and-universities", "media-and-influence"],
    )
}

/// Section 3c: the newsroom's named patterns leave as a pack and come back in (packs.md 7).
fn exported(db: &Desk, berth: i64) -> Run<()> {
    let folder = temp("rsn-domain-pack-", "");
    let pack = db.export_pack(&folder.0, "port-desk", "Port desk", "Port Desk", "Shapes our editors named.")?;
    let imported = db.import_pack(&folder.0)?;
    drop(folder);
    let found = connections::find(db, berth)?;
    db.remove_pack("port-desk")?;
    pass(
        "The newsroom's named patterns travel as a pack",
        pack.sets.len() == 1
            && pack.sets[0].patterns.len() == 1
            && pack.sets[0].patterns[0].id == "port-desk.berth-for-donations"
            && pack.sources == ["Patterns named by the editors of Port Desk"]
            && imported.author == "Port Desk"
            && found.iter().filter(|l| l.pattern == "port-desk.berth-for-donations").count() == 2,
    )
}

/// Section 3c: lenses cross every domain; a case's questions become its research steps
/// (packs.md 5).
fn asked(db: &Desk, berth: i64) -> Run<()> {
    use newsroom::lenses;
    let builtin = newsroom::packs::builtin()?;
    let all_lenses: Vec<_> = lenses::all()?.iter().chain(builtin.iter().flat_map(|p| p.lenses.iter())).cloned().collect();
    let all_domains: Vec<_> = lenses::domains()?.iter().chain(builtin.iter().flat_map(|p| p.domains.iter())).cloned().collect();
    let crossing = lenses::crossing(&all_lenses, &all_domains);
    let added = db.ask_lenses(berth)?;
    let again = db.ask_lenses(berth)?;
    let asked: Vec<String> = db.follow_ups(berth)?.into_iter().filter(|f| f.link == 0).map(|f| format!("{}|{}|{}", f.tool, f.argument, f.question)).collect();
    let want = [
        "companies|Tern Logistics|Who really owns Tern Logistics?",
        "filings|Friends of Orrin Marsh beneficial owner|Who controls Friends of Orrin Marsh behind its nonprofits and charities structure?",
        "donations|Tern Logistics|Whom has Tern Logistics given political money to?",
        "web|Friends of Orrin Marsh registered address|Which other nonprofits and charities share Friends of Orrin Marsh's owners, address or agent?",
        "ties|Tern Logistics|Who are Tern Logistics' documented partners, relatives and boards?",
        "documents|Friends of Orrin Marsh accounts|Where did the money in Friends of Orrin Marsh come from, and where did it go?",
        "spending|Tern Logistics|What public money has Tern Logistics received?",
        "web|Friends of Orrin Marsh foreign investor|Is there foreign money behind Friends of Orrin Marsh?",
    ];
    if asked != want || crossing != 12942 {
        eprintln!("crossing {crossing}, added {added}, again {again}\n{}", asked.join("\n"));
    }
    pass("Lenses cross every domain, and a case's questions become research steps", crossing == 12942 && added == 8 && again == 0 && asked == want)
}

/// Section 3c: harvested schemes (harvest.md 9).
fn harvested(db: &Desk) -> Run<()> {
    use newsroom::harvest;
    use newsroom::memory::Fact;
    use std::collections::{HashMap, HashSet};
    let folder = shared::root()?.join("fixtures").join("harvest");
    let mut names: Vec<String> = std::fs::read_dir(&folder)?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".json")).map(str::to_string))
        .collect();
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let mut sources: Vec<Article> = Vec::new();
    let mut results = Vec::new();
    for name in &names {
        let fixture = shared::fixture_json(&format!("harvest/{name}.json"))?;
        let t = harvest::read(&fixture["answer"].to_string());
        let written = t.as_ref().map(harvest::to_json);
        let got: Value = match &written {
            Some(w) => serde_json::from_str(w).map_err(|e| Stop::Error(e.to_string()))?,
            None => Value::Null,
        };
        let round = match &written {
            Some(w) => harvest::from_json(w).map(|back| harvest::to_json(&back) == *w).unwrap_or(false),
            None => true,
        };
        let ok = got == fixture["expect"] && round;
        if !ok {
            eprintln!("harvest {name}: got {}", written.as_deref().unwrap_or("null"));
        }
        results.push((name.clone(), ok));
        let a = db.keep(s(&fixture, "title"), s(&fixture, "url"), s(&fixture, "text"), s(&fixture, "date"))?;
        db.add_harvest(a.id, t.as_ref())?;
        sources.push(a);
    }
    for (name, ok) in &results {
        pass(&format!("Harvest {name}"), *ok)?;
    }

    // Templates of one shape merge, count their cases and keep where each came from.
    let library = db.harvest_library()?;
    let mut all_harvested = true;
    for a in &sources {
        all_harvested &= db.harvested(a.id)?;
    }
    pass(
        "Harvested templates of one shape merge and count their cases",
        db.harvests()?.len() == 4
            && all_harvested
            && library.len() == 3
            && library.first().is_some_and(|first| {
                first.id == "harvest.kickbacks-for-county-paving-contracts"
                    && first.count() == 2
                    && sources.len() >= 2
                    && first.sources == [sources[0].id, sources[1].id]
                    && first.outcomes.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(",") == "convicted=1,pleaded=1"
                    && first.flags.len() == 3
                    && first.caught.len() == 2
            })
            && library.iter().map(|s| s.id.as_str()).collect::<Vec<_>>()
                == ["harvest.kickbacks-for-county-paving-contracts", "harvest.hidden-ownership-of-a-supplier-by-a-purchasing-official", "harvest.straw-donors-reimbursed-by-an-employer"],
    )?;

    // A harvested scheme finds its twin in a new case, and not the same acts in the other order.
    let set = harvest::set(&library)?;
    let twin = |award: &str, paid: &str| -> Run<Option<newsroom::memory::Link>> {
        let fact = |id: i64, s: i64, sn: &str, sk: &str, relation: &str, o: i64, on: &str, ok: &str, date: &str, source: i64| Fact {
            id,
            subject: s,
            subject_name: sn.into(),
            subject_kind: sk.into(),
            relation: relation.into(),
            object: o,
            object_name: on.into(),
            object_kind: ok.into(),
            value: String::new(),
            date: date.into(),
            source,
            quote: "q".into(),
            status: "found".into(),
            origin: "model".into(),
            modality: "stated".into(),
            phrase: String::new(),
            amount: String::new(),
            role: String::new(),
            place: String::new(),
            until: String::new(),
        };
        let facts = vec![
            fact(1, 1, "Dunmore City", "organization", "awarded_contract_to", 2, "Kell Builders", "organization", award, 1),
            fact(2, 2, "Kell Builders", "organization", "paid", 3, "Ray Ashe", "person", paid, 1),
            fact(3, 3, "Ray Ashe", "person", "works_for", 1, "Dunmore City", "organization", "", 2),
        ];
        let titles: HashMap<i64, String> = HashMap::from([(1, "source 1".to_string()), (2, "source 2".to_string())]);
        let context = connections::context(facts, HashSet::from([1, 2]), &[], titles, HashMap::new(), None);
        Ok(connections::run_sets([&set], &context)?.into_iter().flatten().find(|l| l.pattern == "harvest.kickbacks-for-county-paving-contracts"))
    };
    let found = twin("2022-01", "2022-03")?;
    let reversed = twin("2022-03", "2022-01")?;
    pass(
        "A harvested scheme finds its twin in a case",
        found.is_some_and(|l| {
            let mut facts = l.facts.clone();
            facts.sort_unstable();
            l.title == "Kickbacks for county paving contracts (2 cases on the record): Dunmore City awarded a contract to Kell Builders; Kell Builders paid Ray Ashe; Ray Ashe works or worked for Dunmore City"
                && facts == [1, 2, 3]
        }) && reversed.is_none(),
    )?;

    pass(
        "Only the public record of enforcement is harvested",
        harvest::is_record("https://www.justice.gov/opa/pr/x")
            && harvest::is_record("https://oig.hhs.gov/fraud/x")
            && harvest::is_record("https://sec.gov/x")
            && !harvest::is_record("https://justice.gov.example/x")
            && !harvest::is_record("https://notjustice.gov/x")
            && !harvest::is_record("https://records.example/press/x")
            && !harvest::is_record("not a url"),
    )?;

    // The harvested schemes leave as a pack, each traceable to its cases, and come back in.
    let folder = temp("rsn-domain-pack-", "");
    let pack = db.export_harvest(&folder.0, "harvest-desk", "Harvested schemes", "Harvest Desk", "Schemes from the public record.")?;
    let imported = db.import_pack(&folder.0)?;
    db.remove_pack("harvest-desk")?;
    drop(folder);
    let want: Vec<String> = library.iter().map(|s| format!("harvest-desk.{}", s.id.strip_prefix("harvest.").unwrap_or(&s.id))).collect();
    pass(
        "Harvested schemes travel as a pack that names their cases",
        pack.sets.len() == 1
            && pack.sets[0].patterns.iter().map(|p| p.id.clone()).collect::<Vec<_>>() == want
            && pack.sources.len() == 4
            && pack.sources[0] == format!("{} ({})", sources[0].title, sources[0].url)
            && imported.id == "harvest-desk",
    )
}

/// Section 3c: connections for a case among 100,000 facts are found within the budget
/// (connections.md 11).
fn quick() -> Run<()> {
    use newsroom::breakers::{Evidence, Source};
    use newsroom::memory::Fact;
    use newsroom::patterns;
    use std::collections::{HashMap, HashSet};
    let mut x: u64 = 1;
    let mut r = |m: i64| -> i64 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((x >> 33) % m as u64) as i64
    };
    const PARTIES: i64 = 20000;
    let kinds = ["person", "organization", "person", "organization", "organization", "place", "thing"];
    let common = newsroom::facts::COMMON;
    let mut facts = Vec::with_capacity(100000);
    for i in 1..=100000i64 {
        let bound = r(PARTIES) + 1;
        let s = 1 + r(bound);
        let mut o = 1 + r(PARTIES);
        if o == s {
            o = s % PARTIES + 1;
        }
        let relation = common[r(common.len() as i64 - 1) as usize];
        let year = 2005 + r(18);
        let month = 1 + r(12);
        facts.push(Fact {
            id: i,
            subject: s,
            subject_name: format!("Party {s}"),
            subject_kind: kinds[(s % kinds.len() as i64) as usize].into(),
            relation: relation.into(),
            object: o,
            object_name: format!("Party {o}"),
            object_kind: kinds[(o % kinds.len() as i64) as usize].into(),
            value: String::new(),
            date: format!("{year}-{month:02}"),
            source: 1 + (i - 1) / 4,
            quote: "q".into(),
            status: if i % 3 == 0 { "record" } else { "found" }.into(),
            origin: "model".into(),
            modality: "stated".into(),
            phrase: String::new(),
            amount: String::new(),
            role: String::new(),
            place: String::new(),
            until: String::new(),
        });
    }
    let clock = std::time::Instant::now();
    let titles: HashMap<i64, String> = newsroom::text::distinct(facts.iter().map(|f| f.source)).into_iter().map(|id| (id, format!("source {id}"))).collect();
    let sources: HashMap<i64, Source> =
        titles.keys().map(|&id| (id, Source { id, title: format!("source {id}"), url: String::new(), date: String::new(), confidential: false })).collect();
    let mut context = connections::context(facts.clone(), (1..=10).collect::<HashSet<i64>>(), &[], titles, Default::default(), None);
    context.evidence = Some(Evidence::new(facts, sources, |_| String::new(), Vec::new()));
    let kept = connections::capped(connections::run_sets(patterns::sets()?.iter(), &context)?);
    let seconds = clock.elapsed().as_secs_f64();
    eprintln!("100,000 facts: {seconds:.2} s, {} links", kept.len());
    pass("Connections among 100,000 facts are found in under 8 seconds", !kept.is_empty() && seconds < 8.0)
}

/// Section 3a: every pattern with a fixture finds exactly what the fixture expects (patterns.md 8).
fn patterned() -> Run<()> {
    use newsroom::patterns;
    for set in patterns::sets()? {
        for pattern in set.patterns.iter().filter(|p| !p.fixture.is_empty()) {
            matched(set, pattern, &shared::fixture_json(&pattern.fixture)?)?;
        }
    }
    for pack in newsroom::packs::builtin()? {
        for set in &pack.sets {
            for pattern in set.patterns.iter().filter(|p| !p.fixture.is_empty()) {
                let Some(bytes) = pack.files.get(&format!("fixtures/{}", pattern.fixture)) else {
                    return Err(Stop::Error(format!("Missing fixture {}", pattern.fixture)));
                };
                matched(set, pattern, &serde_json::from_slice(bytes).map_err(|e| Stop::Error(e.to_string()))?)?;
            }
        }
    }
    Ok(())
}

/// Check 57a: unnamed people, misspellings and pictures, on a desk of their own (checks.md 57a).
fn traced() -> Run<()> {
    let root = temp("rsn-traces-", "");
    let ok = {
        let side = Desk::open(&root.0)?;
        const U: &str = "an unnamed senior official at the Northbrook Water Authority";
        const WATER: &str = "Northbrook Water Authority";
        let memo = side.keep(
            "Water memo",
            "https://nbwater.example/memo-1",
            "A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled. Marcus Hale leads the Northbrook Water Authority. Staff will recieve bids.",
            "2026-01-10",
        )?;
        let brief = side.keep("Water brief", "https://courier.example/brief", "A senior official at the Northbrook Water Authority said the vote was close.", "2026-01-12")?;
        let note = side.keep(
            "Water note",
            "https://pelican.example/note",
            "A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award. Maintainance is seperate.",
            "2026-01-15",
        )?;
        let official = |quote: &str| Found {
            family: "employment".into(),
            role: "senior official".into(),
            ..Found::new(U, "person", "works for", WATER, "organization", "2026-01", quote)
        };
        let in_memo = facts::store(
            &side,
            &memo,
            &[
                official("A senior official at the Northbrook Water Authority, who asked not to be named, said the report was pulled."),
                Found { family: "governance".into(), ..Found::new("Marcus Hale", "person", "leads", WATER, "organization", "", "Marcus Hale leads the Northbrook Water Authority.") },
            ],
        )?;
        let in_brief = facts::store(&side, &brief, &[official("A senior official at the Northbrook Water Authority said the vote was close.")])?;
        let in_note =
            facts::store(&side, &note, &[official("A senior official at the Northbrook Water Authority, speaking on condition of anonymity, confirmed the award.")])?;
        let m = side.facts_from(&[memo.id])?.into_iter().find(|f| f.subject_name == U);
        let n = side.facts_from(&[note.id])?.into_iter().find(|f| f.subject_name == U);
        let misspelt = side.misspelt()?;
        let seperate = side.sources_misspelling("seperate")?;
        side.forget(note.id)?;

        let case_id = side.save_draft(
            &Draft::new("Water memo", "An official spoke.", vec![Claim::new("The report was pulled.", memo.id, "said the report was pulled")], "Who pulled it?"),
            "fixture",
            std::slice::from_ref(&memo),
        )?;
        std::fs::create_dir_all(&root.0)?;
        let (one, two, other) = (root.0.join("one.jpg"), root.0.join("two.jpg"), root.0.join("other.jpg"));
        for file in [&one, &two, &other] {
            std::fs::write(file, [1u8, 2, 3])?;
        }
        for (name, kind, file) in [("Marcus Hale", "person", &one), (WATER, "organization", &two), ("Nobody Known", "person", &other)] {
            side.add_figure(case_id, name, kind, "")?;
            side.set_picture(case_id, name, &file.to_string_lossy(), None, true)?;
        }
        let mut portraits = Vec::new();
        for p in side.portraits()? {
            let name = side.actor_by_id(p.party)?.map(|a| a.name).unwrap_or_default();
            portraits.push(format!("{name} {} {}", p.sha, p.page));
        }
        portraits.sort();
        const SHA: &str = "039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81";
        let resolved = match &m {
            Some(m) => side.resolve(U, "person", memo.id)? == m.subject && side.fine(m.subject)? == "person/unnamed",
            None => false,
        };
        in_memo == 2
            && in_brief == 0
            && in_note == 1
            && matches!((&m, &n), (Some(m), Some(n)) if m.subject != n.subject)
            && resolved
            && misspelt.get(&memo.id).is_some_and(|w| w == &["recieve"])
            && misspelt.get(&note.id).is_some_and(|w| w == &["maintainance", "seperate"])
            && seperate == [note.id]
            && side.sources_misspelling("seperate")?.is_empty()
            && portraits == [format!("Marcus Hale {SHA} "), format!("{WATER} {SHA} ")]
    };
    pass("Unnamed people stay apart, and misspellings and pictures are read from what the desk keeps", ok)
}

/// One pattern on its fixture (patterns.md 8).
fn matched(set: &newsroom::patterns::Set, pattern: &newsroom::patterns::Pattern, fixture: &Value) -> Run<()> {
    use newsroom::memory::Fact;
    use newsroom::patterns;
    let facts: Vec<Fact> = fixture_facts(fixture).into_iter().filter(|f| f.modality != "not").collect();
    let ids = |key: &str| -> Vec<i64> { fixture[key].as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default() };
    let case_sources = ids("case").into_iter().collect();
    let board = newsroom::text::distinct(ids("board"));
    let titles = newsroom::text::distinct(facts.iter().map(|f| f.source)).into_iter().map(|id| (id, format!("source {id}"))).collect();
    let case_of = fixture["cases"]
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str().unwrap_or("").to_string()))).collect())
        .unwrap_or_default();
    let mut context = connections::context(facts, case_sources, &board, titles, case_of, None);
    let fine: std::collections::HashMap<i64, String> = fixture["fine"]
        .as_object()
        .map(|o| o.iter().filter_map(|(k, v)| Some((k.parse::<i64>().ok()?, v.as_str().unwrap_or("").to_string()))).collect())
        .unwrap_or_default();
    context.fine = Box::new(move |id| fine.get(&id).cloned().unwrap_or_default());
    for s in fixture["sources"].as_array().into_iter().flatten() {
        let id = s["id"].as_i64().unwrap_or(0);
        let text = |k: &str| s[k].as_str().unwrap_or("").to_string();
        context.sources.insert(id, newsroom::desk::Article { id, title: text("title"), url: text("url"), body: text("body"), date: text("date"), ..Default::default() });
    }
    context.set_portraits(
        fixture["pictures"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| newsroom::traces::Portrait::new(p["party"].as_i64().unwrap_or(0), s(p, "sha256"), s(p, "page")))
            .collect(),
    );
    let got = patterns::run(set, pattern, &context)?;
    let expect = fixture["expect"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    pass(
        &format!("Pattern {}", pattern.id),
        got.len() == expect.len()
            && got.iter().zip(expect).all(|(l, e)| l.signature == s(e, "signature") && l.title == s(e, "title") && Some(l.score) == e["score"].as_f64()),
    )
}

/// Check 37's assertions on an evidence pack.
fn pack_ok(path: &Path) -> Run<bool> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(|e| Stop::Error(e.to_string()))?;
    let mut read = |name: &str| -> Run<Option<Vec<u8>>> {
        match zip.by_name(name) {
            Ok(mut e) => {
                let mut v = Vec::new();
                e.read_to_end(&mut v)?;
                Ok(Some(v))
            }
            Err(_) => Ok(None),
        }
    };
    let Some(sums) = read("checksums.sha256")? else { return Ok(false) };
    let sums = String::from_utf8_lossy(&sums).into_owned();
    let lines: Vec<&str> = sums.split('\n').filter(|l| !l.is_empty()).collect();
    if lines.len() < 8 {
        return Ok(false);
    }
    for line in lines {
        let Some((hash, name)) = line.trim().split_once("  ") else { return Ok(false) };
        let Some(bytes) = read(name)? else { return Ok(false) };
        if !newsroom::sha256_hex(&bytes).eq_ignore_ascii_case(hash) {
            return Ok(false);
        }
    }
    let names: Vec<String> = zip.file_names().map(String::from).collect();
    Ok(names.iter().any(|n| n.starts_with("sources/")))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    live_models::budget();
    let root = std::env::temp_dir().join(format!("redstring-check-{}", uuid_like()));
    let outcome = std::fs::create_dir_all(&root).map_err(Stop::from).and_then(|_| checks(&root, &args));
    let _ = std::fs::remove_dir_all(&root);
    match outcome {
        Ok(()) => {
            if live_research::FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                std::process::exit(1);
            }
            if TODO_LEFT.load(std::sync::atomic::Ordering::SeqCst) {
                std::process::exit(2);
            }
        }
        Err(Stop::Check(name)) => {
            eprintln!("FAIL {name}");
            std::process::exit(1);
        }
        Err(Stop::Error(message)) if message == "Expected rejection" => {
            eprintln!("FAIL Expected rejection");
            std::process::exit(1);
        }
        Err(Stop::Error(message)) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}

/// A random GUID in .NET's default form (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`).
fn uuid_like() -> String {
    let n = newsroom::guid_n();
    format!("{}-{}-{}-{}-{}", &n[..8], &n[8..12], &n[12..16], &n[16..20], &n[20..])
}
