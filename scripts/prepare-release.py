#!/usr/bin/env python3
"""Stamp a release channel, then verify and prepare its built binary for packaging."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tomllib


# Puts the install folder, and so datalith-cli, on the user's PATH.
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


def channel_for_tag(tag):
    if re.fullmatch(r"v\d+\.\d+\.\d+", tag):
        return "stable"
    if re.fullmatch(r"v\d+\.\d+\.\d+-rc\.(0|[1-9][0-9]*)", tag):
        return "preview"
    raise ValueError(f"Unsupported release tag: {tag}")


def prepare(tag, target):
    channel = channel_for_tag(tag)
    version = tag.removeprefix("v")
    config = tomllib.loads(Path(f"packager.{channel}.toml").read_text())
    directory = Path("target") / target / "release"
    binary = directory / ("datalith.exe" if os.name == "nt" else "datalith")
    identity = json.loads(subprocess.check_output([str(binary), "--print-build-identity"], text=True))
    expected = {
        "channel": channel,
        "product_name": config["product-name"],
        "identifier": config["identifier"],
        "stem": config["binaries"][0]["path"],
        "data_directory": config["name"],
        "update_endpoint": f"https://updates.datalith.work/{channel}",
        "version": version,
    }
    if identity != expected:
        raise ValueError(f"Build identity mismatch: {identity!r}; expected {expected!r}")
    packaged_binary = directory / (identity["stem"] + binary.suffix)
    if packaged_binary != binary:
        shutil.copy2(binary, packaged_binary)
    config["version"] = version
    config["out-dir"] = str(directory.resolve())
    config["icons"] = [str(Path(icon).resolve()) for icon in config["icons"]]
    config["nsis"]["installer-icon"] = str(Path(config["nsis"]["installer-icon"]).resolve())
    config["dmg"]["background"] = str(Path(config["dmg"]["background"]).resolve())
    if target.endswith("-apple-darwin"):
        # The Liquid Glass icon compiled by scripts/macos_icon.py, which the Info.plist overlay names
        # (CFBundleIconName); macOS before 26 keeps using the .icns from `icons`.
        config["resources"].append({"src": f"assets/logo/{channel}/Assets.car", "target": "Assets.car"})
        config.setdefault("macos", {})["info-plist-path"] = str(Path("packaging/macos/Info.plist").resolve())
    # The CLI ships next to the app: Contents/MacOS, the AppImage's usr/bin, the Windows install folder.
    config["binaries"].append({"path": "datalith-cli", "main": False})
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
