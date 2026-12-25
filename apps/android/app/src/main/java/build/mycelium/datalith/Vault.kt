package build.mycelium.datalith

import android.content.Context
import androidx.core.content.edit
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import androidx.core.net.toUri
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.MutableStateFlow
import org.json.JSONArray
import java.io.IOException
import java.io.File
import java.security.DigestOutputStream
import java.security.MessageDigest
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import androidx.compose.ui.text.TextRange
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

data class Recent(val tree: Uri, val name: String)

class Vault(private val context: Context, private val scope: CoroutineScope,
    private val providerStep: (String) -> Unit = {}) {
    internal val preferences by lazy { Preferences() }
    private val resolver = context.contentResolver
    private val prefs = context.getSharedPreferences("vaults", Context.MODE_PRIVATE)
    private var folder by mutableStateOf<Folder?>(null)
    private var core: MobileVault? = null
    internal var catalog by mutableStateOf<MobileCatalog?>(null)
        private set
    private var indexing: Job? = null
    private var verification: Job? = null
    internal var foreground by mutableStateOf(true)
        private set
    private val pauseChecks = MutableStateFlow(false)
    private var idle: Job? = null
    internal var childDrag = false
    var touching = false
        set(value) {
            field = value
            if (value) pauseChecks.value = true
        }
    var verifying by mutableStateOf(false)
        private set
    var skipped by mutableStateOf(emptyList<String>())
        private set

    fun interaction() {
        pauseChecks.value = true
        idle?.cancel()
        idle = scope.launch {
            delay(1500)
            if (foreground && !touching) pauseChecks.value = false
        }
    }

    fun pause() {
        cancelRequestedEdit()
        if (naming && editingCreation && !conflict) enterTitle(onBack = true)
        foreground = false
        pauseChecks.value = true
        background()
    }

    private fun verify(index: MobileCatalog, provider: Folder) {
        verification = scope.launch {
            val activity = launch(Dispatchers.IO) {
                pauseChecks.collect { index.setVerificationPaused(it) }
            }
            try {
                provider.scanning {
                    while (isActive) {
                        val progress = withContext(Dispatchers.IO) { index.verificationRemaining() }
                        when (progress.state) {
                            VerificationState.FAILED -> {
                                if (index.cacheBusy()) refreshIndex() else indexState = IndexState.ERROR
                                break
                            }
                            VerificationState.FINISHED -> {
                                skipped = withContext(Dispatchers.IO) { index.skippedFiles() }
                                if (verifying) {
                                    results = null
                                    generation++
                                }
                                break
                            }
                            else -> { verifying = true; delay(200) }
                        }
                    }
                }
            } finally {
                activity.cancel()
                if (catalog === index && isActive) verifying = false
            }
        }
    }

    var indexState by mutableStateOf(IndexState.LOADING)
        private set

    var undoOptions by mutableStateOf(emptyList<UndoOption>())
    var recoveryCopies by mutableStateOf(emptyList<RecoveryCopy>())
    var notice by mutableIntStateOf(0)
    var pending by mutableStateOf(emptyList<String>())
    var saveError by mutableStateOf(false)
    var lostAccess by mutableStateOf<Uri?>(null)
    var removing by mutableStateOf<Recent?>(null)
    private var unavailable by mutableStateOf<String?>(null)
    val canEdit get() = current?.readable == true && !readOnly &&
        folder?.preservesName(current?.path.orEmpty()) != false && current?.path != unavailable && current?.path !in folder?.partial.orEmpty()
    var generation by mutableIntStateOf(0)
    private var recoveryVersion = 0

    private suspend fun recovery(index: MobileCatalog) {
        if (core == null || catalog !== index) return
        val version = ++recoveryVersion
        val writable = !readOnly
        val journals = listOfNotNull(file, creationFile)
        val (undo, copies, links) = withContext(Dispatchers.IO) {
            Triple(if (writable) index.undoOptions() else emptyList(), index.recoveryCopies() + journals.flatMap { it.damaged() },
                if (writable) index.pendingRelocation() else emptyList())
        }
        if (catalog !== index || version != recoveryVersion) return
        undoOptions = undo
        recoveryCopies = copies
        pending = links
    }

    fun acknowledge(paths: List<String>) = perform(leave = false) {
        val index = catalog ?: return@perform
        if (withContext(Dispatchers.IO) { index.acknowledgeRelocation(paths) }) notice++
        recovery(index)
    }

    var cacheWaiting by mutableStateOf(false)
        private set

    private suspend fun scan(index: MobileCatalog, refresh: Boolean): IndexState {
        var retry = refresh
        while (true) {
            try {
                if (retry) index.refresh()
                while (index.state() == IndexState.LOADING) delay(50)
                if (!index.cacheBusy()) return index.state()
            } catch (_: VaultException.CacheBusy) {
                // A scan of the same vault is still finishing in another session.
            }
            withContext(Dispatchers.Main) { cacheWaiting = true }
            delay(250)
            retry = true
        }
    }

    fun refreshIndex() {
        if (name.isEmpty() || indexing?.isActive == true) return
        val session = core
        val identity = activeTree
        val provider = folder
        val previous = catalog
        verification?.cancel()
        verifying = false
        skipped = emptyList()
        results = null
        indexState = IndexState.LOADING
        indexing = scope.launch {
            try {
                val revision = generation
                val (index, state) = withContext(Dispatchers.IO) {
                    if (provider == null || session == null) {
                        val index = previous ?: documentationCatalog()
                        while (index.state() == IndexState.LOADING) delay(50)
                        index to index.state()
                    } else provider.scanning {
                        val index = previous ?: session.openCatalog(identity.toString())
                        withContext(Dispatchers.Main) { if (core === session) catalog = index }
                        index to scan(index, previous != null)
                    }
                }
                catalog = index
                if (session != null) {
                    val tree = withContext(Dispatchers.IO) { index.scanTree() }
                    if (generation == revision && tree != null) entries = tree
                }
                generation++
                indexState = state
                if (provider != null) verify(index, provider)
                recovery(index)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                indexState = IndexState.ERROR
                if (session != null && !hasGrant(identity)) lostAccess = identity
            } finally {
                if (isActive) cacheWaiting = false
            }
        }
    }

    private fun hasGrant(tree: Uri?) = resolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission }

    val activeTree get() = folder?.tree
    var name by mutableStateOf("")
    var current by mutableStateOf<Entry?>(null)
    private var treeEntries by mutableStateOf(emptyList<Entry>())
    private var preparingNames: Job? = null
    internal var nameIndex by mutableStateOf<NameIndex?>(null)
        private set
    var entries: List<Entry>
        get() = treeEntries
        set(value) {
            if (value == treeEntries) return
            treeEntries = value
            preparingNames?.cancel()
            nameIndex?.close()
            nameIndex = null
            if (value.isEmpty()) return
            preparingNames = scope.launch {
                var prepared: NameIndex? = null
                try {
                    withContext(Dispatchers.Default) { prepared = NameIndex(value) }
                    nameIndex = prepared
                    prepared = null
                } finally { prepared?.close() }
            }
        }
    private var content by mutableStateOf("")
    var source: String
        get() = content
        set(value) {
            if (value != content) passage = null
            content = value
        }
    var error by mutableStateOf<String?>(null)
    var failedSave by mutableIntStateOf(0)
    val hasHistory get() = back.isNotEmpty()
    var busy by mutableStateOf(false)
    private var opening by mutableStateOf<Job?>(null)
    internal val previewing get() = opening != null && folder?.confirming == true
    val loadingFolder get() = opening != null && !previewing
    private data class EditRequest(val anchor: Int?, val row: Int, val offset: Int)
    private var requestedEdit by mutableStateOf<EditRequest?>(null)
    internal val waitingToEdit get() = requestedEdit != null
    internal var previewPosition: (() -> Int)? = null
    internal var pendingTap: Job? = null

    internal fun cancelRequestedEdit() {
        pendingTap?.cancel()
        pendingTap = null
        requestedEdit = null
    }

    private fun requestEdit(anchor: Int?) {
        val list = page.list
        requestedEdit = EditRequest(anchor, list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
    }

    fun ambiguous(path: String) = folder?.ambiguous(path) == true

    fun cancelOpening() {
        val job = opening ?: return
        opening = null
        job.cancel()
        prefs.edit { remove("last") }
        close()
        busy = false
    }
    var query by mutableStateOf("")
    var passage by mutableStateOf<RankedHit?>(null)
    var results by mutableStateOf<List<RankedHit>?>(null)
    private var searchVisible by mutableStateOf(false)
    var searching: Boolean
        get() = searchVisible
        set(value) {
            if (value) cancelRequestedEdit()
            searchVisible = value
        }
    internal var searchPosition = androidx.compose.foundation.lazy.LazyListState()
    internal var pendingReturn: String? = null
    internal var passageQuery = ""
    internal var passageId by mutableIntStateOf(0)
    internal var shownId = 0

    fun closeSearch() {
        searching = false
        pendingReturn = null
        passageId++
        passage = null
    }
    internal var editor by mutableStateOf<Editor?>(null)
        private set
    internal var draft by mutableStateOf<Draft?>(null)
        private set
    internal var taskTemplate by mutableStateOf("")
        private set
    internal var taskText by mutableStateOf("")
        private set
    val naming get() = draft?.input == Input.NAME
    val editing get() = draft?.input == Input.NOTE
    val adding get() = draft?.input == Input.ADD
    val composing get() = draft != null
    internal var cell by mutableStateOf<CellInput?>(null)
        private set
    private var definitionOriginal: String? = null
    internal var lastEdit by mutableStateOf<BaseEdit?>(null)
    var conflict by mutableStateOf(false)
    var restoredDraft by mutableStateOf(false)
        private set
    private var file: DraftFile? = null
    private var creationFile: DraftFile? = null
    private var creationJob: Job? = null
    private var pendingNote by mutableStateOf<Draft?>(null)
    val creating get() = pendingNote != null
    val editingCreation get() = creating && draft === pendingNote
    var creationError by mutableStateOf<String?>(null)
        private set
    private var timer: Job? = null
    private var deadline: Long? = null
    private val writing = Mutex()
    private val identity get() = activeTree?.toString() ?: "documentation"
    internal var page by mutableStateOf(Page())
    private fun rememberFile(document: String? = null) {
        prefs.edit {
            putString("last", identity)
            putString("file:$identity", current?.path)
            putString("document:$identity", document)
        }
    }
    fun rememberFolders() {
        prefs.edit { putStringSet("folders:$identity", expanded.toSet()) }
    }
    private var resumePending = false
    var rereading by mutableStateOf(false)
        private set

    fun resume(launchLink: Boolean = false) {
        foreground = true
        if (!touching && idle?.isActive != true) pauseChecks.value = false
        resumePending = busy
        if (busy || lostAccess != null || removing != null) return
        if (editingCreation) return refreshIndex()
        if (name.isNotEmpty()) perform(leave = false) {
            val item = current
            if (item != null && core != null) {
                rereading = true
                try {
                    writing.withLock { reread(item) }
                } finally {
                    rereading = false
                }
            }
            refreshIndex()
        }
        else when (val last = prefs.getString("last", null)) {
            null -> Unit
            "documentation" -> documentation(reopen = true)
            else -> open(last.toUri(), resumeLast = !launchLink, allowEditing = !launchLink)
        }
    }
    // A previous scan may still be loading. Only the displayed document gates input.
    private suspend fun reread(item: Entry) {
        if (item.icon == "image" || item.path == pendingNote?.path) return
        val (latest, document) = try {
            withContext(Dispatchers.IO) { readItem(item) }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            unavailable = item.path
            if (!hasGrant(activeTree)) lostAccess = activeTree
            else error = text(TextKey.CURRENT_UNAVAILABLE)
            return
        }
        unavailable = null
        if (source == latest) return
        prefs.edit { putString("document:$identity", document) }
        val active = draft
        if (active == null) source = latest
        else if (active.taskSheet && active.value == active.expected &&
            taskText == taskDescription(active.expected, requireNotNull(active.line))) {
            // The original line may now refer to a different task.
            endInput()
            source = latest
        } else if (editing && editor != null && active.value == active.expected) {
            val caret = editor?.field?.selection?.start ?: 0
            file?.clear()
            source = latest
            draft = active.copy(expected = latest, value = latest)
            startEditor(latest, caret)
        } else {
            checkpoint(active)
            conflict = true
        }
    }

    var deleted by mutableStateOf<Entry?>(null)
    var lastRevealed: String? = null
    internal var themes by mutableStateOf(false)
    private var settingsVisible by mutableStateOf(false)
    internal var settings: Boolean
        get() = settingsVisible
        set(value) {
            if (value) cancelRequestedEdit()
            settingsVisible = value
        }
    internal var copiedLink by mutableIntStateOf(0)
    private var drawerVisible by mutableStateOf(false)
    var showFiles: Boolean
        get() = drawerVisible
        set(value) {
            if (value) cancelRequestedEdit()
            drawerVisible = value
        }
    val expanded = mutableStateListOf<String>()
    internal val back = mutableStateListOf<Visit>()
    internal val forward = mutableStateListOf<Visit>()
    val readOnly get() = folder?.writable != true
    var recents by mutableStateOf(context.recentVaults())

    private fun update(items: List<Recent>) {
        recents = items
        val trees = JSONArray(items.map { listOf(it.tree.toString(), it.name) })
        prefs.edit { putString("trees", trees.toString()) }
    }

    internal suspend fun offline(tree: Uri) = withContext(Dispatchers.IO) {
        val migration = runCatching { DraftFile.migrate(context) }
        val journals = listOf(DraftFile(context, tree), DraftFile(context, tree, creation = true))
        val drafts = journals.map { runCatching { it.read() } }
        val backups = runCatching {
            try {
                privateRecoveryCopies(tree.toString())
            } catch (_: VaultException.Unavailable) {
                // A concurrent catalog operation can briefly hold the recovery lock.
                delay(100)
                privateRecoveryCopies(tree.toString())
            }
        }
        val damaged = runCatching {
            journals.zip(drafts).flatMap { (journal, draft) -> journal.damaged(includeCurrent = draft.isFailure) }
        }
        Offline(tree, drafts.mapNotNull { it.getOrNull() }, backups.getOrDefault(emptyList()) + damaged.getOrDefault(emptyList()),
            migration.isFailure || damaged.isFailure || backups.isFailure)
    }

    fun remove(item: Recent) = perform(leave = false) {
        if (item.tree == activeTree) {
            if (composing || conflict) return@perform
            creationJob?.join()
            prefs.edit { remove("last") }
            close()
        }
        val data = offline(item.tree)
        if (data.failed || data.draft != null || data.copies.isNotEmpty()) removing = item
        else forget(item)
    }

    fun forget(item: Recent) {
        removing = null
        if (item.tree == activeTree) return
        update(recents - item)
        prefs.edit { remove("document:${item.tree}") }
        if (prefs.getString("last", null) == item.tree.toString()) prefs.edit { remove("last") }
        val grant = resolver.persistedUriPermissions.firstOrNull { it.uri == item.tree } ?: return
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
            (if (grant.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0)
        resolver.releasePersistableUriPermission(item.tree, flags)
    }

    private fun perform(leave: Boolean = true, switching: Boolean = false, action: suspend () -> Unit) {
        if (switching && previewing) cancelOpening()
        if (leave) cancelRequestedEdit()
        if (busy) return
        if (leave && conflict) return
        if (leave && naming && editingCreation) enterTitle(onBack = true)
        if (leave && composing && !editing) return
        busy = true
        scope.launch {
            try {
                if (leave && editing) {
                    if (editingCreation) {
                        source = requireNotNull(draft).value
                        if (creationJob?.isActive != true) publishNote(reopening = true)
                    }
                    else if (!flush()) return@launch
                    endInput()
                }
                action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: VaultException) {
                error = text(when (e) {
                    is VaultException.Conflict -> TextKey.CONFLICT
                    is VaultException.UnlistedChildren -> TextKey.UNLISTED_CHILDREN
                    is VaultException.CannotRestore -> TextKey.CANNOT_RESTORE
                    is VaultException.ReadOnly -> TextKey.READ_ONLY
                    is VaultException.Indexing, is VaultException.CacheBusy -> TextKey.STILL_LOADING
                    else -> TextKey.UNAVAILABLE
                })
            } catch (e: Exception) {
                error = e.localizedMessage ?: text(TextKey.UNAVAILABLE)
            } finally {
                if (opening === coroutineContext.job) opening = null
                if (isActive) {
                    busy = false
                    if (resumePending && foreground && name.isNotEmpty()) resume()
                }
            }
        }
    }

    fun homeKeepingDraft() = perform(leave = false) {
        writing.withLock {
            val active = draft ?: return@withLock
            requireNotNull(if (editingCreation) creationFile else file).write(active)
            prefs.edit { remove("last") }
            close()
        }
    }

    fun home() = perform(switching = true) {
        creationJob?.join()
        prefs.edit { remove("last") }
        close()
    }

    fun close() {
        cancelRequestedEdit()
        timer?.cancel()
        deadline = null
        creationJob?.cancel()
        creationJob = null
        creationFile = null
        pendingNote = null
        creationError = null
        file = null
        draft = null
        taskTemplate = ""
        taskText = ""
        restoredDraft = false
        cell = null
        conflict = false
        editor = null
        definitionOriginal = null
        lastEdit = null
        page = Page()
        lastRevealed = null
        generation++
        undoOptions = emptyList()
        recoveryCopies = emptyList()
        pending = emptyList()
        lostAccess = null
        unavailable = null
        saveError = false
        results = null
        indexing?.cancel()
        cacheWaiting = false
        verification?.cancel()
        idle?.cancel()
        pauseChecks.value = !foreground
        touching = false
        verifying = false
        skipped = emptyList()
        catalog?.close()
        catalog = null
        core?.close()
        core = null
        folder = null
        name = ""
        settings = false
        themes = false
        entries = emptyList()
        source = ""
        current = null
        expanded.clear()
        back.clear()
        forward.clear()
        showFiles = false
        deleted = null
        closeSearch()
        searchPosition = androidx.compose.foundation.lazy.LazyListState()
        query = ""
        passage = null
    }

    fun reconnect(chosen: Uri) {
        val original = lostAccess ?: return
        if (!sameTree(original, chosen)) return
        open(original)
    }

    fun open(tree: Uri, link: String? = null, resumeLast: Boolean = false, allowEditing: Boolean = true) = perform(
        leave = !composing || tree != activeTree, switching = true,
    ) {
        if (composing && tree == activeTree) {
            withContext(Dispatchers.IO) {
                resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            }
            lostAccess = null
            current?.let { writing.withLock { reread(it) } }
            if (canEdit) background()
            return@perform
        }
        opening = currentCoroutineContext().job
        var pendingSession: MobileVault? = null
        var previewPage: Page? = null
        val (newFolder, session, loaded) = try {
            withContext(Dispatchers.IO) {
                try {
                    resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                } catch (_: SecurityException) {
                    resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                ensureActive()
                DraftFile.migrate(context)
                var value = Folder(context, tree, providerStep)
                ensureActive()
                if (resumeLast && link == null && name.isEmpty()) {
                    val path = prefs.getString("file:$tree", null)
                    val saved = prefs.getString("document:$tree", null)
                    if (path != null && saved != null && canResume(tree)) {
                        val entry = note(path)
                        val content = value.reopen(path, saved, listed = false)
                        if (content != null && entry.icon == "note") {
                            previewPage = withContext(Dispatchers.Main) { showEarly(value, entry, content, saved) }
                                ?: return@withContext null
                            value = Folder(context, tree, providerStep)
                        }
                    }
                }
                val opened = MobileVault(value, !value.writable)
                pendingSession = opened
                Triple(value, opened, opened.entries())
            }
        } catch (e: Exception) {
            pendingSession?.close()
            currentCoroutineContext().ensureActive()
            if (e is CancellationException) throw e
            if (!hasGrant(tree) || recents.any { it.tree == tree }) lostAccess = tree
            else error = text(TextKey.UNAVAILABLE)
            return@perform
        } ?: return@perform
        if (link != null && loaded.none { it.openable && it.path == link }) {
            session.close()
            error = text(TextKey.INVALID_DATALITH_LINK)
            return@perform
        }
        attach(newFolder, session)
        entries = loaded
        update(listOf(Recent(tree, name)) + recents.filterNot { it.tree == tree })
        showFiles = true
        try {
            restore(null, link = link, previewPage = previewPage, allowEditing = allowEditing)
        } finally {
            if (currentCoroutineContext().isActive) refreshIndex()
        }
    }

    private fun attach(provider: Folder, session: MobileVault) {
        close()
        core = session
        folder = provider
        name = provider.name
        file = DraftFile(context, provider.tree)
        creationFile = DraftFile(context, provider.tree, creation = true)
    }

    private fun canResume(tree: Uri) = !DraftFile.pending(context, tree) && ShareJournal.pendingIds(context).isEmpty() &&
        resolver.persistedUriPermissions.any { it.uri == tree && it.isReadPermission && it.isWritePermission }

    // The catalog exposes the tree as soon as its provider walk finishes, before
    // indexing note bodies. Keep the same page and reader throughout that walk.
    // If confirmation fails, pass the reader position to ordinary recovery, never the edit.
    private suspend fun showEarly(provider: Folder, entry: Entry, content: String, saved: String): Page? {
        val tree = provider.tree
        provider.confirming = true
        attach(provider, MobileVault(provider, !provider.writable))
        try {
            expanded.addAll(prefs.getStringSet("folders:$identity", emptySet()).orEmpty())
            current = entry
            source = content
            reveal(entry)
            if (documentMode(preferences.opening.mode, entry.path, readOnly, false) == OpeningMode.EDITING) {
                requestEdit(null)
            }
            refreshIndex()
            var listed: List<Entry>? = null
            while (indexState == IndexState.LOADING && listed == null) {
                val index = catalog
                if (index != null) listed = withContext(Dispatchers.IO) { index.scanTree() }
                if (listed == null) delay(25)
            }
            val loaded = listed ?: entries
            if (entry !in loaded) return page
            val confirmed = withContext(Dispatchers.IO) {
                canResume(tree) && provider.reopen(entry.path, saved, listed = true) == content
            }
            if (!confirmed) return page
            entries = loaded
            update(listOf(Recent(tree, name)) + recents.filterNot { it.tree == tree })
            val request = requestedEdit
            requestedEdit = null
            provider.confirming = false
            opening = null
            if (request != null && canEdit && foreground && !settings && !showFiles && !searching) {
                val list = page.list
                val unchanged = request.row == list.firstVisibleItemIndex && request.offset == list.firstVisibleItemScrollOffset
                edit(if (unchanged) request.anchor ?: 0 else previewPosition?.invoke() ?: 0)
            }
            return null
        } finally {
            if (provider.confirming && folder === provider) close()
        }
    }

    fun documentation(reopen: Boolean = false, link: String? = null) = perform(switching = true) {
        val (note, tree) = withContext(Dispatchers.IO) {
            openDocumentation() to fileTree(documentationPaths(), emptyList())
        }
        close()
        entries = tree
        name = note.vault
        refreshIndex()
        restore("Welcome.md", reopen, link)
    }

    internal fun openLink(request: LinkRequest) {
        if (busy || creating || composing && (editor == null || !editing) || conflict || saveError ||
            lostAccess != null || removing != null) {
            error = text(TextKey.FINISH_EDITING_FIRST)
            return
        }
        val tree = request.recent?.tree
        if (tree != null && (request.recent !in recents || !hasGrant(tree))) {
            error = text(TextKey.UNKNOWN_VAULT)
            return
        }
        if (tree != null && !composing && DraftFile.pending(context, tree)) {
            open(tree, request.path)
            return
        }
        if (name.isNotEmpty() && tree == activeTree) {
            val entry = entries.firstOrNull { it.path == request.path && it.openable }
            if (entry == null) error = text(TextKey.INVALID_DATALITH_LINK)
            else perform {
                display(entry, 0, allowEditing = false)
                settings = false
                closeSearch()
            }
        } else if (tree == null) documentation(link = request.path)
        else open(tree, request.path)
    }

    private suspend fun restore(default: String?, reopen: Boolean = true, link: String? = null,
        previewPage: Page? = null, allowEditing: Boolean = true) {
        expanded.addAll(prefs.getStringSet("folders:$identity", emptySet()).orEmpty())
        suspend fun recover(journal: DraftFile?): Draft? {
            if (journal == null) return null
            return try {
                withContext(Dispatchers.IO) { journal.read() }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                try {
                    withContext(Dispatchers.IO) { journal.quarantine() }
                } catch (failure: IOException) {
                    close()
                    throw failure
                }
                error = text(TextKey.DAMAGED_DRAFT)
                null
            }
        }
        val saved = recover(file)
        val next = creationFile
        val vaultId = identity
        withContext(Dispatchers.IO) { prefs.edit(commit = true) { putString("last", vaultId) } }
        val pending = recover(next)
        if (link != null && saved == null && pending == null) {
            val entry = entries.firstOrNull { it.path == link && it.openable }
            if (entry == null) error = text(TextKey.INVALID_DATALITH_LINK)
            else display(entry, 0, allowEditing = false)
            return
        }
        if (link != null) error = text(TextKey.FINISH_EDITING_FIRST)
        val path = saved?.path ?: if (reopen) prefs.getString("file:$identity", default) else default
        if (pending != null) {
            pendingNote = pending
            // The last-viewed path may still name the previous document after a kill.
            val show = saved == null
            if (show) openCreation(pending)
            if (next?.restored == true || readOnly) {
                if (show) { restoredDraft = true; conflict = true }
                else creationError = text(TextKey.RESTORED_DRAFT) + "\n" + pending.path
            } else if (link == null && pending.input == Input.NOTE) publishNote(reopening = true)
            else if (!show) creationError = text(TextKey.UNAVAILABLE) + "\n" + pending.path
            if (show) return
        }
        if (path == null) return
        val entry = entries.find { it.openable && it.path == path }
        if (saved == null) {
            if (entry != null) {
                if (previewPage != null) page = previewPage
                display(entry, 0, allowEditing = allowEditing && previewPage == null)
            }
            return
        }
        val latest = withContext(Dispatchers.IO) { runCatching { read(path) }.getOrNull() }
        current = entry ?: fileTree(listOf(path), emptyList()).first { it.path == path }
        source = latest ?: saved.expected
        rememberFile()
        showFiles = false
        reveal(requireNotNull(current))
        if (saved.input == Input.CELL) {
            draft = saved
            return
        }
        val value = withContext(Dispatchers.Default) { runCatching { saved.document() }.getOrNull() }
        if (value != null && saved.input != Input.NAME && latest == value && value != saved.expected) {
            file?.clear()
            return
        }
        // Old task journals contain just one raw line. Reconstruct only against their own snapshot.
        val restored = when {
            saved.input == Input.ADD && saved.queued.isNotEmpty() && latest != null &&
                latest == addTask(saved.expected, saved.queued.first()) ->
                saved.copy(expected = latest, queued = saved.queued.drop(1))
            saved.input == Input.TASK && value != null && saved.line != null && taskDescription(value, saved.line) != null ->
                saved.copy(input = Input.NOTE, value = value)
            saved.input == Input.NOTE && latest != null && latest == saved.saving ->
                saved.copy(expected = latest, saving = null)
            else -> saved
        }
        draft = restored
        if (restored.taskSheet) startTask(restored)
        else if (restored.input == Input.NOTE || restored.input == Input.NAME) startEditor(restored.value, restored.value.length)
        restoredDraft = file?.restored == true
        if (restoredDraft || value == null || latest != restored.expected || readOnly ||
            restored.input == Input.TASK || restored.input == Input.CHANGE) {
            conflict = true
        } else if (link == null) {
            if (restored.queued.isNotEmpty()) drainTasks {}
            else if (editing) background()
        }
    }

    private fun readItem(item: Entry): Pair<String, String?> {
        if (item.icon == "image") return "" to null
        val content = read(item.path)
        return content to if (item.icon == "note") folder?.identity(item.path, content) else null
    }

    private fun read(path: String): String {
        folder?.requireComplete(path)
        return core?.readText(path) ?: documentationFile(path) ?: throw IOException(text(TextKey.UNAVAILABLE))
    }

    private suspend fun <T> guarded(index: MobileCatalog, operation: () -> T): T {
        while (true) {
            try {
                return withContext(Dispatchers.IO) { operation() }
            } catch (_: VaultException.CacheBusy) {
                if (index !== catalog) throw CancellationException()
                cacheWaiting = true
                refreshIndex()
                indexing?.join()
                if (index !== catalog) throw CancellationException()
                if (indexState == IndexState.ERROR) throw VaultException.Unavailable()
            }
        }
    }

    suspend fun search(query: String): List<RankedHit> = withContext(Dispatchers.Main) {
        val index = catalog ?: return@withContext emptyList()
        guarded(index) { index.search(query) }
    }

    fun openResult(entry: Entry, hit: RankedHit?, wide: Boolean) = perform {
        val token = passageId
        val term = query
        if (!wide) searching = false
        display(entry, 0)
        if (token == passageId && current == entry) {
            passageId++
            passageQuery = term
            passage = hit
            if (hit != null) page.tasks.reset()
        }
    }

    fun follow(target: String) = perform {
        val path = withContext(Dispatchers.Default) {
            linkPath(entries.filter { it.openable }.map { it.path }, current?.path.orEmpty(), target)
        }
        entries.find { it.path == path }?.let { display(it, 0) } ?: run { error = text(TextKey.UNAVAILABLE) }
    }

    fun previous() { back.lastOrNull()?.let { select(it.entry, -1) } }
    fun next() { forward.lastOrNull()?.let { select(it.entry, 1) } }

    fun select(entry: Entry, travel: Int = 0) = perform { display(entry, travel) }

    private suspend fun display(entry: Entry, travel: Int, allowEditing: Boolean = true) {
        if (ambiguous(entry.path)) {
            error = text(TextKey.OCCUPIED_PATH) + entry.path
            return
        }
        if (!entry.openable || folder?.partial?.contains(entry.path) == true) {
            error = text(if (entry.openable) TextKey.DOWNLOADING else TextKey.UNSUPPORTED)
            return
        }
        val pending = pendingNote?.takeIf { it.path == entry.path && it.input == Input.NOTE && !conflict }
        val (content, document) = if (pending != null) pending.value to null
            else withContext(Dispatchers.IO) { readItem(entry) }
        unavailable = null
        current?.takeIf { it != entry || travel != 0 }?.let {
            if (travel == 0) {
                back.add(Visit(it, page)); page = Page()
                forward.clear()
            } else {
                val from = if (travel < 0) back else forward
                val to = if (travel < 0) forward else back
                to.add(Visit(it, page))
                repeat(kotlin.math.abs(travel) - 1) { to.add(from.removeAt(from.lastIndex)) }
                page = from.removeAt(from.lastIndex).page
            }
        }
        passage = null
        source = content
        current = entry
        if (entry.readable && !readOnly && folder?.preservesName(entry.path) == false) {
            error = text(TextKey.READ_ONLY) + "\n" + text(TextKey.RENAME) + " · " + entry.path
        }
        lastEdit = null
        reveal(entry)
        rememberFolders()
        rememberFile(document)
        showFiles = false
        if (allowEditing && canEdit && !composing &&
            documentMode(preferences.opening.mode, entry.path, readOnly, false) == OpeningMode.EDITING) {
            edit(0)
        }
    }

    private fun reveal(entry: Entry) {
        var parent = entry.parent
        while (parent.isNotEmpty()) {
            if (parent !in expanded) expanded.add(parent)
            parent = parent.substringBeforeLast('/', "")
        }
    }

    fun beginEditing(anchor: Int) {
        if (!canEdit || composing) return
        if (previewing) {
            requestEdit(anchor)
            return
        }
        if (busy) return
        val item = current ?: return
        if (pendingNote?.path == item.path || folder?.local == true) edit(anchor)
        else perform(leave = false) {
            reread(item)
            if (canEdit) edit(anchor)
        }
    }

    private fun edit(anchor: Int) {
        val path = current?.path ?: return
        val active = pendingNote?.takeIf { it.path == path && it.input == Input.NOTE } ?: Draft(path, source, source, Input.NOTE)
        draft = active
        startEditor(active.value, anchor)
    }

    private fun startEditor(value: String, anchor: Int) {
        definitionOriginal = source.takeIf { current?.icon == "base" }
        lateinit var bound: Editor
        val selection = if (naming) TextRange(0, value.length) else TextRange(anchor.coerceIn(0, value.length))
        bound = Editor(value, selection, current?.icon == "note") {
            if (editor === bound) changeInput(it)
        }
        editor = bound
    }

    private fun unclaimedDraft(): Boolean {
        if (draft != null || file?.pending != true && (creating || creationFile?.pending != true)) return false
        error = text(TextKey.FINISH_EDITING_FIRST)
        return true
    }

    fun beginTask(line: ULong? = null) {
        if (busy || composing || !canEdit || unclaimedDraft()) return
        val path = current?.path ?: return
        draft = if (line == null) Draft(path, source, "", Input.ADD)
            else Draft(path, source, source, Input.NOTE, line).also(::startTask)
    }

    private fun startTask(active: Draft) {
        val description = taskDescription(active.value, requireNotNull(active.line))
        taskTemplate = if (description == null) active.expected else active.value
        taskText = description.orEmpty()
    }

    internal fun changeTask(template: String?, description: String) {
        val active = draft ?: return
        if (!active.taskSheet || conflict || busy) return
        // A blank field is transient. Even a process kill must leave the parent and its children together.
        val singleLine = description.replace("\r\n", " ").replace('\r', ' ').replace('\n', ' ')
        val next = template?.let {
            if (singleLine.isBlank()) it else setTaskDescription(it, requireNotNull(active.line), singleLine)
        }
        if (next == null) {
            error = text(TextKey.TASK_EDIT_FAILED)
            return
        }
        taskTemplate = template
        taskText = singleLine
        updateDraft(active, next)
    }

    fun beginSubtask(source: String, line: ULong) = perform {
        if (!canEdit || this.source != source || current?.path == pendingNote?.path) return@perform
        val path = current?.path ?: return@perform
        draft = Draft(path, source, "", Input.SUBTASK, line, java.time.LocalDate.now().toString())
    }

    fun changeInput(value: String) {
        val active = draft ?: return
        if (active.taskSheet) changeTask(taskTemplate, value) else updateDraft(active, value)
    }

    private fun updateDraft(active: Draft, value: String) {
        if (value == active.value) return
        interaction()
        val next = active.copy(value = value)
        updateNote(next, editingCreation)
        checkpoint(next)
        if (editingCreation) return
        if (next.input == Input.NOTE && !conflict) {
            val now = SystemClock.elapsedRealtime()
            val due = deadline ?: (now + 2000).also { deadline = it }
            timer?.cancel()
            timer = scope.launch {
                delay(minOf(300L, due - now))
                background()
            }
        }
    }

    private fun updateNote(next: Draft, creation: Boolean) {
        if (!creation || editingCreation) draft = next
        if (creation) pendingNote = next
    }

    private fun checkpoint(next: Draft) {
        try {
            requireNotNull(if (next === pendingNote) creationFile else file).write(next)
        } catch (_: IOException) {
            failedSave++
            error = text(TextKey.UNAVAILABLE)
        }
    }

    fun background() {
        if (editing && !editingCreation && !conflict) scope.launch { flush(drain = false) }
    }

    private suspend fun flush(drain: Boolean = true, creation: Boolean = false): Boolean = writing.withLock {
        if (!creation) {
            timer?.cancel()
            deadline = null
        }
        while (true) {
            val active = (if (creation) pendingNote else draft) ?: break
            if (!creation && (editingCreation || active.input != Input.NOTE || conflict)) return false
            if (active.value == active.expected) {
                if (creation) {
                    creationFile?.clear()
                    if (editingCreation) source = active.value
                    pendingNote = null
                    break
                }
                saveError = false
                try {
                    file?.clear()
                } catch (_: IOException) {
                    error = text(TextKey.UNAVAILABLE)
                    return false
                }
                break
            }
            // The journal already holds this value. A keystroke during the write must retain it too.
            updateNote(active.copy(saving = active.value), creation)
            if (!write(active, active.value, creation)) return false
            // A newer change already has its own timer. Only navigation has to drain it.
            if (!drain && draft?.value != active.value) break
        }
        true
    }

    private suspend fun write(active: Draft, value: String, creation: Boolean = false): Boolean {
        val target = core ?: return false
        if (!creation) check(active.path == current?.path && active.expected == source)
        try {
            val original = if (creation) null else definitionOriginal
            val provider = folder
            val remember = current?.let { it.icon == "note" && it.path == active.path } == true
            val (change, document) = withContext(Dispatchers.IO) {
                val undo = if (original != null && value != original && validateBase(value) == null) {
                    target.editBase(active.path, original, value)
                } else null
                target.save(active.path, active.expected, value)
                undo to if (remember) provider?.identity(active.path, value) else null
            }
            if (core === target && remember && current?.path == active.path) {
                prefs.edit { putString("document:$identity", document) }
            }
            if (core === target && original != null) lastEdit = change
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (creation) throw e
            if (core !== target) return false
            failedSave++
            val missing = withContext(Dispatchers.IO) {
                runCatching { target.entries().none { it.path == active.path } }.getOrDefault(false)
            }
            if (e is VaultException.Conflict || missing) conflict = true
            else {
                if (!hasGrant(activeTree)) lostAccess = activeTree
                saveError = true
            }
            return false
        }
        if (core !== target) return false
        if (!creation) {
            source = value
            saveError = false
        }
        generation++
        if (active.input == Input.NOTE) {
            val latest = requireNotNull(if (creation) pendingNote else draft)
            val next = latest.copy(expected = value, saving = null)
            updateNote(next, creation)
            if (value != latest.value) checkpoint(next)
        }
        settle()
        return true
    }

    internal fun beginCell(page: BaseRows, row: BaseRecord, column: Int) = perform(leave = false) {
        if (composing || !canEdit || !row.cells[column].editable) {
            error = text(TextKey.READ_ONLY_CELL)
            return@perform
        }
        val expected = withContext(Dispatchers.IO) { read(row.path) }
        if (page.request.state() != BaseState.READY) return@perform
        val input = CellInput(page, row.index, column, row.cells[column].raw, page.info.columns[column].label)
        draft = Draft(row.path, expected, input.initial, Input.CELL, property = input.label)
        cell = input
    }

    internal fun submitCell() = perform(leave = false) {
        val input = cell ?: return@perform
        val active = draft ?: return@perform
        if (active.value == input.initial) {
            endInput()
            return@perform
        }
        if (input.issue(active.value) != null || !canEdit || conflict) return@perform
        try {
            val edit = withContext(Dispatchers.IO) {
                input.page.request.editCell(input.row, input.column.toUInt(), active.expected, active.value)
            }
            check(edit.path() == active.path && edit.original() == active.expected)
            saveBaseChange(edit)
        } catch (_: VaultException.Conflict) {
            // Preparation failed before a complete note could be made.
            saveError = true
        }
    }

    private suspend fun saveBaseChange(edit: BaseEdit) {
        val prepared = Draft(edit.path(), edit.original(), edit.source(), Input.CHANGE)
        draft = prepared
        checkpoint(prepared)
        try {
            withContext(Dispatchers.IO) { edit.save() }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failedSave++
            conflict = true
            return
        }
        if (prepared.value != prepared.expected || edit.relocation() != null) lastEdit = edit
        endInput()
        generation++
        settle()
    }

    internal fun moveCard(page: BaseRows, row: BaseRecord, target: Int) = perform {
        if (!canEdit || page.request.state() != BaseState.READY) return@perform
        val edit = withContext(Dispatchers.IO) {
            val original = read(row.path)
            page.request.moveCard(row.index, target.toUInt(), original).also {
                check(it.path() == row.path && it.original() == original)
            }
        }
        val folder = page.request.boardColumn(target.toUInt())?.folder
        if (folder == null) saveBaseChange(edit)
        else relocateCard(edit, undo = false, folder = folder)
    }

    private suspend fun relocateCard(edit: BaseEdit, undo: Boolean, folder: String? = null) {
        val from = edit.path()
        val path = mutateIndexed(folder?.let { moveTarget(from, it) }) {
            if (undo) edit.undo() else edit.save()
            edit.path()
        }
        lastEdit = if (undo) null else edit
        applyRelocation(from, path, requireNotNull(edit.relocation()).failed)
    }

    internal fun createCard(page: BaseRows, column: Int) = perform {
        if (!canEdit || page.request.state() != BaseState.READY) return@perform
        mutateIndexed { page.request.createCard(column.toUInt()) }
        lastEdit = null
    }

    internal fun undoBaseChange() = perform {
        val edit = lastEdit ?: return@perform
        if (edit.relocation() != null) return@perform relocateCard(edit, undo = true)
        withContext(Dispatchers.IO) { edit.undo() }
        if (edit.path() == current?.path) source = edit.original()
        lastEdit = null
        generation++
        settle()
    }

    fun finishEditing() = perform { }

    fun flushDrawer(open: () -> Unit) {
        if (naming && editingCreation) enterTitle(onBack = true)
        if (editingCreation || previewing) open()
        else perform(leave = false) { if (!composing || editing && flush()) open() }
    }

    fun endInput() {
        timer?.cancel()
        deadline = null
        try {
            if (!editingCreation) file?.clear()
            else if (conflict) {
                creationFile?.clear()
                pendingNote = null
            }
        } catch (_: IOException) {
            error = text(TextKey.UNAVAILABLE)
        }
        saveError = false
        draft = null
        taskTemplate = ""
        taskText = ""
        restoredDraft = false
        cell = null
        editor = null
        definitionOriginal = null
        conflict = false
    }

    fun enterTitle(onBack: Boolean = false, fromKeyboard: Boolean = false) {
        val name = draft?.takeIf { it.input == Input.NAME }?.value ?: return
        val item = current ?: return
        if (conflict || busy) return
        val invalid = invalidNameText(name).takeIf { name.isNotBlank() }
        if (invalid != null && !onBack && !(fromKeyboard && editingCreation)) {
            error = invalid
            return
        }
        val leaf = childName(TextKey.NEW_NOTE, name)
        val target = if (leaf == null || name.trim() == item.title) item.path else moveTarget(leaf, item.parent)
        if (!editingCreation) {
            // A title from the old editor already has a file.
            if (target != item.path) relocate(item, name.trim())
            else { endInput(); edit(0) }
            return
        }
        val editor = requireNotNull(editor)
        editor.titleWarning.value = invalid
        val next = Draft(target, "", draft?.body.orEmpty(), Input.NOTE)
        if (!fromKeyboard) editor.field.edit { replace(0, length, next.value) }
        scope.launch { yield(); editor.field.undoState.clearHistory() }
        confirmCreation(next, item.path.takeUnless { it == target })
    }

    private fun confirmCreation(next: Draft, fallback: String? = null, occupied: Set<String> = emptySet()) {
        updateNote(next, creation = true)
        current = note(next.path)
        checkpoint(next)
        rememberFile()
        publishNote(fallback = fallback, occupied = occupied)
    }

    private fun note(path: String) = fileTree(listOf(path), emptyList()).first { it.path == path }

    private fun openCreation(active: Draft) {
        current = note(active.path)
        source = active.body.orEmpty()
        draft = active
        showFiles = false
        reveal(requireNotNull(current))
        rememberFile()
        startEditor(active.value, active.value.length)
    }

    fun recoverCreation() = perform {
        val active = pendingNote ?: return@perform
        creationError = null
        openCreation(active)
        if (readOnly || creationFile?.restored == true) conflict = true
        else if (editing) publishNote(reopening = true)
    }

    private fun publishNote(reopening: Boolean = false, fallback: String? = null, occupied: Set<String> = emptySet()) {
        val session = requireNotNull(core)
        val initial = requireNotNull(pendingNote)
        val path = initial.path
        creationJob = scope.launch {
            var created = false
            try {
                val entry = note(path)
                val existing = reopening && entries.any { it.path == path }
                val saved = withContext(Dispatchers.IO) {
                    if (existing) {
                        created = true
                        session.readText(path).also {
                            if (it != initial.expected && it != initial.saving && it != initial.value) throw VaultException.Conflict()
                        }
                    } else {
                        providerStep("before-create")
                        check(session.createItem(entry.parent, TextKey.NEW_NOTE, path.substringAfterLast('/')) == path)
                        created = true
                        providerStep("note-created")
                        ""
                    }
                }
                if (core !== session) return@launch
                if (current?.path == path && pendingNote?.value == saved) {
                    val document = withContext(Dispatchers.IO) { folder?.identity(path, saved) }
                    if (core !== session) return@launch
                    if (current?.path == path) prefs.edit { putString("document:$identity", document) }
                }
                if (entries.none { it.path == path }) entries = entries + entry
                generation++
                updateNote(requireNotNull(pendingNote).copy(expected = saved, saving = null), creation = true)
                flush(creation = true)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (core !== session) return@launch
                val latest = pendingNote ?: return@launch
                if (created && entries.none { it.path == path }) entries = entries + note(path)
                val message = if (e is VaultException.Conflict) text(TextKey.OCCUPIED_PATH) + path
                    else text(TextKey.SAVE_FAILED) + "\n" + path
                val attached = editingCreation
                if (e !is VaultException.Conflict) {
                    if (attached) editor?.titleWarning?.value = message else creationError = message
                    return@launch
                }
                if (attached && !created) {
                    editor?.titleWarning?.value = message
                    val parent = note(path).parent
                    if (occupied.size >= 3) return@launch
                    val taken = occupied + path.substringAfterLast('/')
                    val next = fallback ?: moveTarget(freeName(parent, TextKey.NEW_NOTE, text(TextKey.NEW_NOTE), taken) + ".md", parent)
                    confirmCreation(latest.copy(path = next), occupied = taken)
                    return@launch
                }
                if (!created) {
                    val parent = note(path).parent
                    val fallback = freeName(parent, TextKey.NEW_NOTE, text(TextKey.NEW_NOTE))
                    val retry = Draft(moveTarget("$fallback.md", parent), "", note(path).title, Input.NAME, body = latest.value)
                    pendingNote = retry
                    checkpoint(retry)
                }
                if (attached) {
                    conflict = true
                    error = message
                } else creationError = message
            }
        }
    }

    fun submitTask(saved: () -> Unit) {
        val active = draft ?: return
        if (!canEdit || conflict || saveError || active.input !in listOf(Input.ADD, Input.SUBTASK)) return
        if (active.value.any { it == '\n' || it == '\r' }) {
            error = text(TextKey.UNAVAILABLE)
            return
        }
        if (active.input == Input.SUBTASK) {
            if (active.value.isBlank()) return
            perform(leave = false) {
                val value = withContext(Dispatchers.Default) { active.document() }
                if (value == active.expected || write(active, value)) {
                    endInput()
                    saved()
                }
            }
            return
        }
        if (active.value.isNotBlank()) {
            val next = active.copy(value = "", queued = active.queued + active.value)
            draft = next
            checkpoint(next)
        }
        // A running drain picks up returns submitted while the provider was suspended.
        perform(leave = false) { drainTasks(saved) }
    }

    private suspend fun drainTasks(saved: () -> Unit) {
        while (true) {
            val active = draft ?: return
            val line = active.queued.firstOrNull() ?: return
            val value = withContext(Dispatchers.Default) { addTask(active.expected, line) }
            if (!write(active, value)) return
            val latest = requireNotNull(draft)
            val next = latest.copy(expected = value, queued = latest.queued.drop(1))
            draft = next
            if (next.queued.isEmpty() && next.value.isEmpty()) file?.clear() else checkpoint(next)
            saved()
        }
    }

    fun save(value: String, onSaved: () -> Unit = {}) = transform(source, { value }, onSaved)

    fun transform(expected: String, edit: (String) -> String?, onSaved: () -> Unit = {}) = perform(leave = draft?.taskSheet == true) {
        if (source != expected || !canEdit || current?.path == pendingNote?.path) return@perform
        val item = current ?: return@perform
        if (draft != null && !naming) return@perform
        if (naming) endInput()
        val value = withContext(Dispatchers.Default) { edit(expected) }
        if (value == null) {
            error = text(TextKey.TASK_EDIT_FAILED)
            return@perform
        }
        val active = Draft(item.path, source, value, Input.CHANGE)
        draft = active
        checkpoint(active)
        if (write(active, value)) {
            endInput()
            onSaved()
        } else conflict = true
    }

    fun discardConflict() = perform(leave = false) {
        endInput()
        current?.let { writing.withLock { reread(it) } }
        refreshIndex()
    }

    fun resolveConflict(keep: Boolean) = perform(leave = false) {
        val active = draft ?: return@perform
        if (active.input == Input.CELL) return@perform
        val session = core ?: return@perform
        val value = withContext(Dispatchers.Default) { active.document() }
        val original = if (keep) null else withContext(Dispatchers.IO) { session.readText(active.path) }
        // Reload also protects the local version. Only a verified copy releases the draft.
        val path = if (value == original) active.path else mutate { it.saveCopyBytes(active.path, value.toByteArray()) }
        val destination = if (keep) path else active.path
        val entry = entries.firstOrNull { it.path == destination && it.readable } ?: throw VaultException.Unavailable()
        display(entry, 0, allowEditing = false)
        if (current == entry && (if (keep) source == value else source == original)) endInput()
    }

    internal fun export(uri: Uri, copy: RecoveryCopy?, active: Draft? = draft) = perform(leave = false) {
        withContext(Dispatchers.IO) {
            val hash = MessageDigest.getInstance("SHA-256")
            val output = resolver.openOutputStream(uri, "wt") ?: throw VaultException.Unavailable()
            DigestOutputStream(output, hash).use { stream ->
                val backup = copy?.let { File(it.backupPath) }
                when {
                    backup == null -> {
                        val input = requireNotNull(active)
                        val document = runCatching { input.document() }.getOrElse { input.value }
                        stream.write(document.toByteArray())
                    }
                    backup.isDirectory -> ZipOutputStream(stream).use { zip ->
                        backup.walkTopDown().onFail { _, cause -> throw cause }.forEach { file ->
                            val path = file.relativeTo(backup.parentFile!!).invariantSeparatorsPath
                            zip.putNextEntry(ZipEntry(if (file.isDirectory) "$path/" else path))
                            if (!file.isDirectory) file.inputStream().use { it.copyTo(zip) }
                            zip.closeEntry()
                        }
                    }
                    else -> backup.inputStream().use { it.copyTo(stream) }
                }
            }
            if (resolver.openInputStream(uri)?.use(::digest) != hash.digest().toHexString()) {
                throw VaultException.Unavailable()
            }
        }
    }

    fun share(context: Context, item: Entry) = perform {
        val provider = folder
        val share = if (provider != null) {
            val (uri, mime) = withContext(Dispatchers.IO) {
                val uri = provider.uri(item.path)
                uri to resolver.getType(uri)
            }
            Intent(Intent.ACTION_SEND).setType(mime ?: "application/octet-stream")
                .putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } else Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, source)
        context.startActivity(Intent.createChooser(share, text(TextKey.SHARE)))
    }

    /** The core indexes its own changes. Reread the folder only if that failed or if what happened is unknown. */
    private suspend fun settle(uncertain: Boolean = false) {
        results = null
        val state = withContext(Dispatchers.IO) { catalog?.state() }
        when {
            uncertain || state == IndexState.ERROR -> refreshIndex()
            state != null && state != IndexState.LOADING -> indexState = state
        }
    }

    private suspend fun mutate(moveTo: String? = null, operation: (MobileVault) -> String): String {
        val session = core ?: throw VaultException.Unavailable()
        val index = catalog
        val result = runCatching {
            if (index == null) withContext(Dispatchers.IO) { operation(session) }
            else guarded(index) { operation(session) }
        }
        val failure = result.exceptionOrNull()
        // Refused before any change.
        if (failure is VaultException.Indexing || failure is VaultException.UnlistedChildren || failure is CancellationException) throw failure
        try {
            entries = withContext(Dispatchers.IO) { session.entries() }
        } finally {
            generation++
            settle(uncertain = failure != null)
            // The refresh already reads recovery data. A second read can mask the move failure.
            if (moveTo == null || failure == null) catalog?.let { recovery(it) }
        }
        if (failure is VaultException.Conflict && moveTo != null) {
            val occupied = entries.firstOrNull { it.path.equals(moveTo, ignoreCase = true) }
            if (occupied != null) throw IOException(text(TextKey.OCCUPIED_PATH) + occupied.path, failure)
        }
        return result.getOrThrow()
    }

    private fun moveTarget(from: String, folder: String) =
        (if (folder.isEmpty()) "" else "$folder/") + from.substringAfterLast('/')

    private suspend fun mutateIndexed(moveTo: String? = null, operation: (MobileCatalog) -> String) = mutate(moveTo) {
        operation(catalog ?: throw if (indexState == IndexState.LOADING) VaultException.Indexing() else VaultException.Unavailable())
    }

    private fun freeName(parent: String, kind: TextKey, input: String, occupied: Set<String> = emptySet()): String {
        val names = entries.filter { it.parent == parent }.map { it.path.substringAfterLast('/') }.toSet() + occupied
        var name = input
        var number = 2
        while (childName(kind, name) in names) name = "$input ${number++}"
        return name
    }

    fun create(kind: TextKey, input: String, parent: String) = perform {
        if (unclaimedDraft()) return@perform
        val name = freeName(parent, kind, input)
        if (kind == TextKey.NEW_NOTE) {
            if (creating) return@perform
            val path = moveTarget(requireNotNull(childName(kind, name)), parent)
            current?.let { back.add(Visit(it, page)); page = Page(); forward.clear() }
            val active = Draft(path, "", name, Input.NAME)
            pendingNote = active
            checkpoint(active)
            openCreation(active)
        } else {
            val path = mutate { it.createItem(parent, kind, name) }
            if (parent.isNotEmpty() && parent !in expanded) expanded.add(parent)
            val child = entries.find { it.path == path }
            if (child?.folder == true) {
                if (path !in expanded) expanded.add(path)
                rememberFolders()
            } else if (child?.openable == true) display(child, 0)
        }
    }

    fun relocate(item: Entry, value: String, move: Boolean = false) = perform(leave = !naming) {
        val pending = pendingNote?.path
        if (pending == item.path || pending?.startsWith(item.path + "/") == true) {
            creationJob?.join()
            if (creating) {
                error = text(TextKey.SAVE_FAILED) + "\n" + pending
                return@perform
            }
        }
        var failures = emptyList<String>()
        val path = mutateIndexed(if (move) moveTarget(item.path, value) else null) { index ->
            val result = if (move) index.moveItem(item.path, value) else index.renameItem(item.path, value)
            failures = result.failed
            result.path
        }
        applyRelocation(item.path, path, failures)
    }

    private suspend fun applyRelocation(from: String, path: String, failures: List<String>) {
        if (failures.isNotEmpty()) error = text(TextKey.PARTIAL_FAILURE) + "\n" + failures.joinToString("\n")
        fun newPath(old: String) = when {
            old == from -> path
            old.startsWith(from + "/") -> path + old.removePrefix(from)
            else -> old
        }
        val byPath = entries.associateBy { it.path }
        for (stack in listOf(back, forward)) {
            val mapped = stack.mapNotNull { visit -> byPath[newPath(visit.entry.path)]?.let { visit.copy(entry = it) } }
            stack.clear()
            stack.addAll(mapped)
        }
        expanded.replaceAll(::newPath)
        rememberFolders()
        var document: String? = null
        current?.let { active ->
            val updated = byPath[newPath(active.path)]
            current = updated
            if (updated != null) {
                val (content, saved) = withContext(Dispatchers.IO) { readItem(updated) }
                source = content
                document = saved
                reveal(updated)
            }
        }
        rememberFile(document)
        if (naming) {
            endInput()
            edit(0)
        }
    }

    fun duplicate(item: Entry) = perform {
        val path = mutateIndexed { index -> index.duplicate(item.path) }
        entries.find { it.path == path && it.openable }?.let { display(it, 0) }
    }

    fun delete(item: Entry) = perform {
        val before = entries
        try {
            mutateIndexed { index -> index.deleteItem(item.path); item.path }
        } finally {
            val remaining = entries.mapTo(mutableSetOf()) { it.path }
            if (before.any { (it.path == item.path || it.path.startsWith(item.path + "/")) && it.path !in remaining }) {
                deleted = item
                back.removeAll { it.entry.path !in remaining }
                forward.removeAll { it.entry.path !in remaining }
                expanded.removeAll { it !in remaining }
                if (current?.path !in remaining) {
                    current = null
                    page = Page()
                    source = ""
                    rememberFile()
                }
            }
        }
    }

    fun undoDelete(option: UndoOption) = perform {
        try {
            val path = mutateIndexed { index -> index.undoDeleteById(option.id) }
            deleted = null
            entries.firstOrNull { it.path == path && it.openable }?.let { display(it, 0) }
        } catch (e: VaultException) {
            val latest = undoOptions.find { it.id == option.id } ?: throw e
            error = latest.occupiedPath?.let { text(TextKey.OCCUPIED_PATH) + it }
                ?: latest.missingParent?.let { text(TextKey.MISSING_PARENT) + it } ?: throw e
        }
    }

}
