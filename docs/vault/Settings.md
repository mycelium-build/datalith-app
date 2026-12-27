---
category: reference
---

Open settings from the preferences menu, or press **Cmd/Ctrl+,**.

# General

- **Documents:** Choose whether existing notes open in **Reading** or **Editing** mode in a new tab.
- **Updates:** Toggle automatic update checks and downloads (when built with the updater).

# Appearance

- **Display:** Zoom scales the interface from `0.5×` to `3.0×`, independent of themes and fonts.
- **Themes & Fonts:** Click **Manage themes** (or open **Theme** from the preferences menu) to configure appearance:
  - **Mode:** Choose **System**, **Light**, or **Dark** (**Cmd/Ctrl+Shift+D** toggles light/dark without changing selected variants).
  - **Themes:** Bundled themes are read-only; editing one creates a custom copy saved as JSON in the `themes` folder next to `config.json` (see [[formats/Themes|Theme format]]). Custom themes can be imported, exported, renamed, or deleted (with undo).
  - **Fonts:** Configured per variant for four roles — Interface (platform default), Reading (follows Interface), Headings (`Pixeloid Sans`), and Code and editing (platform code font). Missing fonts fall back to the role default until available.

# Search

Shared with the CLI in `ai.toml` (see [[ai/Semantic Search]]):

- **Search:** Result Limit (`1..=500`, default `25`) and Hybrid Ratio (`0.0` full text to `1.0` full semantic, default `0.50`).
- **Semantic Search:** Embedding Model, Auto-update (`debounced` / `manual`), and Update Delay (`5..=3600` s).
- **Vault Vector Databases:** Build (chunk size, overlap, and vector dimensions), configure (chunk size and overlap), regenerate, or delete per-model vector databases for the open vault.

# Sorting

Shared with the CLI in `ai.toml`, with per-vault rules in `sorting.toml` and `folders.toml` (see [[ai/Sort]]):

- **Sorting:** Decision Model, Maximum Depth, Branching, and Branch Margin.
- **Vault Sorting:** Extra instructions, Inbox folders, Excluded folders, and Folder purposes.

# AI

Manage shared AI providers (base URL, API type, and OS keychain API keys) and named models (`Decision`, `Embedding`, `LLM`) used by **Search** and **Sorting**.

# Local Server

Expose a local HTTP API for external tools such as the Datalith Clipper browser extension:

- **Enabled & Port:** Start/stop the server and choose its local port.
- **Token:** Generate, copy, or clear an optional bearer token (empty disables authentication).
- **Status:** Shows the active bind address or any startup error.

# Command Line

Shows a copyable quick-start command (`datalith --help`) and, on macOS app bundles and Linux AppImages, a one-time shell command to link the CLI onto your `PATH`. See [[cli/Overview]].

# About

Shows the app version, third-party license notices, privacy policy, terms of service, and release source link.

# Shortcuts

Keyboard shortcuts have their own editor in the preferences menu; see [[Shortcuts]].
