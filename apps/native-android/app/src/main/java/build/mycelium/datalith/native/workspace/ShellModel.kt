package build.mycelium.datalith.native.workspace

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CoreException
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.LinkVault
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.ViewPosition
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.data.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*

/**
 * What the shell's own chrome follows besides the core's slices: the vault it shows (its key, for
 * per-vault saved UI state), the visit and where it was left on screen, and the drawer and search
 * as the core last settled them. Everything shown, and how it got there, is the core's.
 */
data class ShellState(
    val vault: String? = null,
    val visit: ULong = 0u,
    val drawer: Boolean = false,
    val search: Boolean = false,
    val viewport: DocumentViewport = DocumentViewport(),
    val readOnly: Boolean = false,
)

class ShellModel(app: Application) : AndroidViewModel(app) {
    private val core = app as DatalithApp

    /** Sends [action] to the core. */
    fun dispatch(action: Action) = core.dispatch(action)

    private val mutable = MutableStateFlow(ShellState())
    val state = mutable.asStateFlow()

    private fun update(fn: (ShellState) -> ShellState) = mutable.update(fn)

    /** The core's vault session these screens show. */
    private var session: ULong? = null

    /** The core's visit last followed (on Main). */
    private var followedVisit: ULong? = null

    private val covers =
        CoverCache(java.io.File(getApplication<Application>().cacheDir, "cover-thumbnails"))

    init {
        viewModelScope.launch { core.store.shell.collect(::follow) }
        viewModelScope.launch { core.store.document.collect(::followDocument) }
        viewModelScope.launch {
            core.store.sidebar.collect { sidebar ->
                update { it.copy(readOnly = sidebar.readOnly != null) }
            }
        }
    }

    /** Follows the core: its vault session, its drawer and search. */
    private fun follow(shell: ShellView) {
        update { it.copy(drawer = shell.drawerOpen, search = shell.searchOpen) }
        if (shell.vaultSession == session) return
        session = shell.vaultSession
        val key = shell.vaultSession?.let { core.platform.live?.grant ?: DOCUMENTATION_KEY }
        update {
            ShellState(
                vault = key,
                readOnly = core.store.sidebar.value.readOnly != null,
                drawer = it.drawer,
                search = it.search,
            )
        }
        followedVisit = null
        followDocument(core.store.document.value)
    }

    /** Follows the core's content: a new visit starts where the core says it was left. */
    private fun followDocument(view: DocumentView) {
        if (view.visit == followedVisit || session == null) return
        followedVisit = view.visit
        update {
            it.copy(
                visit = view.visit,
                viewport = DocumentViewport(Place.decode(view.restore?.encoded)),
            )
        }
    }

    /** A platform call failed: the core shows it as an error toast. */
    fun failed(e: Exception) {
        android.util.Log.w("Datalith", "platform call failed", e)
        dispatch(Action.PlatformFailed(e.message ?: e.javaClass.simpleName))
    }

    /** The folders this app holds a grant to, which a link may name: the open one first. */
    private suspend fun knownFolders(): List<Recent> =
        withContext(Dispatchers.IO) {
            val resolver = getApplication<Application>().contentResolver
            val open =
                core.platform.live?.let { Recent(it.grant, core.store.sidebar.value.vaultName) }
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
            (listOfNotNull(open) + folders).distinctBy { it.uri }
        }

    private fun Recent.link() = LinkVault.Folder(uri, name)

    /**
     * An incoming link: this shell only resolves what needs its grants (the folder a link names, the
     * vault a shared file lies in); the core opens it, from any screen, and recovers when it can't.
     */
    fun viewUri(uri: Uri) =
        viewModelScope.launch {
            val candidates = knownFolders()
            val found =
                withContext(Dispatchers.IO) {
                    candidates.firstNotNullOfOrNull { candidate ->
                        runCatching { resolveView(getApplication(), uri, candidate) }
                            .getOrNull()
                            ?.takeIf {
                                it.substringAfterLast('.').lowercase() in
                                    setOf("md", "todotxt", "base")
                            }
                            ?.let { candidate to it }
                    }
                }
            dispatch(
                if (found == null) Action.OpenLink(LinkVault.Unresolved, "")
                else Action.OpenLink(found.first.link(), found.second)
            )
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

    fun coverPreview(path: String, width: Int) = covers.preview(path, width)

    /** A Base card's cover: a remote picture, or a file of the open vault through the core. */
    suspend fun cover(path: String, width: Int) =
        withContext(Dispatchers.IO) {
            val key = state.value.vault ?: return@withContext null
            val remote = path.startsWith("https://") || path.startsWith("http://")
            val version =
                if (remote) (System.currentTimeMillis() / 86_400_000L).toString()
                else
                    core.platform.live?.provider?.attributes(path)?.let {
                        "${it.size}/${it.modifiedNs}"
                    } ?: BuildConfig.VERSION_NAME
            covers.load(path, "$key\u0000$path\u0000$version", width) {
                if (remote) download(path) else core.core.fileBytes(path)
            }
        }

    /** An image of the open vault, its bytes through the core's data plane. */
    suspend fun media(path: String) =
        withContext(Dispatchers.IO) {
            core.core.fileBytes(path)?.let { bytes -> MediaSource { bytes.inputStream() } }
        }

    suspend fun image(path: String) = withContext(Dispatchers.IO) { media(path)?.preview(720) }

    /** ✓ and Read: a note or a Base's definition goes back through the core, which saves it. */
    fun done() = dispatch(Action.EditorKeyboardDone)

    /** Asks the core to open or close search; the panel follows its answer. */
    fun search(open: Boolean) = dispatch(Action.SearchSettled(open))

    companion object {
        /** Keeps the folder picker's grant across launches, writable when the provider allows. */
        suspend fun persistGrant(context: Context, uri: Uri) =
            withContext(Dispatchers.IO) {
                val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
                try {
                    context.contentResolver.takePersistableUriPermission(
                        uri,
                        read or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                    )
                } catch (_: SecurityException) {
                    context.contentResolver.takePersistableUriPermission(uri, read)
                }
            }

        /** A remote cover, at most 16 MB. */
        private fun download(url: String): ByteArray? {
            val request = java.net.URL(url).openConnection() as java.net.HttpURLConnection
            try {
                request.connectTimeout = 5_000
                request.readTimeout = 10_000
                request.inputStream.use { input ->
                    val buffer = ByteArray(16 * 1024)
                    val output = java.io.ByteArrayOutputStream()
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        if (output.size() + count > 16 * 1024 * 1024) return null
                        output.write(buffer, 0, count)
                    }
                    return output.toByteArray()
                }
            } finally {
                request.disconnect()
            }
        }
    }
}
