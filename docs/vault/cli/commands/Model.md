---
category: reference
---

`datalith model` manages named models in `<app_data>/<channel>/ai.toml`. Each model references a configured [[cli/commands/Provider|provider]] and one capability. Omit options on a terminal to be prompted.

# Commands

| Command | Description |
| --- | --- |
| `datalith model list` | List configured models. |
| `datalith model add [alias]` | Add a model (`--provider`, `--id`, `--capability`). |
| `datalith model edit [alias]` | Edit a model (`--rename`, `--provider`, `--id`, `--capability`). |
| `datalith model remove [alias]` | Remove a model no feature uses. |

- `--capability` accepts `decision`, `embedding`, or `llm` (`systemone` providers serve `decision` models only).
- Renaming the active sorting or search model updates `[sorting].model` / `[search].model` automatically.

# Examples

```sh
datalith model add d1 --provider lmstudio --id d1-2b --capability decision
datalith model add nomic --provider local-openai --id text-embedding-nomic-embed-text-v1.5 --capability embedding
datalith model edit d1 --rename fast-d1
datalith model list
```

See [[cli/Overview]], [[cli/commands/Provider]], [[cli/commands/Sort]], and [[cli/commands/Search]].
