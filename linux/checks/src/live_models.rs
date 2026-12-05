//! Live modes that need models and hardware (`checks.md` section 4): `--machine`,
//! `--embedding`, `--trial`, `--advisor [--install <tier> --runtime-root <dir>]` and `--media`.
//! Same arguments and output lines as `windows/Checks/Program.cs`.

use super::{Run, Stop, pass};
use newsroom::advisor;
use newsroom::desk::Desk;
use newsroom::devices;
use newsroom::machine::{self, Machine};
use newsroom::models::{self, Models, ModelsEmbedder, runtimes};
use newsroom::sensors::Sensors;
use newsroom::{Cancel, semantic, trial};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The whole run's 15-minute budget, passed to every live network and model call. The clock
/// starts at the first call.
pub fn budget() -> Cancel {
    static BUDGET: OnceLock<Cancel> = OnceLock::new();
    BUDGET
        .get_or_init(|| {
            let c = Cancel::new();
            let t = c.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(15 * 60));
                t.cancel();
            });
            c
        })
        .clone()
}

/// The argument after a flag.
pub fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn print(line: &str) {
    println!("{line}");
}

fn flag(v: bool) -> &'static str {
    if v { "True" } else { "False" }
}

/// `--machine`: what the hardware detection found.
pub fn machine(_root: &Path) -> Run<()> {
    let m = Machine::current();
    println!("{} {} {} {} · {} MB RAM", machine::arch(), m.backend, m.api, m.toolkit, m.ram >> 20);
    for g in &m.gpus {
        println!("use {} · {} MB · integrated {}", g.name, g.memory >> 20, flag(g.integrated));
    }
    for g in &m.unused {
        println!("skip {} · {} MB · integrated {}", g.name, g.memory >> 20, flag(g.integrated));
    }
    println!("{}", runtimes::for_machine(m)?.iter().map(|p| p.name).collect::<Vec<_>>().join(", "));
    let cpu = devices::cpu();
    println!(
        "cpu {} | {}P+{}E {}T | L3 {} MB | {} | RAM {} GB",
        cpu.name,
        cpu.performance,
        cpu.efficient,
        cpu.threads,
        cpu.cache >> 20,
        cpu.features.join(" "),
        devices::installed_ram() >> 30
    );
    let sensors = Sensors::new();
    std::thread::sleep(Duration::from_millis(1500));
    let reading = sensors.read();
    println!("cpu {}% ram {}/{} MB", reading.cpu.map(|c| models::fixed(c, 1)).unwrap_or_default(), reading.ram_used >> 20, reading.ram_total >> 20);
    for a in devices::adapters() {
        println!(
            "{} {} | luid {:x} | {} MB own {} MB shared | integrated {} | driver {} | {}",
            a.kind,
            a.name,
            a.luid,
            a.dedicated >> 20,
            a.shared >> 20,
            flag(a.integrated),
            a.driver,
            reading.adapters.get(&a.luid).map(|r| r.to_string()).unwrap_or_default()
        );
    }
    for (name, cards) in &reading.nvidia {
        println!("nvml {name} {}", cards.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" "));
    }
    Ok(())
}

/// `--embedding`: a verified Hub download and search by meaning on the check desk.
pub fn embedding(db: &Desk, root: &Path) -> Run<()> {
    let cancel = budget();
    let repo = semantic::DEFAULT_REPO;
    let library = Models::new(root);
    let files = Models::files(repo, &cancel)?;
    let weight = files.weights.first().ok_or_else(|| Stop::Error("Sequence contains no elements".into()))?;
    let path = library.install(repo, weight, &|_| {}, &cancel)?;
    db.set("embedding", &path)?;
    db.set_embedder(Box::new(ModelsEmbedder::new(root)));
    let matches = semantic::search(db, "bridge inspection", &print, &cancel, false)?;
    pass("Verified Hub weight download and local vector retrieval", matches.iter().any(|a| a.title.contains("Rivergate")))
}

/// `--trial <model.gguf> --runtime-root <dir>`: the test story on a model. Ends the run.
pub fn trial(args: &[String], root: &Path) -> Run<()> {
    let cancel = budget();
    let model = arg(args, "--trial").ok_or_else(|| Stop::Error("--trial needs a model file.".into()))?;
    let mut models = Models::new(arg(args, "--runtime-root").map(Path::new).unwrap_or(root));
    models.context = 8192;
    models.ready(model, &print, &cancel, false)?;
    let r = trial::run(&models, model, &cancel)?;
    println!("{}", trial::line(&r));
    Ok(())
}

/// `--advisor [--install <quick|balanced|best> --runtime-root <dir>]`. Ends the run.
pub fn advisor(args: &[String], root: &Path) -> Run<()> {
    let cancel = budget();
    let pc = Machine::current();
    let picks = advisor::pick(pc.gpu_memory(), pc.ram, pc.backend != "cpu" && !pc.shared_memory());
    for (tier, family) in picks.entries() {
        let found = advisor::resolve(family, &cancel)?;
        match &found {
            Some((repo, w)) => println!("{tier}: {} -> {repo} / {} {} MB", family.name, w.name, w.bytes() >> 20),
            None => println!("{tier}: {} -> none", family.name),
        }
        let Some((repo, w)) = found else { continue };
        if arg(args, "--install") != Some(tier) {
            continue;
        }
        let mut models = Models::new(arg(args, "--runtime-root").map(Path::new).unwrap_or(root));
        models.context = 8192;
        let shown: std::cell::Cell<Option<Instant>> = std::cell::Cell::new(None);
        let file = models.install(
            &repo,
            &w,
            &|p| {
                if shown.get().is_some_and(|s| s.elapsed() < Duration::from_secs(15)) {
                    return;
                }
                shown.set(Some(Instant::now()));
                println!("  {} / {} MB", p.done >> 20, p.total >> 20);
            },
            &cancel,
        )?;
        println!("installed {file}");
        models.ready(&file, &print, &cancel, false)?;
        let r = trial::run(&models, &file, &cancel)?;
        println!("{}", trial::line(&r));
    }
    Ok(())
}

/// `--media <model.gguf> <mmproj.gguf> <file> [<file> …]`: pictures and recordings described
/// by a local multimodal model.
pub fn media(args: &[String], root: &Path) -> Run<()> {
    let cancel = budget();
    let pos = args.iter().position(|a| a == "--media").unwrap_or(0);
    let (Some(model), Some(projector)) = (args.get(pos + 1), args.get(pos + 2)) else {
        return Err(Stop::Error("--media needs a model, a projector and files.".into()));
    };
    let mut models = Models::new(root);
    models.projector = projector.clone();
    models.ready(model, &newsroom::quiet, &cancel, false)?;
    for file in &args[pos + 3..] {
        let kind = if file.ends_with(".wav") { "audio/wav" } else { "image/png" };
        let result = models.describe(kind, &std::fs::read(file)?, &cancel)?;
        let name = Path::new(file).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        pass(&format!("Local media inference · {name}"), !result.trim().is_empty())?;
        println!("{result}");
    }
    Ok(())
}
