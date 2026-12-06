//! Live modes that need the network or a model for research (`checks.md` section 4):
//! `--pictures`, `--records`, `--open`, `--research`, `--online`, `--model`,
//! `--followup-case`, `--sources` and `--propose`. Same arguments and output lines as `windows/Checks/Program.cs`.

use super::live_models::{arg, budget};
use super::{Run, Stop, pass};
use newsroom::desk::Desk;
use newsroom::investigator::Investigator;
use newsroom::models::{Models, fixed};
use newsroom::records::{self, Finding};
use newsroom::{Cancel, llm, research, wire};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Set when a `--research` probe failed: the run goes on but exits with status 1.
pub static FAILED: AtomicBool = AtomicBool::new(false);

fn flag(v: bool) -> &'static str {
    if v { "True" } else { "False" }
}

fn position(args: &[String], name: &str) -> usize {
    args.iter().position(|a| a == name).unwrap_or(0)
}

fn at(args: &[String], i: usize) -> Run<&str> {
    args.get(i).map(String::as_str).ok_or_else(|| Stop::Error("Index was outside the bounds of the array.".into()))
}

/// `--pictures <who> <kind> <context> [--rest-wikidata]`. Returns true when the run ends here.
pub fn pictures(args: &[String], root: &Path) -> Run<bool> {
    let cancel = budget();
    let p = position(args, "--pictures");
    let (who, kind, context) = (at(args, p + 1)?, at(args, p + 2)?, at(args, p + 3)?);
    let rest = args.iter().any(|a| a == "--rest-wikidata");
    if rest {
        research::rest("www.wikidata.org", Duration::from_secs(300));
    }
    let mut problems = Vec::new();
    for pic in research::pictures(who, kind, context, &cancel, Some(&mut problems))? {
        let ranked = !research::ranked(std::slice::from_ref(&pic), kind, who, context).is_empty();
        println!("{} | {} | {} | ranked {}", pic.origin, pic.title, pic.license, flag(ranked));
    }
    println!("problems: {}", problems.join(" / "));
    if rest {
        return Ok(true);
    }
    let e = research::profile(who, &cancel)?;
    match &e {
        Some(e) => println!("entity {} {} | {} | image {}", e.id, e.label, e.description, e.image),
        None => println!("entity   |  | image "),
    }
    for pic in research::pictures(who, kind, context, &cancel, None)? {
        println!("{} | {} | {} | {} | {}", pic.origin, pic.title, pic.license, pic.credit, pic.thumb);
        match research::download(&pic, root, &cancel) {
            Ok(path) => println!("  saved {path}"),
            Err(x) => println!("  download failed: {x}"),
        }
    }
    Ok(false)
}

/// `--records`: fifteen public-record lookups; failures do not stop the run.
pub fn records_mode(root: &Path) -> Run<()> {
    let cancel = budget();
    let show = |name: &str, found: newsroom::Result<Vec<Finding>>| match found {
        Ok(found) => {
            let first = found.first();
            let line = match first {
                None => String::new(),
                Some(f) if !f.body.is_empty() => f.body.split('\n').take(2).collect::<Vec<_>>().join(" / "),
                Some(f) => f.summary.clone(),
            };
            println!(
                "{name}: {} findings, {} facts | {} | {} | {line}",
                found.len(),
                found.iter().map(|f| f.facts.len()).sum::<usize>(),
                first.map(|f| f.title.as_str()).unwrap_or(""),
                first.map(|f| f.url.as_str()).unwrap_or("")
            );
        }
        Err(e) => println!("{name}: FAILED {e}"),
    };
    show("courts", records::gov_info("Flint water lead", true, "", &cancel));
    show("government", records::gov_info("Flint water crisis", false, "", &cancel));
    show("spending", records::spending("Veolia", &cancel));
    show("donations", records::donations("Veolia", "", &cancel));
    show("lobbying", records::lobbying("Veolia", &cancel));
    show("companies", records::companies("Veolia Environnement", &cancel));
    show("filings", records::filings("Flint water", &cancel));
    show("offshore", records::offshore("Mossack Fonseca", &cancel));
    show("sanctions", records::sanctions("Viktor Bout", root, &cancel));
    show("nonprofits", records::nonprofits("Flint Community Schools", &cancel));
    show("rules", records::rules("lead service lines", "", &cancel));
    show("documents", records::documents("Flint water", &cancel));
    show("history", records::history("Flint river", &cancel));
    show("papers", records::papers("Flint lead water children", &cancel));
    show("ties", records::ties("Rick Snyder", "Michigan governor Flint water", &cancel));
    Ok(())
}

/// `--open <url>`.
pub fn open(args: &[String]) -> Run<()> {
    let page = research::open(at(args, position(args, "--open") + 1)?, &budget())?;
    println!("{} | {} | {} chars | {}", page.title, page.url, newsroom::text::len16(&page.body), newsroom::text::left16(&page.body, 300));
    Ok(())
}

/// `--research`: eleven live probes; a failure is reported and the run goes on.
pub fn research_mode(root: &Path) -> Run<()> {
    let cancel = budget();
    let probe = |name: &str, run: &dyn Fn() -> newsroom::Result<bool>| match run() {
        Ok(true) => println!("PASS {name}"),
        Ok(false) => {
            println!("FAIL {name}: {name}");
            FAILED.store(true, Ordering::SeqCst);
        }
        Err(e) => {
            println!("FAIL {name}: {e}");
            FAILED.store(true, Ordering::SeqCst);
        }
    };
    probe("Web search", &|| Ok(research::web("ProPublica nursing home inspections", "", &cancel)?.len() > 3));
    probe("Worldwide news", &|| Ok(!research::news("climate", &cancel)?.is_empty()));
    probe("Open a page", &|| Ok(newsroom::text::len16(&research::open("https://www.propublica.org/about", &cancel)?.body) > 200));
    probe("Wikipedia", &|| Ok(research::wikipedia("Flint water crisis", &cancel)?.is_some_and(|p| p.body.contains("Flint"))));
    probe("Wikidata profile", &|| {
        let e = research::profile("Rick Snyder", &cancel)?;
        println!("  {}", e.as_ref().map(|e| e.facts.replace('\n', "\n  ")).unwrap_or_default());
        Ok(e.is_some_and(|e| e.facts.contains("Governor of Michigan")))
    });
    probe("Domain record", &|| Ok(research::domain("propublica.org", &cancel)?.body.contains("Registration")));
    probe("Archive history", &|| Ok(research::archive("propublica.org", &cancel)?.contains("First capture")));
    probe("Place lookup", &|| Ok(research::place("Flint, Michigan", &cancel)?.contains("43.")));
    probe("Pictures of a place", &|| {
        let found = research::pictures("Golden Gate Bridge", "place", "bridge in San Francisco", &cancel, None)?;
        let best = research::best(&found, "place", "Golden Gate Bridge", "bridge in San Francisco");
        let b = best.clone().unwrap_or_default();
        println!("  {} found · best {} · {} · {} · {}", found.len(), b.title, b.license, b.credit, b.origin);
        let Some(best) = best else { return Ok(false) };
        let file = research::download(&best, root, &cancel)?;
        Ok(std::fs::metadata(&file)?.len() > 10_000)
    });
    probe("Portrait needs a matching description", &|| {
        let story = "Michigan governor and politician during the Flint water crisis";
        let right = research::best(&research::pictures("Rick Snyder", "person", story, &cancel, None)?, "person", "Rick Snyder", story);
        let lyon = "a bakery owner in Lyon";
        let wrong = research::best(&research::pictures("Rick Snyder", "person", lyon, &cancel, None)?, "person", "Rick Snyder", lyon);
        let r = right.clone().unwrap_or_default();
        println!("  {} · {}", r.title, r.origin);
        Ok(right.is_some() && wrong.is_none())
    });
    probe("Local addresses refused", &|| match research::open("http://127.0.0.1:8080/", &cancel) {
        Ok(_) => Ok(false),
        Err(newsroom::Error::Http(..)) => Ok(true),
        Err(e) => Err(e),
    });
    Ok(())
}

/// `--sources <text>` or `--propose <place> <topic keys>`: look a paste up, or propose a wire
/// for a place, live (no check).
pub fn sources_mode(args: &[String], db: &Desk) -> Run<()> {
    use newsroom::{atlas, sources};
    let cancel = budget();
    let lookup = sources::Lookup::new();
    let started = std::time::Instant::now();
    let view = sources::DeskView::of(db)?;
    let en = vec!["en".to_string()];
    if args.iter().any(|a| a == "--sources") {
        let text = at(args, position(args, "--sources") + 1)?;
        sources::resolve(&view, text, &lookup, &en, &cancel)?;
    } else {
        let p = position(args, "--propose");
        let place = atlas::find_places(at(args, p + 1)?).into_iter().next().ok_or_else(|| Stop::Error("Sequence contains no elements".into()))?;
        let keys: Vec<&str> = at(args, p + 2)?.split(',').collect();
        let topics: Vec<atlas::Topic> = atlas::topics().iter().filter(|t| keys.contains(&t.key.as_str())).cloned().collect();
        println!("Beat: {} · {}", atlas::show(&place), topics.iter().map(|t| t.label.as_str()).collect::<Vec<_>>().join(", "));
        let beat = sources::Beat { places: vec![place], topics, languages: en };
        sources::propose(&view, &beat, &lookup, &sources::Known::default(), &cancel)?;
    }
    println!("== {}", lookup.header());
    for c in lookup.snapshot() {
        println!("[{}] {:<8} {:<7} {} · {} · {} · {} · {}", if c.checked { "x" } else { " " }, c.state, c.kind, c.name, c.detail, c.metric, c.why, c.url);
    }
    println!("{:.1}s", started.elapsed().as_secs_f64());
    Ok(())
}

/// `--online`: the Hub and the wire, live.
pub fn online(db: &Desk) -> Run<()> {
    let cancel = budget();
    pass("Live Hub search", !Models::search("unsloth", &cancel)?.is_empty())?;
    pass("Revision, hash and weight sizes", !Models::files("bartowski/Qwen2.5-1.5B-Instruct-GGUF", &cancel)?.weights.is_empty())?;
    pass("Live wire intake", wire::refresh(db, &|line| println!("{line}"), &cancel)? > 0)?;
    Ok(())
}

fn log_line(line: &str) {
    println!("  > {line}");
}

/// The memory, links and follow-ups of a case (`--model`).
fn connections(target: &Desk, generated: i64) -> Run<()> {
    let h = target.holdings()?;
    println!("\nmemory: {} sources, {} passages, {} embedded, {} facts, {} parties", h.sources, h.passages, h.embedded, h.facts, h.actors);
    println!("case facts: {}", target.facts_from(&target.case_sources(generated)?)?.len());
    for l in target.links(generated)? {
        println!("link {} {} {}\n    {}", l.kind, fixed(l.score, 2), l.title, l.detail.replace('\n', "\n    "));
    }
    for f in target.follow_ups(generated)? {
        println!("follow-up [{}] {}({}) — {}", f.status, f.tool, f.argument, f.question);
    }
    Ok(())
}

/// `--model <model.gguf> [--runtime-root <dir>] [--desk <dir>] [--brief <text>] [--trace] [--follow]`.
pub fn model(args: &[String], db: &Desk, root: &Path) -> Run<()> {
    let cancel: Cancel = budget();
    let path = at(args, position(args, "--model") + 1)?.to_string();
    let runtime = arg(args, "--runtime-root").map(Path::new).unwrap_or(root);
    let mut models = llm::local(runtime);
    let other = match arg(args, "--desk") {
        Some(d) => Some(Desk::open(Path::new(d))?),
        None => None,
    };
    let target = other.as_ref().unwrap_or(db);
    let brief = arg(args, "--brief").unwrap_or("Rivergate bridge inspection").to_string();
    let result = Investigator::new(target, models.as_mut()).investigate(&brief, &path, &log_line, &cancel);
    if args.iter().any(|a| a == "--trace") {
        if let Some(run) = target.runs()?.first() {
            println!("{}", run.trace);
        }
    }
    let generated = result?;
    let made = target.cases()?.into_iter().find(|c| c.id == generated).ok_or_else(|| Stop::Error("Sequence contains no matching element".into()))?;
    println!("\n# {}\n{}", made.draft.title, made.draft.summary);
    let articles = target.articles()?;
    for claim in &made.draft.claims {
        let cited = articles.iter().find(|a| a.id == claim.source).ok_or_else(|| Stop::Error("Sequence contains no matching element".into()))?;
        println!("- {}\n    “{}” — {}", claim.text, claim.quote, cited.domain());
    }
    println!("Open question: {}", made.draft.open_question);
    for f in target.figures(generated)? {
        let picture = if f.has_picture() {
            let file = Path::new(&f.file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            format!("{file} · {} · {} · {}", f.credit, f.license, f.origin)
        } else {
            "none".to_string()
        };
        println!("subject {} {} ({}) · picture {picture}", f.kind, f.name, f.role);
    }
    println!("people {}", made.meta.people.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    connections(target, generated)?;
    if args.iter().any(|a| a == "--follow") {
        let more = Investigator::new(target, models.as_mut()).follow_up(generated, &path, &log_line, &cancel)?;
        println!("\nfollow-ups found {more} new links");
        connections(target, generated)?;
    }
    pass("Live model, tool loop and citation validation", !made.draft.claims.is_empty())?;
    Ok(())
}

/// `--followup-case <case id> --runtime-root <dir> --desk <dir> --followup-model <model.gguf>`.
pub fn followup_case(args: &[String]) -> Run<()> {
    let cancel = budget();
    let need = |name: &str| arg(args, name).ok_or_else(|| Stop::Error("Index was outside the bounds of the array.".into()));
    let mut models = llm::local(Path::new(need("--runtime-root")?));
    let target = Desk::open(Path::new(need("--desk")?))?;
    let case_no: i64 = need("--followup-case")?.trim().parse().map_err(|_| Stop::Error("The input string was not in a correct format.".into()))?;
    let more = Investigator::new(&target, models.as_mut()).follow_up(case_no, need("--followup-model")?, &log_line, &cancel)?;
    for f in target.follow_ups(case_no)? {
        println!("[{}] {}({}) => {}", f.status, f.tool, f.argument, f.result.split('\n').next().unwrap_or(""));
    }
    let h = target.holdings()?;
    println!("{more} new links · ({}, {}, {}, {}, {})", h.sources, h.passages, h.embedded, h.facts, h.actors);
    Ok(())
}
