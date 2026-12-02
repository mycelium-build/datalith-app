# Parity fixtures

Datalith Native must show what the desktop shows (architecture §7 of the native-core handbook).

- `vault-extra/` is laid over `docs/vault` to make the fixture vault. Its `parity/` folder holds what the sample vault lacks: two notes named `Same Name.md` in different folders, nested and numbered lists, text with surrogate pairs, a note whose front matter does not parse, a todo file with parse errors, a 200 KB note, and a graph Base over 120 notes (`parity/graph`). `datalith_vault::testing::copy_parity_vault` copies it and sets every file's modification time to 2024-01-01.
- `golden/*.json` are desktop values. `cargo test -p datalith-parity` computes them through the desktop's code paths and compares; `UPDATE_GOLDEN=1 cargo test -p datalith-parity` rewrites them. The `parity_*` tests of `datalith-native-core` read the same files and check the app against them.

Change a golden only in a commit that names the desktop change that moved it.

What the goldens leave out:

- File times (`file.mtime`, `file.ctime`) read `<time>`: creation times and the time zone of their text depend on the machine.
- Search hits with equal scores are listed by path: their engine order is not a rule.
- Graph nodes are keyed by vault-relative path. The desktop seeds start positions from absolute paths, so its layout depends on where the vault lives (`datalith_parity::desktop::GRAPH_ROOT`).
- Numbers match within a tolerance (`datalith_parity::golden::Tolerance`): `libm` differs in the last bits between macOS and Linux.
