# Design system: Claude Design to the repository

**Rule: the UI uses only the design system's values and components; what is missing is asked
for, never invented.**

The design system is the Claude Design artifact "Datalith"
(https://claude.ai/artifact/6mU8F44A9QJZ3oHUMrJ1pP). Its `project/README.md`, `project/sections/`
and `project/components/*/README.md` are the reference; read them in the artifact.

1. **One design system.** Luca only ever edits that artifact. Each mockup snapshots the version
   it was made with.
2. **Changes flow one way, Claude Design → repository.** When Luca says "importe le design
   système", an agent copies the artifact's `project/tokens.json` unchanged to
   `assets/design/tokens.json` (Artifact tools: `list_files`, then `read_file`), records the
   artifact and its version in `assets/design/source.toml`, then runs
   `uv run scripts/mobile/design_tokens.py`, which rewrites the constants in the same commit:
   - `apps/ios/Datalith/DesignTokens.swift`
   - `apps/android/app/src/main/java/build/mycelium/datalith/DesignTokens.kt`
   - `crates/datalith-ui/src/design_tokens.rs` (for the desktop, redesigned later on the same base)

   Nobody edits these files by hand; `check.sh` fails when the constants are not those of the
   tokens, or when the core's palette differs from the design system's colours in Datalith Light
   and Dark (`crates/datalith-mobile/tests/design.rs`).
3. **Drift check, at the start of every slice:** call the Artifact tool `get_artifact` with the
   `slug` of `assets/design/source.toml`. If its `version` differs from the recorded one, tell
   Luca before coding; import only when he asks.
4. **Checks, not prose.** `crates/datalith-mobile/tests/apps.rs` rejects, in both apps, raw
   colours, sizes, spacing and radii, fixed text sizes, icons outside the pixel family, words
   outside the core's text table, and disabled keyboard predictions or autocorrection. Zero
   exceptions.
5. **Components share their names** between Claude Design and the code: a SwiftUI view or a
   Compose function that draws one carries its name. A new component goes into the design system
   first, then into the code. The components today:

   | Component | What it is |
   |---|---|
   | `Bar` | The bars around a view: title on top, actions at the bottom on mobile. |
   | `Button` | Primary (one per screen), secondary, icon, danger. |
   | `Field` | A one-line text field: search, new task, file name. |
   | `FileRow` | A row of the file tree: chevron, type icon, name. |
   | `PriorityBadge` | A todo.txt priority, `(A)` to `(E)`. |
   | `Sheet` | A temporary panel over the view. |
   | `Tag` | A `@context`, `+project`, `key:value` or note tag. |
   | `TaskRow` | A todo.txt task: checkbox, priority, text, tags, due date. |

6. **Visual check per slice**: captures in light, dark and the largest text size, next to the
   mockup.

## What the generator does not cover yet

- **Colours** are resolved at run time by the core, from the theme. The design system names each
  role's theme key and fallback in prose (`usage`), so the core maps them by hand, one role at a
  time as screens need them; `tests/design.rs` holds each mapped role to the exported values.
- **Text styles** need the fonts (IBM Plex Sans, Literata, JetBrains Mono are not in the
  repository) and their platform mapping, which the export gives only in prose.

## Undecided in the design system, ask Luca

- Priorities F to Z (proposed: `surface-sunken` / `text-muted`, no colour).
- Desktop interface at 13 or 14 with Plex Sans.
- Catppuccin Latte's contrast (accent 2.6:1, button label 2.8:1).
- Android interface sizes: `tokens.json` gives `ui` 17 as `bodyLarge`, the Mobile section says
  `bodyLarge` 16 sp, `bodyMedium` 14 sp, `labelMedium` 12 sp.
- Which first-launch button is the primary one (one per screen).
