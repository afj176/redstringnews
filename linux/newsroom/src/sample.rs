//! The fictional Northbrook case, for a first look at the app (Sample.cs, `shared/spec/data.md`
//! section 17; the same strings as `shared/fixtures/sample-case.json`).

use crate::desk::{CaseMeta, Claim, Desk, Draft, Person};
use crate::{Error, Result};

/// The model name the sample case is saved under.
pub const MODEL: &str = "Fictional sample";
/// The host suffix of the sample's sources.
pub const SUFFIX: &str = "northbrook.example";

const ARTICLES: [(&str, &str, &str); 4] = [
    (
        "sentinel",
        "Reservoir contamination report pulled from public archive",
        "The 2024 Q3 water-quality report for the Northbrook Reservoir has been quietly removed from the city's public records portal. Cached copies show detectable levels of trihalomethane and an unidentified solvent at Intake 4. The Authority's director, Marcus Hale, did not appear at a scheduled council briefing on Friday.",
    ),
    (
        "records",
        "Outbound wire from Water Authority maintenance account",
        "A $4,212,000 wire was transferred from the Northbrook Water Authority maintenance account to Pelican Capital LLC on December 11, 2025. The transfer came eleven days after the no-bid contract was executed.",
    ),
    (
        "registry",
        "Pelican Capital LLC filing history",
        "Pelican Capital LLC was incorporated in Delaware in August 2025. Its registered agent address corresponds to a mailbox shared with three other entities. The listed principal is Daniel Vance, a former director of state enforcement.",
    ),
    (
        "transit",
        "Compliance analyst last seen at Central Station",
        "Janet Pyle, senior compliance analyst at the Water Authority, was last seen entering Northbrook Central Station on April 22. Pyle had filed two internal complaints regarding Intake 4 testing irregularities in March.",
    ),
];

/// What the official records in the sample say, so its connections can be shown (data.md 17).
const FACTS: [(&str, [&str; 7]); 8] = [
    ("sentinel", ["Northbrook Water Authority", "organization", "removed_report", "the 2024 Q3 water-quality report", "", "2026-01", "The 2024 Q3 water-quality report for the Northbrook Reservoir has been quietly removed from the city's public records portal."]),
    ("sentinel", ["Marcus Hale", "person", "leads", "Northbrook Water Authority", "organization", "", "The Authority's director, Marcus Hale, did not appear at a scheduled council briefing on Friday."]),
    ("records", ["Northbrook Water Authority", "organization", "awarded_contract_to", "Pelican Capital LLC", "organization", "2025-11-30", "The transfer came eleven days after the no-bid contract was executed."]),
    ("records", ["Northbrook Water Authority", "organization", "paid", "Pelican Capital LLC", "organization", "2025-12-11", "A $4,212,000 wire was transferred from the Northbrook Water Authority maintenance account to Pelican Capital LLC on December 11, 2025."]),
    ("registry", ["Pelican Capital LLC", "organization", "registered_in", "Delaware", "place", "2025-08", "Pelican Capital LLC was incorporated in Delaware in August 2025."]),
    ("registry", ["Daniel Vance", "person", "leads", "Pelican Capital LLC", "organization", "", "The listed principal is Daniel Vance, a former director of state enforcement."]),
    ("transit", ["Janet Pyle", "person", "works_for", "Northbrook Water Authority", "organization", "", "Janet Pyle, senior compliance analyst at the Water Authority, was last seen entering Northbrook Central Station on April 22."]),
    ("transit", ["Janet Pyle", "person", "complained_about", "Northbrook Water Authority", "organization", "2025-03", "Pyle had filed two internal complaints regarding Intake 4 testing irregularities in March."]),
];

fn url(host: &str) -> String {
    format!("https://{host}.{SUFFIX}/rsn-207")
}

/// Loads the sample case (once) and returns its id.
pub fn load(desk: &Desk) -> Result<i64> {
    if let Some(existing) = desk.cases()?.into_iter().find(|c| c.model == MODEL) {
        return Ok(existing.id);
    }
    for (host, title, body) in ARTICLES {
        desk.add_article(title, &url(host), body, &crate::iso_now())?;
    }
    let rows: Vec<_> = desk.articles()?.into_iter().filter(|a| a.url.contains(SUFFIX)).collect();
    let id = |host: &str| -> Result<i64> {
        let found: Vec<_> = rows.iter().filter(|a| a.url == url(host)).collect();
        match found.as_slice() {
            [one] => Ok(one.id),
            _ => Err(Error::InvalidOperation("Sequence contains no matching element".into())),
        }
    };
    let draft = Draft::new(
        "The Northbrook Files: who drained the reservoir reports?",
        "A water-quality report vanished from Northbrook's public archive weeks after a no-bid contractor was paid in full. The analyst who raised the testing problems has not been seen since April. This case is fictional.",
        vec![
            Claim::new("The city removed the Q3 water-quality report from its public portal.", id("sentinel")?, "has been quietly removed from the city's public records portal"),
            Claim::new("Cached copies show a solvent at Intake 4.", id("sentinel")?, "an unidentified solvent at Intake 4"),
            Claim::new("Pelican Capital was paid $4.2M eleven days after a no-bid contract.", id("records")?, "eleven days after the no-bid contract was executed"),
            Claim::new(
                "Pelican's principal, Daniel Vance, is a former state enforcement director.",
                id("registry")?,
                "The listed principal is Daniel Vance, a former director of state enforcement",
            ),
            Claim::new(
                "Janet Pyle had filed two complaints about Intake 4 testing.",
                id("transit")?,
                "Pyle had filed two internal complaints regarding Intake 4 testing irregularities",
            ),
            Claim::new("Director Marcus Hale missed the council briefing.", id("sentinel")?, "Marcus Hale, did not appear at a scheduled council briefing"),
        ],
        "Who ordered the report taken down?",
    );
    let case_id = desk.save_draft(&draft, MODEL, &rows)?;
    let meta = CaseMeta {
        states: ["verified", "verified", "verified", "unverified", "unverified", "disputed"].map(String::from).to_vec(),
        people: vec![
            Person::new("Daniel Vance", "Principal, Pelican Capital", "pending"),
            Person::new("Janet Pyle", "Compliance analyst", "cleared"),
            Person::new("Marcus Hale", "Director, Water Authority", "flagged"),
        ],
        layout: Vec::new(),
    };
    desk.save_meta(case_id, &meta)?;
    for (host, [subject, subject_kind, relation, object, object_kind, date, line]) in FACTS {
        let found: Vec<_> = rows.iter().filter(|a| a.url == url(host)).collect();
        let [article] = found.as_slice() else { return Err(Error::InvalidOperation("Sequence contains no matching element".into())) };
        crate::facts::store_records(desk, article, &[crate::facts::RecordFact::new(subject, subject_kind, relation, object, object_kind, date, line)])?;
    }
    desk.add_case_sources(case_id, &rows.iter().map(|a| a.id).collect::<Vec<_>>())?;
    desk.save_links(case_id, &crate::connections::find(desk, case_id)?)?;
    Ok(case_id)
}

/// Removes the sample case and its articles.
pub fn remove(desk: &Desk) -> Result<()> {
    desk.remove_sample(MODEL, &format!("%.{SUFFIX}/%"))
}
