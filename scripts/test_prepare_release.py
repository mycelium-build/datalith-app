import importlib.util
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("prepare_release", Path(__file__).with_name("prepare-release.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


def fake_probe(identity, cli_version):
    def check_output(cmd, text=True):
        if cmd[1] == "--print-build-identity":
            return json.dumps(identity)
        if cmd[1] == "--version":
            return cli_version + "\n"
        raise AssertionError(f"Unexpected command: {cmd}")
    return check_output


def fake_legacy_launcher(target_triple, app_executable, output_path):
    Path(output_path).write_bytes(f"legacy:{target_triple}:{app_executable}".encode())


class ReleaseIdentityTests(unittest.TestCase):
    def test_release_tags_select_channel(self):
        self.assertEqual(release.channel_for_tag("v1.2.3"), "stable")
        self.assertEqual(release.channel_for_tag("v1.2.3-rc.2"), "preview")
        for tag in ("1.2.3", "v1.2.3-beta.1", "v1.2.3-rcfoo", "v1.2.3-rc", "v1.2.3-rc.01"):
            with self.assertRaises(ValueError):
                release.channel_for_tag(tag)

    def test_prepares_both_products_and_rejects_identity_drift(self):
        for channel, stem, app_exec, product, version in (
            ("stable", "datalith", "datalith-app", "Datalith", "1.2.3"),
            ("preview", "datalith-preview", "datalith-preview-app", "Datalith Preview", "1.2.3-rc.2"),
        ):
            with self.subTest(channel=channel), tempfile.TemporaryDirectory() as temporary:
                target = str(Path(temporary) / "x86_64-unknown-linux-gnu")
                directory = Path(target) / "release"
                directory.mkdir(parents=True)
                (directory / "datalith-app").write_bytes(b"gui-binary")
                (directory / "datalith").write_bytes(b"cli-binary")
                identity = dict(
                    channel=channel,
                    stem=stem,
                    app_executable=app_exec,
                    product_name=product,
                    identifier=f"build.mycelium.{stem}",
                    data_directory=stem,
                    update_endpoint=f"https://updates.datalith.work/{channel}",
                    version=version,
                )
                with patch.object(
                    release.subprocess,
                    "check_output",
                    side_effect=fake_probe(identity, f"{stem} {version}"),
                ):
                    release.prepare(f"v{version}", target)
                config = json.loads((directory / "packager.json").read_text())
                stage_dir = Path(config["binaries-dir"])
                self.assertEqual(config["version"], version)
                self.assertEqual(
                    config["binaries"],
                    [
                        {"path": app_exec, "main": True},
                        {"path": stem, "main": False},
                    ],
                )
                self.assertEqual((stage_dir / app_exec).read_bytes(), b"gui-binary")
                self.assertEqual((stage_dir / stem).read_bytes(), b"cli-binary")
                # Raw Cargo outputs remain untouched so re-running prepare is idempotent.
                self.assertEqual((directory / "datalith-app").read_bytes(), b"gui-binary")
                self.assertEqual((directory / "datalith").read_bytes(), b"cli-binary")
                self.assertTrue(all(Path(icon).is_file() for icon in config["icons"]))
                background = Path(config["dmg"]["background"])
                self.assertTrue(background.is_absolute() and background.is_file())
                self.assertEqual(background.name, f"background-{channel}.png")
                for key in identity:
                    with patch.object(
                        release.subprocess,
                        "check_output",
                        side_effect=fake_probe(dict(identity, **{key: "wrong"}), f"{stem} {version}"),
                    ):
                        with self.assertRaises(ValueError):
                            release.prepare(f"v{version}", target)
                with patch.object(
                    release.subprocess,
                    "check_output",
                    side_effect=fake_probe(identity, f"datalith-dev {version}"),
                ):
                    with self.assertRaises(ValueError):
                        release.prepare(f"v{version}", target)

    def test_missing_cli_or_gui_binary_fails(self):
        for present in ("datalith-app", "datalith"):
            with self.subTest(present=present), tempfile.TemporaryDirectory() as temporary:
                target = str(Path(temporary) / "x86_64-unknown-linux-gnu")
                directory = Path(target) / "release"
                directory.mkdir(parents=True)
                (directory / present).write_bytes(b"binary")
                with self.assertRaises(FileNotFoundError):
                    release.prepare("v1.2.3", target)

    def test_macos_layout_stages_cli_and_legacy_launcher_without_clobbering_raw_cli(self):
        identity_name = "Developer ID Application: Example (TEAMID1234)"
        for triple, expected_signing, is_apple in (
            ("aarch64-apple-darwin", identity_name, True),
            ("x86_64-apple-darwin", identity_name, True),
            ("x86_64-unknown-linux-gnu", None, False),
            ("x86_64-pc-windows-msvc", None, False),
        ):
            with self.subTest(target=triple), tempfile.TemporaryDirectory() as temporary:
                target = str(Path(temporary) / triple)
                directory = Path(target) / "release"
                directory.mkdir(parents=True)
                suffix = ".exe" if "-windows-" in triple else ""
                (directory / f"datalith-app{suffix}").write_bytes(b"gui-binary")
                (directory / f"datalith{suffix}").write_bytes(b"cli-binary")
                identity = dict(
                    channel="stable",
                    stem="datalith",
                    app_executable="datalith-app",
                    product_name="Datalith",
                    identifier="build.mycelium.datalith",
                    data_directory="datalith",
                    update_endpoint="https://updates.datalith.work/stable",
                    version="1.2.3",
                )
                with patch.object(
                    release.subprocess,
                    "check_output",
                    side_effect=fake_probe(identity, "datalith 1.2.3"),
                ), patch.object(
                    release, "build_macos_legacy_launcher", side_effect=fake_legacy_launcher
                ), patch.dict(release.os.environ, {"APPLE_SIGNING_IDENTITY": identity_name}):
                    release.prepare("v1.2.3", target)
                config = json.loads((directory / "packager.json").read_text())
                stage_dir = Path(config["binaries-dir"])
                self.assertEqual(config.get("macos", {}).get("signing-identity"), expected_signing)
                self.assertEqual((stage_dir / f"datalith-app{suffix}").read_bytes(), b"gui-binary")
                self.assertEqual((directory / f"datalith{suffix}").read_bytes(), b"cli-binary")
                if is_apple:
                    self.assertEqual(
                        config["binaries"],
                        [
                            {"path": "datalith-app", "main": True},
                            {"path": "cli", "main": False},
                            {"path": "datalith", "main": False},
                        ],
                    )
                    self.assertEqual((stage_dir / "cli").read_bytes(), b"cli-binary")
                    self.assertEqual(
                        (stage_dir / "datalith").read_bytes(),
                        f"legacy:{triple}:datalith-app".encode(),
                    )
                else:
                    self.assertEqual(
                        config["binaries"],
                        [
                            {"path": "datalith-app", "main": True},
                            {"path": "datalith", "main": False},
                        ],
                    )
                    self.assertEqual((stage_dir / f"datalith{suffix}").read_bytes(), b"cli-binary")

    def test_liquid_glass_icon_applies_only_to_apple_targets(self):
        for triple, apple in (("aarch64-apple-darwin", True), ("x86_64-unknown-linux-gnu", False)):
            with self.subTest(target=triple), tempfile.TemporaryDirectory() as temporary:
                target = str(Path(temporary) / triple)
                directory = Path(target) / "release"
                directory.mkdir(parents=True)
                (directory / "datalith-app").write_bytes(b"gui-binary")
                (directory / "datalith").write_bytes(b"cli-binary")
                identity = dict(
                    channel="preview",
                    stem="datalith-preview",
                    app_executable="datalith-preview-app",
                    product_name="Datalith Preview",
                    identifier="build.mycelium.datalith-preview",
                    data_directory="datalith-preview",
                    update_endpoint="https://updates.datalith.work/preview",
                    version="1.2.3-rc.1",
                )
                with patch.object(
                    release.subprocess,
                    "check_output",
                    side_effect=fake_probe(identity, "datalith-preview 1.2.3-rc.1"),
                ), patch.object(
                    release, "build_macos_legacy_launcher", side_effect=fake_legacy_launcher
                ), patch.dict(release.os.environ, {"APPLE_SIGNING_IDENTITY": ""}):
                    release.prepare("v1.2.3-rc.1", target)
                config = json.loads((directory / "packager.json").read_text())
                cars = [r for r in config["resources"] if r["target"] == "Assets.car"]
                plist = config.get("macos", {}).get("info-plist-path")
                self.assertIn("AddCliToPath", config["nsis"]["preinstall-section"])
                if apple:
                    self.assertEqual(len(cars), 1)
                    self.assertTrue(Path(cars[0]["src"]).is_file())
                    self.assertEqual(Path(cars[0]["src"]).parent.name, "preview")
                    self.assertTrue(Path(plist).is_file())
                else:
                    self.assertEqual(cars, [])
                    self.assertIsNone(plist)

    @unittest.skipUnless(sys.platform == "darwin", "macOS-only real legacy launcher test")
    def test_macos_legacy_launcher_execs_sibling_app(self):
        arch = "aarch64" if platform.machine() == "arm64" else "x86_64"
        triple = f"{arch}-apple-darwin"
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            launcher = directory / "datalith"
            sibling = directory / "datalith-app"
            sibling.write_text("#!/bin/sh\nprintf 'launched:%s' \"$*\"\n")
            sibling.chmod(0o755)
            release.build_macos_legacy_launcher(triple, "datalith-app", launcher)
            output = subprocess.check_output([str(launcher), "arg1", "arg 2"], text=True)
            self.assertEqual(output, "launched:arg1 arg 2")


if __name__ == "__main__":
    unittest.main()
