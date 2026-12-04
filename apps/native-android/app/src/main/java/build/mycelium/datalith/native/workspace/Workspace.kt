package build.mycelium.datalith.native.workspace

import android.app.Application
import android.net.Uri
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.CoreException
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.LinkVault
import build.mycelium.datalith.core.SettingId
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.ToastKind
import build.mycelium.datalith.core.ViewPosition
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
}

/**
 * The state of the screens not moved to the core yet. What is shown, and how it got there, is the
 * core's (`DocumentView`): [visit] is the visit these screens show, [document] the Base they read
 * themselves until S6, [editor] a Base's definition in editing (a note's
 * editing is the core's, S3). The vault, the drawer and search come from the core (`ShellView`).
 */
data class WorkspaceState(
    val vault: Recent? = null,
    val visit: ULong = 0u,
    val document: Document? = null,
    val editor: TextFieldValue? = null,
    val focusEditorOnOpen: Boolean = false,
    val drawer: Boolean = false,
    val search: Boolean = false,
    val sheet: Sheet? = null,
    val settings: Boolean = false,
    val viewport: DocumentViewport = DocumentViewport(),
    val target: String = "",
    val cardGroup: String? = null,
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

    private var repo: VaultRepository? = null
    private val mutable = MutableStateFlow(WorkspaceState())
    val state = mutable.asStateFlow()
    private val s
        get() = mutable.value

    private fun update(fn: (WorkspaceState) -> WorkspaceState) = mutable.update(fn)

    private val baseViews = mutableMapOf<String, String>()
    private val basePositions = android.util.LruCache<Pair<String, String>, Place>(50)
    private val operations = Mutex()
    private var baseQuery: Job? = null

    /** The core's vault session this state shows. */
    private var session: ULong? = null

    /** The session [repo] wraps: set and read only inside [action], so a write checks it there. */
    private var bound: ULong? = null

    /** The core's visit last followed (on Main). */
    private var followedVisit: ULong? = null

    /** The core's sidebar: the file actions of a kanban card come from it. */
    val sidebar = core.store.sidebar

    /** What the core shows. */
    val document = core.store.document

    init {
        viewModelScope.launch { core.store.shell.collect(::follow) }
        viewModelScope.launch { core.store.document.collect(::followDocument) }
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
        // "Open notes in" is the core's setting (prefs.json); the Settings screen still writes the
        // old store until S8, so its value is handed to the core once the core's preferences are
        // read, and again whenever it changes there.
        viewModelScope.launch {
            combine(
                    appearance.filterNotNull().map { it.editing }.distinctUntilChanged(),
                    core.store.shell.map { !it.loading }.distinctUntilChanged(),
                ) { editing, ready ->
                    editing.takeIf { ready }
                }
                .filterNotNull()
                .collect { editing ->
                    core.dispatch(
                        Action.SettingSet(
                            SettingId.GENERAL_OPEN_MODE,
                            if (editing) "editing" else "reading",
                        )
                    )
                }
        }
    }

    /** Follows the core: its vault session, its drawer and search. */
    private fun follow(shell: ShellView) {
        update { it.copy(drawer = shell.drawerOpen, search = shell.searchOpen) }
        if (shell.vaultSession != session) {
            session = shell.vaultSession
            val generation = shell.vaultSession
            action { bind(generation) }
        }
    }

    /** Follows the core's content: a new visit. */
    private fun followDocument(view: DocumentView) {
        if (view.visit == followedVisit) return
        followedVisit = view.visit
        action { show(view) }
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
    private suspend fun bind(generation: ULong?) {
        save()
        baseQuery?.cancel()
        repo?.close()
        repo = null
        bound = null
        baseViews.clear()
        basePositions.evictAll()
        val next = generation?.let { attach(it) }
        update {
            WorkspaceState(
                vault = next?.let { vault -> Recent(vault.key, vault.name) },
                readOnly = next?.readOnly ?: false,
                drawer = it.drawer,
                search = it.search,
            )
        }
        if (next == null) return
        repo = next
        bound = generation
        next.events(
            object : ChangeListener {
                override fun changed(paths: List<String>, structureChanged: Boolean) {
                    action {
                        if (repo !== next) return@action
                        refresh(next, paths, structureChanged)
                    }
                }
            }
        )
        // What the core shows in this vault, which may have come before the vault was bound.
        val shown = core.store.document.value
        show(shown)
    }

    /**
     * A change outside the app: the Base shown reads its file again (a note in
     * reading is the core's, which does not read it again until S3C).
     */
    private suspend fun refresh(vault: VaultRepository, paths: List<String>, structure: Boolean) {
        val doc = s.document ?: return
        if (s.editor != null || !(structure || doc.path in paths || doc.base != null)) return
        val refreshed =
            try {
                vault.document(doc.path, baseViews[doc.path], metadataOnly = doc.base != null)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // Gone: the core drops it as the current file.
                return
            }
        if (s.editor != null || s.document !== doc) return
        if (
            refreshed.base != null &&
                refreshed.base.selected == doc.base?.selected &&
                refreshed.source == doc.source
        ) {
            queryBase(vault, doc, doc.base)
        } else {
            update { it.copy(document = refreshed) }
            if (refreshed.base?.loading == true) queryBase(vault, refreshed)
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
     * A new visit: its view starts where the core says it was left, and a Base is read here until
     * its slice. Only in the vault these screens are bound to.
     */
    private suspend fun show(view: DocumentView) {
        val vault = repo ?: return
        if (core.store.shell.value.vaultSession != bound) return
        baseQuery?.cancel()
        val place = Place.decode(view.restore?.encoded)
        val path = view.path
        val document =
            try {
                when (view.body) {
                    DocumentBody.Base ->
                        path?.let {
                            vault.document(it, view = place.view ?: baseViews[it], metadataOnly = true)
                        }
                    else -> null
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                showError(e)
                null
            }
        if (path != null) document?.base?.selected?.let { baseViews[path] = it.name }
        update {
            it.copy(
                visit = view.visit,
                document = document,
                editor = null,
                focusEditorOnOpen = false,
                sheet = null,
                viewport = DocumentViewport(place),
            )
        }
        if (document?.base?.loading == true) queryBase(vault, document)
    }

    /** Where the visit [visit] is left now: the core keeps it for ← → and the next launch. */
    fun reportViewport(visit: ULong, place: Place) {
        if (visit == 0uL) return
        try {
            core.core.setViewport(visit, ViewPosition(place.encode()))
        } catch (e: CoreException) {
            android.util.Log.e("Datalith", "core stopped", e)
        }
    }

    /** Asks the core to open or close the drawer; its answer comes back in `ShellView`. */
    fun drawer(open: Boolean) = dispatch(Action.DrawerSettled(open))

    fun sheet(sheet: Sheet?) = update { it.copy(sheet = sheet) }

    fun coverPreview(path: String, width: Int) = repo?.coverPreview(path, width)

    suspend fun cover(path: String, width: Int) = repo?.cover(path, width)

    suspend fun media(path: String) = repo?.media(path)

    suspend fun image(path: String) = withContext(Dispatchers.IO) { media(path)?.preview(720) }

    /** The system share sheet with [path] of the open vault, once the text is saved. */
    fun share(path: String, launch: (android.content.Intent) -> Unit) = action {
        save()
        repo?.share(getApplication(), path)?.let {
            launch(android.content.Intent.createChooser(it, null))
        }
    }

    fun settings() {
        if (s.drawer) drawer(false)
        if (s.search) search(false)
        update { it.copy(settings = true) }
    }

    /**
     * The core renamed or moved [from] to [to], or deleted it ([to] null): the Base shown follows
     * it, and what was under a folder goes with the folder. Comes before the core's
     * update that shows the change.
     */
    fun pathChanged(from: String, to: String?) = action {
        fun map(path: String) =
            if (path == from || path.startsWith("$from/")) to?.plus(path.removePrefix(from))
            else path
        update {
            val doc = it.document
            val moved = doc?.path?.let(::map)
            // The core's next update names the same file: nothing to open again.
            it.copy(document = if (doc != null && moved != null) doc.copy(path = moved) else doc)
        }
    }

    /** A Base's row, card or graph node: the core opens it as a followed link. */
    fun openBaseRow(path: String) {
        sheet(null)
        dispatch(Action.BaseRowOpened(path))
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
        base.selected?.let { basePositions.put(doc.path to it.name, s.viewport.snapshot(it.name)) }
        val viewport = DocumentViewport(basePositions.get(doc.path to name) ?: Place(view = name))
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


    /** Edit definition: a Base's source in the editor (a note's editing is the core's). */
    fun startEdit(offset: Int) {
        if (s.readOnly) return
        val doc = s.document?.takeIf { it.base != null } ?: return
        update {
            it.copy(
                search = false,
                focusEditorOnOpen = true,
                editor =
                    TextFieldValue(doc.source, TextRange(offset.coerceIn(0, doc.source.length))),
            )
        }
    }

    fun editorFocused() = update { it.copy(focusEditorOnOpen = false) }

    /** The Base definition's text changed (a note's editing is the core's). */
    fun change(value: TextFieldValue) {
        if (s.editor == null) return
        update { it.copy(editor = value) }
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

    fun indent(out: Boolean) {
        val field = s.editor ?: return
        val start = field.text.take(field.selection.min).lastIndexOf('\n') + 1
        val count = if (out) field.text.drop(start).take(4).takeWhile { it == ' ' }.length else 0
        val prefix = if (out) "" else "    "
        val text = field.text.replaceRange(start, start + count, prefix)
        val caret = (field.selection.end + prefix.length - count).coerceIn(start, text.length)
        change(TextFieldValue(text, TextRange(caret)))
    }

    /** Writes a Base's definition (a note's text is the core's to save). */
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

    /** ✓ and Read: a note goes back to reading through the core; a Base's definition here. */
    fun done() {
        if (document.value.body is DocumentBody.NoteEditing) {
            dispatch(Action.EditorKeyboardDone)
            return
        }
        action {
            if (s.editor == null) return@action
            save()
            val doc = s.document ?: return@action
            val base = doc.base ?: return@action
            if (s.editor?.text != doc.source) return@action
            val index = base.views.indexOfFirst { it == base.selected }
            val refreshed =
                repo?.document(
                    doc.path,
                    view = base.selected?.name,
                    viewIndex = index,
                    metadataOnly = true,
                ) ?: doc
            refreshed.base?.selected?.let { baseViews[doc.path] = it.name }
            if (s.editor?.text == doc.source) {
                update { it.copy(editor = null, document = refreshed) }
                if (refreshed.base?.loading == true) repo?.let { queryBase(it, refreshed) }
            }
        }
    }

    /** Asks the core to open or close search; the panel follows its answer. */
    fun search(open: Boolean) = dispatch(Action.SearchSettled(open))

    override fun onCleared() {
        repo?.close()
        repo = null
        super.onCleared()
    }

    /**
     * System Back for what the core does not own yet, in the handbook's order around the core's
     * part: [core] closes the core's sheet, search or drawer, leaves a note's editing, goes back
     * in history and, when nothing is left, leaves the app (`Effect.LeaveApp`).
     */
    fun back(coreHasSomething: Boolean, core: () -> Unit) {
        when {
            s.sheet != null -> sheet(null)
            s.settings -> update { it.copy(settings = false) }
            coreHasSomething -> core()
            // A Base's definition in the editor (a note's editing is the core's).
            s.editor != null -> done()
            else -> core()
        }
    }

    /** Closes Settings. */
    fun closeSettings() = update { it.copy(settings = false) }
}
