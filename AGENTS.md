# Working on the mobile app

These rules cover mobile work only: `apps/ios`, `scripts/mobile` and the mobile Rust crates.
Desktop work follows [CONTRIBUTING.md](CONTRIBUTING.md).
What the app should be, function by function: `~/DEV/datalith-mobile-handbook/duo/direction.md`.

## The cycle
- Build each of the four blocks in one pass across iPhone, iPhone Duo, iPad and Android, starting with the normal path, without interrupting Luca.
- Before coding a screen, do its task in the interactive mockup of that device. Then do the same task in the app and compare the touches, what stays open and what moves. A function that exists is not proof.
- Use native components, composed so that the approved gesture stays. The gesture wins over a component's default. An approval on one device holds for that device.
- Follow the agreed direction and mockups. Reuse suitable pieces of Datalith Native from `feat/native-ios` without importing its app model.
- Luca tries the whole block once and gives feedback together. Include any choices left open by the references in that trial. Fix what is kept and replay only the tasks touched.
- Once accepted, keep one commit per function and only a few focused tests. Delete dropped work and leave accepted functions closed.
- Share the Apple implementation across devices. The Rust core is frozen: touch it only when a function needs it.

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
3. a screen writes directly into another screen's state (name each screen `...Screen`).

When one cause keeps producing defects, reorganise the code instead of patching it again.
