---
category: reference
---

`datalith purpose` manages per-folder rules for [[ai/Sort|AI sorting]] inside `<vault>/.datalith/[<channel>/]folders.toml`. Omit `<folder>` on a terminal to be prompted.

# Commands

| Command | Description |
| --- | --- |
| `datalith purpose get <folder>` | Print the folder's purpose text and `exclude` / `inbox` flags. |
| `datalith purpose set <folder> <text...>` | Set or replace what belongs in the folder. |
| `datalith purpose remove <folder>` | Clear the purpose text while keeping any flags. |
| `datalith purpose exclude <folder>` | Exclude the folder and its subtree from sort destinations. |
| `datalith purpose include <folder>` | Re-include a previously excluded folder. |
| `datalith purpose inbox <folder>` | Mark a folder as an inbox (included in `datalith sort --unsorted`). |
| `datalith purpose inbox <folder> --remove` | Remove the inbox marker. |

# Examples

```sh
datalith purpose set Dev/Rust "Rust crates, compiler notes, and Cargo guides"
datalith purpose exclude Archive
datalith purpose inbox Inbox
datalith purpose get Dev/Rust
datalith purpose remove Dev/Rust
```

See [[ai/Sort]] for how folder rules affect sorting and [[cli/commands/Sort]] to run sorts from the terminal.
