//! The Packs tab of the Memory page (spec/ui.md 8.14, board.md 4): the packs that come with the
//! app and those imported, the patterns learned from editors' rulings and the schemes harvested
//! from the record.

use super::*;
use crate::shell::Severity;

fn many(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn tab() -> gtk::Widget {
    guide::tip("packs");
    let packs = core::all_packs();
    let learned = core::learned_patterns();
    let named = core::named_patterns();
    let schemes = core::harvest_library();
    let page = vbox(18);
    let intro = text(
        &tx(
            "packs.intro",
            "Packs teach the connection finder the shapes of wrongdoing in one field. Every pack is data only: patterns, breakers and the questions to ask. Import one a colleague shares, or share what this newsroom has learned.",
        ),
        13.5,
        "soft",
    );
    let import = act(&tx("packs.import", "Import a pack…"), true, Some(G::Import), || spawn(import_pack()));
    page.append(&split(&intro, &row(8, &[import.upcast()]), 12));

    let list = vbox(10);
    list.append(&section_title(&tx("packs.title", "Packs"), Some(count(packs.len() as i64).upcast())));
    for p in &packs {
        let info = column(
            3,
            &[
                head(&p.name, 16.0, "ink").upcast(),
                label(&fill(&t("packs.meta"), &[("id", &p.id), ("version", &p.version), ("author", &p.author)]), "muted", 11.5).upcast(),
                text(&p.about, 13.0, "soft").lines(3).upcast(),
                label(
                    &format!(
                        "{} · {} · {} · {}",
                        many(p.patterns, "pattern", "patterns"),
                        many(p.breakers, "breaker", "breakers"),
                        many(p.lenses, "lens", "lenses"),
                        many(p.domains, "domain", "domains")
                    ),
                    "blue",
                    11.5,
                )
                .upcast(),
            ],
        );
        let side: gtk::Widget = if p.builtin {
            chip(&tx("packs.builtin", "Comes with the app"), "green", false).upcast()
        } else {
            let id = p.id.clone();
            icon_button(G::Delete, &fill(&tx("packs.remove", "Remove {name}"), &[("name", &p.name)]), move || {
                shell::try_(|| core::remove_pack(&id));
                shell::draw();
            })
            .upcast()
        };
        list.append(&card(&split(&info, &side, 12), 14));
    }
    page.append(&list);

    let mine = vbox(10);
    mine.append(&section_title(&tx("packs.learned.title", "Learned by this newsroom"), Some(count((learned.len() + named.len()) as i64).upcast())));
    mine.append(&text(&tx("packs.learned.body", "Shapes taken from connections your editors accepted, and shapes they named. They run on every case."), 13.0, "muted"));
    for (why, id) in named.iter().chain(learned.iter()) {
        mine.append(&card(&column(2, &[text(why, 13.5, "ink").lines(2).upcast(), label(id, "muted", 11.0).upcast()]), 12));
    }
    if learned.is_empty() && named.is_empty() {
        mine.append(&text(&tx("packs.learned.none", "Nothing yet. Accept a connection on a case and its shape is learned."), 13.0, "muted"));
    }
    let export_named = act(&tx("packs.export", "Export as a pack…"), false, Some(G::Export), || spawn(export_pack(false)));
    export_named.set_sensitive(!named.is_empty());
    mine.append(&row(8, &[export_named.upcast()]));
    page.append(&mine);

    let harvested = vbox(10);
    harvested.append(&section_title(&tx("packs.harvest.title", "Harvested schemes"), Some(count(schemes.len() as i64).upcast())));
    harvested.append(&text(&tx("packs.harvest.body", "Schemes read from the public record of enforcement: how others were caught, and what gave them away."), 13.0, "muted"));
    for s in &schemes {
        let flags: Vec<&str> = s.flags.iter().take(4).map(|f| f.as_str()).collect();
        harvested.append(&card(
            &column(
                3,
                &[
                    head(&s.name, 15.0, "ink").upcast(),
                    text(&s.summary, 13.0, "soft").lines(3).upcast(),
                    label(&format!("{} · {}", many(s.count, "case", "cases"), flags.join(", ")), "amber", 11.5).upcast(),
                ],
            ),
            12,
        ));
    }
    let follows = core::follows_enforcement();
    if schemes.is_empty() {
        harvested.append(&text(
            &if follows {
                tx(
                    "packs.harvest.none.following",
                    "None yet. After each refresh, with a model chosen, enforcement press releases on the wire are read for the scheme they describe.",
                )
            } else {
                tx(
                    "packs.harvest.none.follow",
                    "None yet. Follow enforcement news and, after each refresh, its press releases are read for the scheme they describe. Cases that use such a record teach its scheme too.",
                )
            },
            13.0,
            "muted",
        ));
    }
    let export_harvest = act(&tx("packs.export", "Export as a pack…"), false, Some(G::Export), || spawn(export_pack(true)));
    export_harvest.set_sensitive(!schemes.is_empty());
    if follows {
        harvested.append(&row(8, &[export_harvest.upcast()]));
    } else {
        // Follow enforcement news (harvest.md 7.1): its feeds join the wire in one step.
        let follow = act(&tx("packs.harvest.follow", "Follow enforcement news"), schemes.is_empty(), Some(G::Add), || {
            match core::follow_enforcement() {
                Ok(n) => {
                    guide::did("enforcement");
                    shell::toast(
                        &tx("packs.harvest.following.title", "Following enforcement news"),
                        &fill(
                            &tx("packs.harvest.following.body", "{sources} added to the wire: {names}."),
                            &[("sources", &many(n, "source", "sources")), ("names", &core::enforcement_feed_names().join(", "))],
                        ),
                    );
                }
                Err(e) => shell::fail(&e),
            }
            shell::draw();
        });
        harvested.append(&row(8, &[follow.upcast(), export_harvest.upcast()]));
    }
    page.append(&harvested);
    page.upcast()
}

async fn import_pack() {
    let Some(folder) = pick_folder().await else { return };
    match core::import_pack(&folder) {
        Ok(name) => {
            guide::did("pack-import");
            shell::toast(&tx("packs.imported.title", "Pack imported"), &fill(&tx("packs.imported.body", "{name} now runs on every case."), &[("name", &name)]));
        }
        Err(e) => shell::notify(&tx("packs.refused.title", "That pack was refused"), &e, Severity::Error, None),
    }
    shell::draw();
}

/// Asks for the pack's id and names, then a folder, and writes the pack there.
async fn export_pack(harvest: bool) {
    let field = |header: String, initial: &str| -> (gtk::Widget, gtk::Entry) {
        let e = gtk::Entry::new();
        e.set_text(initial);
        e.set_size_request(360, -1);
        set_name(&e, &header);
        (with_header(&header, &e).upcast(), e)
    };
    let (w1, id) = field(tx("packs.export.id", "Pack id (lower case, words joined by -)"), if harvest { "harvested" } else { "our-patterns" });
    let (w2, name) = field(
        tx("packs.export.name", "Name"),
        &if harvest { tx("packs.export.name.harvest", "Harvested schemes") } else { tx("packs.export.name.named", "Our named patterns") },
    );
    let (w3, author) = field(tx("packs.export.author", "Author"), "");
    let (w4, about) = field(tx("packs.export.about", "About"), "");
    let content = column(12, &[w1, w2, w3, w4]);
    let d = dialogs::dialog(&tx("packs.export.title", "Export as a pack"), &content, &tx("packs.export.primary", "Choose a folder…"));
    if !d.run().await {
        return;
    }
    let Some(folder) = pick_folder().await else { return };
    let id = id.text().trim().to_string();
    let target = folder.join(&id);
    match core::export_pack(harvest, &target, &id, name.text().trim(), author.text().trim(), about.text().trim()) {
        Ok(n) => {
            shell::toast(
                &tx("packs.written.title", "Pack written"),
                &fill(&tx("packs.written.body", "{name} is in {path}."), &[("name", &n), ("path", &target.to_string_lossy())]),
            );
            guide::did("pack-export");
        }
        Err(e) => shell::notify(&tx("packs.notWritten.title", "The pack could not be written"), &e, Severity::Error, None),
    }
}
