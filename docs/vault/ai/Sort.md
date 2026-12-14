---
category: guide
---

**Sort** places notes into your vault's folder tree with a decision model. The model walks one branch point at a time, weighing each folder's purpose, two-level subfolder tree, and existing note titles until it settles, branching and comparing leaves head-to-head when options are close.

With a local provider such as LM Studio, note excerpts stay on `127.0.0.1` and never leave your machine. Cloud providers receive the note excerpt and folder descriptions at their base URL.

# Recommended setup

Use [LM Studio](https://lmstudio.ai/) with the recommended GGUF model: `LiquidAI/D1-2B-GGUF:Q8_0`.

1. In LM Studio, search for **LiquidAI/D1-2B-GGUF** and download the **Q8_0** quantization.
2. Then in Library tab, verify the model reports **Decision** (override in **sidebar → info → domain control** if needed) and set **Context length**, **Evaluation batch size**, and **Physical batch size** to at least **16384** in **sidebar → load**.
3. Open **Settings → AI** in Datalith, add an LM Studio provider (`http://127.0.0.1:1234/v1`, System One), add the model with capability **Decision** and id `d1-2b`, and pick it under **Sorting → Model**.

# Sorting notes

- **Single note:** Right-click a note and choose **Sort with AI**. Moves immediately with an **Undo** notification.
- **Folder:** Right-click a folder and choose **Sort folder with AI** to sort all searchable notes inside it (including subfolders).
- **Inbox:** Click **Sort inbox notes** in the title bar (or **File → Sort Inbox Notes**) to sort direct notes in all configured inbox folders.

Folder and inbox sorts stage results in a persistent notification with a **Review** button. Open it to inspect destinations, pick a folder for undecided notes, undo individual rows, then click **Apply** (which also offers batch **Undo**).

For terminal usage and automation, see [[cli/Overview]], [[cli/commands/Sort]], and [[cli/commands/Purpose]].

# Settings

## Global settings

Configured in **Settings → AI** and saved to `<app_data>/<channel>/ai.toml`. Provider API keys are stored in the OS keychain.

| Setting | Range / Default | Meaning |
| --- | --- | --- |
| **Model** | — | Decision model alias used for sorting. |
| **Maximum Depth** | `1..=20` (default `6`) | Maximum folder descents per note. |
| **Branching** | `1`, `2`, `4`, `8` (default `2`) | Max paths explored on close splits (`branch_depth` `0..=3` in config for `2^n` paths, `1` disables branching). |
| **Branch Margin** | `0.0..=0.5` (default `0.20`) | Relative margin below which close options branch. |

## Vault overrides

`<vault>/.datalith/[<channel>/]sorting.toml` can override `model`, `max_depth`, `branch_depth`, and `branch_margin` for a single vault, and holds vault-only **Extra instructions** (`extra_instructions`, editable in **Settings → AI → Vault Sorting**) appended to the sorting prompt. Providers and models are machine-local and cannot be defined in a vault file.

# Folders

Manage folder rules in **Settings → AI → Vault Sorting** or by right-clicking any folder and choosing **Set purpose**. Rules are stored in `<vault>/.datalith/[<channel>/]folders.toml`.

- **Purpose:** Short description of what belongs in the folder (avoid repeating broad parent topics covered by child folders).
- **Exclude from AI sorting:** Skips the folder and its subtree as sort destinations. Asset folders (`assets`, `attachments`, `images`, `media`, or non-empty folders with no searchable notes) are skipped automatically unless given an explicit purpose.
- **Inbox folder:** Marks a landing zone whose notes are sorted out by **Sort inbox notes** and never offered as a destination.
