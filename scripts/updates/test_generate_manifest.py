import base64
import copy
import io
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import json

import generate_manifest as generator
import sign as signer

from generate_manifest import bundles, generate_manifest, latest_release


class ReleaseLookupTests(unittest.TestCase):
    def test_explicit_tag_finds_draft_or_published_release_on_later_page(self):
        for draft in (True, False):
            with self.subTest(draft=draft), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                output = directory / "validated-update.json"
                release = {"tag_name": "v0.2.0-rc.1", "draft": draft}
                pages = [[{"tag_name": "v0.3.0", "draft": False}], [release]]
                manifest = {"version": "0.2.0-rc.1", "platforms": {}}
                with patch("sys.argv", ["generate_manifest.py", "--repository", "example/app",
                                        "--tag", release["tag_name"], "--assets", str(directory),
                                        "--output", str(output)]), \
                     patch.object(generator, "gh_json", return_value=pages) as api, \
                     patch.object(generator, "generate_manifest", return_value=manifest) as generate:
                    generator.main()
                api.assert_called_once_with("api", "--paginate", "--slurp",
                                            "repos/example/app/releases?per_page=100")
                generate.assert_called_once_with(release, directory)
                self.assertEqual(json.loads(output.read_text()), manifest)

    def test_missing_explicit_tag_fails_without_overwriting_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "validated-update.json"
            output.write_text('{"version":"0.2.0"}\n')
            with patch("sys.argv", ["generate_manifest.py", "--repository", "example/app",
                                    "--tag", "v0.2.0-rc.1", "--output", str(output)]), \
                 patch.object(generator, "gh_json", return_value=[[{"tag_name": "v0.2.0"}]]), \
                 patch.object(generator, "generate_manifest") as generate, \
                 patch("sys.stderr", new_callable=io.StringIO) as error, \
                 self.assertRaises(SystemExit) as failure:
                generator.main()
            self.assertEqual(failure.exception.code, 2)
            self.assertIn("Release not found: v0.2.0-rc.1", error.getvalue())
            generate.assert_not_called()
            self.assertEqual(output.read_text(), '{"version":"0.2.0"}\n')


class ManifestTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temporary = tempfile.TemporaryDirectory()
        cls.directory = Path(cls.temporary.name)
        cls.secret = cls.directory / "secret.key"
        raw_key = cls.directory / "public.key"
        subprocess.run(["minisign", "-G", "-W", "-s", str(cls.secret), "-p", str(raw_key)],
                       check=True, capture_output=True)
        cls.public_key = cls.directory / "public-key.txt"
        cls.public_key.write_text(base64.b64encode(raw_key.read_bytes()).decode())
        cls.release = {
            "tag_name": "v1.2.0", "draft": False, "prerelease": False,
            "published_at": "2026-09-11T12:00:00Z", "assets": [],
        }
        for name, _ in bundles("1.2.0").values():
            bundle = cls.directory / name
            bundle.write_bytes(f"Fixture for {name}".encode())
            raw_signature = cls.directory / "signature"
            subprocess.run(["minisign", "-S", "-s", str(cls.secret), "-m", str(bundle),
                            "-x", str(raw_signature), "-t", f"timestamp:1\tfile:{name}"],
                           check=True, capture_output=True)
            signature = cls.directory / f"{name}.sig"
            signature.write_text(base64.b64encode(raw_signature.read_bytes()).decode())
            for asset in (bundle, signature):
                cls.release["assets"].append({
                    "name": asset.name, "size": asset.stat().st_size,
                    "browser_download_url": f"https://github.com/example/app/releases/download/v1.2.0/{asset.name}",
                })

    @classmethod
    def tearDownClass(cls):
        cls.temporary.cleanup()

    def generate(self, release=None):
        return generate_manifest(release or self.release, self.directory, self.public_key)

    def test_signed_five_platform_manifest(self):
        manifest = self.generate()
        self.assertEqual(manifest["version"], "1.2.0")
        self.assertEqual(manifest["pub_date"], self.release["published_at"])
        self.assertEqual({key: value["format"] for key, value in manifest["platforms"].items()}, {
            "linux-x86_64": "appimage", "linux-aarch64": "appimage",
            "macos-aarch64": "app",
            "windows-x86_64": "nsis", "windows-aarch64": "nsis",
        })

    def test_signed_preview_bundles_use_the_full_rc_version(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            release = dict(self.release, tag_name="v1.2.0-rc.2", prerelease=True, assets=[])
            for name, _ in bundles("1.2.0-rc.2").values():
                self.assertTrue(name.startswith("datalith-preview_1.2.0-rc.2_"))
                bundle = directory / name
                bundle.write_bytes(f"Preview fixture {name}".encode())
                raw = directory / "signature"
                subprocess.run(["minisign", "-S", "-s", str(self.secret), "-m", str(bundle),
                                "-x", str(raw), "-t", f"timestamp:1\tfile:{name}"],
                               check=True, capture_output=True)
                signature = directory / f"{name}.sig"
                signature.write_text(base64.b64encode(raw.read_bytes()).decode())
                for asset in (bundle, signature):
                    release["assets"].append(dict(name=asset.name, size=asset.stat().st_size,
                                                 browser_download_url=f"https://example.com/{asset.name}"))
            manifest = generate_manifest(release, directory, self.public_key)
            self.assertEqual(manifest["version"], "1.2.0-rc.2")
            self.assertEqual(len(manifest["platforms"]), 5)
            self.assertIsNone(latest_release([release], "stable"))

    def test_missing_bundle_or_signature(self):
        for index in range(len(self.release["assets"])):
            with self.subTest(index=index):
                release = copy.deepcopy(self.release)
                release["assets"].pop(index)
                with self.assertRaises(ValueError):
                    self.generate(release)

    def test_duplicate(self):
        release = copy.deepcopy(self.release)
        release["assets"].append(release["assets"][0])
        with self.assertRaises(ValueError):
            self.generate(release)

    def test_wrong_version_or_target(self):
        for replacement in ("1.3.0", "i686"):
            release = copy.deepcopy(self.release)
            release["assets"][0]["name"] = release["assets"][0]["name"].replace(
                "1.2.0" if replacement == "1.3.0" else "x86_64", replacement)
            with self.assertRaises(ValueError):
                self.generate(release)

    def test_unexpected_update_asset(self):
        release = copy.deepcopy(self.release)
        release["assets"].append({"name": "unrecognized.AppImage"})
        with self.assertRaises(ValueError):
            self.generate(release)

    def test_tampered_bundle(self):
        bundle = self.directory / self.release["assets"][0]["name"]
        original = bundle.read_bytes()
        try:
            bundle.write_bytes(bytes([original[0] ^ 1]) + original[1:])
            with self.assertRaises(subprocess.CalledProcessError):
                self.generate()
        finally:
            bundle.write_bytes(original)

    def test_signature_cannot_move_between_platforms(self):
        signatures = [self.directory / asset["name"] for asset in self.release["assets"]
                      if asset["name"].endswith(".sig")]
        original = signatures[0].read_bytes()
        try:
            signatures[0].write_bytes(signatures[1].read_bytes())
            with self.assertRaises((ValueError, subprocess.CalledProcessError)):
                self.generate()
        finally:
            signatures[0].write_bytes(original)

    def test_wrong_key(self):
        key = self.directory / "wrong.pub"
        subprocess.run(["minisign", "-G", "-W", "-s", str(self.directory / "wrong.key"),
                        "-p", str(key)], check=True, capture_output=True)
        encoded_key = self.directory / "wrong-key.txt"
        encoded_key.write_text(base64.b64encode(key.read_bytes()).decode())
        with self.assertRaises(subprocess.CalledProcessError):
            generate_manifest(self.release, self.directory, encoded_key)

    def test_size_mismatch(self):
        release = copy.deepcopy(self.release)
        release["assets"][0]["size"] += 1
        with self.assertRaises(ValueError):
            self.generate(release)

    def test_selects_highest_semver_and_handles_removal(self):
        def release(tag, **changes):
            return dict(self.release, tag_name=tag, **changes)
        older = release("v0.2.9")
        newer = release("v0.2.10")
        ignored = [release("v0.1.0"), release("v0.3.0-rc.1", prerelease=True),
                   release("v0.4.0", draft=True), release("v0.5.0", prerelease=True)]
        self.assertIs(latest_release([newer, *ignored, older], "stable"), newer)
        self.assertIs(latest_release([*ignored, older], "stable"), older)
        self.assertIsNone(latest_release(ignored, "stable"))

    def test_empty_channel_publishes_no_update_without_removing_other_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            stable = directory / "stable.json"
            stable.write_text('{"version":"0.2.0"}\n')
            preview = directory / "preview.json"
            with patch("sys.argv", ["generate_manifest.py", "--repository", "example/app",
                                    "--channel", "preview", "--output", str(preview)]), \
                 patch.object(generator, "gh_json", return_value=[[self.release]]):
                generator.main()
            self.assertEqual(json.loads(preview.read_text()), {"version": "0.0.0", "platforms": {}})
            self.assertEqual(stable.read_text(), '{"version":"0.2.0"}\n')

    def test_preview_selection_is_numeric_and_never_selects_stable(self):
        def release(tag, **changes):
            return dict(self.release, tag_name=tag, prerelease=True, **changes)
        older = release("v0.2.0-rc.2")
        newer = release("v0.2.0-rc.10")
        next_version = release("v0.3.0-rc.1")
        stable = dict(self.release, tag_name="v0.4.0")
        ignored = [stable, release("v0.5.0-beta.1"), release("v0.6.0-rc.1", draft=True),
                   release("v0.2.0-rc.01"), dict(newer, prerelease=False)]
        self.assertIs(latest_release([older, newer, *ignored], "preview"), newer)
        self.assertIs(latest_release([next_version, newer, *ignored], "preview"), next_version)
        self.assertIs(latest_release([older, *ignored], "preview"), older)
        self.assertIsNone(latest_release(ignored, "preview"))
        self.assertIs(latest_release([older, newer, stable], "stable"), stable)


class SignNormalizationTests(unittest.TestCase):
    def test_normalizes_app_suffixed_appimage_and_nsis_names(self):
        cases = (
            ("datalith-app_1.2.0_x86_64.AppImage", "datalith_1.2.0_x86_64.AppImage"),
            ("datalith-preview-app_1.2.0-rc.2_aarch64.AppImage", "datalith-preview_1.2.0-rc.2_aarch64.AppImage"),
            ("datalith-app_1.2.0_x64-setup.exe", "datalith_1.2.0_x64-setup.exe"),
            ("datalith-preview-app_1.2.0-rc.2_arm64-setup.exe", "datalith-preview_1.2.0-rc.2_arm64-setup.exe"),
        )
        for packaged_name, canonical_name in cases:
            with self.subTest(canonical_name=canonical_name), tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                (directory / packaged_name).write_bytes(b"new-bundle")
                (directory / canonical_name).write_bytes(b"stale-bundle")
                result = signer.normalize_bundle(directory, canonical_name)
                self.assertEqual(result, directory / canonical_name)
                self.assertEqual(result.read_bytes(), b"new-bundle")
                self.assertFalse((directory / packaged_name).exists())


if __name__ == "__main__":
    unittest.main()
