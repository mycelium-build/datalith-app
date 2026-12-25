# Working on the mobile app

These rules cover mobile work only: `apps/ios`, `scripts/mobile` and the mobile Rust crates.
Desktop work follows [CONTRIBUTING.md](CONTRIBUTING.md).
What the app should be, function by function: `~/DEV/datalith-mobile-handbook/duo/direction.md`.

## The cycle
- One small function at a time: one sentence, one verb. An "and also" makes it two.
- Look at the reference, let Luca judge it, write the direction, then build on iPhone only, normal path first.
- Luca tries it on the iPhone Duo and says keep, change or drop. Three rounds at most.
- A dropped try is deleted, not repaired. A kept one is cleaned up, gets one test, one commit, and is not reopened.
- Android waits. The Rust core is frozen: touch it only when a function needs it.

## Proof
- Install on the Duo: `scripts/mobile/duo.sh`. It is incremental, so never clean `target` or `apps/ios/build`.
- Each round: the app compiles, launches on the real phone, and the normal path works once.
- Logic: fast tests, with `scripts/mobile/check.sh` for the core.
- When a function is kept: its tests once, then a sentence typed on the real keyboard and the file read back.
- A function that writes files gets one 15-minute review: three defects at most, each reproduced in five normal gestures.
- Never run lldb on a simulator.

## What we stopped
Screen test suites on simulators, forced-failure series, exFAT keys, 1 MB notes, a signed release per try,
reviews of reviews, screenshots as proof of a gesture, complete mockups.

## Code rules
`scripts/mobile/rules.py` refuses a commit to the iPhone app when:
1. a file exceeds 500 lines, tests included;
2. a function exceeds a complexity of 15;
3. a screen writes directly into another screen's state (name each screen `...Screen`);
4. a file gets a third fix commit in a row: stop and reorganise it.
