---
category: reference
---

`datalith search` queries a vault using full-text, hybrid, or [[ai/Semantic Search|semantic search]], and configures search defaults shared with the desktop app.

# Search a vault

```sh
datalith search "ownership"
datalith search "memory safety" --mode semantic --limit 10
datalith search "turso vectors" --mode hybrid --weight 0.6 --json
```

| Flag | Description |
| --- | --- |
| `<query>` | Search query text (prompted on a terminal when omitted). |
| `--mode <mode>` | `text` (default), `hybrid`, or `semantic`. |
| `--limit <n>` | Maximum number of results (`1..=500`, defaults to configured limit, default `25`). |
| `--weight <f>` | Hybrid semantic weight (`0.0` = full text, `1.0` = full semantic). Only valid with `--mode hybrid`. |
| `--model <alias>` | Override the embedding model alias for this run. |
| `--root <dir>` | Vault directory to search inside (default: `.`). |
| `--json` | Emit machine-readable JSON output. |

In `hybrid` and `semantic` modes, if `auto_update` is `debounced` and the active model's vector database already exists, `datalith search` incrementally syncs new or modified notes before querying (falling back to the existing database with a warning if syncing fails). If no vector database exists yet, run [[cli/commands/Vectors|`datalith vectors regen`]] first.

# Configure defaults

```sh
datalith search config --model nomic --limit 25 --weight 0.5 --auto-update debounced --debounce 60
```

Omit all flags on a terminal to be prompted interactively for each value. Settings are saved to `[search]` in `<app_data>/<channel>/ai.toml` (see [[ai/Semantic Search]] for vault overrides).

# JSON output

```json
{
  "mode": "hybrid",
  "query": "turso vectors",
  "limit": 25,
  "model": "nomic",
  "weight": 0.6,
  "hits": [
    {
      "path": "Notes/Database.md",
      "score": 0.84,
      "snippet": "Database: Turso stores vectors with vector32 and cosine distance…"
    }
  ]
}
```

See [[cli/Overview]], [[cli/commands/Vectors]], and [[cli/commands/Model]].
