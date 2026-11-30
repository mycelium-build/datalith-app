package build.mycelium.datalith.native.workspace

import android.app.Application
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import build.mycelium.datalith.native.data.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.datalith_android_ffi.*

enum class Sheet {
    Vaults,
    Remove,
}

enum class Navigation {
    Browse,
    Link,
    Back,
    Forward,
}

data class WorkspaceState(
    val loading: Boolean = true,
    val vault: Recent? = null,
    val recents: List<Recent> = emptyList(),
    val rows: List<TreeRow> = emptyList(),
    val expanded: Set<String> = emptySet(),
    val document: Document? = null,
    val editor: TextFieldValue? = null,
    val suggestions: List<String> = emptyList(),
    val drawer: Boolean = false,
    val search: Boolean = false,
    val sheet: Sheet? = null,
    val removeUri: String? = null,
    val settings: Boolean = false,
    val back: List<String> = emptyList(),
    val forward: List<String> = emptyList(),
    val query: String = "",
    val hits: List<Hit> = emptyList(),
    val searching: Boolean = false,
    val hint: Boolean = false,
    val error: String? = null,
)

class Workspace(app: Application) : AndroidViewModel(app) {
    private val prefs = Prefs(app)
    private var repo: VaultRepository? = null
    private val mutable = MutableStateFlow(WorkspaceState())
    val state = mutable.asStateFlow()
    private val s
        get() = mutable.value

    private fun update(fn: (WorkspaceState) -> WorkspaceState) = mutable.update(fn)

    private val operations = Mutex()
    private var autosave: Job? = null
    private var searches: Job? = null
    private var suggestions: Job? = null
    private var providerRefresh: Job? = null

    init {
        action {
            val grant = prefs.current()
            if (grant != null) switch(grant) else update { it.copy(loading = false) }
        }
    }

    private fun action(block: suspend () -> Unit) =
        viewModelScope.launch {
            try {
                operations.withLock { block() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                showError(e)
            }
        }

    fun showError(e: Exception) = update {
        it.copy(loading = false, error = e.localizedMessage ?: "Folder access unavailable")
    }

    fun dismissError() = update { it.copy(error = null) }

    fun openVault(grant: String) {
        action { switch(grant) }
    }

    private suspend fun switch(grant: String) {
        if (repo?.recent?.uri == grant) {
            update { it.copy(sheet = null) }
            return
        }
        save()
        val next = VaultRepository.open(getApplication(), grant)
        val expanded = prefs.expanded(grant)
        val tree =
            try {
                next.tree(expanded)
            } catch (e: Exception) {
                next.close()
                throw e
            }
        val old = repo
        repo = next
        update {
            WorkspaceState(loading = false, vault = next.recent, expanded = expanded, rows = tree)
        }
        old?.close()
        prefs.select(next.recent)
        val recents = prefs.recents()
        val last = prefs.last(grant)
        val hint = last == null && prefs.showHint()
        update { it.copy(recents = recents, hint = hint) }
        next.events(
            object : ChangeListener {
                override fun changed(paths: List<String>, structureChanged: Boolean) {
                    action {
                        if (repo !== next) return@action
                        if (structureChanged) refreshTree()
                        val doc = s.document
                        if (
                            doc != null &&
                                s.editor == null &&
                                (structureChanged || doc.path in paths)
                        ) {
                            val refreshed = next.document(doc.path)
                            if (s.editor == null) update { it.copy(document = refreshed) }
                        }
                        if (s.search) query(s.query)
                    }
                }
            }
        )
        next.onProviderChange {
            viewModelScope.launch {
                providerRefresh?.cancel()
                providerRefresh =
                    viewModelScope.launch {
                        delay(200)
                        action {
                            if (repo === next) {
                                next.refresh()
                                refreshTree()
                            }
                        }
                    }
            }
        }
        // Query once after registering so cursor notification URIs are observed.
        refreshTree()
        if (last != null) navigate(last, Navigation.Browse)
    }

    private suspend fun refreshTree() {
        val rows = repo?.tree(s.expanded).orEmpty()
        update { it.copy(rows = rows) }
    }

    fun expand(path: String) {
        action {
            val expanded = if (path in s.expanded) s.expanded - path else s.expanded + path
            val rows = repo?.tree(expanded).orEmpty()
            update { it.copy(expanded = expanded, rows = rows) }
            s.vault?.let { prefs.expand(it.uri, expanded) }
        }
    }

    fun drawer(open: Boolean) {
        update { it.copy(drawer = open) }
        val path = s.document?.path ?: return
        if (!open || s.rows.any { it.entry.path == path }) return
        action {
            val ancestors = path.indices.filter { path[it] == '/' }.map { path.substring(0, it) }
            val expanded = s.expanded + ancestors
            val rows = repo?.tree(expanded).orEmpty()
            update { it.copy(expanded = expanded, rows = rows) }
            s.vault?.let { prefs.expand(it.uri, expanded) }
        }
    }

    fun sheet(sheet: Sheet?, uri: String? = null) = update {
        it.copy(sheet = sheet, removeUri = uri)
    }

    fun remove() {
        action {
            s.removeUri?.let { prefs.remove(it) }
            val recent = prefs.recents()
            update { it.copy(recents = recent, sheet = Sheet.Vaults) }
        }
    }

    fun settings() = update { it.copy(settings = true, drawer = false) }

    fun open(path: String) {
        action { navigate(path, Navigation.Browse) }
    }

    fun follow(target: String) {
        action { repo?.resolve(target)?.let { navigate(it, Navigation.Link) } }
    }

    fun history(forward: Boolean) {
        action {
            (if (forward) s.forward else s.back).lastOrNull()?.let {
                navigate(it, if (forward) Navigation.Forward else Navigation.Back)
            }
        }
    }

    private suspend fun navigate(path: String, kind: Navigation) {
        val vault = repo ?: return
        val current = s.document?.path
        save()
        val doc = vault.document(path)
        val previous = listOfNotNull(current)
        update {
            it.copy(
                document = doc,
                editor = null,
                drawer = false,
                search = false,
                suggestions = emptyList(),
                back =
                    when (kind) {
                        Navigation.Back -> it.back.dropLast(1)
                        Navigation.Link,
                        Navigation.Forward -> it.back + previous
                        else -> it.back
                    },
                forward =
                    when (kind) {
                        Navigation.Back -> it.forward + previous
                        Navigation.Forward -> it.forward.dropLast(1)
                        Navigation.Link -> emptyList()
                        else -> it.forward
                    },
            )
        }
        prefs.opened(vault.recent.uri, path)
    }

    fun startEdit(offset: Int) {
        val doc = s.document ?: return
        update {
            it.copy(
                editor =
                    TextFieldValue(doc.source, TextRange(offset.coerceIn(0, doc.source.length)))
            )
        }
    }

    fun change(value: TextFieldValue) {
        val old = s.editor ?: return
        update { it.copy(editor = value) }
        if (value.text != old.text) {
            autosave?.cancel()
            autosave =
                viewModelScope.launch {
                    delay(600)
                    action { save() }
                }
            val cursor = old.selection.min
            if (value.text == old.text.replaceRange(cursor, old.selection.max, "\n")) {
                val path = s.document?.path
                viewModelScope.launch {
                    val edit =
                        withContext(Dispatchers.IO) { continueList(old.text, cursor) }
                            ?: return@launch
                    val live = s.editor ?: return@launch
                    if (
                        s.document?.path != path ||
                            !live.text.startsWith(value.text.take(cursor + 1))
                    )
                        return@launch
                    val next =
                        live.text.replaceRange(edit.range.start, cursor + 1, edit.replacement)
                    val shift = next.length - live.text.length
                    val caret = (live.selection.end + shift).coerceIn(0, next.length)
                    change(TextFieldValue(next, TextRange(caret)))
                }
            }
        }
        val prefix = wikiPrefix(value)
        suggestions?.cancel()
        if (prefix == null) update { it.copy(suggestions = emptyList()) }
        else {
            suggestions =
                viewModelScope.launch {
                    val items = repo?.suggest(prefix, s.document?.path.orEmpty()).orEmpty()
                    if (s.editor == value) update { it.copy(suggestions = items) }
                }
        }
    }

    private fun wikiPrefix(value: TextFieldValue): String? {
        val line = value.text.substring(0, value.selection.min).substringAfterLast('\n')
        val start = line.lastIndexOf("[[")
        return if (start >= 0) line.substring(start + 2).takeUnless { ']' in it } else null
    }

    fun insert(text: String) {
        val field = s.editor ?: return
        change(
            TextFieldValue(
                field.text.replaceRange(field.selection.min, field.selection.max, text),
                TextRange(field.selection.min + text.length),
            )
        )
    }

    fun suggest(target: String) {
        val field = s.editor ?: return
        val prefix = wikiPrefix(field) ?: return
        val start = field.selection.min - prefix.length
        val end = field.selection.max.let { if (field.text.startsWith("]]", it)) it + 2 else it }
        change(
            TextFieldValue(
                field.text.replaceRange(start, end, "$target]]"),
                TextRange(start + target.length + 2),
            )
        )
    }

    fun indent(out: Boolean) {
        val field = s.editor ?: return
        val start = field.text.take(field.selection.min).lastIndexOf('\n') + 1
        val count = if (out) field.text.drop(start).take(4).takeWhile { it == ' ' }.length else 0
        val prefix = if (out) "" else "    "
        val text = field.text.replaceRange(start, start + count, prefix)
        val caret = (field.selection.end + prefix.length - count).coerceIn(start, text.length)
        change(TextFieldValue(text, TextRange(caret)))
    }

    private suspend fun save() {
        val editor = s.editor ?: return
        val doc = s.document ?: return
        if (editor.text == doc.source) return
        repo?.save(doc.path, doc.source, editor.text)
        update { it.copy(document = doc.copy(source = editor.text)) }
    }

    fun pause() {
        action { save() }
    }

    fun done() {
        action {
            save()
            val doc = s.document ?: return@action
            val blocks = repo?.render(doc.source).orEmpty()
            if (s.editor?.text == doc.source)
                update {
                    it.copy(
                        editor = null,
                        document = doc.copy(blocks = blocks),
                        suggestions = emptyList(),
                    )
                }
        }
    }

    fun toggle(block: Block) {
        action {
            val doc = s.document ?: return@action
            val offset = block.checkboxOffset ?: return@action
            val text =
                doc.source.replaceRange(offset, offset + 1, if (block.checked == true) " " else "x")
            val vault = repo ?: return@action
            vault.save(doc.path, doc.source, text)
            val updated = vault.document(doc.path)
            update { it.copy(document = updated) }
        }
    }

    fun search(open: Boolean) {
        searches?.cancel()
        update { it.copy(search = open, query = "", hits = emptyList(), searching = false) }
    }

    fun query(text: String) {
        searches?.cancel()
        val valid = text.trim().toByteArray().size >= 3
        update { it.copy(query = text, hits = emptyList(), searching = valid) }
        if (valid)
            searches =
                viewModelScope.launch {
                    delay(120)
                    val hits = repo?.search(text).orEmpty()
                    if (s.search && s.query == text)
                        update { it.copy(hits = hits, searching = false) }
                }
    }

    override fun onCleared() {
        repo?.let { vault -> CoroutineScope(Dispatchers.IO).launch { vault.close() } }
        super.onCleared()
    }

    fun back(background: () -> Unit) {
        when {
            s.sheet != null -> sheet(null)
            s.settings -> update { it.copy(settings = false) }
            s.search -> search(false)
            s.drawer -> drawer(false)
            s.editor != null -> done()
            s.back.isNotEmpty() -> history(false)
            else -> background()
        }
    }
}
