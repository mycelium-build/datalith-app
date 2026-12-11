#!/usr/bin/env python3
"""Stamp a release channel, then verify and prepare its built binaries for packaging."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib


# Puts the install folder, and so the CLI and app commands, on the user's PATH.
# The entry stays after an uninstall: cargo-packager has no uninstall hook.
NSIS_CLI_PATH = r'''Section AddCliToPath
  ReadRegStr $0 HKCU "Environment" "Path"
  ${StrLoc} $1 ";$0;" ";$INSTDIR;" ">"
  ${If} $1 == ""
    ${If} $0 == ""
      WriteRegExpandStr HKCU "Environment" "Path" "$INSTDIR"
    ${Else}
      WriteRegExpandStr HKCU "Environment" "Path" "$0;$INSTDIR"
    ${EndIf}
    SendMessage 0xFFFF 0x1A 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}
SectionEnd
'''

# Shipped macOS releases (v1.1.2 / v1.2.0-rc.1) restart updates by executing their old Contents/MacOS/<stem> path.
# Keep a tiny signed Mach-O launcher there so "Restart to update" still reopens the renamed <stem>-app binary.
MACOS_LEGACY_LAUNCHER_TEMPLATE = """use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let target = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(APP_EXECUTABLE)))
        .unwrap_or_else(|| PathBuf::from(APP_EXECUTABLE));
    let error = Command::new(&target)
        .args(std::env::args_os().skip(1))
        .exec();
    eprintln!("Failed to launch {}: {error}", target.display());
    std::process::exit(1);
}
"""


def channel_for_tag(tag):
    if re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        return "stable"
    if re.fullmatch(r"v\d+\.\d+\.\d+-rc\.(0|[1-9][0-9]*)", tag):
        return "preview"
    raise ValueError(f"Unsupported release tag: {tag}")


def binary_suffix(target):
    triple = Path(target).name
    if "-windows-" in triple:
        return ".exe"
    if triple.endswith(("-apple-darwin", "-unknown-linux-gnu", "-unknown-linux-musl")):
        return ""
    return ".exe" if os.name == "nt" else ""


def build_macos_legacy_launcher(target_triple, app_executable, output_path):
    source = f"const APP_EXECUTABLE: &str = {json.dumps(app_executable)};\n" + MACOS_LEGACY_LAUNCHER_TEMPLATE
    with tempfile.TemporaryDirectory() as temporary:
        src = Path(temporary) / "legacy_launcher.rs"
        src.write_text(source)
        subprocess.run(
            ["rustc", "--target", target_triple, "-O", "-o", str(output_path), str(src)],
            check=True,
        )


def prepare(tag, target):
    channel = channel_for_tag(tag)
    version = tag.removeprefix("v")
    config = tomllib.loads(Path(f"packager.{channel}.toml").read_text())
    directory = Path("target") / target / "release"
    suffix = binary_suffix(target)
    gui_binary = directory / f"datalith-app{suffix}"
    cli_binary = directory / f"datalith{suffix}"
    if not gui_binary.is_file():
        raise FileNotFoundError(gui_binary)
    if not cli_binary.is_file():
        raise FileNotFoundError(cli_binary)

    identity = json.loads(subprocess.check_output([str(gui_binary), "--print-build-identity"], text=True))
    expected = {
        "channel": channel,
        "product_name": config["product-name"],
        "identifier": config["identifier"],
        "stem": config["name"],
        "app_executable": config["binaries"][0]["path"],
        "data_directory": config["name"],
        "update_endpoint": f"https://updates.datalith.work/{channel}",
        "version": version,
    }
    if identity != expected:
        raise ValueError(f"Build identity mismatch: {identity!r}; expected {expected!r}")

    cli_version = subprocess.check_output([str(cli_binary), "--version"], text=True).strip()
    expected_cli_version = f"{identity['stem']} {version}"
    if cli_version != expected_cli_version:
        raise ValueError(f"CLI identity mismatch: {cli_version!r}; expected {expected_cli_version!r}")

    stage_dir = directory / "package-binaries"
    if stage_dir.exists():
        shutil.rmtree(stage_dir)
    stage_dir.mkdir(parents=True)

    stem = identity["stem"]
    app_executable = identity["app_executable"]
    shutil.copy2(gui_binary, stage_dir / f"{app_executable}{suffix}")

    if target.endswith("-apple-darwin"):
        # macOS keeps Contents/MacOS/<stem> as a legacy restart shim for pre-rename installations
        # and stages the CLI at Contents/MacOS/cli.
        shutil.copy2(cli_binary, stage_dir / "cli")
        build_macos_legacy_launcher(Path(target).name, app_executable, stage_dir / stem)
        config["binaries"] = [
            {"path": app_executable, "main": True},
            {"path": "cli", "main": False},
            {"path": stem, "main": False},
        ]
    else:
        shutil.copy2(cli_binary, stage_dir / f"{stem}{suffix}")
        config["binaries"] = [
            {"path": app_executable, "main": True},
            {"path": stem, "main": False},
        ]

    config["version"] = version
    config["binaries-dir"] = str(stage_dir.resolve())
    config["out-dir"] = str(directory.resolve())
    config["icons"] = [str(Path(icon).resolve()) for icon in config["icons"]]
    config["nsis"]["installer-icon"] = str(Path(config["nsis"]["installer-icon"]).resolve())
    config["dmg"]["background"] = str(Path(config["dmg"]["background"]).resolve())
    if target.endswith("-apple-darwin"):
        # The Liquid Glass icon compiled by scripts/macos_icon.py, which the Info.plist overlay names
        # (CFBundleIconName); macOS before 26 keeps using the .icns from `icons`.
        config["resources"].append({"src": f"assets/logo/{channel}/Assets.car", "target": "Assets.car"})
        config.setdefault("macos", {})["info-plist-path"] = str(Path("packaging/macos/Info.plist").resolve())
    config["nsis"]["preinstall-section"] = NSIS_CLI_PATH
    for resource in config["resources"]:
        resource["src"] = str(Path(resource["src"]).resolve())
    # cargo-packager reads the certificate and notarization credentials from
    # the environment, but the signing identity only from its configuration.
    signing_identity = os.environ.get("APPLE_SIGNING_IDENTITY")
    if signing_identity and target.endswith("-apple-darwin"):
        config.setdefault("macos", {})["signing-identity"] = signing_identity
    output = directory / "packager.json"
    output.write_text(json.dumps(config, indent=2) + "\n")
    print(f"Verified {identity['product_name']} {version}; wrote {output}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--target", help="Verify built identity and prepare packager.json; omit to stamp CHANNEL")
    args = parser.parse_args()
    if args.target:
        prepare(args.tag, args.target)
    else:
        Path("CHANNEL").write_text(channel_for_tag(args.tag) + "\n")


if __name__ == "__main__":
    main()
