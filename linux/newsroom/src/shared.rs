//! Finds and loads the files every app shares (`shared/`): prompts, strings, design tokens, the
//! ontology, the connection patterns, the breakers and fixtures.
//!
//! The folder is looked for, in order, at:
//! 1. `$REDSTRING_SHARED` (when set and not empty);
//! 2. `../share/redstringnews/` next to the running binary (the installed layout:
//!    `usr/bin/redstringnews` and `usr/share/redstringnews/{design,strings,prompts,ontology,patterns,breakers,lenses,packs,harvest,guide,stories,fixtures}`);
//! 3. the repository's `shared/` folder, found by walking up from the binary and from this
//!    crate's source folder (development builds).

use crate::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn looks_shared(p: &Path) -> bool {
    p.join("prompts").is_dir() && p.join("strings").is_dir()
}

fn locate() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("REDSTRING_SHARED").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(v));
    }
    let exe = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    if let Some(dir) = &exe {
        let installed = dir.join("..").join("share").join("redstringnews");
        if looks_shared(&installed) {
            return Some(installed);
        }
    }
    let starts = exe.into_iter().chain(std::iter::once(PathBuf::from(env!("CARGO_MANIFEST_DIR"))));
    for start in starts {
        let mut at = Some(start.as_path());
        while let Some(dir) = at {
            let candidate = dir.join("shared");
            if looks_shared(&candidate) {
                return Some(candidate);
            }
            at = dir.parent();
        }
    }
    None
}

/// The shared folder.
pub fn root() -> Result<PathBuf> {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(locate)
        .clone()
        .ok_or_else(|| Error::Other("The shared files (prompts, strings, fixtures) were not found. Set REDSTRING_SHARED to their folder.".into()))
}

/// A file under the shared folder as bytes, e.g. `file("fixtures/checks/wire.json")`.
pub fn file(relative: &str) -> Result<Vec<u8>> {
    let path = relative.split('/').fold(root()?, |p, part| p.join(part));
    std::fs::read(&path).map_err(|e| Error::Other(format!("Could not read shared file {}: {e}", path.display())))
}

/// A UTF-8 text file under the shared folder, byte for byte (a leading BOM is removed).
pub fn text(relative: &str) -> Result<String> {
    let bytes = file(relative)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    String::from_utf8(bytes.to_vec()).map_err(|_| Error::InvalidData(format!("{relative} is not UTF-8.")))
}

/// A prompt, exactly as stored: `prompt("facts-system.txt")`.
pub fn prompt(name: &str) -> Result<String> {
    text(&format!("prompts/{name}"))
}

/// A fixture as text: `fixture("checks/wire.json")`.
pub fn fixture(name: &str) -> Result<String> {
    text(&format!("fixtures/{name}"))
}

/// A fixture parsed as JSON.
pub fn fixture_json(name: &str) -> Result<serde_json::Value> {
    Ok(serde_json::from_str(&fixture(name)?)?)
}

/// The design tokens (`design/tokens.json`).
pub fn tokens() -> Result<serde_json::Value> {
    Ok(serde_json::from_str(&text("design/tokens.json")?)?)
}

fn strings() -> Result<&'static HashMap<String, String>> {
    static STRINGS: OnceLock<HashMap<String, String>> = OnceLock::new();
    if let Some(s) = STRINGS.get() {
        return Ok(s);
    }
    let parsed: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text("strings/en.json")?)?;
    let map = parsed.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect();
    Ok(STRINGS.get_or_init(|| map))
}

/// A visible string from `strings/en.json`. A key with a Linux variant (`key.linux`) gives
/// that; otherwise the plain key. `None` when neither exists.
pub fn string(key: &str) -> Option<String> {
    let s = strings().ok()?;
    s.get(&format!("{key}.linux")).or_else(|| s.get(key)).cloned()
}

/// [`string`] with `{name}` placeholders filled in.
pub fn format(key: &str, values: &[(&str, &str)]) -> Option<String> {
    let mut s = string(key)?;
    for (name, value) in values {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    Some(s)
}
