package build.mycelium.datalith.native.workspace

import android.app.Application
import android.net.Uri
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
    Actions,
    BaseRow,
    BaseViews,
    KanbanMove,
    NewFile,
    Name,
    Move,
    Link,
    TodoFilter,
    TodoSortOrder,
    TodoTask,
}

enum class FileAction(val label: String, val defaultName: String, val extension: String) {
    Note("New note", "Untitled", ".md"),
    Todo("New todo", "Untitled", ".todotxt"),
    Base("New base", "Untitled", ".base"),
    Folder("New folder", "New folder", ""),
    Rename("Rename", "", ""),
}

data class TaskEditor(val id: Int, val field: TextFieldValue, val focusOnOpen: Boolean = false)

data class TaskUndo(val path: String, val deletion: TodoDeletion, val collapsed: List<Int>)

data class WorkspaceState(
    val loading: Boolean = true,
    val vault: Recent? = null,
    val recents: List<Recent> = emptyList(),
    val rows: List<TreeRow> = emptyList(),
    val expanded: Set<String> = emptySet(),
    val document: Document? = null,
    val editor: TextFieldValue? = null,
    val focusEditorOnOpen: Boolean = false,
    val suggestions: List<String> = emptyList(),
    val drawer: Boolean = false,
    val search: Boolean = false,
    val sheet: Sheet? = null,
    val removeUri: String? = null,
    val settings: Boolean = false,
    val history: LinkHistory = LinkHistory(),
    val viewport: DocumentViewport = DocumentViewport(),
    val query: String = "",
    val hits: List<Hit> = emptyList(),
    val searching: Boolean = false,
    val indexing: Boolean = false,
    val indexFailed: Boolean = false,
    val failedVault: Recent? = null,
    val target: String = "",
    val cardGroup: String? = null,
    val fileAction: FileAction = FileAction.Note,
    val folders: List<String> = emptyList(),
    val todoQuery: TodoQuery = defaultTodoQuery(),
    val taskEditor: TaskEditor? = null,
    val link: String = "",
    val wiki: Boolean = false,
    val recentFiles: List<String> = emptyList(),
    val hint: Boolean = false,
    val readOnly: Boolean = false,
)

class Workspace(app: Application) : AndroidViewModel(app) {
    val toasts = ToastQueue()

    fun notify(message: String, kind: ToastKind = ToastKind.Error) =
        toasts.add(Notice(message, kind))

    private val settingsStore = AppearanceStore(app)
    val appearance = settingsStore.appearance.stateIn(viewModelScope, SharingStarted.Eagerly, null)

    fun changeSettings(change: suspend AppearanceStore.() -> Unit) = action {
        withContext(Dispatchers.IO) { settingsStore.change() }
    }

    fun importTheme(uri: Uri) =
        action({ showError(it, "This file isn't a Datalith theme") }) {
            withContext(Dispatchers.IO) {
                val stream =
                    requireNotNull(
                        getApplication<Application>().contentResolver.openInputStream(uri)
                    )
                settingsStore.import(stream.bufferedReader().use { it.readText() })
            }
            notify("Theme imported", ToastKind.Success)
        }

    private val prefs = Prefs(app)
    private var repo: VaultRepository? = null
    private val mutable = MutableStateFlow(WorkspaceState())
    val state = mutable.asStateFlow()
    private val s
        get() = mutable.value

    private fun update(fn: (WorkspaceState) -> WorkspaceState) = mutable.update(fn)

    private val baseViews = mutableMapOf<String, String>()
    private val basePositions = android.util.LruCache<Pair<String, String>, ViewPosition>(50)
    private val operations = Mutex()
    private var autosave: Job? = null
    private var searches: Job? = null
    private var suggestions: Job? = null
    private var providerRefresh: Job? = null
    private var baseQuery: Job? = null

    init {
        action {
            val grant = prefs.current()
            if (grant != null) switch(grant) else update { it.copy(loading = false) }
        }
    }

    private fun action(
        onError: (Exception) -> Unit = { showError(it) },
        block: suspend () -> Unit,
    ) =
        viewModelScope.launch {
            try {
                operations.withLock { block() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                onError(e)
            }
        }

    fun showError(e: Exception, message: String = "Couldn’t complete that action") {
        android.util.Log.w("Datalith", message, e)
        update { it.copy(loading = false) }
        notify(message)
    }

    fun openPickedVault(uri: Uri) = action {
        VaultRepository.persistGrant(getApplication(), uri)
        switch(uri.toString())
    }

    fun viewUri(uri: Uri, picker: () -> Unit) = action {
        val known =
            (listOfNotNull(s.vault) + prefs.recents() + VaultRepository.documentation).distinctBy {
                it.uri
            }
        val destination =
            if (uri.scheme == "datalith") {
                val route = withContext(Dispatchers.IO) { parseOpenTarget(uri.toString()) }
                if (route == null) {
                    notify("Invalid Datalith link")
                    return@action
                }
                val vault = known.firstOrNull { it.name == route.vault }
                if (vault == null) {
                    toasts.add(
                        Notice(
                            "Vault ${route.vault} isn't open on this device",
                            ToastKind.Error,
                            "Open folder…",
                            picker,
                        )
                    )
                    return@action
                }
                vault to route.path
            } else {
                val found =
                    withContext(Dispatchers.IO) {
                        known.firstNotNullOfOrNull { candidate ->
                            runCatching { resolveView(getApplication(), uri, candidate) }
                                .getOrNull()
                                ?.takeIf {
                                    it.substringAfterLast('.').lowercase() in
                                        setOf("md", "todotxt", "base")
                                }
                                ?.let { candidate to it }
                        }
                    }
                if (found == null) {
                    notify("Open its folder as a vault first")
                    return@action
                }
                found
            }
        val (vault, path) = destination
        if (repo?.recent != vault) switch(vault.uri)
        val current = repo?.takeIf { it.recent == vault } ?: return@action
        if (current.missingFiles(listOf(path)).isNotEmpty())
            notify("$path not found in ${vault.name}")
        else {
            update { it.copy(sheet = null, settings = false) }
            navigate(path, Navigation.Browse)
        }
    }

    fun openVault(grant: String) {
        action { switch(grant) }
    }

    private suspend fun switch(grant: String, destination: String? = null) {
        if (repo?.recent?.uri == grant) {
            update { it.copy(sheet = null, settings = false) }
            if (destination != null) navigate(destination, Navigation.Browse)
            return
        }
        saveBeforeLeavingVault()
        baseQuery?.cancel()
        val recent = prefs.recents()
        val next =
            try {
                VaultRepository.open(getApplication(), grant)
            } catch (e: Exception) {
                android.util.Log.w("Datalith", "Couldn’t open folder", e)
                repo?.close()
                repo = null
                val failed =
                    recent.find { it.uri == grant }
                        ?: Recent(
                            grant,
                            android.net.Uri.parse(grant)
                                .lastPathSegment
                                .orEmpty()
                                .substringAfterLast('/'),
                        )
                update {
                    WorkspaceState(
                        loading = false,
                        failedVault = failed,
                        recents = recent,
                        drawer = true,
                    )
                }
                return
            }
        val expanded = prefs.expanded(grant)
        val tree =
            try {
                next.tree(expanded)
            } catch (e: Exception) {
                next.close()
                throw e
            }
        searches?.cancel()
        suggestions?.cancel()
        toasts.clear()
        val old = repo
        repo = next
        update {
            WorkspaceState(
                loading = false,
                vault = next.recent,
                indexing = true,
                readOnly = next.readOnly,
                expanded = expanded,
                rows = tree,
            )
        }
        viewModelScope.launch {
            val failed =
                try {
                    next.awaitIndex()
                    false
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    android.util.Log.w("Datalith", "Vault indexing failed", e)
                    true
                }
            if (repo === next) {
                update { it.copy(indexing = false, indexFailed = failed) }
                if (s.search) query(s.query)
            }
        }
        baseViews.clear()
        basePositions.evictAll()
        old?.close()
        prefs.select(next.recent)
        val recents = prefs.recents()
        val savedPath = prefs.last(grant)
        val missing = refreshRecentFiles(restoring = true)
        val last =
            destination
                ?: prefs.last(grant)
                ?: "Welcome.md".takeIf { next.recent == VaultRepository.documentation }
        val lost = savedPath?.takeIf { destination == null && it in missing }
        val hint = last == null && (lost != null || prefs.showHint())
        update { it.copy(recents = recents, hint = hint) }

        lost?.let { notify("${it.substringAfterLast('/')} no longer exists") }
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
                                (structureChanged || doc.path in paths || doc.base != null)
                        ) {
                            val refreshed =
                                next.document(
                                    doc.path,
                                    s.todoQuery,
                                    baseViews[doc.path],
                                    metadataOnly = doc.base != null,
                                )
                            if (s.editor == null && s.taskEditor == null && s.document === doc) {
                                if (
                                    refreshed.base != null &&
                                        refreshed.base.selected == doc.base?.selected &&
                                        refreshed.source == doc.source
                                ) {
                                    queryBase(next, doc, doc.base)
                                } else if (refreshed.todo == null) {
                                    // Link resolution can change even when the note itself did not.
                                    update { it.copy(document = refreshed) }
                                    if (refreshed.base?.loading == true) queryBase(next, refreshed)
                                } else if (refreshed.source != doc.source) {
                                    val query = s.todoQuery.copy(collapsed = emptyList())
                                    val current = project(refreshed, query)
                                    update { it.copy(document = current, todoQuery = query) }
                                }
                            }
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
        if (last != null) {
            val entry = prefs.lastEntry(grant)?.takeIf { it.path == last }
            navigate(last, Navigation.Browse, entry)
        }
    }

    private suspend fun refreshRecentFiles(restoring: Boolean = false): Set<String> {
        val vault = repo ?: return emptySet()
        val files =
            prefs.checkedFiles(
                vault.recent.uri,
                if (restoring) null else s.history,
                vault::missingFiles,
            )
        update { it.copy(recentFiles = files.recents, history = files.history) }
        return files.missing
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
            update {
                if (it.failedVault?.uri == it.removeUri && it.failedVault != null)
                    WorkspaceState(loading = false, recents = recent, sheet = Sheet.Vaults)
                else it.copy(recents = recent, sheet = Sheet.Vaults)
            }
        }
    }

    fun rowActions(path: String) = update { it.copy(sheet = Sheet.Actions, target = path) }

    fun name(action: FileAction, target: String) = update {
        it.copy(sheet = Sheet.Name, target = target, fileAction = action)
    }

    private fun parentOfTarget() =
        if (s.rows.any { it.entry.path == s.target && it.entry.kind == EntryKind.FOLDER }) s.target
        else s.target.substringBeforeLast('/', "")

    private fun child(parent: String, name: String) =
        if (parent.isEmpty()) name else "$parent/$name"

    fun submit(input: String) = action {
        val vault = repo ?: return@action
        if (s.readOnly || s.sheet != Sheet.Name) return@action
        val name = input.trim()
        if (name.isEmpty() || name.startsWith('.') || '/' in name || '\\' in name) {
            notify("Enter a file or folder name")
            return@action
        }
        try {
            val action = s.fileAction
            if (action == FileAction.Rename) {
                val to = child(s.target.substringBeforeLast('/', ""), name)
                if (to != s.target) rename(s.target, to)
            } else {
                val path =
                    child(
                        parentOfTarget(),
                        if (name.endsWith(action.extension, true)) name else name + action.extension,
                    )
                vault.create(path, action == FileAction.Folder)
                if (action == FileAction.Folder) {
                    val expanded = s.expanded + path + parentOfTarget()
                    prefs.expand(vault.recent.uri, expanded)
                    update { it.copy(expanded = expanded, drawer = true) }
                } else {
                    navigate(path, Navigation.Browse)
                    if (action == FileAction.Note) startEdit(0)
                }
            }
            refreshTree()
            sheet(null)
        } catch (e: Exception) {
            if (e is CancellationException) throw e
            showError(e, "Couldn’t use that name")
        }
    }

    private suspend fun rewritePaths(from: String, to: String?) {
        val vault = repo ?: return
        fun map(path: String) =
            if (path == from || path.startsWith("$from/")) to?.plus(path.removePrefix(from))
            else path
        prefs.rewrite(vault.recent.uri, ::map)
        val current =
            s.document?.path?.let(::map)?.let {
                vault.document(it, s.todoQuery, baseViews[it], previous = s.document?.base)
            }
        val recent = prefs.recentFiles(vault.recent.uri)
        val expanded = prefs.expanded(vault.recent.uri)
        update {
            it.copy(
                document = current,
                recentFiles = recent,
                expanded = expanded,
                history = it.history.mapPaths(::map),
            )
        }
    }

    private suspend fun rename(from: String, to: String) {
        val vault = repo ?: return
        val parent = to.substringBeforeLast('/', "")
        require(vault.tree(emptySet(), parent).none { it.entry.path == to }) {
            "An item with that name already exists"
        }
        val rewritten = vault.rename(from, to)
        rewritePaths(from, to)
        if (!rewritten.complete) notify("Some links could not be updated", ToastKind.Warning)
        else if (rewritten.links > 0uL)
            notify("Renamed · ${rewritten.links} links updated", ToastKind.Success)
    }

    fun destinations() = action {
        val folders =
            repo?.folders().orEmpty().filterNot { it == s.target || it.startsWith(s.target + "/") }
        update { it.copy(folders = folders, sheet = Sheet.Move) }
    }

    fun move(from: String, parent: String) = action {
        if (s.readOnly) return@action
        val to = child(parent, from.substringAfterLast('/'))
        if (to != from) rename(from, to)
        refreshTree()
        sheet(null)
    }

    fun duplicate() = action {
        val vault = repo ?: return@action
        if (s.readOnly) return@action
        vault.duplicate(s.target)
        refreshTree()
        sheet(null)
    }

    fun delete() = action {
        val vault = repo ?: return@action
        if (s.readOnly || s.sheet !in listOf(Sheet.Actions, Sheet.BaseRow)) return@action
        val path = s.target
        val item = vault.delete(path)
        var restoring = false
        toasts.add(
            Notice(
                "Deleted ${path.substringAfterLast('/')}",
                label = "Undo",
                activate = {
                    restoring = true
                    action {
                            vault.restore(item)
                            refreshTree()
                        }
                        .invokeOnCompletion {
                            CoroutineScope(Dispatchers.IO).launch { item.close() }
                        }
                },
                release = { if (!restoring) CoroutineScope(Dispatchers.IO).launch { item.close() } },
            )
        )
        update { it.copy(sheet = null) }
        rewritePaths(path, null)
        refreshTree()
    }

    fun link(target: String, wiki: Boolean) = update {
        it.copy(sheet = Sheet.Link, link = target, wiki = wiki)
    }

    suspend fun render(text: String) = repo?.render(text).orEmpty()

    fun coverPreview(path: String, width: Int) = repo?.coverPreview(path, width)

    suspend fun cover(path: String, width: Int) = repo?.cover(path, width)

    suspend fun media(path: String) = repo?.media(path)

    suspend fun resolveImage(note: String, target: String) = repo?.resolveImage(note, target)

    suspend fun image(path: String) = withContext(Dispatchers.IO) { media(path)?.preview(720) }

    fun openImage(path: String) = action { navigate(path, Navigation.Link) }

    fun share(launch: (android.content.Intent) -> Unit) = action {
        save()
        val doc = s.document ?: return@action
        repo?.share(getApplication(), doc)?.let {
            launch(android.content.Intent.createChooser(it, null))
        }
    }

    fun documentation() = action { switch(VaultRepository.documentation.uri, "Welcome.md") }

    fun settings() = update { it.copy(settings = true, drawer = false, search = false) }

    fun open(path: String) {
        action { navigate(path, Navigation.Browse) }
    }

    fun follow(target: String) {
        action { repo?.resolve(target)?.let { navigate(it, Navigation.Link) } }
    }

    fun openLink(target: String, wiki: Boolean, openUri: (String) -> Unit) {
        if (wiki) {
            follow(target)
            return
        }
        action {
            val vault = repo ?: return@action
            val current = s.document?.path ?: return@action
            val path = vault.href(current, target)
            if (path == null) openUri(target)
            else if (path != current) navigate(path, Navigation.Link)
        }
    }

    fun history(forward: Boolean) {
        action {
            (if (forward) s.history.forward else s.history.back).lastOrNull()?.let {
                navigate(it.path, if (forward) Navigation.Forward else Navigation.Back, it)
            }
        }
    }

    private suspend fun navigate(path: String, kind: Navigation, entry: HistoryEntry? = null) {
        val vault = repo ?: return
        if (!isReadablePath(path)) {
            rowActions(path)
            return
        }
        val current = currentEntry()
        save()
        val doc = vault.document(path, view = entry?.view ?: baseViews[path], metadataOnly = true)
        doc.base?.selected?.let { baseViews[path] = it.name }
        baseQuery?.cancel()
        val editor =
            if (!vault.readOnly && path.endsWith(".md", true) && settingsStore.openInEditor())
                TextFieldValue(doc.source)
            else null
        val history = s.history.navigate(kind, current)
        val view = doc.base?.selected?.name
        val position =
            entry?.takeIf { it.view == view }?.position
                ?: current?.takeIf { it.path == path && it.view == view }?.position
                ?: view?.let { basePositions.get(path to it) }
        val visit = HistoryEntry(path, view, position ?: ViewPosition())
        val viewport = DocumentViewport(visit.position)
        prefs.opened(vault.recent.uri, visit, history)
        update {
            it.copy(
                document = doc,
                todoQuery = defaultTodoQuery(),
                taskEditor = null,
                editor = editor,
                focusEditorOnOpen = false,
                drawer = false,
                search = false,
                suggestions = emptyList(),
                history = history,
                viewport = viewport,
            )
        }
        if (doc.base?.loading == true) queryBase(vault, doc)
        val recent = prefs.recentFiles(vault.recent.uri)
        update { it.copy(recentFiles = recent) }
    }

    private fun currentEntry(): HistoryEntry? {
        val doc = s.document ?: return null
        val view = doc.base?.selected?.name
        val position = s.viewport.snapshot()
        if (view != null) basePositions.put(doc.path to view, position)
        return HistoryEntry(doc.path, view, position)
    }

    fun openBaseRow(path: String) = action {
        sheet(null)
        navigate(path, Navigation.Link)
    }

    private fun queryBase(vault: VaultRepository, doc: Document, previous: BaseDocument? = null) {
        val definition = doc.base ?: return
        baseQuery?.cancel()
        baseQuery =
            viewModelScope.launch {
                val result =
                    try {
                        vault.evaluateBase(doc.path, definition, previous)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        definition.copy(
                            loading = false,
                            error = e.localizedMessage ?: "Couldn’t load this view",
                        )
                    }
                update {
                    if (repo === vault && it.document === doc)
                        it.copy(document = doc.copy(base = result))
                    else it
                }
            }
    }

    fun selectBaseView(name: String) {
        val doc = s.document ?: return
        val base = doc.base ?: return
        val selected = base.views.find { it.name == name } ?: return
        val vault = repo ?: return
        sheet(null)
        if (selected == base.selected) return
        currentEntry()
        val viewport = DocumentViewport(basePositions.get(doc.path to name) ?: ViewPosition())
        baseViews[doc.path] = name
        val loading = doc.copy(base = BaseDocument(base.views, selected, loading = true))
        update { it.copy(document = loading, viewport = viewport) }
        queryBase(vault, loading)
    }

    suspend fun writeCell(
        basePath: String,
        row: String,
        key: String,
        kind: CellType,
        value: String,
        items: List<BaseListItem>,
    ) =
        operations.withLock {
            val vault = requireNotNull(repo)
            check(s.document?.path == basePath && !s.readOnly)
            vault.setCell(row, key, kind, value, items)
            val current = s.document ?: return@withLock
            queryBase(vault, current, current.base)
        }

    private fun changeBoard(
        finished: () -> Unit = {},
        write: suspend (VaultRepository, String, String, String) -> Unit,
    ) {
        val expectedVault = repo
        val expected = s.document
        action {
            try {
                val doc = s.document ?: return@action
                val base = doc.base ?: return@action
                val property = base.page?.groupProperty ?: return@action
                val view = base.selected?.name ?: return@action
                val vault = repo ?: return@action
                if (
                    s.readOnly ||
                        vault !== expectedVault ||
                        doc.path != expected?.path ||
                        base.selected != expected.base?.selected ||
                        property != expected.base?.page?.groupProperty
                )
                    return@action
                write(vault, doc.path, view, property)
                val current = s.document ?: return@action
                queryBase(vault, current, current.base)
                update {
                    it.copy(sheet = it.sheet.takeUnless { sheet -> sheet == Sheet.KanbanMove })
                }
            } finally {
                finished()
            }
        }
    }

    fun moveCard(row: String, destination: BaseGroup) = changeBoard { vault, _, _, property ->
        vault.setCell(row, property, CellType.GROUP_VALUE, destination.valueJson, emptyList())
    }

    fun createCard(column: BaseGroup, title: String, created: () -> Unit, finished: () -> Unit) =
        changeBoard(finished) { vault, path, view, property ->
            vault.createCard(path, view, property, column.valueJson, title)
            created()
        }

    fun baseRowActions(path: String, group: String? = null) = update {
        it.copy(sheet = Sheet.BaseRow, target = path, cardGroup = group)
    }

    fun startEdit(offset: Int, showKeyboard: Boolean = true) {
        if (s.readOnly) return
        val doc = s.document ?: return
        update {
            it.copy(
                search = false,
                focusEditorOnOpen = showKeyboard,
                editor =
                    TextFieldValue(doc.source, TextRange(offset.coerceIn(0, doc.source.length))),
            )
        }
    }

    fun editorFocused() = update { it.copy(focusEditorOnOpen = false) }

    fun change(value: TextFieldValue) {
        val old = s.editor ?: return
        update { it.copy(editor = value) }
        if (s.document?.base != null) return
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

    fun format(left: String, right: String) {
        val field = s.editor ?: return
        val start = field.selection.min
        val end = field.selection.max
        val replacement = left + field.text.substring(start, end) + right
        val caret =
            when {
                right == "]()" -> start + replacement.length - 1
                start == end -> start + left.length
                else -> start + replacement.length
            }
        change(TextFieldValue(field.text.replaceRange(start, end, replacement), TextRange(caret)))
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

    private suspend fun saveBeforeLeavingVault() {
        save()
        val uri = s.vault?.uri ?: return
        currentEntry()?.let { prefs.rememberPosition(uri, it) }
    }

    fun pause() {
        action { saveBeforeLeavingVault() }
    }

    fun done() {
        action {
            if (s.editor == null) return@action
            save()
            val doc = s.document ?: return@action
            if (s.editor?.text != doc.source) return@action
            val refreshed =
                if (doc.base != null) {
                    val index = doc.base.views.indexOfFirst { it == doc.base.selected }
                    repo?.document(
                        doc.path,
                        view = doc.base.selected?.name,
                        viewIndex = index,
                        metadataOnly = true,
                    ) ?: doc
                } else doc.copy(blocks = repo?.render(doc.source).orEmpty())
            refreshed.base?.selected?.let { baseViews[doc.path] = it.name }
            if (s.editor?.text == doc.source) {
                update { it.copy(editor = null, document = refreshed, suggestions = emptyList()) }
                if (refreshed.base?.loading == true) repo?.let { queryBase(it, refreshed) }
            }
        }
    }

    fun toggle(block: Block) {
        if (s.readOnly) return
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

    private suspend fun project(doc: Document, query: TodoQuery) =
        withContext(Dispatchers.IO) { doc.copy(todo = queryTodo(doc.source, query)) }

    fun todoQuery(query: TodoQuery) {
        val path = s.document?.path ?: return
        update { it.copy(todoQuery = query) }
        action {
            val doc = s.document ?: return@action
            if (doc.path != path || doc.todo == null || s.todoQuery != query) return@action
            val result = project(doc, query)
            if (s.todoQuery == query) update { it.copy(document = result) }
        }
    }

    fun openTask(doc: Document, task: TodoTask) = update {
        if (it.document?.path != doc.path || it.document.source != doc.source) it
        else
            it.copy(
                sheet = Sheet.TodoTask,
                taskEditor = TaskEditor(task.id, TextFieldValue(task.description)),
            )
    }

    fun taskText(value: TextFieldValue) = update {
        it.copy(taskEditor = it.taskEditor?.copy(field = value))
    }

    fun discardTask() {
        val doc = s.document ?: return
        update { it.copy(sheet = null, taskEditor = null) }
        // External changes are deferred while the sheet owns a draft.
        if (!s.readOnly)
            action {
                if (s.document?.path != doc.path || s.taskEditor != null) return@action
                val refreshed = repo?.document(doc.path, s.todoQuery) ?: return@action
                if (refreshed.source != s.document?.source) {
                    val query = s.todoQuery.copy(collapsed = emptyList())
                    val next = project(refreshed, query)
                    update { it.copy(document = next, todoQuery = query) }
                }
            }
    }

    fun closeTask() {
        val editor = s.taskEditor ?: return
        val doc = s.document ?: return
        if (
            !s.readOnly && editor.field.text != doc.todo?.tasks?.getOrNull(editor.id)?.description
        ) {
            editTask(doc, editor.id, TodoEdit.SetText(editor.field.text), close = true)
        } else discardTask()
    }

    fun editTask(
        expected: Document,
        id: Int?,
        edit: TodoEdit,
        close: Boolean = false,
        onToggled: (Boolean) -> Unit = {},
        onError: (Exception) -> Unit = { showError(it, "Couldn’t update the task") },
    ) =
        action(onError) {
            val vault = repo ?: return@action
            val doc = s.document ?: return@action
            if (s.readOnly || doc.path != expected.path || doc.todo == null) return@action
            // Accessibility can deliver the same activation again before recomposition.
            // A checkbox intent belongs to the revision that supplied its line index.
            if (edit == TodoEdit.Toggle && doc.source != expected.source) return@action
            require(doc.source == expected.source || edit is TodoEdit.Add) {
                "Tasks changed. Try again."
            }
            val editor = s.taskEditor
            val draft = editor?.takeIf { it.id == id }?.field?.text
            val change =
                withContext(Dispatchers.IO) {
                    val source =
                        if (
                            id != null &&
                                draft != null &&
                                draft != doc.todo.tasks[id].description &&
                                edit !is TodoEdit.SetText &&
                                edit != TodoEdit.Delete
                        )
                            editTodo(doc.source, id, TodoEdit.SetText(draft)).text
                        else doc.source
                    editTodo(source, id, edit)
                }
            val previous = s.todoQuery
            val query = previous.afterTaskEdit(id, change)
            val next = project(doc.copy(source = change.text), query)
            if (change.text != doc.source) vault.save(doc.path, doc.source, change.text)
            val child = change.focus?.let { next.todo?.tasks?.getOrNull(it) }
            val dismiss = close || change.deletion != null
            update {
                it.copy(
                    document = next,
                    todoQuery = it.todoQuery.afterTaskEdit(id, change),
                    taskEditor =
                        when {
                            dismiss -> null
                            child != null ->
                                TaskEditor(
                                    child.id,
                                    TextFieldValue(
                                        child.description,
                                        TextRange(0, child.description.length),
                                    ),
                                    true,
                                )
                            else -> it.taskEditor
                        },
                    sheet = if (dismiss) null else it.sheet,
                )
            }
            if (edit == TodoEdit.Toggle && id != null)
                next.todo?.tasks?.getOrNull(id)?.let { onToggled(it.done) }
            change.deletion?.let { deletion ->
                val undo = TaskUndo(doc.path, deletion, previous.collapsed)
                toasts.add(
                    Notice("Task deleted", label = "Undo", activate = { finishTaskUndo(undo) })
                )
            }
            if (s.todoQuery != query) todoQuery(s.todoQuery)
        }

    private fun finishTaskUndo(undo: TaskUndo) = action {
        val doc = repo?.document(undo.path) ?: return@action
        if (!s.readOnly) {
            val source = withContext(Dispatchers.IO) { undoTodoDelete(doc.source, undo.deletion) }
            val query = s.todoQuery.copy(collapsed = undo.collapsed)
            val next = project(doc.copy(source = source), query)
            repo?.save(doc.path, doc.source, source)
            if (s.document?.path == undo.path)
                update {
                    it.copy(document = next, todoQuery = query, taskEditor = null, sheet = null)
                }
        }
    }

    fun search(open: Boolean) {
        searches?.cancel()
        update {
            it.copy(
                search = open,
                query = "",
                hits = emptyList(),
                recentFiles = emptyList(),
                searching = false,
            )
        }
        if (open) action { refreshRecentFiles() }
    }

    fun query(text: String) {
        searches?.cancel()
        val valid = text.trim().toByteArray().size >= 3
        update { it.copy(query = text, hits = emptyList(), searching = valid) }
        if (s.search && text.isBlank()) action { refreshRecentFiles() }
        if (valid && !s.indexing && !s.indexFailed)
            searches =
                viewModelScope.launch {
                    delay(120)
                    val hits =
                        try {
                            repo?.search(text).orEmpty()
                        } catch (e: CancellationException) {
                            throw e
                        } catch (e: Exception) {
                            showError(e)
                            emptyList()
                        }
                    if (s.search && s.query == text)
                        update { it.copy(hits = hits, searching = false) }
                }
    }

    override fun onCleared() {
        toasts.clear()
        val vault = repo
        CoroutineScope(Dispatchers.IO).launch { vault?.close() }
        super.onCleared()
    }

    fun back(background: () -> Unit) {
        when {
            s.sheet == Sheet.TodoTask -> closeTask()
            s.sheet != null -> sheet(null)
            s.settings -> update { it.copy(settings = false) }
            s.search -> search(false)
            s.drawer -> drawer(false)
            s.editor != null -> done()
            s.history.back.isNotEmpty() -> history(false)
            else -> background()
        }
    }
}
