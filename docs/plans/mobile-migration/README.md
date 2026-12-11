# Mobile migration notes

Temporary: this folder is deleted when the migration ends. Decisions live in the handbook's
`restart/decisions.md`, outside the repository; nothing here overrides it.

- [functions.md](functions.md): the v1 function list, as context.
- [design-system.md](design-system.md): how the design system comes from Claude Design.

## Where things are

| Path | What |
|---|---|
| `crates/datalith-mobile` | The core: rules, content, settings, strings, assets. No presentation state. |
| `apps/ios` | SwiftUI app (XcodeGen spec `project.yml`; the `.xcodeproj` is generated). |
| `apps/android` | Compose app. |
| `assets/design/` | The design system's tokens, copied from Claude Design, and their source. |
| `scripts/mobile/check.sh` | Every check. `--fast` skips the two app builds. |
| `scripts/mobile/prove.sh` | Runs one function's UI test on a device and keeps its screenshots. |

## A function, from start to proof

1. Add a case to `Function` (`crates/datalith-mobile/src/function.rs`) and the rule behind it in
   the core, with a test of what a user observes.
2. Perform the case in each app's exhaustive `switch` / `when`: an app that misses it does not
   build.
3. Add a UI test named after it in each app (`testOpenDocumentation`, `openDocumentation`) that
   takes the user's path and saves a screenshot before and after.
4. `scripts/mobile/check.sh` passes, then `scripts/mobile/prove.sh` passes on both platforms, on
   a simulator and an emulator of your own. Show the two pairs of screenshots in the report.

For anything else on a device (a gesture, a posture, a setting), drive it with T3's device tools
(`device_open`, then the `agent-device` command it returns).

## Plugging in a Claude Design mockup

A slice names the mockup it implements. Before coding it:

1. Run the drift check (design-system.md, step 3).
2. Read the mockup artifact (Artifact tool, `action: read`). It is a reference for layout and
   components, not code to copy: the screen is written in SwiftUI and Compose with the system's
   containers, the named components, the generated `Tokens`, the core's palette and text table.
3. A value or component the mockup uses and the design system lacks is asked of Luca, to be
   added in Claude Design and imported; it is never written into the app.
4. The report shows the mockup next to captures in light, dark and the largest text size.

## Claude Design artifacts

- Design system "Datalith": https://claude.ai/artifact/6mU8F44A9QJZ3oHUMrJ1pP
- Mockups, the canvas "Datalith mobile — maquettes":
  https://claude.ai/artifact/7YcbT9Z2U9wzH4VogW4GV4 (slug `3500d30b-d469-495c-b748-d50b423c1c9f`).
  Slices read their mockups there: `project/canvas.json` lists the artboards, each one a
  `project/*.dc.html` file (Artifact tools: `list_files`, then `read_file`). Its
  `designSystems` entry says which design system version the mockups were drawn with, and its
  notes hold Luca's open points; a slice does not start on a mockup while its points are open.

  On 2026-12-11 it has one page, "iOS — iPhone", in light and dark:
  - First launch: `Main.dc.html`, `AccueilSombre.dc.html`.
  - Files drawer: list (`Tiroir`), long-press "+" menu (`TiroirMenu`), empty (`TiroirVide`),
    loading (`TiroirChargement`), and an empty vault with the drawer closed (`CoffreVide`);
    each with its `…Sombre` twin.

Add the other sets here as Luca shares them (Android, iPhone Duo, iPad).
