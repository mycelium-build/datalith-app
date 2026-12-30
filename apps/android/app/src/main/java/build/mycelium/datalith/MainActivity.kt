package build.mycelium.datalith

import androidx.core.content.edit
import android.app.Application
import androidx.activity.compose.BackHandler
import androidx.compose.ui.input.pointer.*
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree
import androidx.activity.viewModels
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import build.mycelium.datalith.core.IncomingLink
import build.mycelium.datalith.core.IndexState
import build.mycelium.datalith.core.incomingLink
import androidx.compose.ui.platform.LocalWindowInfo
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.first

@Composable
fun SaveOnLeave(save: () -> Unit) {
    val latest by rememberUpdatedState(save)
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    val view = androidx.compose.ui.platform.LocalView.current
    DisposableEffect(lifecycle, view) {
        val focus = android.view.ViewTreeObserver.OnWindowFocusChangeListener { if (!it) latest() }
        val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
            if (event == androidx.lifecycle.Lifecycle.Event.ON_PAUSE) latest()
        }
        view.viewTreeObserver.addOnWindowFocusChangeListener(focus)
        lifecycle.addObserver(observer)
        onDispose {
            view.viewTreeObserver.removeOnWindowFocusChangeListener(focus)
            lifecycle.removeObserver(observer)
        }
    }
}

class MainActivity : ComponentActivity() {
    private val folders by viewModels<FolderPicker>()

    private var lastTouch = -250L

    override fun dispatchTouchEvent(event: android.view.MotionEvent): Boolean {
        if (event.eventTime - lastTouch >= 120) {
            folders.folder?.catalog?.userActivity()
            lastTouch = event.eventTime
        }
        return super.dispatchTouchEvent(event)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        folders.receive(intent)
    }

    override fun onResume() {
        super.onResume()
        folders.refresh()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus) folders.savePending()
    }

    override fun onPause() {
        folders.rememberTabs()
        if (isFinishing) folders.releaseScan()
        super.onPause()
    }

    override fun onStop() {
        folders.savePending()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        build.mycelium.datalith.core.start(filesDir.path)
        if (savedInstanceState == null) folders.receive(intent)
        enableEdgeToEdge()
        setContent {
            DatalithTheme {
                Surface(Modifier.fillMaxSize()) { FolderScreen(folders) }
            }
        }
    }
}

class FolderPicker(app: Application) : AndroidViewModel(app) {
    private companion object {
        var scanning: Folder? = null
    }

    val recents = RecentFolders(app)
    var folder by mutableStateOf<Folder?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var failure by mutableStateOf<String?>(null)
        private set
    var selected by mutableStateOf<Uri?>(null)
        private set
    var switcher by mutableStateOf(false)
    private var opening: Job? = null
    private var active: Uri? = null
    var removal by mutableStateOf<Uri?>(null)

    init {
        recents.last?.let { open(it) }
    }

    var incoming by mutableStateOf<IncomingLink?>(null)

    fun receive(intent: Intent) {
        if (intent.action != Intent.ACTION_VIEW) return
        val url = intent.dataString ?: return
        incoming = incomingLink(url, recents.all.map { it.name } + "Documentation")
    }

    fun rememberTabs() {
        val uri = active ?: return
        val tabs = folder?.ui?.tabs ?: return
        getApplication<Application>().vaultState(uri).edit { putString("tabs", tabs.snapshot()) }
    }

    private fun priorities(uri: Uri?, path: String?): List<String> {
        val raw = uri?.let { getApplication<Application>().vaultState(it).getString("tabs", null) }
            ?: return listOfNotNull(path)
        val state = org.json.JSONObject(raw)
        val tabs = state.getJSONArray("tabs")
        val active = tabs.optJSONObject(state.optInt("active"))
        val past = active?.optJSONArray("past")
        return buildList {
            path?.let { add(it) }
            active?.optString("path")?.takeIf { it.isNotEmpty() }?.let { add(it) }
            for (i in 0 until tabs.length()) add(tabs.getJSONObject(i).optString("path"))
            if (past != null) for (i in past.length() - 1 downTo 0) add(past.getJSONObject(i).optString("path"))
        }.filter { it.isNotEmpty() }.distinct().take(20)
    }

    private fun restoreTabs(next: Folder) {
        val uri = next.provider?.tree ?: return
        val raw = getApplication<Application>().vaultState(uri).getString("tabs", null) ?: return
        next.ui.tabs.resume(raw, next.files)
    }

    fun home() {
        rememberTabs()
        opening?.cancel()
        loading = false
        failure = null
        switcher = false
        folder?.close()
        folder = null
        selected = null
        active = null
        recents.last = null
    }

    fun remove(uri: Uri) {
        if (selected == uri) {
            if (active == uri) home() else cancelOpening()
        }
        recents.forget(uri)
        removal = uri
    }

    fun cancelOpening() {
        if (folder == null) return home()
        opening?.cancel()
        loading = false
        failure = null
        selected = active
    }

    var canRetry by mutableStateOf(false)
        private set

    private fun openingFailure(uri: Uri?): String {
        if (uri == null) return "Documentation couldn’t be opened."
        val grants = getApplication<Application>().contentResolver.persistedUriPermissions
        canRetry = grants.any { it.uri == uri && it.isReadPermission }
        return if (canRetry) "This folder isn’t responding." else "This folder couldn’t be found."
    }

    fun open(uri: Uri?, grant: Boolean = false, path: String? = null) {
        switcher = false
        val current = folder
        if (current != null && active == uri && failure == null) {
            if (path != null) current.ui.incomingPath = path
            return
        }
        selected = uri
        loading = true
        failure = null
        opening?.cancel()
        opening = viewModelScope.launch {
            val request = coroutineContext.job
            var pending = scanning.also { scanning = null }
            val transferred = pending
            try {
                withContext(Dispatchers.IO) {
                    if (grant && uri != null) recents.grant(uri)
                    val files = uri?.let { SafProvider(getApplication(), it) { request.isCancelled } }
                    val prior = pending
                    val next = if (prior != null && prior.canResume(files)) {
                        prior.refresh()
                        prior
                    } else {
                        prior?.close()
                        pending = null
                        val order = priorities(uri, path)
                        Folder(files, order).also { pending = it; it.firstEntries(order) }
                    }
                    restorePages(next, path)
                }
                val next = checkNotNull(pending)
                if (uri != null) recents.remember(uri, next.name)
                rememberTabs()
                folder?.close()
                folder = next
                active = uri
                pending = null
                recents.last = uri
                if (next.listingPending) completeListing(next, uri)
                if (next === transferred) requestRefresh(next)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                if (isActive) failure = openingFailure(uri)
            } finally {
                pending?.close()
                if (isActive) loading = false
            }
        }
    }

    private fun completeListing(next: Folder, uri: Uri?) {
        viewModelScope.launch {
            try {
                next.finishTree()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                if (folder === next) failure = openingFailure(uri)
            }
        }
    }

    private suspend fun restorePages(next: Folder, path: String?) {
        restoreTabs(next)
        next.loadRestoredPage(next.ui.tabs.current)
        next.ui.incomingPath = path
        if (next.documentation && path == null) {
            val page = next.read(next.files.getValue("Welcome.md"))
            next.ui.tabs.show(page, Visit.Open)
        }
    }

    private var pendingRefresh: Folder? = null
    private var refreshing: Job? = null

    fun refresh() {
        val current = folder ?: return
        if (current.documentation || loading) return
        requestRefresh(current)
    }

    private fun requestRefresh(current: Folder) {
        pendingRefresh = current
        if (refreshing?.isActive == true) return
        refreshing = viewModelScope.launch {
            while (true) {
                val next = pendingRefresh ?: break
                if (folder !== next) {
                    pendingRefresh = null
                } else if (loading || next.catalog.state() == IndexState.LOADING) {
                    delay(100)
                } else {
                    pendingRefresh = null
                    refreshFolder(next)
                }
            }
        }
    }

    private suspend fun refreshFolder(current: Folder) {
        try {
            current.ui.tasks.flush()
            current.refreshCatalog()
            if (folder === current) current.reloadDocuments()
        } catch (e: CancellationException) {
            throw e
        } catch (_: build.mycelium.datalith.core.VaultException.Indexing) {
            if (folder === current) pendingRefresh = current
            delay(100)
        } catch (_: Exception) {
            if (folder === current) current.ui.notices.add(Notice("Couldn’t refresh this folder.", true))
        }
    }

    fun savePending() {
        val current = folder ?: return
        val draft = current.ui.editing.draft ?: return
        if (draft.canAutosave) viewModelScope.launch { draft.flush(current) }
    }

    private fun Folder.canResume(files: SafProvider?) =
        files != null && provider?.tree == files.tree && writable == files.writable && name == files.name &&
            catalog.state() == IndexState.LOADING

    // Closing a UniFFI handle does not stop the scan. A competing scan waits on its index lock.
    internal fun releaseScan() {
        val current = folder ?: return
        if (loading || current.documentation || current.ui.editing.draft != null || current.ui.tasks.busy) return
        if (current.catalog.state() != IndexState.LOADING) return
        scanning?.close()
        scanning = current.transferScan()
        folder = null
    }

    override fun onCleared() {
        releaseScan()
        folder?.close()
    }
}

@Composable
private fun FolderScreen(picker: FolderPicker) {
    val launcher = rememberLauncherForActivityResult(OpenDocumentTree()) { uri ->
        if (uri != null) {
            val replaced = if (picker.failure != null) picker.selected else null
            picker.open(uri, true)
            if (replaced != null && replaced != uri) picker.recents.forget(replaced)
        }
    }
    val choose = { picker.switcher = false; launcher.launch(null) }
    val folder = picker.folder
    when {
        picker.failure != null || (picker.loading && folder == null) -> OpeningFolder(picker, choose)
        folder == null -> {
            Home(picker, choose)
            IncomingLinkDialog(picker, null)
        }
        else -> key(folder) { Library(folder, picker) }
    }
    if (picker.loading && folder != null) SwitchingFolder(picker)
    if (picker.switcher) VaultSwitcher(picker, choose)
}

@Composable
fun IncomingLinkDialog(picker: FolderPicker, files: FileCommands?) {
    val link = picker.incoming ?: return
    val current = picker.folder
    val dismiss = { picker.incoming = null }
    val window = LocalWindowInfo.current
    var ready by remember(link) { mutableStateOf(false) }
    LaunchedEffect(link) {
        snapshotFlow { window.isWindowFocused }.first { it }
        ready = true
    }
    if (!ready) return
    if (link !is IncomingLink.OpenNote) {
        if (link == IncomingLink.Launch) {
            LaunchedEffect(link) { dismiss() }
            return
        }
        val error = if (link == IncomingLink.UnknownVault) "Open this vault first."
            else "This Datalith link couldn’t be opened."
        AlertDialog(dismiss, text = { Text(error) },
            confirmButton = { TextButton(dismiss) { Text("OK") } })
        return
    }
    val target = picker.recents.all.firstOrNull { it.name == link.vault }?.uri
    if (current?.provider?.tree == target && current?.ui?.tabs?.current?.page?.entry?.path == link.path) {
        LaunchedEffect(link) { dismiss() }
        return
    }
    AlertDialog(dismiss, title = { Text("Open “" + link.path + "”?") },
        text = { Text("A link from another app points to this file in “" + link.vault + "”.") },
        confirmButton = { TextButton({
            dismiss()
            if (files == null) picker.open(target, path = link.path)
            else files.beforeOpeningLink { picker.open(target, path = link.path) }
        }) { Text("Open") } },
        dismissButton = { TextButton(dismiss) { Text("Cancel") } })
}

@Composable
private fun SwitchingFolder(picker: FolderPicker) {
    var progress by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { delay(180); progress = true }
    BackHandler { picker.cancelOpening() }
    Box(Modifier.fillMaxSize().pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
        }
    }) {
        if (progress) LinearProgressIndicator(Modifier.fillMaxWidth().statusBarsPadding())
    }
}
