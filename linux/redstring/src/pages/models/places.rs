//! Finding the models already on this computer (models.md 2.6, ui.md 11.9): the places strip,
//! the Library grouped by place, the Places page, and the look that runs in the background.

use super::*;
use crate::core::{LookProgress, Place, PlaceKind, PlaceReport};

// ---- looking (11.9.1) ------------------------------------------------------------------

/// Shows what earlier looks found at once, then sweeps the drives and reads every place again
/// in the background, only where something changed. Forced, it sweeps every drive again.
pub(super) fn scan_library(force: bool) {
    if st(|s| s.looking.is_some()) {
        st(|s| s.look_again = true);
        return;
    }
    let cancel = Cancel::new();
    let patient: HashSet<String> = st(|s| {
        s.looking = Some(cancel.clone());
        s.library_error.clear();
        s.look_now = Some(LookProgress { current: String::new(), done: 0, total: 1, folders: 0 });
        s.look_clock = Some(Instant::now());
        s.patient.clone()
    });
    shell::live();
    spawn(async move {
        // 1. What was found before, at once.
        let remembered = shell::background(core::library_remembered).await;
        if let Some((plan, found)) = remembered {
            let show = st(|s| {
                let show = !found.is_empty() || s.library.is_none();
                if show {
                    if s.library.as_ref().is_none_or(|l| l.is_empty()) {
                        s.library = Some(found);
                    }
                    s.places = plan;
                }
                show
            });
            if show {
                refresh_models();
            }
        }
        // 2 to 4. Sweep, plan, read.
        let c = cancel.clone();
        let r = shell::background(move || {
            let sweeping = |p: LookProgress| {
                glib::MainContext::default().invoke(move || {
                    st(|s| s.look_now = Some(p));
                    shell::live();
                });
            };
            let planned = |plan: &[Place], suggestions: &[core::Suggestion], slow: &[String]| {
                let (plan, suggestions, slow) = (plan.to_vec(), suggestions.to_vec(), slow.to_vec());
                glib::MainContext::default().invoke(move || {
                    st(|s| {
                        s.places = plan;
                        s.seen_folders = suggestions;
                        for root in slow {
                            let place = Place::new(PlaceKind::Folder, root.clone(), true, "drive");
                            s.reports.insert(root, PlaceReport { place, state: "slow".into(), models: 0, new: 0, bytes: 0, reread: true });
                        }
                    });
                    shell::live();
                });
            };
            let progress = |p: LookProgress, report: Option<PlaceReport>| {
                glib::MainContext::default().invoke(move || {
                    st(|s| {
                        s.look_now = Some(p);
                        if let Some(r) = report {
                            s.reports.insert(r.place.path.clone(), r);
                        }
                    });
                    shell::live();
                });
            };
            core::library_look(force, &patient, &sweeping, &planned, &progress, &c)
        })
        .await
        .unwrap_or_else(|| Err("The look stopped unexpectedly.".into()));
        let again = st(|s| {
            match r {
                Ok(look) => {
                    s.library = Some(look.models);
                    s.places = look.plan;
                    s.new_paths = look.new_paths.into_iter().collect();
                    s.look_new = s.new_paths.len();
                    s.looked_at = fmt::now_iso();
                }
                Err(e) if e == core::CANCELLED || cancel.is_cancelled() => {
                    s.library.get_or_insert_with(Vec::new);
                }
                Err(e) => {
                    s.library.get_or_insert_with(Vec::new);
                    s.library_error = e;
                }
            }
            s.look_seconds = s.look_clock.map(|c| c.elapsed().as_secs_f64()).unwrap_or(0.0);
            s.looking = None;
            s.look_now = None;
            std::mem::take(&mut s.look_again)
        });
        if shell::app().closing.get() {
            return;
        }
        refresh_models();
        // Which models the llama.cpp in use can read (updates.md 4.3).
        crate::pages::updates::judge_library(false);
        if again {
            scan_library(false);
        }
    });
}

/// Redraws the Models page if it is showing, keeping the engine's projector in step.
fn refresh_models() {
    let model = model_setting();
    core::set_projector(if model.is_empty() { None } else { Some(core::projector_for(&model)) });
    shell::draw_engine_card();
    redraw();
}

/// The kind a model is listed under: chat, speech or search by meaning.
fn kind_of(m: &LocalModel) -> &'static str {
    if m.is_speech() {
        "speech"
    } else if m.is_embedding() {
        "embedding"
    } else {
        "chat"
    }
}

fn many(n: usize, one: &str) -> String {
    fmt::plural(n as i64, one, &format!("{one}s"))
}

fn sum(ms: &[&LocalModel]) -> i64 {
    ms.iter().map(|m| m.bytes).sum()
}

// ---- mounts ----------------------------------------------------------------------------

/// Mount points and their file system types, from `/proc/mounts`.
fn mounts() -> Vec<(String, String)> {
    let unescape = |s: &str| {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\' && i + 3 < b.len() && b[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c)) {
                out.push((b[i + 1] - b'0') * 64 + (b[i + 2] - b'0') * 8 + (b[i + 3] - b'0'));
                i += 4;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).to_string()
    };
    std::fs::read_to_string("/proc/mounts")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut f = l.split(' ');
            let _dev = f.next()?;
            let at = unescape(f.next()?);
            let kind = f.next()?.to_string();
            Some((at, kind))
        })
        .collect()
}

/// The mount point a path is on ("/" when none is closer).
fn mount_of(path: &str, mounts: &[(String, String)]) -> String {
    mounts
        .iter()
        .map(|(m, _)| m.as_str())
        .filter(|m| core::inside(path, m) || *m == "/")
        .max_by_key(|m| m.len())
        .unwrap_or("/")
        .to_string()
}

/// Whether a folder is a whole drive: the root or a mount point.
fn is_drive(path: &str, mounts: &[(String, String)]) -> bool {
    path == "/" || mounts.iter().any(|(m, _)| m == path)
}

/// Drives the editor can add: mounted under `/media`, `/run/media` or `/mnt`, not swept by
/// themselves and not added yet. (root, label, network)
fn removable(mounts: &[(String, String)]) -> Vec<(String, String, bool)> {
    let auto = core::automatic_roots();
    let added = core::lines("places-drives");
    let mut out: Vec<(String, String, bool)> = mounts
        .iter()
        .filter(|(m, _)| ["/media/", "/run/media/", "/mnt/"].iter().any(|b| m.starts_with(b)))
        .filter(|(m, _)| !auto.contains(m) && !added.contains(m))
        .map(|(m, kind)| {
            let network = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "fuse.sshfs", "sshfs", "davfs", "fuse.rclone"].contains(&kind.as_str());
            (m.clone(), fmt::file_name(m), network)
        })
        .collect();
    out.dedup_by(|a, b| a.0 == b.0);
    out
}

// ---- Library tab (11.9.2) --------------------------------------------------------------

pub(super) fn library_tab() -> gtk::Widget {
    if st(|s| s.places_page) {
        return places_page();
    }
    let Some(lib) = st(|s| s.library.clone()) else {
        return card(&row(12, &[spinner(20).upcast(), text(&t("library.looking"), 14.0, "soft").upcast()]), 18).upcast();
    };
    let panel = vbox(14);
    let mounts = mounts();
    let drives: HashSet<String> = lib.iter().map(|m| mount_of(&m.path, &mounts)).collect();
    let places = lib.iter().filter(|m| !m.place.is_empty()).map(|m| m.place.clone()).collect::<HashSet<_>>().len() + usize::from(lib.iter().any(|m| m.place.is_empty()));
    let all: Vec<&LocalModel> = lib.iter().collect();
    let summary = if lib.is_empty() {
        "No models on this computer yet".to_string()
    } else {
        format!("{} on this computer · {} · found in {} on {}", many(lib.len(), "model"), fmt::bytes(sum(&all)), many(places, "place"), many(drives.len(), "drive"))
    };
    let add = act("Add a folder or drive", false, Some(G::Add), open_places);
    let again = act("Look again", false, Some(G::Refresh), || scan_library(true));
    panel.append(&split(&text(&summary, 14.0, "soft"), &row(8, &[add.upcast(), again.upcast()]), 12));
    let err = st(|s| s.library_error.clone());
    if !err.is_empty() {
        panel.append(&text(&err, 13.0, "red"));
    }
    let looking = st(|s| s.looking.is_some() && s.look_now.is_some());
    if looking {
        panel.append(&look_card());
    }
    for slow in slow_places() {
        panel.append(&slow_banner(&slow, &lib));
    }
    if lib.is_empty() && !st(|s| s.looking.is_some()) {
        panel.append(&empty_library());
        return panel.upcast();
    }
    panel.append(&places_strip(&lib, &mounts));

    let filter = entry("Filter by name, publisher or architecture", "Filter models");
    filter.set_text(&st(|s| s.filter.clone()));
    filter.set_hexpand(true);
    let kind = st(|s| s.kind.clone());
    let mut pills: Vec<gtk::Widget> = Vec::new();
    for (key, name) in [("all", "All"), ("chat", "Chat"), ("speech", "Speech"), ("embedding", "Search by meaning")] {
        let n = if key == "all" { lib.len() } else { lib.iter().filter(|m| kind_of(m) == key).count() };
        if n == 0 && key != "all" {
            continue;
        }
        let k = key.to_string();
        pills.push(
            act(&format!("{name} {n}"), kind == key, None, move || {
                st(|s| s.kind = k.clone());
                redraw();
            })
            .upcast(),
        );
    }
    panel.append(&split(&row(6, &pills), &filter, 12));
    let groups = vbox(14);
    let g2 = groups.clone();
    filter.connect_changed(move |e| {
        st(|s| s.filter = e.text().to_string());
        fill_groups(&g2);
    });
    fill_groups(&groups);
    panel.append(&groups);
    panel.upcast()
}

fn fill_groups(slot: &gtk::Box) {
    clear_box(slot);
    let lib = library();
    let (kind, q, plan) = st(|s| (s.kind.clone(), s.filter.trim().to_string(), s.places.clone()));
    let current = [model_setting(), core::setting("embedding"), core::setting("speech")];
    let ql = q.to_lowercase();
    let shown: Vec<&LocalModel> = lib
        .iter()
        .filter(|m| kind == "all" || kind_of(m) == kind)
        .filter(|m| {
            let hay = format!("{} {} {} {}", m.title, m.publisher, m.info.as_ref().map(|i| i.architecture.as_str()).unwrap_or(""), m.origin);
            hay.to_lowercase().contains(&ql)
        })
        .collect();
    if shown.is_empty() {
        slot.append(&text("No models match.", 14.0, "muted"));
        return;
    }
    let order: Vec<String> = plan.iter().map(|p| p.path.clone()).collect();
    let mut keys: Vec<String> = Vec::new();
    for m in &shown {
        if !keys.contains(&m.place) {
            keys.push(m.place.clone());
        }
    }
    let rank = |k: &str| if k.is_empty() { usize::MAX } else { order.iter().position(|p| p == k).unwrap_or(usize::MAX - 1) };
    keys.sort_by_key(|k| rank(k));
    // One group starts open: the one holding the model in use, else the first.
    if st(|s| s.open_groups.is_empty()) {
        let first = keys.iter().find(|k| shown.iter().any(|m| m.place == **k && current.contains(&m.path))).unwrap_or(&keys[0]).clone();
        st(|s| s.open_groups.insert(first));
    }
    let filtering = !q.is_empty();
    for k in keys {
        let rows: Vec<&LocalModel> = shown.iter().filter(|m| m.place == k).copied().collect();
        let open = filtering || st(|s| s.open_groups.contains(&k));
        slot.append(&group(&k, &rows, open, &current, filtering));
    }
}

fn place_of(path: &str) -> Place {
    if path.is_empty() {
        return Place::new(PlaceKind::Imported, "", false, "chosen");
    }
    st(|s| s.places.iter().find(|p| p.path == path).cloned()).unwrap_or_else(|| Place::new(PlaceKind::Folder, path, false, "added"))
}

/// What a group or tile says under the place's name.
fn place_note(p: &Place) -> String {
    match p.kind {
        PlaceKind::Library => "only these can be deleted from here".into(),
        PlaceKind::Folder => "a folder you added".into(),
        PlaceKind::Imported => "files you chose one by one".into(),
        PlaceKind::LMStudio if p.why == "LM Studio settings" => format!("{}, read from LM Studio's settings", p.path),
        _ => p.path.clone(),
    }
}

fn group(place_path: &str, rows: &[&LocalModel], open: bool, current: &[String], filtering: bool) -> gtk::Widget {
    let place = place_of(place_path);
    let name = if place.kind == PlaceKind::Library { "Red String downloads".to_string() } else { place.name() };
    let head_ = column(
        2,
        &[
            head(&name, 17.0, "ink").upcast(),
            text(&format!("{} · {} · {}", many(rows.len(), "model"), fmt::bytes(sum(rows)), place_note(&place)), 12.5, "muted").upcast(),
        ],
    );
    let note: gtk::Widget = if matches!(place.kind, PlaceKind::Library | PlaceKind::Imported) {
        empty_widget()
    } else {
        label("Used where they are, never copied", "muted", 11.0).nowrap().upcast()
    };
    if !open {
        let key = place_path.to_string();
        let show = act(&format!("Show {}", rows.len()), false, None, move || {
            st(|s| s.open_groups.insert(key.clone()));
            redraw();
        });
        let right = row(12, &[note, show.upcast()]);
        return card(&split(&head_, &right, 12), 14).upcast();
    }
    let stack = vbox(8);
    stack.append(&split(&head_, &note, 12));
    let mut ordered: Vec<&LocalModel> = rows.to_vec();
    ordered.sort_by(|a, b| current.contains(&b.path).cmp(&current.contains(&a.path)).then_with(|| newsroom::text::cmp_ignore_case(&a.title, &b.title)));
    let whole = filtering || st(|s| s.whole_groups.contains(place_path));
    let n = if whole { ordered.len() } else { ordered.len().min(3) };
    for m in &ordered[..n] {
        stack.append(&model_row(m));
    }
    if !whole && ordered.len() > 3 {
        let key = place_path.to_string();
        let all = act("Show all", false, None, move || {
            st(|s| s.whole_groups.insert(key.clone()));
            redraw();
        });
        stack.append(&row(8, &[text(&format!("+ {} more", ordered.len() - 3), 13.0, "muted").upcast(), all.upcast()]));
    }
    stack.upcast()
}

// ---- places strip and look progress ----------------------------------------------------

fn tile_state(p: &Place) -> (String, &'static str) {
    st(|s| {
        if let (Some(now), true) = (&s.look_now, s.looking.is_some()) {
            if now.current == p.path {
                return ("Reading".into(), "amber");
            }
        }
        let Some(r) = s.reports.get(&p.path) else {
            return (if s.looking.is_some() { "Waiting".into() } else { String::new() }, "muted");
        };
        match r.state.as_str() {
            "missing" => return ("Not connected".into(), "red"),
            "slow" => return ("Slow".into(), "amber"),
            _ => {}
        }
        if r.new > 0 {
            return (format!("{} new", r.new), "green");
        }
        (if r.reread { String::new() } else { "Unchanged".into() }, "muted")
    })
}

/// The end of a place's path that names it: `.ollama/models`, `huggingface/hub`.
fn place_short(path: &str) -> String {
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let last = parts.last().copied().unwrap_or("");
    if parts.len() >= 2 && ["models", "hub", "exports", "outputs"].contains(&last) {
        format!("{}/{}", parts[parts.len() - 2], last)
    } else {
        last.to_string()
    }
}

fn places_strip(lib: &[LocalModel], mounts: &[(String, String)]) -> gtk::Widget {
    let mut tiles: Vec<gtk::Widget> = Vec::new();
    for p in st(|s| s.places.clone()) {
        let ms: Vec<&LocalModel> = lib.iter().filter(|m| m.place == p.path).collect();
        let (state, tone) = tile_state(&p);
        // Empty automatic places stay on the Places page; the strip shows where models are.
        if ms.is_empty() && p.auto && !matches!(state.as_str(), "Reading" | "Slow" | "Not connected") {
            continue;
        }
        let badge = if p.kind == PlaceKind::Library { "App" } else if p.auto { "Auto" } else { "Folder" };
        let where_ = if p.kind == PlaceKind::Library {
            "Downloaded here".to_string()
        } else if !p.auto {
            "You added it".to_string()
        } else {
            format!("{} · {}", mount_of(&p.path, mounts), if p.why == "LM Studio settings" { "from its settings".to_string() } else { place_short(&p.path) })
        };
        let name = if p.kind == PlaceKind::Folder {
            let leaf = fmt::file_name(p.path.trim_end_matches('/'));
            if leaf.is_empty() { p.path.clone() } else { leaf }
        } else {
            p.name()
        };
        let body = vbox(3);
        body.append(&split(&text(&name, 14.0, "ink").lines(1), &label(badge, "muted", 11.0).nowrap(), 8));
        body.append(&text(&format!("{} · {}", many(ms.len(), "model"), fmt::bytes(sum(&ms))), 12.5, "soft"));
        body.append(&text(&where_, 12.0, "muted").lines(1));
        if !state.is_empty() {
            body.append(&label(&state, tone, 11.0).nowrap());
        }
        let path = p.path.clone();
        let tile_ = tile(&body, &p.name(), None, move || {
            st(|s| {
                s.open_groups.clear();
                s.open_groups.insert(path.clone());
            });
            redraw();
        });
        tile_.set_size_request(190, -1);
        tile_.set_hexpand(false);
        tile_.set_tooltip_text(Some(&p.path));
        tiles.push(tile_.upcast());
    }
    let plus = vbox(4);
    plus.append(&glyph(G::Add, 16, Some("red")));
    plus.append(&text("Add a place", 13.5, "soft"));
    let add = tile(&plus, "Add a place", None, open_places);
    add.set_size_request(150, -1);
    add.set_hexpand(false);
    tiles.push(add.upcast());
    let (looking, at, new) = st(|s| (s.looking.is_some(), s.looked_at.clone(), s.look_new));
    let checked = if looking {
        "looking now".to_string()
    } else if at.is_empty() {
        String::new()
    } else {
        format!("checked {}{}", fmt::ago(&at).trim(), if new > 0 { format!(", {new} new") } else { ", nothing new".into() })
    };
    let title = row(
        8,
        &[head("Where your models are", 17.0, "ink").upcast(), text(&if checked.is_empty() { String::new() } else { format!("· {checked}") }, 13.0, "muted").upcast()],
    );
    let manage = act("Manage places", false, None, open_places);
    column(10, &[split(&title, &manage, 12).upcast(), pane::flow(10, &tiles).upcast()]).upcast()
}

fn open_places() {
    st(|s| s.places_page = true);
    redraw();
}

fn look_line(n: &LookProgress, secs: f64) -> (String, String) {
    let title = format!("Looking for models · {} of {} places done", n.done, n.total);
    let where_ = if n.current.is_empty() { "Starting".to_string() } else { n.current.clone() };
    let folders = if n.folders > 0 { format!(" · {} folders read", fmt::n0(n.folders as i64)) } else { String::new() };
    (title, format!("{where_}{folders} · {secs:.0} s"))
}

fn look_card() -> gtk::Widget {
    let (now, secs) = st(|s| (s.look_now.clone().unwrap_or(LookProgress { current: String::new(), done: 0, total: 1, folders: 0 }), s.look_clock.map(|c| c.elapsed().as_secs_f64()).unwrap_or(0.0)));
    let (t1, t2) = look_line(&now, secs);
    let title = text(&t1, 14.0, "ink");
    let detail = text(&t2, 12.5, "muted");
    let bar = progress(now.done as f64, now.total.max(1) as f64, true, "Looking for models");
    if now.total <= 1 && now.done == 0 {
        bar.pulse();
    }
    UI.with(|u| u.borrow_mut().look = Some((title.clone(), detail.clone(), bar.clone())));
    let stop = act("Stop", false, Some(G::Stop), || {
        if let Some(c) = st(|s| s.looking.clone()) {
            c.cancel();
        }
    });
    let top = split(&column(4, &[title.upcast(), detail.upcast()]), &stop, 12);
    let col = column(
        8,
        &[top.upcast(), bar.upcast(), text("You can use the app meanwhile. Models already known show at once; new ones are marked.", 12.5, "muted").upcast()],
    );
    card(&col, 14).upcast()
}

/// Updates the progress card in place; redraws the tab when a place was reported.
pub(super) fn live_look() {
    let (now, secs, reports, looking) = st(|s| (s.look_now.clone(), s.look_clock.map(|c| c.elapsed().as_secs_f64()).unwrap_or(0.0), s.reports.len(), s.looking.is_some()));
    let key = format!("{reports}|{looking}");
    let changed = UI.with(|u| {
        let mut u = u.borrow_mut();
        let c = !u.look_key.is_empty() && u.look_key != key;
        u.look_key = key;
        c
    });
    if changed && st(|s| s.tab == 1 && !s.places_page) {
        redraw();
        return;
    }
    let Some(n) = now else { return };
    if let Some((title, detail, bar)) = UI.with(|u| u.borrow().look.clone()) {
        let (t1, t2) = look_line(&n, secs);
        title.set_text(&t1);
        detail.set_text(&t2);
        if n.total <= 1 && n.done == 0 {
            bar.pulse();
        } else {
            bar.set_fraction((n.done as f64 / n.total.max(1) as f64).clamp(0.0, 1.0));
        }
    }
}

fn slow_places() -> Vec<String> {
    st(|s| {
        let mut v: Vec<String> = s
            .reports
            .values()
            .filter(|r| r.state == "slow" && !s.skipped_slow.contains(&r.place.path) && !s.patient.contains(&r.place.path))
            .map(|r| r.place.path.clone())
            .collect();
        v.sort();
        v
    })
}

fn slow_banner(path: &str, lib: &[LocalModel]) -> gtk::Widget {
    let found = lib.iter().filter(|m| m.place == path).count();
    let p1 = path.to_string();
    let keep = act("Keep looking", true, None, move || {
        st(|s| s.patient.insert(p1.clone()));
        scan_library(true);
    });
    let p2 = path.to_string();
    let choose = act("Choose a folder in it…", false, None, move || {
        let p = p2.clone();
        open_folder(move |folder| {
            let folder = folder.to_string_lossy().to_string();
            let mut places: Vec<String> = core::lines("places").into_iter().filter(|x| *x != p).collect();
            places.push(folder);
            core::set_lines("places", &places);
            let drives: Vec<String> = core::lines("places-drives").into_iter().filter(|x| *x != p).collect();
            core::set_lines("places-drives", &drives);
            st(|s| s.reports.remove(&p));
            scan_library(false);
        });
    });
    let p3 = path.to_string();
    let skip = act("Skip it", false, None, move || {
        st(|s| s.skipped_slow.insert(p3.clone()));
        redraw();
    });
    let body = column(
        8,
        &[
            row(8, &[glyph(G::Warning, 15, Some("amber")).upcast(), head("Slow drive", 17.0, "ink").upcast()]).upcast(),
            text(
                &format!(
                    "{path} answers slowly, so it was paused after 15 seconds. {} found there so far {} listed.",
                    many(found, "model"),
                    if found == 1 { "is" } else { "are" }
                ),
                13.5,
                "soft",
            )
            .upcast(),
            text("Pointing at the folder that holds the models, not the whole drive, makes it quick.", 12.5, "muted").upcast(),
            row(8, &[keep.upcast(), choose.upcast(), skip.upcast()]).upcast(),
        ],
    );
    add_dyn(&body, "& { background-color: #241C12; border: 1px solid #6B4A1E; border-radius: 8px; padding: 12px 16px; }");
    body.upcast()
}

// ---- empty state (11.9.4) --------------------------------------------------------------

fn empty_library() -> gtk::Widget {
    let home = core::home();
    let known = core::known_places();
    let secs = st(|s| s.look_seconds);
    let looked = vbox(6);
    looked.append(&label(&format!("Where it looked · {secs:.1} s"), "muted", 11.0).nowrap());
    let j = |parts: &[&str]| newsroom::stores::join(&home, parts);
    for (kind, fallback) in [
        (PlaceKind::Ollama, j(&[".ollama", "models"])),
        (PlaceKind::LMStudio, j(&[".lmstudio", "models"])),
        (PlaceKind::HuggingFace, j(&[".cache", "huggingface", "hub"])),
        (PlaceKind::Unsloth, j(&[".unsloth", "studio"])),
    ] {
        let place = known.iter().find(|p| p.kind == kind);
        let name = Place::new(kind, "", true, "").name();
        let left = column(2, &[text(&name, 13.5, "ink").upcast(), text(place.map(|p| p.path.as_str()).unwrap_or(&fallback), 12.0, "muted").upcast()]);
        looked.append(&split(&left, &label(if place.is_none() { "Not installed" } else { "No GGUF files" }, "muted", 11.0).nowrap(), 12));
    }
    let roots = core::automatic_roots();
    let left = column(2, &[text("Drives", 13.5, "ink").upcast(), text(&format!("{} · 4 levels", roots.join(", ")), 12.0, "muted").upcast()]);
    looked.append(&split(&left, &label("Nothing matching", "muted", 11.0).nowrap(), 12));
    let picks = act("See picks for this computer", true, None, || {
        st(|s| s.tab = 0);
        redraw();
    });
    let add = act("Add a folder or drive", false, None, open_places);
    let choose = act("Choose a GGUF file…", false, None, import);
    let main = card(
        &column(
            12,
            &[
                glyph(G::Processing, 30, Some("red")).upcast(),
                head("No models found in the usual places", 21.0, "ink").upcast(),
                text(
                    &format!(
                        "Red String looked on {} for Ollama, LM Studio, Hugging Face and Unsloth, and in its own downloads. If you keep models somewhere else, add that folder; otherwise download one picked for this computer.",
                        roots.join(" and ")
                    ),
                    14.0,
                    "muted",
                )
                .upcast(),
                row(8, &[picks.upcast(), add.upcast(), choose.upcast()]).upcast(),
                looked.upcast(),
            ],
        ),
        20,
    );
    let side = column(
        12,
        &[
            card(
                &column(
                    6,
                    &[
                        head("Already use another app?", 16.0, "ink").upcast(),
                        text("Ollama, LM Studio and Unsloth keep their models in their own folders. If you moved them, Red String reads the new place from the app's settings or OLLAMA_MODELS. If it still missed them, add the folder: the models are used where they are and nothing is copied.", 13.0, "soft").upcast(),
                    ],
                ),
                16,
            )
            .upcast(),
            card(
                &column(
                    6,
                    &[
                        head("Kept on a USB or network drive?", 16.0, "ink").upcast(),
                        text("Those are only searched once you add them, so a sleeping disk never slows Models down. When the drive is unplugged its models are hidden, not forgotten.", 13.0, "soft").upcast(),
                    ],
                ),
                16,
            )
            .upcast(),
        ],
    );
    pane::main_side(&main, &side, 340, false).upcast()
}

// ---- Places page (11.9.5) --------------------------------------------------------------

fn add_place(path: &str) {
    let path = path.trim().trim_matches('"').trim();
    if path.is_empty() {
        return;
    }
    if !std::path::Path::new(path).is_dir() {
        shell::notify("That folder was not found", path, Severity::Warning, None);
        return;
    }
    let full = core::norm_path(path);
    let drive = is_drive(&full, &mounts());
    let key = if drive { "places-drives" } else { "places" };
    let mut list = core::lines(key);
    list.push(full.clone());
    core::set_lines(key, &list);
    let hidden: Vec<String> = core::lines("places-hidden").into_iter().filter(|p| *p != full).collect();
    core::set_lines("places-hidden", &hidden);
    st(|s| s.place_draft.clear());
    shell::report(&format!("Looking in {full}."));
    scan_library(drive);
    redraw();
}

fn link(title: &str, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    b.set_child(Some(&text(title, 13.0, "red").nowrap()));
    add_dyn(&b, "button& { background: transparent; border: none; box-shadow: none; padding: 0; min-height: 0; min-width: 0; } button&:hover label { text-decoration: underline; }");
    set_name(&b, title);
    b.connect_clicked(move |_| action());
    b
}

fn close_places() {
    st(|s| s.places_page = false);
    redraw();
}

fn places_page() -> gtk::Widget {
    let lib = library();
    let main = vbox(16);
    let back = row(
        6,
        &[
            link("Models", close_places).upcast(),
            text("›", 13.0, "muted").upcast(),
            link("Library", close_places).upcast(),
            text("›", 13.0, "muted").upcast(),
            text("Places", 13.0, "soft").upcast(),
        ],
    );
    main.append(&column(
        6,
        &[
            back.upcast(),
            head("Where to look for models", 26.0, "ink").upcast(),
            text("Red String finds Ollama, LM Studio, Hugging Face and Unsloth on every fixed drive by itself. Add any other folder or drive here.", 14.0, "soft").upcast(),
        ],
    ));

    // Add box
    let bx = entry("A folder, such as /mnt/models", "Folder to add");
    bx.set_text(&st(|s| s.place_draft.clone()));
    bx.set_size_request(320, -1);
    bx.set_hexpand(true);
    bx.connect_changed(|e| st(|s| s.place_draft = e.text().to_string()));
    bx.connect_activate(|e| add_place(&e.text()));
    let choose = act("Choose folder…", false, None, || open_folder(|f| add_place(&f.to_string_lossy())));
    let b2 = bx.clone();
    let add = act("Add", true, None, move || add_place(&b2.text()));
    let mounts = mounts();
    let fixed = core::automatic_roots();
    let mut others: Vec<gtk::Widget> = vec![text("Or a whole drive:", 13.0, "muted").upcast()];
    for (root, name, network) in removable(&mounts) {
        let l = format!("{root} · {} ({})", if name.is_empty() { "Drive" } else { &name }, if network { "network" } else { "USB" });
        others.push(act(&l, false, None, move || add_place(&root)).upcast());
    }
    others.push(text(&format!("{} {} already covered", fixed.join(" and "), if fixed.len() == 1 { "is" } else { "are" }), 12.5, "muted").upcast());
    let add_card = column(
        10,
        &[
            head("Add a folder or a whole drive", 16.0, "ink").upcast(),
            split(&bx, &row(8, &[choose.upcast(), add.upcast()]), 12).upcast(),
            pane::flow(8, &others).upcast(),
        ],
    );
    main.append(&card(&add_card, 18));

    // Folders you added
    let added = vbox(10);
    added.append(&section_title("Folders you added", Some(label("Looked through to 6 levels deep", "muted", 11.0).nowrap().upcast())));
    let mut paths = core::lines("places");
    paths.extend(core::lines("places-drives"));
    if paths.is_empty() {
        added.append(&text("None yet.", 13.5, "muted"));
    }
    for path in paths {
        let n = core::norm_path(&path);
        let ms: Vec<&LocalModel> = lib.iter().filter(|m| m.place == n).collect();
        let missing = st(|s| s.reports.get(&n).is_some_and(|r| r.state == "missing"));
        let note = if missing {
            "Drive not connected · models from the last look are hidden until it's back".to_string()
        } else {
            let mut s = format!("{} · {}", many(ms.len(), "model"), fmt::bytes(sum(&ms)));
            if !ms.is_empty() {
                s.push_str(" · ");
                s.push_str(&ms.iter().take(3).map(|m| m.title.as_str()).collect::<Vec<_>>().join(", "));
            }
            s
        };
        let p = path.clone();
        let remove = act("Remove", false, None, move || {
            let places: Vec<String> = core::lines("places").into_iter().filter(|x| *x != p).collect();
            core::set_lines("places", &places);
            let drives: Vec<String> = core::lines("places-drives").into_iter().filter(|x| *x != p).collect();
            core::set_lines("places-drives", &drives);
            st(|s| s.reports.remove(&core::norm_path(&p)));
            scan_library(false);
            redraw();
        });
        let left = column(3, &[text(&path, 14.0, "ink").upcast(), text(&note, 12.5, if missing { "amber" } else { "muted" }).lines(2).upcast()]);
        added.append(&card(&split(&left, &remove, 12), 14));
    }
    main.append(&added);

    // Found by itself
    let auto = vbox(10);
    auto.append(&section_title(
        "Found by itself",
        Some(label(&format!("Fixed drives {} · 4 levels deep, system folders skipped", fixed.join(" and ")), "muted", 11.0).nowrap().upcast()),
    ));
    for p in st(|s| s.places.clone()).into_iter().filter(|p| p.auto && p.kind != PlaceKind::Library) {
        let ms: Vec<&LocalModel> = lib.iter().filter(|m| m.place == p.path).collect();
        let open = st(|s| s.open_places.contains(&p.path));
        let why = match p.why.as_str() {
            "default" | "Unsloth Studio" | "LM Studio settings" | "system" => String::new(),
            w if w.starts_with("found in ") => String::new(),
            w => format!(" ({w})"),
        };
        let count = if ms.is_empty() { "Nothing yet".to_string() } else { format!("{} · {}", many(ms.len(), "model"), fmt::bytes(sum(&ms))) };
        let k = p.path.clone();
        let expand = icon_button(if open { G::ChevronUp } else { G::ChevronDown }, if open { "Hide what it found" } else { "Show what it found" }, move || {
            st(|s| {
                if !s.open_places.remove(&k) {
                    s.open_places.insert(k.clone());
                }
            });
            redraw();
        });
        let h = p.path.clone();
        let hide = act("Hide", false, None, move || {
            let mut hidden = core::lines("places-hidden");
            hidden.push(h.clone());
            core::set_lines("places-hidden", &hidden);
            scan_library(false);
            redraw();
        });
        let head_ = split(
            &column(3, &[text(&p.name(), 14.5, "ink").upcast(), text(&format!("{}{why}", p.path), 12.5, "muted").upcast()]),
            &row(10, &[text(&count, 13.0, "soft").upcast(), expand.upcast(), hide.upcast()]),
            12,
        );
        let c = vbox(8);
        c.append(&head_);
        if open {
            if !ms.is_empty() {
                c.append(&text(&ms.iter().map(|m| m.title.as_str()).collect::<Vec<_>>().join(" · "), 13.0, "soft"));
            }
            let how = match p.kind {
                PlaceKind::Ollama => "Read from Ollama's manifests; each name points at its weight file in blobs. Nothing is copied or moved.",
                PlaceKind::LMStudio if p.why == "LM Studio settings" => "The folder named in LM Studio's own settings.",
                PlaceKind::HuggingFace => "Hugging Face's download cache, read where it is.",
                PlaceKind::Unsloth => "Unsloth Studio's exports, and unsloth repos in the Hugging Face cache.",
                _ => "",
            };
            if !how.is_empty() {
                c.append(&text(how, 12.5, "muted"));
            }
        }
        auto.append(&card(&c, 14));
    }
    main.append(&auto);

    // Also seen while looking
    let dismissed = core::lines("places-dismissed");
    let places_ = core::lines("places");
    let suggestions: Vec<core::Suggestion> = st(|s| s.seen_folders.clone()).into_iter().filter(|s| !dismissed.contains(&s.path) && !places_.contains(&s.path)).collect();
    if !suggestions.is_empty() {
        let seen = vbox(10);
        seen.append(&section_title("Also seen while looking", None));
        for s in suggestions {
            let (p1, p2) = (s.path.clone(), s.path.clone());
            let add = act(&format!("Add {}", s.path), true, None, move || add_place(&p1));
            let later = act("Not now", false, None, move || {
                let mut d = core::lines("places-dismissed");
                d.push(p2.clone());
                core::set_lines("places-dismissed", &d);
                redraw();
            });
            let line = text(&format!("{} has {} ({}) that belong to no app", s.path, many(s.files.max(0) as usize, "GGUF file"), fmt::bytes(s.bytes)), 13.5, "soft");
            seen.append(&card(&split(&line, &row(8, &[add.upcast(), later.upcast()]), 12), 14));
        }
        main.append(&seen);
    }

    // Hidden
    let hidden = core::lines("places-hidden");
    if !hidden.is_empty() {
        let c = vbox(8);
        c.append(&text(&format!("Hidden: {}", many(hidden.len(), "place")), 13.5, "soft"));
        let list = vbox(6);
        for h in hidden {
            let p = h.clone();
            let again = act("Show again", false, None, move || {
                let rest: Vec<String> = core::lines("places-hidden").into_iter().filter(|x| *x != p).collect();
                core::set_lines("places-hidden", &rest);
                scan_library(false);
                redraw();
            });
            list.append(&split(&text(&h, 12.5, "muted"), &again, 12));
        }
        c.append(&list);
        main.append(&card(&c, 14));
    }

    let side = column(
        12,
        &[
            card(
                &column(
                    8,
                    &[
                        label("How looking works", "muted", 11.0).nowrap().upcast(),
                        text("Each app's own folders first: its default, its environment variable, and the folder its settings name.", 13.0, "soft").upcast(),
                        text("Then a shallow pass over your home folder and the drives mounted under /media, /run/media and /mnt for those apps' folders, skipping system folders such as /usr, /var and /proc, and code folders.", 13.0, "soft").upcast(),
                        text("What it found is remembered. Next time only folders that changed are read again, so opening Models is instant.", 13.0, "soft").upcast(),
                        text("USB and network drives are only searched when you add them.", 13.0, "soft").upcast(),
                    ],
                ),
                16,
            )
            .upcast(),
            card(
                &column(
                    8,
                    &[
                        label("Hide vs remove", "muted", 11.0).nowrap().upcast(),
                        text("Hide stops looking in a found place. Remove forgets a folder you added. Neither touches a file.", 13.0, "soft").upcast(),
                    ],
                ),
                16,
            )
            .upcast(),
        ],
    );
    pane::main_side(&main, &side, 320, false).upcast()
}
