---
category: guide
---

# Sort with AI

**Sort** places notes into your vault's folder tree with a decision model. The model walks one branch point at a time, weighing each candidate folder's declared purpose, subfolder tree, and existing note titles until it settles (using conditional beam search and a head-to-head comparison when two branches are close). With a local provider such as LM Studio, note excerpts are only sent to `127.0.0.1` and never leave your machine. Any provider you configure (including OpenRouter/OpenAI) receives the note excerpt and folder descriptions at its base URL, so only use a cloud provider for notes you are comfortable sharing.

# Recommended setup

Use [LM Studio](https://lmstudio.ai/) with the recommended GGUF model: `LiquidAI/D1-2B-GGUF:Q8_0`.

1. In LM Studio, search for **LiquidAI/D1-2B-GGUF**, download the **Q8_0** quantization, and load it.
2. In Datalith, open **Settings → AI** and add an LM Studio provider pointing at `http://127.0.0.1:1234/v1`, then add the model with capability **Decision** and model id `d1-2b`.
3. In the **Sorting** group, set **Model** to that decision model.

# Configure LM Studio correctly

In LM Studio, the model must be reported as a **Decision** model. If it is not the case, then override it in **sidebar → info → domain control** at the bottom.

Also, the load context must hold the note and the candidate folder descriptions together. Set all three to at least **16384** in **sidebar → load** before loading the model:

- **Context length**
- **Evaluation batch size**
- **Physical batch size**

If these are not set up correctly, Sort will fail with an error.

# Folder rules (purposes, exclusions, and inboxes)

Sorting works even without folder purposes thanks to two-level subfolder lookahead and note titles, and gets even sharper when you add folder rules in **Settings → AI → Vault Folders**, via right-click **Set purpose** on any folder, or with `datalith purpose`:

- **Purpose:** A short, concrete description of what belongs in a folder (avoid repeating broad parent topics that are already covered by specific child folders).
- **Exclude from AI sorting:** Skips a folder and its subtree as sort destinations (for example `Todo`, `Tools`, or `Personal`). Attachment folders (`assets`, `attachments`, `images`, `media`, or non-empty folders containing zero searchable notes) are skipped automatically unless you explicitly set a purpose on them.
- **Inbox folder:** Marks a folder as a landing zone whose notes are sorted out (and included in **Sort inbox notes**), never offered as a sort destination.

# Batch and folder sorting

In the desktop app you can:

- Right-click a folder and choose **Sort folder with AI** to sort all searchable notes inside it (including subfolders).
- Click the **Sort inbox notes** button in the title bar (or **File → Sort Inbox Notes**) to sort notes in all configured inbox folders.

Batch sorting stages results in a persistent notification with a **Review** button. Clicking it opens a review table showing each file, its planned destination (or quick-pick candidates for undecided notes), and a per-row **Undo** button, with **Apply** at the bottom. You can close the popup and reopen it from the notification until you apply or discard.

# API keys

A cloud provider needs an API key. Enter it in **Settings → AI** when you add or edit the provider. It is stored in the OS keychain, never in a file.

# Command line

`datalith` (`datalith-preview` on Preview) sets up the same providers, models, folder rules and sorting choices as **Settings → AI**. Run a command up to its verb and it asks for the rest, or pass the options to configure in one line.

```sh
datalith provider add openai --kind openai --base-url https://api.openai.com/v1 --key
datalith model add luna --provider openai --id gpt-6-luna
datalith sort config --model luna
datalith sort Inbox/note.md --apply
datalith sort Inbox --root . --apply
datalith sort --unsorted --root . --apply
```

- `provider list|add|edit|remove|key` and `model list|add|edit|remove` edit the registry. `--key` and `provider key` read the key without echo, or from stdin when piped.
- `sort config` sets the default model and maximum depth. `sort <note-or-folder>` takes `--root`, `--recursive` (for folders), `--unsorted` (configured inbox folders), `--model`, `--max-depth`, `--apply` and `--json`.
- `purpose get|set|remove|exclude|include|inbox <folder>` manages folder purposes, exclusions, and inbox markers.

## JSON output

`--json` prints one object, tagged by `outcome`. A single-note plan carries the note, its destination and the walk that got there. `--apply` adds what the move did, and nothing else changes shape:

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

A walk that could not settle exits `2` and reports why, with the option it leaned toward and ranked candidate folders:

```json
{
  "outcome": "undecided",
  "note": "/vault/Inbox/note.md",
  "reason": "low_confidence",
  "stopped_at": "Dev",
  "preferred": "enter:Web",
  "confidence": 0.42,
  "candidates": [
    { "folder": "Dev/Web", "confidence": 0.42 },
    { "folder": "Dev/Rust", "confidence": 0.39 }
  ],
  "trace": []
}
```

Batch sorting (`sort <folder>` or `sort --unsorted`) emits `{"outcome": "batch", "items": [...]}` where each element uses the same `plan`, `undecided`, or `error` shape.

`reason` is `low_confidence` or `depth_exceeded`. `folder` and `stopped_at` are relative to the vault root. `note` and `destination` are absolute. `probabilities` and `confidence` are `null` when the provider returned none.
