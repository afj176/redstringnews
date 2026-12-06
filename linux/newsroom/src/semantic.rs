//! Search by meaning (Semantic.cs, `shared/spec/data.md` section 10).
//!
//! The vector side (stamps, preparing the vec0 tables, catching up, query prefixes, merging with
//! word search) is here. Running the embedding model is not: it goes through the [`Embedder`]
//! trait, which the models module implements with a local llama.cpp `llama-server`
//! (`--embedding`, context 2048, `--pooling mean` when the GGUF has no pooling type).
//!
//! Plug an engine into a desk with [`crate::desk::Desk::set_embedder`]; [`Vectors`] is then
//! `desk.vectors()` (C# `Desk.Vectors`, class `Embedder`).

use crate::desk::{Article, Desk};
use crate::text;
use crate::{Cancel, Error, Result};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

/// The default search model, installed the first time it is needed.
pub const DEFAULT_REPO: &str = "ggml-org/bge-small-en-v1.5-Q8_0-GGUF";

/// Runs an embedding model. Implemented by the models module.
pub trait Embedder: Send {
    /// Installs the first (smallest) weight of `repo` into the model library under `root`
    /// (`models/{owner}_{repo}/{revision}/{file}`), verified against its LFS hash and size, and
    /// returns the installed file's absolute path. `progress(done, total)` reports bytes;
    /// `total` is 0 when unknown.
    fn install(&mut self, repo: &str, root: &Path, progress: &dyn Fn(u64, u64), cancel: &Cancel) -> Result<String>;

    /// Makes sure the engine is running `model` (starting or restarting it as needed).
    fn ready(&mut self, model: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()>;

    /// Embeds texts with the running model, one float vector per text, in order.
    fn embed(&mut self, texts: &[String], cancel: &Cancel) -> Result<Vec<Vec<f32>>>;
}

struct State {
    engine: Box<dyn Embedder>,
    stamp: String,
    path: String,
}

/// Embeds everything the newsroom stores, passages and facts alike, into sqlite-vec so it can be
/// searched by meaning. Calls are serialised by one gate, as on Windows.
pub struct Vectors {
    gate: Mutex<State>,
}

impl Vectors {
    pub fn new(engine: Box<dyn Embedder>) -> Vectors {
        Vectors { gate: Mutex::new(State { engine, stamp: String::new(), path: String::new() }) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The embedding model file: the `embedding` setting when that file exists, otherwise the
    /// default model, installed now and recorded in the setting.
    fn model(state: &mut State, desk: &Desk, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<String> {
        let chosen = desk.setting("embedding")?;
        if !chosen.is_empty() && Path::new(&chosen).is_file() {
            return Ok(chosen);
        }
        progress("Installing the search model (about 36 MB, once)");
        let report = |done: u64, total: u64| {
            if total > 0 {
                progress(&format!("Installing the search model: {}%", 100 * done / total));
            } else {
                progress("Installing the search model");
            }
        };
        let installed = state.engine.install(DEFAULT_REPO, desk.root(), &report, cancel)?;
        desk.set("embedding", &installed)?;
        Ok(installed)
    }

    fn engine(state: &mut State, desk: &Desk, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<()> {
        state.path = Vectors::model(state, desk, progress, cancel)?;
        let path = state.path.clone();
        state.engine.ready(&path, progress, cancel)?;
        let current = stamp(Path::new(&path))?;
        if current != state.stamp {
            let probe = state.engine.embed(&["probe".to_string()], cancel)?;
            let dimensions = probe.first().map_or(0, Vec::len);
            desk.prepare_vectors(&current, dimensions)?;
            state.stamp = current;
        }
        Ok(())
    }

    /// The vector for a search, or `None` when vector search cannot run on this computer.
    pub fn query(&self, desk: &Desk, text_: &str, progress: &dyn Fn(&str), cancel: &Cancel) -> Result<Option<Vec<f32>>> {
        if !desk.can_search_vectors() {
            return Ok(None);
        }
        let mut state = self.lock();
        Vectors::engine(&mut state, desk, progress, cancel)?;
        let q = as_query(&state.path, text_);
        let mut v = state.engine.embed(&[q], cancel)?;
        Ok(if v.is_empty() { None } else { Some(v.remove(0)) })
    }

    /// Embeds texts as documents (not searches), for comparing them with each other.
    pub fn documents(&self, desk: &Desk, texts: &[String], progress: &dyn Fn(&str), cancel: &Cancel) -> Result<Vec<Vec<f32>>> {
        let mut state = self.lock();
        Vectors::engine(&mut state, desk, progress, cancel)?;
        state.engine.embed(texts, cancel)
    }

    /// Embeds every passage and fact that has no vector yet, newest passages first, at most
    /// `limit` (C# default `int.MaxValue`). Returns how many were embedded.
    pub fn catch_up(&self, desk: &Desk, progress: &dyn Fn(&str), cancel: &Cancel, limit: usize) -> Result<usize> {
        if !desk.can_search_vectors() {
            return Ok(0);
        }
        let mut state = self.lock();
        let mut done = 0usize;
        let h = desk.holdings()?;
        let total = (h.passages - h.embedded).max(0) as usize;
        for facts in [false, true] {
            while done < limit {
                let rows = desk.unembedded(facts, 32)?;
                if rows.is_empty() {
                    break;
                }
                Vectors::engine(&mut state, desk, progress, cancel)?;
                let texts: Vec<String> = rows.iter().map(|(_, t)| text::left16(t, 1600)).collect();
                let vectors = state.engine.embed(&texts, cancel)?;
                if vectors.len() != rows.len() {
                    return Err(Error::InvalidOperation("The search model returned the wrong number of vectors.".into()));
                }
                let put: Vec<(i64, Vec<f32>)> = rows.iter().map(|r| r.0).zip(vectors).collect();
                desk.put_vectors(facts, &put)?;
                done += rows.len();
                if !facts {
                    progress(&format!("Indexing for search: {} of {} passages", done.min(total), total));
                }
            }
        }
        Ok(done)
    }
}

/// The stamp of an embedding model file: `v3|{file name}|{size in bytes}`.
pub fn stamp(path: &Path) -> Result<String> {
    let size = std::fs::metadata(path)?.len();
    Ok(format!("v3|{}|{}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), size))
}

/// BGE models retrieve better when a search is introduced as one.
pub fn as_query(model_path: &str, text_: &str) -> String {
    let name = Path::new(model_path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if text::contains_ignore_case(&name, "bge") {
        format!("Represent this sentence for searching relevant passages: {text_}")
    } else {
        text_.to_string()
    }
}

/// Stored sources ranked by words and meaning together, best first, at most 10. Sources marked
/// confidential are left out unless `confidential` is true: this feeds web research.
pub fn search(desk: &Desk, query: &str, progress: &dyn Fn(&str), cancel: &Cancel, confidential: bool) -> Result<Vec<Article>> {
    let secret: HashSet<i64> = if confidential { HashSet::new() } else { desk.confidential()? };
    let mut vector = None;
    if let Some(v) = desk.vectors() {
        let attempt = v.catch_up(desk, progress, cancel, 4000).and_then(|_| v.query(desk, query, progress, cancel));
        match attempt {
            Ok(q) => vector = q,
            Err(e @ (Error::Http(..) | Error::Io(_) | Error::InvalidOperation(_) | Error::Timeout(_))) if !cancel.is_cancelled() => {
                progress(&format!("Search by meaning is unavailable, so this search uses words only: {e}"));
            }
            Err(e) => return Err(e),
        }
    }
    let found = desk.find(query, vector.as_deref(), 40)?;
    let articles = text::distinct(found.iter().map(|(p, _)| p.article).filter(|a| !secret.contains(a)));
    let mut out = Vec::new();
    for id in articles {
        if out.len() == 10 {
            break;
        }
        if let Some(a) = desk.article_by_id(id)? {
            out.push(a);
        }
    }
    Ok(out)
}
