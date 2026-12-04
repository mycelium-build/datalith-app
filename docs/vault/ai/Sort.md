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

A cloud provider needs an API key. Enter it in **Settings → AI** when you add or edit the provider, or from a terminal:

```sh
datalith-cli key set <provider>
```

The key is typed without echo, or read from stdin when piped. It is stored in the OS keychain, never in a file. `datalith-cli key remove <provider>` deletes it.
