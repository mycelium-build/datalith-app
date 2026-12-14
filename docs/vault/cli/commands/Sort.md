---
category: reference
---

`datalith sort` runs [[ai/Sort|AI sorting]] from the terminal inside any Datalith vault. It dry-runs by default; pass `--apply` to move files and rewrite backlinks through the vault catalog.

# Configure defaults

```sh
datalith sort config --model d1 --max-depth 6 --branch-depth 1 --branch-margin 0.20
```

Omit all flags on a terminal to be prompted for each value. Settings are saved to `[sorting]` in `<app_data>/<channel>/ai.toml` (see [[ai/Sort]] for bounds and vault overrides).

# Sort notes

```sh
datalith sort Inbox/note.md
datalith sort Inbox/note.md --apply
datalith sort Inbox --root . --apply
datalith sort Inbox --recursive --root . --apply
datalith sort --unsorted --root . --apply
```

| Flag | Description |
| --- | --- |
| `<target>` | Note or folder to sort (conflicts with `--unsorted`). |
| `--unsorted` | Sort direct notes in all folders marked `inbox` (see [[cli/commands/Purpose]]). |
| `--recursive` | When `<target>` is a folder, descend into subfolders. |
| `--root <dir>` | Sort root; the walk never leaves this folder (default: `.`). |
| `--model <alias>` | Override the decision model for this run. |
| `--max-depth <n>` | Override maximum walk depth (`1..=20`). |
| `--branch-depth <n>` | Override split depth (`0..=3`, up to `2^n` paths). |
| `--branch-margin <f>` | Override branch margin (`0.0..=0.5`). |
| `--apply` | Move notes and rewrite backlinks (otherwise dry run). |
| `--json` | Emit machine-readable JSON output. |

# Exit codes

- `0` — every note settled on a plan.
- `2` — the note (or at least one note in a batch) ended undecided.
- `1` — operational error (invalid config, outside a vault, or failed model call).

# JSON output

A single-note run prints one object tagged by `outcome` (`plan` or `undecided`). `--apply` adds `applied` and `updated_sources`. When a close split branches, `branch` records `split_at`, recursive `branches`, and the head-to-head `comparison`.

```json
{
  "outcome": "plan",
  "note": "/vault/Inbox/note.md",
  "destination": "/vault/Dev/Rust/note.md",
  "trace": [
    { "folder": ".", "outcome": { "enter": "Dev" }, "probabilities": { "enter:Dev": 0.9, "enter:Notes": 0.1 }, "confidence": 0.9 },
    { "folder": "Dev", "outcome": "stay", "probabilities": null, "confidence": 1.0 }
  ],
  "applied": true,
  "updated_sources": 2
}
```

An undecided note includes `reason` (`low_confidence` or `depth_exceeded`), `stopped_at`, `preferred`, `confidence`, ranked `candidates`, `trace`, and optional `branch`.

Batch runs (`sort <folder>` or `sort --unsorted`) emit `{"outcome": "batch", "items": [...]}` with each element using the same `plan`, `undecided`, or `error` shape.
