---
category: reference
---

`datalith vectors` manages the per-model Turso vector databases used by [[ai/Semantic Search]].

# Commands

| Command | Description |
| --- | --- |
| `datalith vectors list` | List every vector database in the vault (`--root`, `--json`). |
| `datalith vectors regen [id]` | Build or atomically regenerate a vector database (defaults to the active embedding model). |
| `datalith vectors delete [id]` | Delete a vector database (defaults to the active embedding model) or all with `--all`. |

# Regenerate options

```sh
datalith vectors regen
datalith vectors regen --dims 512 --chunk-size 1500
datalith vectors regen nomic-embed-text-a1b2c3d4 --chunk-size 1500
```

| Flag | Description |
| --- | --- |
| `[id]` | Vector database id from `datalith vectors list` (default: active embedding model). |
| `--dims <auto\|n>` | Vector dimensions when creating a new database (`auto` for model default, or `1..=16384`). Delete and rebuild to change dimensions on an existing database. |
| `--chunk-size <n>` | Target chunk size in characters (`200..=32000`, default `2000`). |
| `--chunk-overlap <n>` | Trailing character overlap between chunks (default `200`). |
| `--root <dir>` | Vault directory (default: `.`). |
| `--json` | Emit a machine-readable JSON summary. |

Regeneration writes into a temporary database and swaps it atomically on completion, leaving any existing database intact if cancelled or interrupted.

# Delete options

```sh
datalith vectors delete
datalith vectors delete nomic-embed-text-a1b2c3d4 --yes
datalith vectors delete --all --yes
```

| Flag | Description |
| --- | --- |
| `[id]` | Vector database id to delete (default: active embedding model; conflicts with `--all`). |
| `--all` | Delete every vector database in the vault. |
| `--yes` | Skip the interactive confirmation prompt. |
| `--root <dir>` | Vault directory (default: `.`). |

See [[cli/Overview]], [[cli/commands/Search]], and [[ai/Semantic Search]].
