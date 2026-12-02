# Parity fixtures

Datalith Native must show what the desktop shows (architecture §7 of the native-core handbook).

- `vault-extra/` is laid over `docs/vault` to make the fixture vault. Its `parity/` folder holds what the sample vault lacks: two notes named `Same Name.md` in different folders, nested and numbered lists, text with surrogate pairs, a note whose front matter does not parse, a todo file with parse errors, a 200 KB note, and a graph Base over 120 notes (`parity/graph`). `datalith_vault::testing::copy_parity_vault` copies it and sets every file's modification time to 2024-01-01.
- `golden/*.json` are desktop values. `cargo test -p datalith-parity` computes them through the desktop's code paths and compares; `UPDATE_GOLDEN=1 cargo test -p datalith-parity` rewrites them. The `parity_*` tests of `datalith-native-core` read the same files and check the app against them.

Change a golden only in a commit that names the desktop change that moved it.

What the goldens leave out or pin:

- Creation times (`file.ctime`) read `<time>`: they are the machine's. Modification times are pinned by the copy and compared as the desktop writes them (UTC).
- Search hits keep the engine's order; only a run of consecutive hits with equal scores is listed by path, since the engine breaks ties by index order.
- Table summaries follow the columns: one entry per displayed column, `null` where it has none, and none at all when the view has no summary.
- Graph goldens name the grant a native app opens the fixture vault under (`grant`). The desktop seeds start positions from each node's path under the vault root; the goldens are built under that grant's logical mount root, so the desktop's simulation and the app's start alike, and node paths are written relative to it. Each node lists in `unset` the style fields that hold a default because the Base leaves them unset: a touch shell may default those differently.
- Numbers match within a tolerance (`datalith_parity::golden::Tolerance`). Layout positions allow 0.05 world units: a `libm` that rounds differently moves a chaotic layout far more than any tolerance.

`UPDATE_GOLDEN=1` is refused when `CI` is set.
