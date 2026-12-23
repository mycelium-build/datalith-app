---
category: reference
---

`datalith provider` manages AI providers in `<app_data>/<channel>/ai.toml` and their API keys in the OS keychain. Omit options on a terminal to be prompted.

# Commands

| Command | Description |
| --- | --- |
| `datalith provider list` | List configured providers. |
| `datalith provider add [name]` | Add a provider (`--kind`, `--base-url`, `--key`). |
| `datalith provider edit [name]` | Edit a provider (`--rename`, `--kind`, `--base-url`, `--key`). |
| `datalith provider key [name]` | Store or remove (`--remove`) a provider's API key. |
| `datalith provider remove [name]` | Remove a provider no model uses, and its key. |

- `--kind` accepts `systemone` or `openai`.
- `--key` and `provider key` read the secret without echo, or from stdin when piped.
- Renaming a provider updates its models and keychain entry automatically.

# Examples

```sh
datalith provider add lmstudio --kind systemone --base-url http://127.0.0.1:1234/v1
datalith provider add openai --kind openai --base-url https://api.openai.com/v1 --key
datalith provider edit openai --rename work-openai
datalith provider key work-openai --remove
```

See [[cli/Overview]] and [[cli/commands/Model]].
