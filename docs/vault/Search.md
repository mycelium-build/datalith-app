---
category: guide
---

Datalith keeps a search index of your Vault's file names and contents, so you can find files even when you don't remember where they are.

# Find files by name or content

- Press **Cmd/Ctrl+Shift+F** (or click the search icon in the title bar) to open the search palette.
- Type at least three characters. Matches appear as you type; **↑/↓** moves through results and **Enter** opens the selected file.
- Switch between **Text**, **Hybrid**, and **Semantic** in the palette header (or press **Tab** / **Shift+Tab** to cycle modes). **Hybrid** and **Semantic** become available once you configure an embedding model and build a vector database in **Settings → Search** (see [[ai/Semantic Search]]).
- Adjust the maximum result count, Hybrid ratio, embedding model, and vector databases in **Settings → Search** (see [[Settings]]).

# Quick switcher

- Press **Cmd/Ctrl+P** (or the grid icon in the title bar) to switch between currently open files.
- The switcher lists your open tabs, so you can jump between them without reaching for the mouse.

# What is searchable

Search covers the names and contents of notes and to-do files. It finds images and Bases by name only. The index is derived from your files and updates as you edit, including changes made outside Datalith.
