# datalith-native-core

The one Rust core of Datalith Native: the iOS app (`apps/native-ios`) and the Android app
(`apps/native-android`) are thin shells over it. It holds the state machine, the view models of
every screen, the rules, the strings (`strings/en.toml`), the settings schema and the parity
catalog of what the apps offer, and exposes them through UniFFI. It may depend on
`datalith-core`, `datalith-vault` and `txtodo`, never on the desktop UI, GPUI or the server
(`scripts/mobile/check-core-deps.sh`, `deny.toml`).

Design and rules: `datalith-mobile-handbook/native-core/architecture.md` (core API §2, threading §6,
parity tests §7, the parity contract §12).

- Shells send `Action`s to `App::dispatch`, receive changed slices (`Update`) and `Effect`s through
  `ShellSink`, and provide `Platform` services. Everything runs on the core thread and two IO lanes.
- `src/catalog/` is the parity catalog; `fixtures/parity/manifest.json` is it written as JSON.
- Tests: `cargo test -p datalith-native-core --features parity-walk` (rules, invariants, journeys
  and the parity tests against the desktop goldens). `scripts/mobile/check-parity.sh` runs the
  parity subset, including the scan of both shells.
- Builds for the apps go through `scripts/mobile/build-core.sh <ios|android> <debug|release> <out>`.

After adding a command, setting or string, refresh the manifest with
`UPDATE_GOLDEN=1 cargo test -p datalith-native-core --features parity-walk parity_manifest`.
