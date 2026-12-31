---
category: guide
---

**Semantic Search** indexes your vault into dense vector embeddings so you can find notes by meaning, even when your query does not share exact words with the note. Combine it with full-text search in **Hybrid** mode for both exact keyword matches and conceptual recall.

With a local provider such as [LM Studio](https://lmstudio.ai/), note chunks never leave your machine. Cloud providers receive chunk text. Datalith skips files and folders whose names start with a dot inside your vault, including `.trash`. The next sync removes their old vectors.

# Recommended setup

Use [LM Studio](https://lmstudio.ai/) with the recommended multilingual embedding model: [mykor/granite-embedding-311m-multilingual-r2-GGUF](https://huggingface.co/mykor/granite-embedding-311m-multilingual-r2-GGUF) (GGUF `Q8_0`, 768 dims with Matryoshka support down to 128).

1. In LM Studio, search for **granite-embedding-311m-multilingual-r2** (GGUF, for example `mykor/granite-embedding-311m-multilingual-r2-GGUF`) and download the **Q8_0** quantization.
2. Then in Library tab, verify the model reports **Embedding** (override in **sidebar → info → domain control** if needed).
3. Open **Settings → AI** in Datalith, add an **OpenAI** provider pointing at `http://127.0.0.1:1234/v1`, and add a model with capability **Embedding** and id `text-embedding-granite-embedding-311m-multilingual-r2`.
4. Pick the model under **Settings → Search → Semantic Search → Embedding Model**.
5. Under **Settings → Search → Vault Vector Databases**, click **Build vector DB for active model** (leave **Vector dimensions** on `auto` for 768, or enter a smaller Matryoshka size such as `256` or `128`).

Once built, **Hybrid** and **Semantic** modes unlock in the [[Search|search palette]].

# Search modes

- **Text:** Instant full-text keyword and fuzzy-prefix search. Always available, no AI setup required.
- **Hybrid:** Combines Text and Semantic rankings using Weighted Reciprocal Rank Fusion (RRF). Controlled by **Hybrid Ratio** (`0.0` = full text, `1.0` = full semantic, default `0.50`).
- **Semantic:** Pure semantic search over embedded note chunks, returning the highest-scoring chunk per note.

# Vector databases

Each embedding model gets its own embedded Turso database under `<vault>/.datalith/[<channel>/]vectors/<store_id>.db`:

- **Multi-model support:** You can build and keep vector databases for multiple embedding models. Switching **Embedding Model** immediately selects that model's matching database.
- **Hierarchical chunking:** Notes are split by **Markdown headings → paragraphs → lines → sentences** with configurable chunk size and overlap, prefixed with note title, topic frontmatter (`tags`, `aliases`, `category`, `hub`, etc.), and heading breadcrumbs.
- **Vector dimensions:** Chosen when creating a vector database, defaults to `auto` (the model's native dimension), or an explicit integer for Matryoshka / reduced-dimension models (if a provider ignores `dimensions` and returns the full vector, Datalith truncates and L2-normalizes client-side). Dimensions are fixed once created, delete and rebuild the database to change them.
- **Regenerate on config change:** Chunk size and overlap belong to each vector database. Editing them in **Configure** atomically rebuilds the database into a temporary file and swaps it when done so search stays usable during regeneration.
- **Auto-update:** In `Debounced` mode (default), Datalith checks file size and modification time on startup and re-embeds only added or edited notes after the configured delay (`60s` default). Deleted notes are pruned immediately.

## When indexing stops or skips notes

- **Temporary failures:** Background updates and regenerations retry for about 30 seconds. The CLI update before a search does not retry.
- **Rejected notes:** Datalith skips a note that the provider rejects and removes its old results. Edit the note or regenerate the database to try again.
- **Failed regeneration:** The previous database stays in place. If a first build fails, Datalith keeps the notes already indexed. The next automatic update adds the rest. In `Manual` mode, regenerate the database.

# Settings

Configured in **Settings → Search** (providers and models live in **Settings → AI**), saved to `[search]` in `<app_data>/<channel>/ai.toml`, and shared with the CLI.

| Setting | Range / Default | Meaning |
| --- | --- | --- |
| **Result Limit** | `1..=500` (default `25`) | Maximum results returned across Text, Hybrid, and Semantic search. |
| **Hybrid Ratio** | `0.0..=1.0` (default `0.50`) | Balance between full-text (`0.0`) and semantic (`1.0`) search in Hybrid mode. |
| **Embedding Model** | — | Embedding model alias used for semantic & hybrid search. |
| **Auto-update** | `debounced` / `manual` (default `debounced`) | Whether the active vector DB syncs automatically on startup and after edits. |
| **Update Delay** | `5..=3600` (default `60` s) | Debounce wait after note edits before re-embedding. |

## Vault overrides

`<vault>/.datalith/[<channel>/]search.toml` can override `model`, `limit`, `hybrid_weight`, `auto_update`, and `debounce_secs` for a single vault. Providers and models remain machine-local.

For terminal usage and automation, see [[cli/Overview]], [[cli/commands/Search]], and [[cli/commands/Vectors]].
