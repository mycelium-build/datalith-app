# Design system: Claude Design to the repository

**Rule: the UI uses only the design system's values and components; what is missing is asked
for, never invented.**

1. **One design system**, the "Design System" artifact in Claude Design. Luca only ever edits
   that artifact. Each mockup snapshots the version it was made with.
2. **Changes flow one way, Claude Design → repository.** When Luca says "importe le design
   système", an agent reads the artifact (Artifact tool, `action: read`) and rewrites
   `assets/design/tokens.toml`, with the artifact's URL and version in `[source]`. It then runs
   `uv run scripts/mobile/design_tokens.py`, which rewrites the constants, in the same commit:
   - `apps/ios/Datalith/DesignTokens.swift`
   - `apps/android/app/src/main/java/build/mycelium/datalith/DesignTokens.kt`
   - `crates/datalith-ui/src/design_tokens.rs` (for the desktop, redesigned later on the same base)

   Nobody edits the tokens or the generated files by hand; `check.sh` fails when the constants
   are not those of the tokens.
3. **Drift check.** A slice starts by comparing `[source].version` with the artifact's current
   version and tells Luca when they differ. Not wired yet: it needs the artifact's link.
4. **Checks, not prose.** `crates/datalith-mobile/tests/apps.rs` rejects, in both apps, raw
   colours, sizes, spacing and radii, fixed text sizes, icons outside the pixel family, words
   outside the core's text table, and disabled keyboard predictions or autocorrection. Zero
   exceptions.
5. **Components share their names** between Claude Design and the code. A new component goes into
   the design system first, then into the code.
6. **Visual check per slice**: captures in light, dark and the largest text size, next to the
   mockup.

Colours are not tokens: they come from the themes in `assets/themes`, which the core reads
(`palette`). Until the first import, `tokens.toml` holds placeholders: the themes' default radii
and a spacing scale no theme defines.
