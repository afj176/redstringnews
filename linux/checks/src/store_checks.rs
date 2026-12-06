//! Checks 3f (checks.md 61.1-61.6): finding the models already on a computer, and the speech
//! route, offline, on a folder tree built from `shared/fixtures/checks/stores.json`.

use super::{Run, Stop, fixture, pass};
use newsroom::finder::ModelFinder;
use newsroom::gguf::{self, LocalModel};
use newsroom::models::Models;
use newsroom::speech;
use newsroom::stores::{self, Place};
use newsroom::Cancel;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// A GGUF v3 header with these keys and no tensors (checks.md 3f).
pub(super) fn gguf_bytes(kv: &[Value]) -> Vec<u8> {
    let mut b: Vec<u8> = Vec::new();
    fn s(b: &mut Vec<u8>, t: &str) {
        b.extend((t.len() as u64).to_le_bytes());
        b.extend(t.as_bytes());
    }
    b.extend(b"GGUF");
    b.extend(3u32.to_le_bytes());
    b.extend(0u64.to_le_bytes());
    b.extend((kv.len() as u64).to_le_bytes());
    for pair in kv {
        s(&mut b, pair[0].as_str().unwrap_or(""));
        match &pair[1] {
            Value::String(v) => {
                b.extend(8u32.to_le_bytes());
                s(&mut b, v);
            }
            v => {
                b.extend(4u32.to_le_bytes());
                b.extend((v.as_u64().unwrap_or(0) as u32).to_le_bytes());
            }
        }
    }
    b
}

/// Sets the last-write time of everything below `dir` (files first, then folders) and of `dir`.
fn stamp_all(dir: &Path, when: std::time::SystemTime) -> std::io::Result<()> {
    fn collect(dir: &Path, files: &mut Vec<std::path::PathBuf>, dirs: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                dirs.push(e.path());
                collect(&e.path(), files, dirs)?;
            } else {
                files.push(e.path());
            }
        }
        Ok(())
    }
    let (mut files, mut dirs) = (Vec::new(), Vec::new());
    collect(dir, &mut files, &mut dirs)?;
    dirs.push(dir.to_path_buf());
    for f in files.iter().chain(&dirs) {
        std::fs::File::open(f)?.set_modified(when)?;
    }
    Ok(())
}

struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn store_checks() -> Run<()> {
    let fixture = fixture("stores.json")?;
    let tmp_path = std::env::temp_dir().join(format!("rsn-stores-{}", newsroom::guid_n()));
    let _gone = Gone(tmp_path.clone());
    let tmp = tmp_path.to_string_lossy().into_owned();
    let slash = tmp.replace('\\', "/");
    let at = |rel: &str| format!("{tmp}/{rel}");
    let rel = |path: &str| path.strip_prefix(&format!("{tmp}/")).unwrap_or(path).to_string();
    let fill = |t: &str| t.replace("{tmp}", &slash);

    let stamp: chrono::DateTime<chrono::Utc> =
        fixture["stamp"].as_str().unwrap_or("").parse().map_err(|e: chrono::ParseError| Stop::Error(e.to_string()))?;
    std::fs::create_dir_all(&tmp_path)?;
    let files = fixture["files"].as_array().cloned().unwrap_or_default();
    for item in &files {
        if let Some(dir) = item.get("dir").and_then(|d| d.as_str()) {
            std::fs::create_dir_all(at(dir))?;
            continue;
        }
        let path = at(item["path"].as_str().unwrap_or(""));
        std::fs::create_dir_all(Path::new(&path).parent().unwrap())?;
        match item.get("gguf").and_then(|g| g.as_array()) {
            Some(kv) => std::fs::write(&path, gguf_bytes(kv))?,
            None => std::fs::write(&path, fill(item["text"].as_str().unwrap_or("")))?,
        }
    }
    stamp_all(&tmp_path, stamp.into())?;
    let env: HashMap<String, String> =
        fixture["env"].as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), fill(v.as_str().unwrap_or("")))).collect()).unwrap_or_default();
    let home = at(fixture["home"].as_str().unwrap_or(""));

    // 61.1
    let lookup = |n: &str| env.get(n).cloned();
    let known = stores::known(&lookup, &home, &[]);
    let library = at("rsn/models");
    let plan = stores::plan(&library, &known, &[], &[at("added"), "  ".into(), format!("{slash}/hf/hub")], &[]);
    let hidden = stores::plan(&library, &known, &[], &[], &[format!("{slash}/lmdl/")]);
    let places = |ps: &[Place]| {
        ps.iter()
            .map(|p| format!("{} {}", p.kind.key(), rel(&p.path)) + &if p.why.starts_with("found in ") { String::new() } else { format!(" ({})", p.why) })
            .collect::<Vec<_>>()
            .join(" | ")
    };
    pass(
        "Model stores are read where each app keeps them",
        places(&plan) == "Ollama home/.ollama/models (default) | LMStudio lmdl (LM Studio settings) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads) | Folder added (added)"
            && places(&hidden) == "Ollama home/.ollama/models (default) | HuggingFace hf/hub (HF_HOME) | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)"
            && plan.iter().map(|p| p.name()).collect::<Vec<_>>().join(",").starts_with("Ollama,LM Studio,Hugging Face,Unsloth,Red String,")
            && plan.iter().map(|p| p.auto).collect::<Vec<_>>() == [true, true, true, true, true, false],
    )?;

    // 61.2
    let mut dirs = HashMap::new();
    let ollama = stores::ollama(&at("home/.ollama/models"), &mut dirs);
    let blob = |c: char| format!("home/.ollama/models/blobs/sha256-{}", c.to_string().repeat(64));
    pass(
        "Ollama names come from its manifests and point at the weights",
        ollama
            .iter()
            .map(|f| format!("{} {} [{}] {}", f.title, rel(&f.path), f.publisher, f.projectors.iter().map(|p| rel(p)).collect::<Vec<_>>().join(",")).trim_end().to_string())
            .collect::<Vec<_>>()
            .join(" | ")
            == format!("gemma:4b {} [] | llava:7b {} [] {} | localhost:11434/team/qwen:8b {} [team]", blob('0'), blob('a'), blob('b'), blob('e'))
            && dirs.len() == 14
            && ollama.iter().all(|f| f.kind == stores::PlaceKind::Ollama),
    )?;

    // 61.3
    let speech_ = gguf::read(&at("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"));
    let voice = gguf::read(&at("hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Kokoro-GGUF/kokoro-82m-q8_0.gguf"));
    let chat = gguf::read(&at("single/picked-Q5_K_M.gguf"));
    let ranked = speech::rank(&["x/zeta.gguf".into(), "y/moonshine-streaming-tiny-q8_0.gguf".into(), "w/Alpha.gguf".into(), "z/parakeet-tdt-0.6b-v3-q8_0.gguf".into()]);
    pass(
        "Speech models are told apart by their header",
        speech_.as_ref().is_some_and(|g| g.is_audio() && g.is_speech() && g.family == "parakeet_tdt" && !g.is_embedding())
            && voice.as_ref().is_some_and(|g| g.is_audio() && !g.is_speech() && g.family == "kokoro_tts")
            && chat.as_ref().is_some_and(|g| !g.is_audio() && !g.is_speech() && g.family.is_empty() && g.has_chat_template && g.context_length == 4096)
            && speech::FAMILIES.len() == 41
            && speech::FAMILIES.iter().collect::<HashSet<_>>().len() == 41
            && ranked.join(" ") == "z/parakeet-tdt-0.6b-v3-q8_0.gguf y/moonshine-streaming-tiny-q8_0.gguf w/Alpha.gguf x/zeta.gguf"
            && speech::name("/m/QWEN3-ASR-1.7B-Q8_0.gguf") == "Qwen3-ASR 1.7B",
    )?;

    // 61.4
    let cache = at("rsn/models-found.json");
    let finder = ModelFinder::new(cache.clone());
    finder.load();
    let imports = vec![at("single/picked-Q5_K_M.gguf"), at("nothing.gguf"), format!("{slash}/lmdl/lmstudio-community/gemma-3-4b-it-GGUF/gemma-3-4b-it-Q4_K_M.gguf")];
    let none = HashSet::new();
    let first = finder.look(&plan, &imports, &none, None, &Cancel::none())?;
    let rows = |ms: &[LocalModel]| {
        ms.iter()
            .map(|m| format!("{}: {} [{}] {} {} {}{}", m.origin, m.title, m.publisher, m.quant, m.bytes, m.projectors.len(), if m.is_speech() { " speech" } else { "" }))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let first_read = (finder.places_read(), finder.headers_read(), finder.new_paths().len());
    let reports = finder.reports().iter().map(|r| format!("{}/{}/{}", r.state, r.models, r.new)).collect::<Vec<_>>().join(" ");
    let again = ModelFinder::new(cache);
    again.load();
    let remembered = again.remembered(&plan, &imports);
    let second = again.look(&plan, &imports, &none, None, &Cancel::none())?;
    let second_read = (again.places_read(), again.headers_read(), again.new_paths().len());
    let picked = files.iter().find(|f| f["path"].as_str() == Some("single/picked-Q5_K_M.gguf")).and_then(|f| f["gguf"].as_array()).cloned().unwrap_or_default();
    std::fs::write(at("added/notes/new-model-Q6_K.gguf"), gguf_bytes(&picked))?;
    let third = again.look(&plan, &imports, &none, None, &Cancel::none())?;
    pass(
        "A second look only rereads what changed",
        rows(&first) == "Ollama: gemma:4b []  164 0 | Ollama: llava:7b []  199 1 | Ollama: localhost:11434/team/qwen:8b [team]  162 0 | LM Studio: gemma-3-4b-it-Q4_K_M [lmstudio-community] Q4_K_M 164 1 | Hugging Face cache: parakeet-tdt-0.6b-v3-q8_0 [audio-cpp] Q8_0 130 0 speech | Hugging Face cache: Phi-4-Q4_K_M [bartowski] Q4_K_M 171 0 | Unsloth: Qwen3-4B-Q4_K_M [unsloth] Q4_K_M 162 0 | Unsloth: my_model.Q8_0 [] Q8_0 162 0 | Added folder: old-model-Q4_0 [] Q4_0 105 0 | Imported: picked-Q5_K_M [] Q5_K_M 166 0"
            && first_read == (6, 12, 0)
            && reports == "ok/3/0 ok/1/0 ok/3/0 ok/1/0 ok/0/0 ok/1/0"
            && rows(&remembered) == rows(&first)
            && rows(&second) == rows(&first)
            && second_read == (0, 0, 0)
            && (again.places_read(), again.headers_read()) == (1, 1)
            && again.new_paths().iter().map(|p| rel(p)).collect::<Vec<_>>().join(",") == "added/notes/new-model-Q6_K.gguf"
            && third.len() == 11
            && third[8].title == "new-model-Q6_K"
            && Models::name(&ollama[0].path) == "gemma:4b"
            && Models::projectors_for(&ollama[1].path).iter().map(|p| rel(p)).collect::<Vec<_>>() == [blob('b')]
            && Models::speech_models().iter().map(|p| rel(p)).collect::<Vec<_>>()
                == ["hf/hub/models--audio-cpp--audio.cpp-gguf/snapshots/680/Parakeet-TDT-0.6B-v3-GGUF/parakeet-tdt-0.6b-v3-q8_0.gguf"],
    )?;

    // 61.5
    let swept = stores::sweep(&at("drive"), stores::SWEEP_DEPTH, &Cancel::none(), None, None)?;
    pass(
        "Drive sweeps find stores and skip system folders",
        swept.complete
            && swept.folders == 13
            && places(&swept.places) == "LMStudio drive/backup/.lmstudio/models | HuggingFace drive/stuff/hub | Ollama drive/tools/store"
            && swept.suggestions.iter().map(|x| format!("{} {} {}", rel(&x.path), x.files, x.bytes)).collect::<Vec<_>>().join(" | ") == "drive/a/b/c/d 1 162 | drive/Work/models 1 166"
            && places(&stores::plan(&library, &known, &swept.places, &[], &[]))
                == "Ollama home/.ollama/models (default) | Ollama drive/tools/store | LMStudio lmdl (LM Studio settings) | LMStudio drive/backup/.lmstudio/models | HuggingFace hf/hub (HF_HOME) | HuggingFace drive/stuff/hub | Unsloth home/.unsloth/studio/exports (Unsloth Studio) | Library rsn/models (Red String downloads)",
    )?;

    // 61.6
    let route = |r: (String, String)| if r.1.is_empty() { r.0 } else { format!("{} {}", r.0, r.1) };
    let found: Vec<String> = vec!["/m/moonshine-streaming-tiny-q8_0.gguf".into(), "/m/parakeet-tdt-0.6b-v3-q8_0.gguf".into()];
    let build = |os: &str, arch: &str, backend: &str| match speech::pick(os, arch, backend) {
        Some(b) => format!("{} {} {} {} {}", b.asset, b.bytes, &b.sha[..8], b.folder(), b.backend),
        None => "none".into(),
    };
    let routes = [
        route(speech::choose("", &found, true, true)),
        route(speech::choose("", &found, false, true)),
        route(speech::choose("", &[], true, false)),
        route(speech::choose("model", &found, true, true)),
        route(speech::choose("model", &found, true, false)),
        route(speech::choose("off", &found, true, true)),
        route(speech::choose("/x/mine.gguf", &found, true, false)),
        route(speech::choose("/x/mine.gguf", &found, false, true)),
    ]
    .join(" | ");
    let pairs = [("best", 12i64 << 30), ("best", (12i64 << 30) - 1), ("balanced", 24i64 << 30), ("quick", 0)]
        .iter()
        .map(|(t, g)| speech::pair(t, *g).name)
        .collect::<Vec<_>>()
        .join(", ");
    let parakeet = speech::PARAKEET.weight();
    pass(
        "Recordings go to audio.cpp when a speech model is there",
        routes == "audio.cpp /m/parakeet-tdt-0.6b-v3-q8_0.gguf | model | none | model | none | none | audio.cpp /x/mine.gguf | model"
            && pairs == "Qwen3-ASR 1.7B, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3, Parakeet TDT 0.6B v3"
            && build("windows", "x64", "cpu") == "audio-v0.9.7-bin-windows-x64-cpu-portable.zip 38205663 d6eb194a audio-v0.9.7-cpu cpu"
            && build("windows", "x64", "cuda") == "audio-v0.9.7-bin-windows-x64-vulkan-portable.zip 55515226 8adbafdc audio-v0.9.7-vulkan vulkan"
            && build("windows", "x64", "vulkan") == build("windows", "x64", "cuda")
            && build("windows", "arm64", "cpu") == "none"
            && build("linux", "x64", "cpu") == "audio-v0.9.7-bin-ubuntu-x64-cpu-portable.tar.gz 73750946 32b0e038 audio-v0.9.7-cpu cpu"
            && build("linux", "x64", "cuda") == "audio-v0.9.7-bin-ubuntu-x64-vulkan-portable.tar.gz 87567326 31b238ae audio-v0.9.7-vulkan vulkan"
            && build("linux", "arm64", "vulkan") == "none"
            && build("macos", "arm64", "metal") == "audio-v0.9.7-bin-macos-arm64-metal.tar.gz 42090031 10a56675 audio-v0.9.7-metal metal"
            && build("macos", "x64", "cpu") == "audio-v0.9.7-bin-macos-x64-metal.tar.gz 44567786 0f9a802e audio-v0.9.7-metal cpu"
            && speech::pick("linux", "x64", "vulkan").is_some_and(|b| speech::args(&b, 8123, "/m/p.gguf", "parakeet_tdt").join(" ")
                == "--host 127.0.0.1 --port 8123 --backend vulkan --no-ui --model /m/p.gguf --family parakeet_tdt --model-id speech --task asr --mode offline --max-loaded-models 1")
            && speech::pick("macos", "arm64", "metal").is_some_and(|b| b.url() == "https://github.com/0xShug0/audio.cpp/releases/download/v0.9.7/audio-v0.9.7-bin-macos-arm64-metal.tar.gz")
            && speech::memory(915735472) == 1144669340
            && parakeet.parts.len() == 1
            && parakeet.parts[0].bytes == 915735472
            && parakeet.parts[0].hash == "50d4acd0c99b71cd16a8521c3ffc14aa95fc7363b85df8e7cb5dae0c6c5c1b06"
            && parakeet.revision == "680397a54fcb7164b8bbcbb6c124b15f225f0806",
    )?;
    Ok(())
}
