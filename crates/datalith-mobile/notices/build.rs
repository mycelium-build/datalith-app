//! Reuse the repository’s generated notices without shipping the desktop dependency tree.
//! rust.txt is the union of cargo tree -p datalith-mobile --edges normal --prefix none
//! on aarch64-apple-ios and aarch64-linux-android, excluding Datalith and the three
//! platform-only packages with separate MIT notices. Android coordinates are from
//! releaseRuntimeClasspath. Both lists track the locked dependencies.
use std::{collections::BTreeSet, fmt::Write as _, fs, path::Path, process::Command};

pub fn bundle() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../THIRD-PARTY-NOTICES.md");
    let source = include_str!("../../../THIRD-PARTY-NOTICES.md");
    let (assets, rust) = source
        .split_once("## Bundled asset license texts")
        .ok_or("missing asset notices")?;
    let mut output = String::new();
    let mut licenses = BTreeSet::new();
    for entry in assets.split("\n### ").skip(1) {
        let Some(file) = entry
            .lines()
            .find_map(|line| line.strip_prefix("- License text: "))
        else {
            continue;
        };
        if file.starts_with("assets/fonts/")
            || file.starts_with("assets/themes/")
            || file == "LICENSE"
        {
            writeln!(output, "{}\n", entry.trim())?;
            licenses.insert(file);
        }
    }
    for file in licenses {
        let path = Path::new("../..").join(file);
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(output, "{file}\n\n{}\n", fs::read_to_string(path)?.trim())?;
    }
    writeln!(output, "{}", include_str!("clipper.txt"))?;
    let packages: BTreeSet<_> = include_str!("rust.txt").lines().collect();
    let mut found = BTreeSet::new();
    let (_, texts) = rust
        .split_once("## License texts")
        .ok_or("missing Rust licenses")?;
    for entry in texts.split("\n### ").skip(1) {
        let Some((header, text)) = entry.split_once("\n```\n") else {
            continue;
        };
        let mut used = String::new();
        for line in header.lines().filter(|l| l.starts_with("- `")) {
            let Some((id, _)) = line.split_once(" —") else {
                continue;
            };
            let id = id.trim_start_matches("- ").replace('`', "");
            if id == "gpui-component 1.0.0" {
                writeln!(used, "{line} (named colour values)")?;
            } else if packages.contains(id.as_str()) {
                writeln!(used, "{line}")?;
                found.insert(id);
            }
        }
        if !used.is_empty() {
            writeln!(
                output,
                "{}\n{used}\n{}\n",
                header.lines().next().unwrap_or_default(),
                text.trim_end().trim_end_matches("```")
            )?;
        }
    }
    if found.len() != packages.len() {
        return Err(format!(
            "Missing mobile notices: {:?}",
            packages
                .into_iter()
                .filter(|p| !found.contains(*p))
                .collect::<Vec<_>>()
        )
        .into());
    }
    fs::write(
        Path::new(&std::env::var("OUT_DIR")?).join("notices.txt"),
        output,
    )?;
    Ok(())
}

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir("../..")
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub fn revision() {
    if !Path::new("../../.git").exists() {
        return;
    }
    let Some(head) = git(&["rev-parse", "HEAD"]) else {
        return;
    };
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in [Some("HEAD"), Some("packed-refs"), branch.as_deref()]
        .into_iter()
        .flatten()
    {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    println!("cargo:rustc-env=DATALITH_MOBILE_REVISION={head}");
    if git(&["remote", "get-url", "origin"]).is_some_and(|url| {
        matches!(
            url.trim_end_matches(".git"),
            "git@github.com:mycelium-build/datalith-app"
                | "https://github.com/mycelium-build/datalith-app"
        )
    }) && git(&["branch", "-r", "--contains", "HEAD", "--list", "origin/*"])
        .is_some_and(|refs| !refs.is_empty())
    {
        println!("cargo:rustc-env=DATALITH_PUBLIC_REVISION={head}");
    }
}
