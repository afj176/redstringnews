//! Checks 3g (checks.md 62.1-62.5): model compatibility and updates (updates.md), offline, with
//! `shared/fixtures/checks/updates.json`.

use super::{Run, fixture, pass};
use newsroom::gguf;
use newsroom::support::{self, Header, Need};
use newsroom::updates;
use serde_json::Value;

fn strings(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

fn show(n: Option<Need>) -> String {
    n.map(|n| n.to_string()).unwrap_or_else(|| "ok".into())
}

fn yes(all: &[bool]) -> String {
    all.iter().map(|b| if *b { 'T' } else { 'F' }).collect()
}

pub fn update_checks() -> Run<()> {
    let fx = fixture("updates.json")?;

    // 62.1
    let builds = ["b12977", "b0012", "v1.1.1", "b", "B12"].iter().map(|t| updates::build_number(t).to_string()).collect::<Vec<_>>().join(",");
    let versions = ["v1.2", "0.16.0-check", " V2 ", "1.2.3+abc", "1.x", "1.2.3.4", "", "1..2"]
        .iter()
        .map(|t| updates::version(t).map(|(a, b, c)| format!("{a}.{b}.{c}")).unwrap_or_else(|| "none".into()))
        .collect::<Vec<_>>()
        .join(",");
    pass(
        "Versions compare by build and by release",
        builds == "12977,12,-1,-1,-1"
            && versions == "1.2.0,0.16.0,2.0.0,1.2.3,none,none,none,none"
            && yes(&[
                updates::newer("v0.16.0", "0.15.1"),
                updates::newer("1.0", "1.0.0"),
                updates::newer("x", "1"),
                updates::newer("0.15.10", "0.15.9"),
                updates::newer("1", "x"),
            ]) == "TFFTF",
    )?;

    // 62.2
    let arch = fx["arch"].as_str().unwrap_or("");
    let vocab = fx["vocab"].as_str().unwrap_or("");
    let s = support::parse(arch, vocab);
    pass(
        "Support lists are read from llama.cpp's source",
        s.as_ref().is_some_and(|s| {
            s.architectures.join(",") == "(unknown),gemma4,llama,qwen4exp"
                && s.tokenizers.join(",") == "gpt2,llama,no_vocab,none"
                && s.pretokenizers.join(",") == "default,llama-bpe,llama3,qwen2,qwen35"
        }) && support::parse(arch, "").is_none()
            && support::parse("", vocab).is_none(),
    )?;
    let s = s.unwrap_or(support::Support { architectures: vec![], tokenizers: vec![], pretokenizers: vec![] });

    // 62.3
    let headers: Vec<Header> = fx["headers"].as_array().cloned().unwrap_or_default().iter().map(|h| {
        let v = strings(h);
        Header::new(&v[0], &v[1], &v[2])
    }).collect();
    let consoles: Vec<Vec<String>> = fx["console"].as_array().cloned().unwrap_or_default().iter().map(strings).collect();
    pass(
        "Models that need a newer llama.cpp are told apart",
        headers.iter().map(|h| show(support::check(Some(h), Some(&s)))).collect::<Vec<_>>().join(" | ")
            == "pre-tokenizer qwen4 | ok | ok | ok | ok | architecture mamba9 | tokenizer plamo9 | ok | ok"
            && support::check(Some(&headers[0]), None).is_none()
            && consoles.iter().map(|c| show(support::from_console(c))).collect::<Vec<_>>().join(" | ") == "pre-tokenizer qwen4 | architecture mamba9 | tokenizer plamo9 | ok"
            && support::reason(&consoles[0]).as_deref() == Some(consoles[0][1].as_str())
            && support::reason(&consoles[3]).as_deref() == Some(consoles[3][0].as_str())
            && support::reason::<String>(&[]).is_none(),
    )?;

    // 62.4
    let kv: Vec<Value> = serde_json::from_str(r#"[["general.architecture", "qwen4exp"], ["tokenizer.ggml.model", "gpt2"], ["tokenizer.ggml.pre", "qwen4"]]"#).unwrap_or_default();
    let full = super::store_checks::gguf_bytes(&kv);
    let mut bad = full.clone();
    bad[0] = b'X';
    let peek = |b: &[u8]| gguf::peek(b).map(|h| h.to_string());
    pass(
        "A cut-off header still names its tokenizer",
        peek(&full).as_deref() == Some("qwen4exp/gpt2/qwen4")
            && peek(&full[..full.len() - 3]).as_deref() == Some("qwen4exp/gpt2/")
            && peek(&full[..40]).as_deref() == Some("//")
            && peek(&full[..23]).is_none()
            && peek(&bad).is_none(),
    )?;

    // 62.5
    let packages: Vec<Option<Vec<updates::Asset>>> = fx["pinned"].as_array().cloned().unwrap_or_default().iter().map(|p| updates::packages(&strings(p), "b12716", &fx["release"])).collect();
    let sums = updates::sums(fx["sums"].as_str().unwrap_or(""));
    let mut sum_keys: Vec<&String> = sums.keys().collect();
    sum_keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let listed = packages
        .iter()
        .map(|list| match list {
            None => "none".to_string(),
            Some(l) => l.iter().map(|a| format!("{}:{}:{}", a.name, a.bytes, &a.sha[..8])).collect::<Vec<_>>().join(","),
        })
        .collect::<Vec<_>>()
        .join(" | ");
    pass(
        "Updates are offered once, for this computer, with checksums",
        listed == "llama-b12977-bin-win-cuda-13.5-x64.zip:234979953:1d39d900,cudart-llama-bin-win-cuda-13.5-x64.zip:426314199:c2bf4cc2 | none | llama-b12977-bin-ubuntu-x64.tar.gz:23818051:a0a13d30 | none"
            && packages[0].as_ref().is_some_and(|l| l[0].url == "https://github.com/ggml-org/llama.cpp/releases/download/b12977/llama-b12977-bin-win-cuda-13.5-x64.zip")
            && sum_keys.iter().map(|k| format!("{k}={}", &sums[*k][sums[*k].len() - 4..])).collect::<Vec<_>>().join(" | ")
                == "RedStringNews-linux-x86_64.AppImage=1111 | RedStringNews-macos-universal.dmg=0000 | RedStringNews-windows-x64-setup.exe=a3b3"
            && yes(&[
                updates::offered("llama", "b12716", "v1.1.1", "b12977", ""),
                updates::offered("llama", "b12977", "v1.1.1", "b12977", ""),
                updates::offered("llama", "b12716", "v1.1.1", "b12977", "v1.1.1"),
                updates::offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", ""),
                updates::offered("audio", "v0.9.7", "v0.9.8", "v0.9.8", "v0.9.8"),
                updates::offered("app", "0.15.1", "v0.16.0", "v0.16.0", ""),
                updates::offered("app", "0.16.0", "v0.16.0", "v0.16.0", ""),
                updates::offered("app", "1.0.0", "v0.16.0", "v0.16.0", ""),
            ]) == "TFFTFTFF",
    )?;
    Ok(())
}
