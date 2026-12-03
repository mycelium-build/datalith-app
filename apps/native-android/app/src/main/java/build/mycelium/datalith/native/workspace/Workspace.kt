package build.mycelium.datalith.native.workspace

import android.app.Application
import android.net.Uri
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.LinkVault
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.ToastKind
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.data.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.datalith_android_ffi.*

/** The sheets of the screens not moved to the core yet; the core draws its own (S1A). */
enum class Sheet {
    BaseRow,
    BaseViews,
    KanbanMove,
    Link,
    TodoFilter,
    TodoSortOrder,
    TodoTask,
}

data class TaskEditor(val id: Int, val field: TextFieldValue, val focusOnOpen: Boolean = false)

/** A deleted task's Undo, bound to the vault [session] it was deleted in. */
data class TaskUndo(
    val session: ULong,
    val path: String,
    val deletion: TodoDeletion,
    val collapsed: List<Int>,
)

/**
 * The state of the screens not moved to the core yet. The vault, the drawer and search come from
 * the core (`ShellView`): [vault] is the session the core opened, by its key in the old
 * preferences; [drawer] and [search] mirror the core's.
 */
data class WorkspaceState(
    val vault: Recent? = null,
    val document: Document? = null,
    val editor: TextFieldValue? = null,
    val focusEditorOnOpen: Boolean = false,
    val suggestions: List<String> = emptyList(),
    val drawer: Boolean = false,
    val search: Boolean = false,
    val sheet: Sheet? = null,
    val settings: Boolean = false,
    val history: LinkHistory = LinkHistory(),
    val viewport: DocumentViewport = DocumentViewport(),
    val query: String = "",
    val hits: List<Hit> = emptyList(),
    val searching: Boolean = false,
    val indexing: Boolean = false,
    val indexFailed: Boolean = false,
    val target: String = "",
    val cardGroup: String? = null,
    val todoQuery: TodoQuery = defaultTodoQuery(),
    val taskEditor: TaskEditor? = null,
    val link: String = "",
    val wiki: Boolean = false,
    val recentFiles: List<String> = emptyList(),
    val hint: Boolean = false,
    val readOnly: Boolean = false,
)

class Workspace(app: Application) : AndroidViewModel(app) {
    private val core = app as DatalithApp

    /** A toast on the core's stack (the legacy bridge, until the screen moves to the core). */
    fun notify(message: String, kind: ToastKind = ToastKind.ERROR) =
        core.legacyToast(kind, message)

    /**
     * Sends [action] to the core. Settings are not the core's yet (S8C): its command also opens
     * the screen these legacy views draw.
     */
    fun dispatch(action: Action) {
        if (action is Action.Command && action.id == CommandId.SETTINGS_OPEN) settings()
        core.dispatch(action)
    }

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
            notify("Theme imported", ToastKind.SUCCESS)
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
    private var baseQuery: Job? = null

    /** The core's vault session this state shows, and the current file it last reported. */
    private var session: ULong? = null
    private var observed: String? = null
    private var searchOpen = false

    /** The session [repo] wraps: set and read only inside [action], so a write checks it there. */
    private var bound: ULong? = null

    /**
     * The core's `editRequests` last seen, and the file it asked to open in editing (a new note):
     * shown once, in editing with the keyboard up.
     */
    private var edits = core.store.shell.value.editRequests
    private var editFile: String? = null

    /**
     * The core's `openRequests` last seen: a rise asks to show its current file again (a row
     * tapped), even when the core's current file did not change.
     */
    private var opens = core.store.shell.value.openRequests

    /** The core's sidebar: the file actions of a kanban card come from it. */
    val sidebar = core.store.sidebar

    init {
        viewModelScope.launch { core.store.shell.collect(::follow) }
        // Text not saved yet: the core knows, so leaving the vault waits for a save
        // (Effect.FlushDocument).
        viewModelScope.launch {
            state
                .map { it.editor != null && it.editor.text != it.document?.source }
                .distinctUntilChanged()
                .collect { core.dispatch(Action.DocumentUnsaved(it)) }
        }
        viewModelScope.launch {
            core.store.sidebar.collect { sidebar ->
                update {
                    it.copy(
                        readOnly = sidebar.readOnly != null,
                        vault = it.vault?.copy(name = sidebar.vaultName),
                    )
                }
            }
        }
    }

    /** Follows the core: its vault session, its current file, its drawer and search. */
    private fun follow(shell: ShellView) {
        update { it.copy(drawer = shell.drawerOpen, search = shell.searchOpen) }
        if (shell.editRequests != edits) {
            edits = shell.editRequests
            editFile = shell.currentFile
        }
        if (shell.searchOpen != searchOpen) {
            searchOpen = shell.searchOpen
            searchChanged(shell.searchOpen)
        }
        val requested = shell.openRequests != opens
        opens = shell.openRequests
        if (shell.vaultSession != session) {
            session = shell.vaultSession
            observed = shell.currentFile
            val generation = shell.vaultSession
            val current = shell.currentFile
            action { bind(generation, current) }
        } else if (requested || shell.currentFile != observed) {
            observed = shell.currentFile
            val current = shell.currentFile
            action { followCurrent(current, requested) }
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
        notify(message)
    }

    /** The folders this app holds a grant to, which a link may name: the open one first. */
    private suspend fun knownFolders(): List<Recent> =
        withContext(Dispatchers.IO) {
            val resolver = getApplication<Application>().contentResolver
            val folders =
                resolver.persistedUriPermissions
                    .filter { it.isReadPermission }
                    .sortedByDescending { it.persistedTime }
                    .mapNotNull { grant ->
                        runCatching {
                                Recent(
                                    grant.uri.toString(),
                                    SafProvider(resolver, grant.uri).vaultName(),
                                )
                            }
                            .getOrNull()
                    }
            (listOfNotNull(repo?.let { Recent(it.key, it.name) }) + folders)
                .filter { it.uri != DOCUMENTATION_KEY }
                .distinctBy { it.uri }
        }

    private fun Recent.link() =
        if (uri == DOCUMENTATION_KEY) LinkVault.Documentation else LinkVault.Folder(uri, name)

    /**
     * An incoming link: this shell only resolves what needs its grants (the folder a link names, the
     * vault a shared file lies in); the core opens it, from any screen, and recovers when it can't.
     */
    fun viewUri(uri: Uri) = action {
        update { it.copy(sheet = null, settings = false) }
        if (uri.scheme == "datalith") {
            val route = withContext(Dispatchers.IO) { parseOpenTarget(uri.toString()) }
            if (route == null) {
                notify("Invalid Datalith link")
                return@action
            }
            val vault = knownFolders().firstOrNull { it.name == route.vault }
            dispatch(Action.OpenLink(vault?.link() ?: LinkVault.Named(route.vault), route.path))
            return@action
        }
        val candidates = knownFolders()
        val found =
            withContext(Dispatchers.IO) {
                candidates.firstNotNullOfOrNull { candidate ->
                    runCatching { resolveView(getApplication(), uri, candidate) }
                        .getOrNull()
                        ?.takeIf {
                            it.substringAfterLast('.').lowercase() in setOf("md", "todotxt", "base")
                        }
                        ?.let { candidate to it }
                }
            }
        dispatch(
            if (found == null) Action.OpenLink(LinkVault.Unresolved, "")
            else Action.OpenLink(found.first.link(), found.second)
        )
    }

    /**
     * Binds these screens to the core's session [generation] (none: no vault is open), with the
     * old namespace's `Vault` over the core's catalog. Never opens a vault itself.
     */
    private suspend fun bind(generation: ULong?, current: String?) {
        saveBeforeLeavingVault()
        baseQuery?.cancel()
        searches?.cancel()
        suggestions?.cancel()
        repo?.close()
        repo = null
        bound = null
        baseViews.clear()
        basePositions.evictAll()
        val next = generation?.let { attach(it) }
        update {
            WorkspaceState(
                vault = next?.let { vault -> Recent(vault.key, vault.name) },
                indexing = next != null,
                readOnly = next?.readOnly ?: false,
                drawer = it.drawer,
                search = it.search,
            )
        }
        if (next == null) return
        repo = next
        bound = generation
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
        refreshRecentFiles(restoring = true)
        next.events(
            object : ChangeListener {
                override fun changed(paths: List<String>, structureChanged: Boolean) {
                    action {
                        if (repo !== next) return@action
                        val doc = s.document
                        if (
                            doc != null &&
                                s.editor == null &&
                                (structureChanged || doc.path in paths || doc.base != null)
                        ) {
                            val refreshed =
                                try {
                                    next.document(
                                        doc.path,
                                        s.todoQuery,
                                        baseViews[doc.path],
                                        metadataOnly = doc.base != null,
                                    )
                                } catch (e: CancellationException) {
                                    throw e
                                } catch (e: Exception) {
                                    // Gone: the core drops it as the current file.
                                    return@action
                                }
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
        when {
            current != null ->
                navigate(
                    current,
                    Navigation.Restore,
                    prefs.lastEntry(next.key)?.takeIf { it.path == current },
                    fromCore = true,
                )
            else -> {
                val hint = prefs.showHint()
                update { it.copy(hint = hint) }
            }
        }
    }

    /** The legacy wrapper of session [generation], when it is still the one the core holds. */
    private suspend fun attach(generation: ULong): VaultRepository? =
        withContext(Dispatchers.IO) {
            val vault = core.core.legacyAndroidVault(generation) ?: return@withContext null
            val live = core.platform.live
            // Still the same session: the provider read in between is its own.
            val check = core.core.legacyAndroidVault(generation)
            if (check == null) {
                vault.close()
                return@withContext null
            }
            check.close()
            val sidebar = core.store.sidebar.value
            VaultRepository(
                live?.grant ?: DOCUMENTATION_KEY,
                sidebar.vaultName,
                sidebar.readOnly != null,
                live?.provider,
                vault,
                CoverCache(java.io.File(getApplication<Application>().cacheDir, "cover-thumbnails")),
            )
        }

    /**
     * The core's current file changed (a row tapped, a file created, renamed or deleted), or the
     * core asked to show it again ([requested]: a row tapped while another file shows).
     */
    private suspend fun followCurrent(path: String?, requested: Boolean = false) {
        if (repo == null) return
        if (path == null) {
            if (s.document == null) return
            save()
            baseQuery?.cancel()
            update { it.copy(document = null, editor = null, taskEditor = null, suggestions = emptyList()) }
            return
        }
        if (requested || path != s.document?.path) navigate(path, Navigation.Browse, fromCore = true)
    }

    private suspend fun refreshRecentFiles(restoring: Boolean = false): Set<String> {
        val vault = repo ?: return emptySet()
        val files =
            prefs.checkedFiles(
                vault.key,
                if (restoring) null else s.history,
                vault::missingFiles,
            )
        update { it.copy(recentFiles = files.recents, history = files.history) }
        return files.missing
    }

    /** Asks the core to open or close the drawer; its answer comes back in `ShellView`. */
    fun drawer(open: Boolean) = dispatch(Action.DrawerSettled(open))

    fun sheet(sheet: Sheet?) = update { it.copy(sheet = sheet) }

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

    fun share(launch: (android.content.Intent) -> Unit) {
        s.document?.let { share(it.path, launch) }
    }

    /** The system share sheet with [path] of the open vault, once the text is saved. */
    fun share(path: String, launch: (android.content.Intent) -> Unit) = action {
        save()
        repo?.share(getApplication(), path)?.let {
            launch(android.content.Intent.createChooser(it, null))
        }
    }

    /** The user leaves the vault: save, and tell the core whether the text is safe. */
    fun flushDocument() = action {
        val saved =
            try {
                save()
                true
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                showError(e)
                false
            }
        core.dispatch(Action.DocumentFlushed(saved))
    }

    fun settings() {
        if (s.drawer) drawer(false)
        if (s.search) search(false)
        update { it.copy(settings = true) }
    }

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

    /**
     * The core renamed or moved [from] to [to], or deleted it ([to] null): the history, in memory
     * and kept across launches, the recent files and the open document follow it, and what was
     * under a folder goes with the folder. Comes before the core's update that shows the change.
     */
    fun pathChanged(from: String, to: String?) = action {
        val vault = repo ?: return@action
        fun map(path: String) =
            if (path == from || path.startsWith("$from/")) to?.plus(path.removePrefix(from))
            else path
        prefs.rewrite(vault.key, ::map)
        val recent = prefs.recentFiles(vault.key)
        update {
            val doc = it.document
            val moved = doc?.path?.let(::map)
            it.copy(
                history = it.history.mapPaths(::map),
                recentFiles = recent,
                // The core's next update names the same file: nothing to open again.
                document = if (doc != null && moved != null) doc.copy(path = moved) else doc,
            )
        }
    }

    fun history(forward: Boolean) {
        action {
            (if (forward) s.history.forward else s.history.back).lastOrNull()?.let {
                navigate(it.path, if (forward) Navigation.Forward else Navigation.Back, it)
            }
        }
    }

    /**
     * Shows [path]. Unless the core asked for it ([fromCore]), the core is told, so its sidebar
     * selection and remembered file follow; a file it does not open gets its action sheet there.
     */
    private suspend fun navigate(
        path: String,
        kind: Navigation,
        entry: HistoryEntry? = null,
        fromCore: Boolean = false,
    ) {
        val vault = repo ?: return
        // A file it does not open: the core gives its action sheet.
        if (!isReadablePath(path)) {
            if (!fromCore) dispatch(Action.FileOpened(path))
            return
        }
        val current = currentEntry()
        save()
        val doc = vault.document(path, view = entry?.view ?: baseViews[path], metadataOnly = true)
        doc.base?.selected?.let { baseViews[path] = it.name }
        baseQuery?.cancel()
        // The core asked for this file in editing (a new note): once, keyboard up.
        val edit = editFile == path
        if (edit) editFile = null
        val editor =
            if (
                !vault.readOnly &&
                    path.endsWith(".md", true) &&
                    (edit || settingsStore.openInEditor())
            )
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
        prefs.opened(vault.key, visit, history)
        update {
            it.copy(
                document = doc,
                todoQuery = defaultTodoQuery(),
                taskEditor = null,
                editor = editor,
                focusEditorOnOpen = edit,
                suggestions = emptyList(),
                history = history,
                viewport = viewport,
            )
        }
        // Shown here: the core marks it and closes its drawer, without asking to show it again.
        if (!fromCore) dispatch(Action.FileShown(path))
        // Search closes on a file opened here.
        if (!fromCore && s.search) search(false)
        if (doc.base?.loading == true) queryBase(vault, doc)
        val recent = prefs.recentFiles(vault.key)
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

    /** A long press on a Base row: its file actions, the core's sheet. */
    fun baseRowActions(path: String) = dispatch(Action.RowLongPressed(path))

    /**
     * A long press on a kanban card: the board's sheet (Open, and Move to › when the card moves
     * between [group]s) with the card file's own actions from the core, until the Bases move to the
     * core (S6).
     */
    fun cardActions(path: String, group: String?) = update {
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
            val session = bound
            val deletion = change.deletion
            if (session != null && deletion != null) {
                val undo = TaskUndo(session, doc.path, deletion, previous.collapsed)
                core.legacyToast(ToastKind.INFO, "Task deleted", "Undo", session) {
                    finishTaskUndo(undo)
                }
            }
            if (s.todoQuery != query) todoQuery(s.todoQuery)
        }

    /** Restores a deleted task, in the vault it was deleted in only: checked where it writes. */
    private fun finishTaskUndo(undo: TaskUndo) = action {
        if (bound != undo.session) return@action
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

    /** Asks the core to open or close search; the panel follows its answer. */
    fun search(open: Boolean) = dispatch(Action.SearchSettled(open))

    /** The core opened or closed search: the panel starts empty. */
    private fun searchChanged(open: Boolean) {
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
        repo?.close()
        repo = null
        super.onCleared()
    }

    /**
     * System Back for what the core does not own yet, in the handbook's order around the core's
     * part: [core] closes the core's sheet, search or drawer and, when nothing is left, leaves the
     * app (`Effect.LeaveApp`).
     */
    fun back(coreHasSomething: Boolean, core: () -> Unit) {
        when {
            s.sheet == Sheet.TodoTask -> closeTask()
            s.sheet != null -> sheet(null)
            s.settings -> update { it.copy(settings = false) }
            coreHasSomething -> core()
            s.editor != null -> done()
            s.history.back.isNotEmpty() -> history(false)
            else -> core()
        }
    }

    /** Closes Settings. */
    fun closeSettings() = update { it.copy(settings = false) }
}
