//! Embeds the documentation vault (`docs/vault`): the core opens it read-only and copies it for
//! the parity walk (architecture §8.4, §12.7). Stamps the commit the core is built from, which
//! Settings shows beside the version (`DATALITH_COMMIT` overrides it, as for the iOS build).

#[path = "../../scripts/bundle_docs.rs"]
mod docs;

use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-env-changed=DATALITH_COMMIT");
    let commit = std::env::var("DATALITH_COMMIT").ok().unwrap_or_else(|| {
        let git = |args: &[&str]| {
            Command::new("git")
                .args(args)
                .output()
                .ok()
                .filter(|output| output.status.success())
                .and_then(|output| String::from_utf8(output.stdout).ok())
                .map(|text| text.trim().to_owned())
        };
        // A new commit or checkout stamps again.
        for path in ["HEAD", "refs/heads"] {
            if let Some(file) = git(&["rev-parse", "--git-path", path]) {
                println!("cargo::rerun-if-changed={file}");
            }
        }
        git(&["rev-parse", "--short", "HEAD"]).unwrap_or_default()
    });
    println!("cargo::rustc-env=DATALITH_COMMIT={commit}");
    docs::bundle_docs("../../docs/vault")
}
