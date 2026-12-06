//! Model advice (Advisor.cs, `shared/spec/models.md` sections 5 and 6): general-purpose model
//! families for this computer, judged on the newsroom's work, with files resolved live from
//! publishers whose GGUF conversions are widely used. Also the memory-fit estimate the
//! Library, Discover and Recommended views share (RedString/Hardware.cs).

use crate::gguf::Gguf;
use crate::machine::Machine;
use crate::models::{Models, Weight};
use crate::text::re;
use crate::{Cancel, Result};

/// A model family: its search term, a readable name, its size in billions of parameters, and a note.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub search: &'static str,
    pub name: &'static str,
    pub billions: f64,
    pub strength: &'static str,
}

const fn family(search: &'static str, name: &'static str, billions: f64, strength: &'static str) -> Family {
    Family { search, name, billions, strength }
}

pub static FAMILIES: [Family; 8] = [
    family("Qwen3-4B", "Qwen3 4B", 4.0, "Quick replies; fine for short sources"),
    family("Qwen3-8B", "Qwen3 8B", 8.2, "Quick and dependable on everyday sources"),
    family("gemma-3-12b-it", "Gemma 3 12B", 12.0, "Careful reader of long articles"),
    family("Qwen3-14B", "Qwen3 14B", 14.8, "Good quotes and tool use at moderate size"),
    family("Mistral-Small-3.2-24B-Instruct", "Mistral Small 3.2 24B", 24.0, "Handles long records and filings well"),
    family("gemma-3-27b-it", "Gemma 3 27B", 27.0, "Strong on long documents and drafting"),
    family("Qwen3-32B", "Qwen3 32B", 32.8, "Most careful facts and drafts at this size"),
    family("Llama-3.3-70B-Instruct", "Llama 3.3 70B", 70.6, "Best results; needs a lot of memory"),
];

/// Publishers whose GGUF conversions are widely used and kept current, most preferred first.
pub const PUBLISHERS: [&str; 7] = ["bartowski", "unsloth", "lmstudio-community", "ggml-org", "Qwen", "google", "mistralai"];

/// A tier of advice: key, label and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Tier {
    pub key: &'static str,
    pub label: &'static str,
    pub why: &'static str,
}

pub const TIERS: [Tier; 3] = [
    Tier { key: "quick", label: "Quick", why: "Fast replies for grading the wire and short follow-ups" },
    Tier { key: "balanced", label: "Balanced", why: "The best fit for this PC: accurate and still quick" },
    Tier { key: "best", label: "Best results", why: "Slower and most careful; worth it for long investigations" },
];

/// The quantization to look for at a size.
pub fn quant_for(billions: f64) -> &'static str {
    if billions <= 9.0 { "Q5_K_M" } else { "Q4_K_M" }
}

fn bits(quant: &str) -> f64 {
    if quant == "Q5_K_M" { 5.7 } else { 4.85 }
}

/// Estimated memory to run a family: weights, a 16k context and working buffers.
pub fn estimate(f: &Family) -> i64 {
    (f.billions * 1e9 * bits(quant_for(f.billions)) / 8.0) as i64 + (f.billions * 0.09e9) as i64 + (900i64 << 20)
}

/// The picks per tier, in the order Windows fills them: best, balanced, quick.
#[derive(Clone, Debug, PartialEq)]
pub struct Picks {
    pub best: &'static Family,
    pub balanced: &'static Family,
    pub quick: &'static Family,
}

impl Picks {
    /// The pick for a tier key.
    pub fn get(&self, tier: &str) -> &'static Family {
        match tier {
            "best" => self.best,
            "balanced" => self.balanced,
            _ => self.quick,
        }
    }

    /// (tier, family) in the order Windows enumerates them.
    pub fn entries(&self) -> [(&'static str, &'static Family); 3] {
        [("best", self.best), ("balanced", self.balanced), ("quick", self.quick)]
    }
}

/// Picks a family for each tier from the memory a model can use (`models.md` 6.5).
pub fn pick(gpu_memory: i64, ram: i64, gpu: bool) -> Picks {
    let largest = |share: f64, budget: i64, cap: f64| -> &'static Family {
        let mut best: Option<&'static Family> = None;
        for f in FAMILIES.iter() {
            if f.billions <= cap && (estimate(f) as f64) <= budget as f64 * share && best.is_none_or(|b| f.billions > b.billions) {
                best = Some(f);
            }
        }
        best.unwrap_or(&FAMILIES[0])
    };
    let (best, mut balanced, mut quick);
    if gpu && gpu_memory > (3i64 << 30) {
        best = largest(0.94, gpu_memory, f64::MAX);
        balanced = largest(0.72, gpu_memory, f64::MAX);
        quick = largest(0.42, gpu_memory, 9.0);
    } else {
        let budget = (ram as f64 * 0.5) as i64;
        best = largest(1.0, budget, 15.0);
        balanced = largest(1.0, budget, 9.0);
        quick = &FAMILIES[0];
    }
    // Tiers should differ; when memory is tight they collapse, and the smaller ones step down.
    if balanced == best {
        balanced = FAMILIES.iter().filter(|f| f.billions < best.billions).last().unwrap_or(best);
    }
    if quick.billions >= balanced.billions {
        quick = FAMILIES.iter().filter(|f| f.billions < balanced.billions).last().unwrap_or(&FAMILIES[0]);
    }
    Picks { best, balanced, quick }
}

/// Finds a trusted repository for a family and the right file in it, or `None` (`models.md` 6.6).
pub fn resolve(f: &Family, cancel: &Cancel) -> Result<Option<(String, Weight)>> {
    let repos = Models::search(f.search, cancel)?;
    let name = crate::text::lower(f.search);
    let publisher_index = |id: &str| {
        let owner = id.split('/').next().unwrap_or("");
        PUBLISHERS.iter().position(|p| p.eq_ignore_ascii_case(owner)).map_or(-1, |i| i as i64)
    };
    let mut candidates: Vec<_> = repos
        .into_iter()
        .filter(|r| {
            let parts: Vec<&str> = r.id.split('/').collect();
            let model = crate::text::lower(parts[parts.len() - 1]);
            parts.len() == 2
                && PUBLISHERS.iter().any(|p| p.eq_ignore_ascii_case(parts[0]))
                && model.contains(&name)
                && !re!(r"(?i)coder|code|vl\b|vision|embed|abliterat|uncensor|merge|distill|-math|reward|guard|base\b|qat|imatrix-test").is_match(&model.replace(&name, ""))
        })
        .collect();
    candidates.sort_by(|a, b| publisher_index(&a.id).cmp(&publisher_index(&b.id)).then(b.downloads.cmp(&a.downloads)));
    let quant = quant_for(f.billions);
    for repo in candidates.into_iter().take(3) {
        let files = Models::files(&repo.id, cancel)?;
        let has = |w: &&Weight, q: &str| crate::text::contains_ignore_case(&w.name, q);
        let weight = files.weights.iter().find(|w| has(w, quant)).or_else(|| files.weights.iter().find(|w| has(w, "Q4_K_M")));
        if let Some(w) = weight {
            return Ok(Some((repo.id, w.clone())));
        }
    }
    Ok(None)
}

/// A plain note about a model in use, when it is not suited to the newsroom's work ("" when it is).
pub fn caution(file: &str, info: Option<&Gguf>) -> String {
    let name = crate::text::lower(file.rsplit(['/', '\\']).next().unwrap_or(file));
    if re!(r"coder|code-|starcoder|codestral|deepseek-coder").is_match(&name) {
        return "is tuned for writing code rather than reading reporting. Run the test story to see how it does, and compare a general model before relying on it.".into();
    }
    if re!(r"vl|vision|llava").is_match(&name) {
        return "is built mainly for pictures. Run the test story to see how it handles reporting.".into();
    }
    if info.is_some_and(|i| !i.has_chat_template) {
        return "has no chat template, so it may answer in the wrong form. An instruct model works better.".into();
    }
    String::new()
}

/// Whether a library file belongs to a family (`AdvisorTab.Matches`).
pub fn matches(path: &str, f: &Family) -> bool {
    let name = crate::text::lower(path.rsplit(['/', '\\']).next().unwrap_or(path)).replace('_', "-");
    let search = crate::text::lower(f.search);
    name.contains(&search) && !re!(r"coder|vl|embed").is_match(&name.replace(&search, ""))
}

// ---- Memory fit (RedString/Hardware.cs) ----------------------------------------------------------

/// Where a model would run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Gpu,
    Shared,
    Cpu,
    TooLarge,
}

/// The context windows a model can be given, in tokens.
pub const CONTEXTS: [i32; 6] = [4096, 8192, 16384, 32768, 65536, 131072];

/// Memory a model needs (`models.md` 6.9): its weights, a 16-bit KV cache for the context (a
/// twelfth of the weights when the header does not say), 700 MiB of working buffers, and the
/// picture reader (projector) when one is on.
pub fn needed(weights: i64, info: Option<&Gguf>, context: i32, projector: i64) -> i64 {
    weights + info.map_or(weights / 12, |i| i.kv_bytes(context as i64)) + (700i64 << 20) + projector
}

/// The settings recommended for a model on this computer: context, GPU layers (None:
/// automatic) and whether its picture reader is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub context: i32,
    pub gpu_layers: Option<i32>,
    pub pictures: bool,
}

/// Recommends settings for a model (`models.md` 6.9). `gpu` is true when it runs on a graphics
/// card with memory of its own. The budget is 90% of that memory, or half the system memory
/// without one. Pictures are on when the model has a picture reader and both fit at 8,192
/// tokens; the context is the longest that fits the budget, up to the model's limit and 65,536
/// tokens (16,384 on the processor, which reads long prompts slowly); all layers go to the
/// graphics card when the whole model fits there, else llama.cpp decides.
pub fn tune(weights: i64, info: Option<&Gguf>, projector: i64, gpu: bool, gpu_memory: i64, ram: i64) -> Setup {
    let budget = if gpu { (gpu_memory as f64 * 0.9) as i64 } else { (ram as f64 * 0.5) as i64 };
    let mut cap: i64 = if gpu { 65536 } else { 16384 };
    if let Some(i) = info.filter(|i| i.context_length > 0) {
        cap = cap.min(i.context_length);
    }
    let pictures = projector > 0 && needed(weights, info, 8192, projector) <= budget;
    let extra = if pictures { projector } else { 0 };
    let fits: Vec<i32> = CONTEXTS.iter().copied().filter(|&c| c as i64 <= cap && needed(weights, info, c, extra) <= budget).collect();
    let context = fits.iter().copied().max().unwrap_or(CONTEXTS[0]);
    let gpu_layers = if gpu && !fits.is_empty() { Some(999) } else { None };
    Setup { context, gpu_layers, pictures }
}

/// Whether a model of that size fits this computer on that backend.
pub fn judge(needed: i64, backend: &str) -> Fit {
    judge_on(Machine::current(), needed, backend)
}

/// [`judge`] for a given machine.
pub fn judge_on(pc: &Machine, needed: i64, backend: &str) -> Fit {
    let gpu = backend != "cpu";
    // Integrated graphics borrow system memory, so it only counts once.
    let limit = pc.ram as f64 * 0.8 + if gpu && !pc.shared_memory() { pc.gpu_memory() as f64 * 0.9 } else { 0.0 };
    if needed as f64 > limit {
        return Fit::TooLarge;
    }
    if !gpu {
        return Fit::Cpu;
    }
    if (needed as f64) < pc.gpu_memory() as f64 * 0.94 { Fit::Gpu } else { Fit::Shared }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates() {
        let want = [4153718400, 7524218398, 9298718399, 11248218400, 17653718399, 19742468399, 23780718398, 50098968399];
        for (f, w) in FAMILIES.iter().zip(want) {
            assert_eq!(estimate(f), w, "{}", f.name);
        }
    }

    #[test]
    fn picks() {
        let gb = 1i64 << 30;
        let n = |p: Picks| (p.quick.name, p.balanced.name, p.best.name);
        assert_eq!(n(pick(4 * gb, 16 * gb, true)), ("Qwen3 4B", "Qwen3 4B", "Qwen3 4B"));
        assert_eq!(n(pick(8 * gb, 16 * gb, true)), ("Qwen3 4B", "Qwen3 4B", "Qwen3 8B"));
        assert_eq!(n(pick(12 * gb, 32 * gb, true)), ("Qwen3 4B", "Qwen3 8B", "Qwen3 14B"));
        assert_eq!(n(pick(16 * gb, 32 * gb, true)), ("Qwen3 4B", "Gemma 3 12B", "Qwen3 14B"));
        assert_eq!(n(pick(24 * gb, 64 * gb, true)), ("Qwen3 8B", "Mistral Small 3.2 24B", "Qwen3 32B"));
        assert_eq!(n(pick(32 * gb, 64 * gb, true)), ("Qwen3 8B", "Gemma 3 27B", "Qwen3 32B"));
        assert_eq!(n(pick(80 * gb, 128 * gb, true)), ("Qwen3 8B", "Qwen3 32B", "Llama 3.3 70B"));
        assert_eq!(n(pick(0, 16 * gb, false)), ("Qwen3 4B", "Qwen3 4B", "Qwen3 8B"));
        assert_eq!(n(pick(0, 32 * gb, false)), ("Qwen3 4B", "Qwen3 8B", "Qwen3 14B"));
    }

    #[test]
    fn tunes() {
        let gb = 1i64 << 30;
        let g = |arch: &str, label: &str, ctx: i64, layers: i64, emb: i64| Gguf {
            architecture: arch.into(),
            size_label: label.into(),
            context_length: ctx,
            layers,
            embedding: emb,
            heads: 32,
            kv_heads: 8,
            has_chat_template: true,
            ..Default::default()
        };
        let mistral = g("llama", "24B", 131072, 40, 5120);
        let qwen = g("qwen3", "8B", 40960, 36, 4096);
        let s = |context, gpu_layers, pictures| Setup { context, gpu_layers, pictures };
        assert_eq!(tune(14_300_000_000, Some(&mistral), 900_000_000, true, 24 * gb, 64 * gb), s(32768, Some(999), true));
        assert_eq!(tune(14_300_000_000, Some(&mistral), 900_000_000, false, 0, 16 * gb), s(4096, None, false));
        assert_eq!(tune(5_400_000_000, Some(&qwen), 0, true, 8 * gb, 32 * gb), s(8192, Some(999), false));
        assert_eq!(tune(5_400_000_000, Some(&qwen), 0, false, 0, 32 * gb), s(16384, None, false));
        assert_eq!(tune(5_400_000_000, None, 0, true, 24 * gb, 64 * gb), s(65536, Some(999), false));
        assert_eq!(needed(1 << 30, None, 8192, 1 << 20), (1 << 30) + (1 << 30) / 12 + (700 << 20) + (1 << 20));
    }

    #[test]
    fn cautions() {
        assert!(caution("Qwen2.5-Coder-7B-Instruct-Q5_K_M.gguf", None).contains("code"));
        assert_eq!(caution("Qwen3-14B-Q4_K_M.gguf", None), "");
        assert!(matches("/m/Qwen3-8B-Q5_K_M.gguf", &FAMILIES[1]));
        assert!(!matches("/m/Qwen3-8B-VL-Q5_K_M.gguf", &FAMILIES[1]));
    }
}
