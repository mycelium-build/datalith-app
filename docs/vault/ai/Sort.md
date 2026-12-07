---
category: guide
---

# Sort with AI

**Sort** places one note into your vault's folder tree with a decision model. The model walks one branch point at a time, choosing to keep the note where it is or move down into a listed child folder, until it settles. With a local provider such as LM Studio, note excerpts are only sent to `127.0.0.1` and never leave your machine. Any provider you configure (including OpenRouter/OpenAI) receives the note excerpt and the folder state at its base URL, so only use a cloud provider for notes you are comfortable sharing.

# Recommended setup

Use [LM Studio](https://lmstudio.ai/) with the recommended model: `LiquidAI/D1-2B-GGUF:Q4_K_M`.

1. In LM Studio, search for **LiquidAI/D1-2B-GGUF**, download the **Q4_K_M** quantization, and load it.
2. In Datalith, open **Settings → AI** and add an LM Studio provider pointing at `http://127.0.0.1:1234/v1`, then add the model with capability **Decision** and model id `d1-2b`.
3. In the **Sorting** group, set **Model** to that decision model.

# Configure LM Studio correctly

In LM Studio, the model must be reported as a **Decision** model. If it is not the case, then override it in **sidebar → info → domain control** at the bottom.

Also, the load context must hold the note and the folder tree together, set all three to at least **32768** in **sidebar → load** before loading the model:

- **Context length**
- **Evaluation batch size**
- **Physical batch size**

If these are not set up correctly, Sort will fail with an error.

# API keys

A cloud provider needs an API key. Enter it in **Settings → AI** when you add or edit the provider. It is stored in the OS keychain, never in a file.

# Command line

`datalith` (`datalith-preview` on Preview) sets up the same providers, models and sorting choices as **Settings → AI**. Run a command up to its verb and it asks for the rest, pass the options to configure in one line.

```sh
datalith provider add openai --kind openai --base-url https://api.openai.com/v1 --key
datalith model add luna --provider openai --id gpt-6-luna
datalith sort config --model luna
datalith sort Inbox/note.md --apply
```

- `provider list|add|edit|remove|key` and `model list|add|edit|remove` edit the registry. `--key` and `provider key` read the key without echo, or from stdin when piped.
- `sort config` sets the default model, minimum confidence and maximum depth. `sort <note>` takes `--root`, `--model`, `--min-confidence`, `--max-depth`, `--apply` and `--json`.
- `purpose get|set|remove <folder>` manages folder purposes.

## JSON output

`--json` prints one object, tagged by `outcome`. A plan carries the note, its destination and the walk that got there. `--apply` adds what the move did, and nothing else changes shape:

```json
{
  "outcome": "plan",
  "note": "/vault/Inbox/note.md",
  "destination": "/vault/Dev/Rust/note.md",
  "trace": [
    { "folder": ".", "outcome": { "enter": "Dev" }, "probabilities": { "stay": 0.1, "enter:Dev": 0.9 }, "confidence": 0.9 },
    { "folder": "Dev", "outcome": "stay", "probabilities": null, "confidence": 1.0 }
  ],
  "applied": true,
  "updated_sources": 2
}
```

A walk that could not settle exits `2` and reports why, with the option it leaned toward:

```json
{
  "outcome": "undecided",
  "note": "/vault/Inbox/note.md",
  "reason": "low_confidence",
  "stopped_at": "Dev",
  "preferred": "enter:Web",
  "confidence": 0.42,
  "trace": []
}
```

`reason` is `low_confidence` or `depth_exceeded`. `folder` and `stopped_at` are relative to the vault root. `note` and `destination` are absolute. `probabilities` and `confidence` are `null` when the provider returned none.
