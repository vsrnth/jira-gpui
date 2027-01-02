//! Local fixture capture and exact decoded-pixel comparison. No live app entry point.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail, ensure};
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

const NSH_VERSION: &str = "0.12.0";
const SCENARIOS: &[&str] = &[
    "issues",
    "epic",
    "wide",
    "comments",
    "threads",
    "inline-reply",
    "reply-menu",
    "activity",
    "team",
    "settings",
];
const SIZES: &[(u32, u32)] = &[
    (720, 900),
    (1020, 800),
    (1360, 800),
    (1366, 768),
    (1440, 900),
    (1920, 1080),
    (2400, 1100),
];
const OUTPUT: &str = "target/ui-review/native";
const RECEIPT: &str = "visual-evidence.json";
const USAGE: &str = "cargo test-visual [--before] [scenario]\ncargo test-visual-diff [scenario]\nScenarios: issues, epic, wide, comments, threads, inline-reply, reply-menu, activity, team, settings. Omit to run all.";

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if args.contains(&"--help") {
        println!("{USAGE}");
        return Ok(());
    }
    let (operation, names) = match args.as_slice() {
        ["capture", "--before", rest @ ..] => ("before", rest),
        ["capture", rest @ ..] => ("result", rest),
        ["diff", rest @ ..] => ("diff", rest),
        _ => bail!(USAGE),
    };
    let scenarios = match names {
        [] => SCENARIOS,
        [name] if SCENARIOS.contains(name) => names,
        _ => bail!(USAGE),
    };
    ensure!(env::var_os("CI").is_none(), "Visual checks are local only");
    let platform = match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64") => "macos",
        ("linux", "x86_64") => "linux-wayland",
        _ => bail!("Requires Apple silicon macOS or x86_64 Linux Wayland"),
    };
    env::set_current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))?;
    let root = Path::new(OUTPUT);
    fs::create_dir_all(root)?;
    let lock = fs::File::create(root.join(".lock"))?;
    lock.try_lock()
        .context("Another visual run is in progress")?;
    if operation == "diff" {
        compare(root, scenarios, platform, &sources()?)
    } else {
        capture(root, scenarios, platform, operation)
    }
}

fn run_nsh(platform: &str, scenarios: &[&str]) -> Result<()> {
    let nsh = env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".local/bin/nsh"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from("nsh"));
    let version = Command::new(&nsh)
        .arg("--version")
        .output()
        .with_context(|| format!("Install NSH {NSH_VERSION} (see docs/ui-automation.md)"))?;
    let reported = String::from_utf8_lossy(&version.stdout);
    ensure!(
        version.status.success()
            && reported
                .split_whitespace()
                .any(|s| s.trim_start_matches('v') == NSH_VERSION),
        "Expected NSH {NSH_VERSION}, got {reported:?}"
    );
    let mut command = Command::new(nsh);
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("JIRA_") {
            command.env_remove(key);
        }
    }
    command
        .current_dir("ui/native")
        .args(["test", "desktop.test.ts", "--target"]);
    if platform == "linux-wayland" {
        ensure!(
            env::var_os("WAYLAND_DISPLAY").is_some(),
            "Requires a Wayland desktop"
        );
        command.arg("linux").env("GDK_BACKEND", "wayland");
    } else {
        command.arg("macos");
    }
    if let [name] = scenarios {
        command.args(["--filter", name]);
    }
    ensure!(command.status()?.success(), "Native fixture test failed");
    Ok(())
}

fn cases(scenario: &str) -> impl Iterator<Item = (String, u32, u32)> {
    ["light", "dark"].into_iter().flat_map(move |theme| {
        SIZES
            .iter()
            .map(move |&(w, h)| (format!("{scenario}-{theme}-{w}x{h}"), w, h))
    })
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn sources() -> Result<Value> {
    fn collect(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
        if path.is_dir() {
            for entry in fs::read_dir(path)? {
                let entry = entry?;
                if !entry.file_type()?.is_symlink() {
                    collect(&entry.path(), files)?;
                }
            }
        } else if path.metadata()?.len() > 0 {
            files.push(path.canonicalize()?);
        }
        Ok(())
    }
    let mut paths = Vec::new();
    for path in [
        "apps/nsh/src",
        "apps/nsh/Cargo.toml",
        "assets/app-icon/dev.jiradesk.JiraDesk.svg",
        "Cargo.toml",
        "Cargo.lock",
        "ui/native/src",
        "ui/native/Cargo.toml",
        "ui/native/nsh.json",
        "ui/native/desktop.test.ts",
    ] {
        collect(Path::new(path), &mut paths)?;
    }
    paths.sort();
    let mut records = Vec::new();
    for path in paths {
        records.push(json!({"path":path, "sha256":digest(&fs::read(&path)?)}));
    }
    Ok(Value::Array(records))
}

fn screenshot(path: &Path, w: u32, h: u32) -> Result<(RgbaImage, String, f64)> {
    let bytes = fs::read(path).with_context(|| format!("Missing {}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?.into_rgba8();
    let scale = image.width() as f64 / w as f64;
    ensure!(
        scale >= 1. && (h as f64 * scale).round() == image.height() as f64,
        "{} is {:?}, expected {w}x{h} logical points at a consistent scale",
        path.display(),
        image.dimensions()
    );
    let mut visible = image.pixels().filter(|pixel| pixel[3] > 0);
    let first = visible.next();
    ensure!(
        visible.any(|pixel| Some(pixel) != first),
        "Blank image {}",
        path.display()
    );
    Ok((image, digest(&bytes), scale))
}

fn receipt(
    stage: &Path,
    scenario: &str,
    platform: &str,
    sources: &Value,
    slot: &str,
) -> Result<Value> {
    let mut checks = Vec::new();
    let mut required = Vec::new();
    for (id, w, h) in cases(scenario) {
        let file = format!("{id}.png");
        let (_, hash, scale) = screenshot(&stage.join(&file), w, h)?;
        required.push(json!({"id":id, "kind":"visual"}));
        checks.push(json!({
            "id":id, "status":"pass", "state":id,
            "steps":[format!("Run cargo test-visual {}{scenario}", if slot == "before" {"--before "} else {""})],
            "observed":"Fixture state reached and nonblank PNG captured at expected dimensions. Visual review is separate.",
            "environment":{"kind":"device", "name":format!("{platform} at {scale}×"),"width":w,"height":h},
            "artifacts":[{"kind":"image", "role":"result", "path":file, "sha256":hash}]
        }));
    }
    Ok(json!({
        "schemaVersion":"uizze.visual-evidence.v1", "platform":platform, "comparison":"existing-system",
        "scope":format!("Native {scenario} capture checks ({slot})"), "baseline":"Local fixture, explicit --before reference",
        "sources":sources,"requiredChecks":required,"checks":checks,"unresolved":[]
    }))
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => Ok(other?),
    }
}

fn capture(root: &Path, scenarios: &[&str], platform: &str, slot: &str) -> Result<()> {
    let stage = root.join("staging");
    fs::create_dir_all(&stage)?;
    // Never let an interrupted run or a newly recorded reference match an old result.
    for scenario in scenarios {
        remove_file(&root.join("result").join(scenario).join(RECEIPT))?;
        for (id, ..) in cases(scenario) {
            remove_file(&stage.join(format!("{id}.png")))?;
            remove_file(&root.join("diff").join(scenario).join(format!("{id}.png")))?;
        }
    }
    let inputs = sources()?;
    run_nsh(platform, scenarios)?;
    ensure!(
        inputs == sources()?,
        "Sources changed during capture, rerun"
    );
    let mut captures = Vec::new();
    for scenario in scenarios {
        captures.push((
            scenario,
            receipt(&stage, scenario, platform, &inputs, slot)?,
        ));
    }
    for (scenario, record) in captures {
        let directory = root.join(slot).join(scenario);
        fs::create_dir_all(&directory)?;
        remove_file(&directory.join(RECEIPT))?;
        for (id, ..) in cases(scenario) {
            let file = format!("{id}.png");
            fs::rename(stage.join(&file), directory.join(&file))?;
        }
        let path = directory.join(RECEIPT);
        fs::write(&path, serde_json::to_vec_pretty(&record)?)?;
        println!(
            "Captured {}. Inspect the PNGs for visual correctness.",
            path.display()
        );
    }
    Ok(())
}

fn highlight(before: &RgbaImage, result: &mut RgbaImage) -> Result<usize> {
    ensure!(
        before.dimensions() == result.dimensions(),
        "Display scale changed"
    );
    let mut count = 0;
    for (old, new) in before.pixels().zip(result.pixels_mut()) {
        if old != new {
            *new = Rgba([255, 0, 100, 255]);
            count += 1;
        } else {
            let shade = 25 + new[1] / 3;
            *new = Rgba([shade, shade, shade, 255]);
        }
    }
    Ok(count)
}

fn compare(root: &Path, scenarios: &[&str], platform: &str, current: &Value) -> Result<()> {
    let mut changed = 0;
    for scenario in scenarios {
        let before = root.join("before").join(scenario);
        let result = root.join("result").join(scenario);
        let diff = root.join("diff").join(scenario);
        fs::create_dir_all(&diff)?;
        let read = |dir: &Path| -> Result<Value> {
            let path = dir.join(RECEIPT);
            let data =
                fs::read(&path).with_context(|| format!("Capture {} first", dir.display()))?;
            let record: Value = serde_json::from_slice(&data)?;
            ensure!(
                record["platform"] == platform,
                "Mismatched platform in {}",
                path.display()
            );
            Ok(record)
        };
        let reference = read(&before)?;
        let actual = read(&result)?;
        ensure!(
            &actual["sources"] == current,
            "Stale result, rerun cargo test-visual {scenario}"
        );
        for (i, (id, w, h)) in cases(scenario).enumerate() {
            let file = format!("{id}.png");
            let load = |dir: &Path, record: &Value| -> Result<RgbaImage> {
                let (pixels, hash, _) = screenshot(&dir.join(&file), w, h)?;
                let check = &record["checks"][i];
                ensure!(
                    check["id"] == id && check["artifacts"][0]["sha256"] == hash,
                    "Stale or missing {file} in {}",
                    dir.display()
                );
                Ok(pixels)
            };
            let old = load(&before, &reference)?;
            let mut new = load(&result, &actual)?;
            let count = highlight(&old, &mut new).with_context(|| id.clone())?;
            let path = diff.join(&file);
            if count > 0 {
                changed += 1;
                new.save(&path)?;
                println!("{count} changed pixels in {id}, see {}", path.display());
            } else {
                remove_file(&path)?;
            }
        }
    }
    ensure!(
        changed == 0,
        "{changed} screenshots changed. Review the before, result and diff PNGs."
    );
    println!(
        "All {} native screenshots match.",
        scenarios.len() * SIZES.len() * 2
    );
    Ok(())
}
