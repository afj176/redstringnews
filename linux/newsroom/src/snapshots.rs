//! Copies of web sources as they stood when a story cited them (Snapshots.cs, `shared/spec/data.md`
//! section 13), so a page that later changes or disappears can still be shown. Copies stay on
//! this computer and are never sent anywhere.
//!
//! Fetching is not done here: the caller passes the research module's guarded client
//! (`Research.Raw`: public addresses only, size-capped, success status required) as [`Fetch`].

use crate::desk::{Article, Desk};
use crate::holdings::Snapshot;
use crate::{Cancel, Error, Result};

/// Fetches a page: its bytes and media type (`""` when unknown). `Research.Raw` on Windows.
pub type Fetch<'a> = &'a dyn Fn(&str, &Cancel) -> Result<(Vec<u8>, String)>;

/// Keeps a copy of a source now. Returns the copy, or `None` for sources that are not web pages.
pub fn keep(desk: &Desk, source: &Article, fetch: Fetch, cancel: &Cancel) -> Result<Option<Snapshot>> {
    if !source.url.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("http")) {
        return Ok(None);
    }
    let (bytes, media) = fetch(&source.url, cancel)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let hash = crate::sha256_hex(&bytes);
    // An unchanged page needs no second copy.
    if let Some(last) = desk.snapshots(source.id)?.into_iter().next() {
        if last.sha256 == hash && std::path::Path::new(&last.file).exists() {
            return Ok(Some(last));
        }
    }
    let folder = desk.root().join("snapshots");
    std::fs::create_dir_all(&folder)?;
    let ext = match media.as_str() {
        "application/pdf" => ".pdf",
        "application/json" => ".json",
        "text/plain" => ".txt",
        "text/xml" | "application/xml" => ".xml",
        _ => ".html",
    };
    let taken = chrono::Utc::now();
    let file = folder.join(format!("{}-{}{ext}", source.id, taken.format("%Y%m%d%H%M%S")));
    cancel.check()?;
    desk.write_file(&file, &bytes)?;
    desk.add_snapshot(source.id, &crate::iso(taken), &hash, &file.to_string_lossy(), "")?;
    Ok(desk.snapshots(source.id)?.into_iter().next())
}

/// Keeps copies of every web source a draft cites that has no copy yet. Returns how many were
/// kept. Network, file and timeout failures are reported and skipped; cancellation stops.
pub fn keep_cited(desk: &Desk, cited: &[i64], fetch: Fetch, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<usize> {
    let mut kept = 0;
    for id in crate::text::distinct(cited.iter().copied()) {
        let Some(a) = desk.article_by_id(id)? else { continue };
        if !desk.snapshots(id)?.is_empty() {
            continue;
        }
        match keep(desk, &a, fetch, cancel) {
            Ok(Some(_)) => {
                kept += 1;
                progress(&format!("Kept a copy of {}", a.domain()));
            }
            Ok(None) => {}
            Err(e @ (Error::Http(..) | Error::Io(_) | Error::Timeout(_))) if !cancel.is_cancelled() => {
                progress(&format!("Could not keep a copy of {}: {e}", a.domain()));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(kept)
}
