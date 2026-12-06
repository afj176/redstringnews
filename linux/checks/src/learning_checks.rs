//! Checks 3i (checks.md 64.1-64.3): enforcement records on the wire, where a pattern came from,
//! and an editor's own topics (harvest.md 7.1-7.2, learn.md 2.1, sources.md 3.3a). Offline, on a
//! desk of its own.

use super::{Run, Stop, pass};
use newsroom::desk::Desk;
use newsroom::{atlas, harvest, learn, packs, topics};

pub fn learning_and_topic_checks() -> Run<()> {
    let root = std::env::temp_dir().join(format!("rsn-learning-{}", newsroom::guid_n()));
    let outcome = (|| -> Run<()> {
        let desk = Desk::open(&root)?;
        let none = || Stop::Error("Sequence contains no matching element".into());

        // 64.1
        let wire = [
            ("Contractor pleads guilty", "https://www.justice.gov/opa/pr/a", "2026-01-03"),
            ("Council meets", "https://gazette.example/council", "2026-01-04"),
            ("SEC charges adviser", "https://www.sec.gov/news/press-release/b", "2026-01-05"),
            ("Record c", "https://www.justice.gov/opa/pr/c", "2026-01-06"),
            ("Record d", "https://www.justice.gov/opa/pr/d", "2026-01-07"),
            ("Record e", "https://www.justice.gov/opa/pr/e", "2026-01-08"),
            ("Record f", "https://www.justice.gov/opa/pr/f", "2026-01-09"),
            ("Record g", "https://www.justice.gov/opa/pr/g", "2026-01-10"),
        ];
        for (title, url, date) in wire {
            desk.add_article(title, url, "A record.", date)?;
        }
        let titles = |list: Vec<newsroom::desk::Article>| list.into_iter().map(|a| a.title).collect::<Vec<_>>().join("|");
        let waiting = titles(harvest::waiting(&desk, harvest::EACH_REFRESH)?);
        let g = desk.articles()?.into_iter().find(|a| a.title == "Record g").ok_or_else(none)?;
        desk.add_harvest(g.id, None)?;
        let next = titles(harvest::waiting(&desk, 2)?);
        let before = desk.follows_enforcement()?;
        let added = desk.follow_enforcement()?;
        let again = desk.follow_enforcement()?;
        let feeds = harvest::feeds()?;
        let third = feeds.get(2).map(|f| f.1.as_str()).unwrap_or("");
        let on_desk = desk.feeds()?;
        pass(
            "Enforcement records on the wire wait to be read",
            waiting == "Record g|Record f|Record e|Record d|Record c"
                && next == "Record f|Record e"
                && feeds.len() == 3
                && feeds[0].0 == "Justice Department press releases"
                && feeds.iter().all(|f| harvest::is_record(&f.1))
                && !before
                && added == 3
                && again == 0
                && desk.follows_enforcement()?
                && on_desk.len() == 7
                && on_desk.iter().filter(|f| f.url == third).count() == 1
                && on_desk.iter().any(|f| f.url == third && f.name == "CFTC enforcement"),
        )?;

        // 64.2
        let builtin = packs::builtin()?;
        pass(
            "A link says where its pattern came from",
            learn::origin("learned.timing-money-then-favor", builtin) == "Learned here"
                && learn::origin("named.berth-for-donations", builtin) == "Named here"
                && learn::origin("harvest.kickbacks-for-county-paving-contracts", builtin) == "From the public record"
                && learn::origin("shells.staffless-winner", builtin) == "Shell and front companies"
                && learn::origin("money.round-sums", builtin).is_empty()
                && learn::origin("path", builtin).is_empty(),
        )?;

        // 64.3
        let own = topics::own("  Data   centers ").ok_or_else(|| Stop::Error("Nullable object must have a value.".into()))?;
        let suggested = topics::suggest(["Shipping", "Dredging", "shipping", "Health", "Dredging", "Dredging", ""], atlas::topics());
        let first = desk.add_own_topic("Data centers")?;
        let second = desk.add_own_topic("data  centers")?;
        let all = desk.all_topics()?;
        desk.set("beat-topics", "contracts,own-data-centers")?;
        let source = desk.articles()?.into_iter().find(|a| a.title == "Council meets").ok_or_else(none)?;
        let firm = desk.resolve("Gull Marine", "organization", 0)?;
        desk.add_fact(firm, "in_industry", 0, "Dredging", "2026", source.id, "Gull Marine is a dredging firm.", "model", None)?;
        desk.add_fact(firm, "in_industry", 0, "Data centers", "2026", source.id, "Gull Marine also runs data centers.", "model", None)?;
        let offered = desk.suggested_topics()?.into_iter().map(|t| t.key).collect::<Vec<_>>().join("|");
        desk.remove_own_topic("own-data-centers")?;
        pass(
            "Editors add their own topics, and cases suggest more",
            own.key == "own-data-centers"
                && own.label == "Data centers"
                && own.terms == ["Data centers"]
                && own.watch == r"data\s+centers"
                && own.federal.is_empty()
                && !own.courts
                && own.govuk == "Data centers"
                && topics::own("Courts").is_none()
                && topics::own("health").is_none()
                && topics::own("!!!").is_none()
                && topics::label(&"x".repeat(50)).encode_utf16().count() == 40
                && suggested.iter().map(|t| t.label.as_str()).collect::<Vec<_>>().join("|") == "Dredging|Shipping"
                && first.is_some_and(|t| t.key == "own-data-centers")
                && second.is_some_and(|t| t.label == "Data centers")
                && all.len() == 15
                && all.last().is_some_and(|t| t.key == "own-data-centers")
                && offered == "own-dredging"
                && desk.own_topics()?.is_empty()
                && desk.setting("beat-topics")? == "contracts",
        )?;

        // 64.4: what the model is asked about topics, and how its answer is read (sources.md 3.3b).
        let have = atlas::topics();
        let ideas = topics::read(
            r#"{"topics":[{"label":"  Port   dredging ","why":"Three cases turn on  dredging contracts."},{"label":"Health","why":"x"},{"label":"port dredging","why":"again"},{"label":"!!!","why":""},{"label":7,"why":"no"},"loose",{"label":"Shipping lines"}]}"#,
            have,
        );
        let question = topics::question(&["Courts"], &[] as &[&str], &["  Council\n meets "])?;
        let (cases, headlines) = desk.topic_material()?;
        desk.keep_topic_ideas(&ideas)?;
        let mixed = desk.suggested_topics()?.into_iter().map(|t| t.key).collect::<Vec<_>>().join("|");
        let reason = desk.topic_reason("own-port-dredging")?;
        let none = desk.topic_reason("own-dredging")?;
        desk.add_own_topic("Port dredging")?;
        pass(
            "The model's topic ideas are read with care",
            ideas.iter().map(|i| format!("{}={}", i.topic.label, i.why)).collect::<Vec<_>>().join("|") == "Port dredging=Three cases turn on dredging contracts.|Shipping lines="
                && topics::read("not json", have).is_empty()
                && topics::read("[]", have).is_empty()
                && topics::read(r#"{"topics":{}}"#, have).is_empty()
                && question.ends_with("Topics it follows:\n- Courts\n\nIts cases:\n- (none)\n\nRecent headlines:\n- Council meets\n")
                && !question.contains("{{")
                && cases.is_empty()
                && headlines.len() == 8
                && headlines[0] == "Record g"
                && mixed == "own-port-dredging|own-shipping-lines|own-data-centers|own-dredging"
                && reason == "Three cases turn on dredging contracts."
                && none.is_empty()
                && desk.topic_ideas()?.into_iter().map(|i| i.topic.key).collect::<Vec<_>>().join("|") == "own-shipping-lines",
        )
    })();
    let _ = std::fs::remove_dir_all(&root);
    outcome
}
