package build.mycelium.datalith.native.workspace

import android.app.Application
import android.net.Uri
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

/**
 * The state of the screens not moved to the core yet. What is shown, and how it got there, is the
 * core's (`DocumentView`): [visit] is the visit these screens show, [viewport] where it was left.
 * The vault, the drawer and search come from the core (`ShellView`).
 */
data class WorkspaceState(
    val vault: Recent? = null,
    val visit: ULong = 0u,
    val drawer: Boolean = false,
    val search: Boolean = false,
    val settings: Boolean = false,
    val viewport: DocumentViewport = DocumentViewport(),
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

    private val operations = Mutex()

    /** The core's vault session this state shows. */
    private var session: ULong? = null

    /** The session [repo] wraps: set and read only inside [action], so a write checks it there. */
    private var bound: ULong? = null

    /** The core's visit last followed (on Main). */
    private var followedVisit: ULong? = null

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
        update { it.copy(settings = false) }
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
        repo?.close()
        repo = null
        bound = null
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
        // What the core shows in this vault, which may have come before the vault was bound.
        val shown = core.store.document.value
        show(shown)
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

    /** A new visit: its view starts where the core says it was left. */
    private fun show(view: DocumentView) {
        if (repo == null || core.store.shell.value.vaultSession != bound) return
        update {
            it.copy(
                visit = view.visit,
                viewport = DocumentViewport(Place.decode(view.restore?.encoded)),
            )
        }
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

    fun coverPreview(path: String, width: Int) = repo?.coverPreview(path, width)

    suspend fun cover(path: String, width: Int) = repo?.cover(path, width)

    suspend fun media(path: String) = repo?.media(path)

    suspend fun image(path: String) = withContext(Dispatchers.IO) { media(path)?.preview(720) }

    /** The system share sheet with [path] of the open vault. */
    fun share(path: String, launch: (android.content.Intent) -> Unit) = action {
        repo?.share(getApplication(), path)?.let {
            launch(android.content.Intent.createChooser(it, null))
        }
    }

    fun settings() {
        if (s.drawer) drawer(false)
        if (s.search) search(false)
        update { it.copy(settings = true) }
    }

    /** A graph node: the core opens its file as a followed link. */
    fun openBaseRow(path: String) = dispatch(Action.BaseRowOpened(path))

    /** The graph of the Base [path]'s view [view]: the old screen's, until S7. */
    suspend fun graph(path: String, view: String): GraphSession? = repo?.graph(path, view)

    /** The core renamed, moved or deleted [from]: a graph laid out for it is dropped. */
    fun pathChanged(from: String, to: String?) {
        if (to != from) repo?.forgetGraphs(from)
    }

    /** ✓ and Read: a note or a Base's definition goes back through the core, which saves it. */
    fun done() = dispatch(Action.EditorKeyboardDone)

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
            s.settings -> update { it.copy(settings = false) }
            coreHasSomething -> core()
            else -> core()
        }
    }

    /** Closes Settings. */
    fun closeSettings() = update { it.copy(settings = false) }
}
