---
category: reference
---

Datalith ignores files and folders whose names start with a dot inside your vault. The vault folder itself can have any name. Moving, copying or deleting a folder includes all its contents, even hidden files.

Every file Datalith can open has a registered **File Type**. Each type declares which capabilities its files support:

| File Type | Editor | Viewer | Text search | Wiki Links | Properties |
| --- | --- | --- | --- | --- | --- |
| `.md` Note | ✓ | ✓ | ✓ | ✓ | ✓ |
| `.base` Base | ✓ | ✓ | — | — | — |
| `.todotxt` To-do | ✓ | — | ✓ | — | — |
| Images | — | ✓ | — | — | — |

- **Editor**: files open in a dedicated editor, not just a viewer.
- **Viewer**: files get a rendered preview (a [[formats/bases/Overview|Base]] view or a Markdown preview).
- **Text search**: file names and contents are indexed and searchable.
- **Wiki Links**: `[[links]]` are resolved and feed the graph edges.
- **Properties**: leading YAML frontmatter is read as structured data. See [[Properties]].

Anything else in a Vault is simply browsed in the file tree and never indexed.
