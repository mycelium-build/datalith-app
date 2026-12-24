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
        val local = file
        val (undo, copies, links) = withContext(Dispatchers.IO) {
            Triple(if (writable) index.undoOptions() else emptyList(), index.recoveryCopies() + local?.damaged().orEmpty(),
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
    var entries by mutableStateOf(emptyList<Entry>())
    var source by mutableStateOf("")
    var error by mutableStateOf<String?>(null)
    var failedSave by mutableIntStateOf(0)
    val hasHistory get() = back.isNotEmpty()
    var busy by mutableStateOf(false)
    private var opening by mutableStateOf<Job?>(null)
    val loadingFolder get() = opening != null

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
    var searching by mutableStateOf(false)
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
    internal val positions = mutableMapOf<String, Pair<Int, Int>>()
    private fun rememberFile() {
        prefs.edit {
            putString("last", identity)
            putString("file:$identity", current?.path)
        }
    }
    fun rememberFolders() {
        prefs.edit { putStringSet("folders:$identity", expanded.toSet()) }
    }
    private var resumePending = false
    var rereading by mutableStateOf(false)
        private set

    fun resume() {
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
            else -> open(last.toUri())
        }
    }
    // A previous scan may still be loading. Only the displayed document gates input.
    private suspend fun reread(item: Entry) {
        if (item.icon == "image" || item.path == pendingNote?.path) return
        val latest = try {
            withContext(Dispatchers.IO) { read(item.path) }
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
        val active = draft
        if (active == null) source = latest
        else if (editing && editor != null && active.value == active.expected) {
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
    var showFiles by mutableStateOf(false)
    val expanded = mutableStateListOf<String>()
    val back = mutableStateListOf<Entry>()
    val forward = mutableStateListOf<Entry>()
    val readOnly get() = folder?.writable != true
    var recents by mutableStateOf(
        JSONArray(prefs.getString("trees", "[]")).let { list ->
            List(list.length()) { i ->
                val row = list.getJSONArray(i)
                Recent(row.getString(0).toUri(), row.getString(1))
            }
        }
    )

    private fun update(items: List<Recent>) {
        recents = items
        val trees = JSONArray(items.map { listOf(it.tree.toString(), it.name) })
        prefs.edit { putString("trees", trees.toString()) }
    }

    internal suspend fun offline(tree: Uri) = withContext(Dispatchers.IO) {
        val migration = runCatching { DraftFile.migrate(context) }
        val local = DraftFile(context, tree)
        val draft = runCatching { local.read() ?: DraftFile(context, tree, creation = true).read() }
        val backups = runCatching { privateRecoveryCopies(tree.toString()) }
        val damaged = runCatching { local.damaged(includeCurrent = draft.isFailure) }
        Offline(tree, draft.getOrNull(), backups.getOrDefault(emptyList()) + damaged.getOrDefault(emptyList()),
            migration.isFailure || damaged.isFailure || backups.isFailure)
    }

    fun remove(item: Recent) = perform(leave = false) {
        val data = offline(item.tree)
        if (data.failed || data.draft != null || data.copies.isNotEmpty()) removing = item
        else forget(item)
    }

    fun forget(item: Recent) {
        removing = null
        if (item.tree == activeTree) return
        update(recents - item)
        if (prefs.getString("last", null) == item.tree.toString()) prefs.edit { remove("last") }
        val grant = resolver.persistedUriPermissions.firstOrNull { it.uri == item.tree } ?: return
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
            (if (grant.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0)
        resolver.releasePersistableUriPermission(item.tree, flags)
    }

    private fun perform(leave: Boolean = true, action: suspend () -> Unit) {
        if (busy) return
        if (leave && conflict) return
        if (leave && naming && editingCreation) enterTitle(onBack = true)
        if (leave && composing && !editing) return
        busy = true
        scope.launch {
            try {
                if (leave && editing) {
                    if (editingCreation) source = requireNotNull(draft).value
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

    fun home() = perform {
        creationJob?.join()
        prefs.edit { remove("last") }
        close()
    }

    fun close() {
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
        positions.clear()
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
        entries = emptyList()
        source = ""
        current = null
        expanded.clear()
        back.clear()
        forward.clear()
        showFiles = false
        deleted = null
        searching = false
        query = ""
        passage = null
    }

    fun reconnect(chosen: Uri) {
        val original = lostAccess ?: return
        if (!sameTree(original, chosen)) return
        open(original)
    }

    fun open(tree: Uri) = perform(leave = !composing || tree != activeTree) {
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
        val (newFolder, session, loaded) = try {
            withContext(Dispatchers.IO) {
                try {
                    resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                } catch (_: SecurityException) {
                    resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                ensureActive()
                DraftFile.migrate(context)
                val value = Folder(context, tree, providerStep)
                ensureActive()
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
        }
        close()
        core = session
        folder = newFolder
        name = newFolder.name
        entries = loaded
        update(listOf(Recent(tree, name)) + recents.filterNot { it.tree == tree })
        file = DraftFile(context, tree)
        creationFile = DraftFile(context, tree, creation = true)
        showFiles = true
        try {
            restore(null)
        } finally {
            if (currentCoroutineContext().isActive && catalog == null) refreshIndex()
        }
    }

    fun documentation(reopen: Boolean = false) = perform {
        val (note, tree) = withContext(Dispatchers.IO) {
            openDocumentation() to fileTree(documentationPaths(), emptyList())
        }
        close()
        entries = tree
        name = note.vault
        refreshIndex()
        restore("Welcome.md", reopen)
    }

    private suspend fun restore(default: String?, reopen: Boolean = true) {
        expanded.addAll(prefs.getStringSet("folders:$identity", emptySet()).orEmpty())
        val journal = try {
            val local = file
            withContext(Dispatchers.IO) { local?.read() }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            val local = requireNotNull(file)
            try {
                withContext(Dispatchers.IO) { local.quarantine() }
            } catch (failure: IOException) {
                close()
                throw failure
            }
            error = text(TextKey.DAMAGED_DRAFT)
            null
        }
        val saved = if (journal?.renamingTo != null) {
            // Let the catalog repair an interrupted move (including a case-only
            // staging name) before choosing the note that owns these keystrokes.
            refreshIndex()
            indexing?.join()
            try {
                entries = withContext(Dispatchers.IO) { requireNotNull(core).entries() }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // Don't let another editor replace the draft until its owner is known.
                close()
                error = text(TextKey.UNAVAILABLE) + "\n" + journal.renamingTo
                return
            }
            val moved = entries.none { it.path == journal.path } && entries.any { it.path == journal.renamingTo }
            if (moved) journal.copy(path = journal.renamingTo, renamingTo = null) else journal
        } else journal
        val next = creationFile
        val vaultId = identity
        val pending = try {
            withContext(Dispatchers.IO) {
                prefs.edit(commit = true) { putString("last", vaultId) }
                next?.read()
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            close()
            error = text(TextKey.DAMAGED_DRAFT)
            return
        }
        val path = saved?.path ?: if (reopen) prefs.getString("file:$identity", default) else default
        if (pending != null) {
            pendingNote = pending
            // The last-viewed path may still name the previous document after a kill.
            val show = saved == null
            if (show) openCreation(pending)
            if (next?.restored == true || readOnly) {
                if (show) { restoredDraft = true; conflict = true }
                else creationError = text(TextKey.RESTORED_DRAFT) + "\n" + pending.path
            } else if (pending.input == Input.NOTE) publishNote(reopening = true)
            else if (!show) creationError = text(TextKey.UNAVAILABLE) + "\n" + pending.path
            if (show) return
        }
        if (path == null) return
        val entry = entries.find { it.openable && it.path == path }
        if (saved == null) {
            if (entry != null) display(entry, 0)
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
        if (saved.renamingTo == null && value != null && saved.input != Input.NAME && latest == value && value != saved.expected) {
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
            restored.renamingTo?.let { error = text(TextKey.CONFLICT) + "\n" + it }
        } else if (restored.renamingTo != null) {
            recoverLegacyTitle(restored.path, restored.renamingTo)
        } else if (restored.queued.isNotEmpty()) drainTasks {}
        else if (editing) background()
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

    fun openHit(hit: RankedHit) = perform {
        display(hit.item, 0)
        passage = hit
        searching = false
    }

    fun follow(target: String) = perform {
        val path = withContext(Dispatchers.Default) {
            linkPath(entries.filter { it.openable }.map { it.path }, current?.path.orEmpty(), target)
        }
        entries.find { it.path == path }?.let { display(it, 0) } ?: run { error = text(TextKey.UNAVAILABLE) }
    }

    fun previous() { back.lastOrNull()?.let { select(it, -1) } }
    fun next() { forward.lastOrNull()?.let { select(it, 1) } }

    fun select(entry: Entry, travel: Int = 0) = perform { display(entry, travel) }

    private suspend fun display(entry: Entry, travel: Int) {
        if (ambiguous(entry.path)) {
            error = text(TextKey.OCCUPIED_PATH) + entry.path
            return
        }
        if (!entry.openable || folder?.partial?.contains(entry.path) == true) {
            error = text(if (entry.openable) TextKey.DOWNLOADING else TextKey.UNSUPPORTED)
            return
        }
        val pending = pendingNote?.takeIf { it.path == entry.path && it.input == Input.NOTE && !conflict }
        val content = pending?.value ?: if (entry.icon == "image") "" else withContext(Dispatchers.IO) { read(entry.path) }
        unavailable = null
        current?.takeIf { it != entry }?.let {
            if (travel == 0) {
                back.add(it)
                forward.clear()
            } else {
                val from = if (travel < 0) back else forward
                val to = if (travel < 0) forward else back
                to.add(it)
                repeat(kotlin.math.abs(travel) - 1) { to.add(from.removeAt(from.lastIndex)) }
                from.removeAt(from.lastIndex)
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
        rememberFile()
        showFiles = false
    }

    private fun reveal(entry: Entry) {
        var parent = entry.parent
        while (parent.isNotEmpty()) {
            if (parent !in expanded) expanded.add(parent)
            parent = parent.substringBeforeLast('/', "")
        }
    }

    fun beginEditing(anchor: Int) {
        if (!canEdit || composing || busy) return
        val item = current ?: return
        val pending = pendingNote
        if (pending?.path == item.path && pending.input == Input.NOTE) {
            draft = pending
            startEditor(pending.value, anchor)
        } else if (folder?.local == true) edit(anchor)
        else perform(leave = false) {
            reread(item)
            if (canEdit) edit(anchor)
        }
    }

    private fun edit(anchor: Int) {
        val path = current?.path ?: return
        draft = Draft(path, source, source, Input.NOTE)
        startEditor(source, anchor)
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

    fun beginTask(line: ULong? = null) {
        if (busy || composing || !canEdit) return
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
        if (editingCreation) pendingNote = next
        draft = next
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

    private fun checkpoint(next: Draft) {
        try {
            requireNotNull(if (next === pendingNote) creationFile else file).write(next)
        } catch (_: IOException) {
            failedSave++
            error = text(TextKey.UNAVAILABLE)
        }
    }

    fun background() {
        if (editing && !editingCreation && !conflict && draft?.renamingTo == null) scope.launch { flush(drain = false) }
    }

    private suspend fun flush(drain: Boolean = true): Boolean = writing.withLock {
        timer?.cancel()
        deadline = null
        while (true) {
            val active = draft ?: break
            if (editingCreation || active.input != Input.NOTE || active.renamingTo != null || conflict) return false
            if (active.value == active.expected) {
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
            draft = active.copy(saving = active.value)
            if (!write(active, active.value)) return false
            // A newer change already has its own timer. Only navigation has to drain it.
            if (!drain && draft?.value != active.value) break
        }
        true
    }

    private suspend fun write(active: Draft, value: String): Boolean {
        val target = core ?: return false
        check(active.path == current?.path && active.expected == source)
        try {
            val original = definitionOriginal
            val change = withContext(Dispatchers.IO) {
                val undo = if (original != null && value != original && validateBase(value) == null) {
                    target.editBase(active.path, original, value)
                } else null
                target.save(active.path, active.expected, value)
                undo
            }
            if (core === target && original != null) lastEdit = change
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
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
        source = value
        saveError = false
        generation++
        val latest = requireNotNull(draft)
        if (active.input == Input.NOTE) {
            draft = latest.copy(expected = value, saving = null)
            if (value != latest.value) checkpoint(requireNotNull(draft))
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
        if (editingCreation) open()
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
        val invalid = invalidNameText(name)
        if (invalid != null && name.isNotBlank() && !onBack) {
            error = invalid
            return
        }
        val leaf = childName(TextKey.NEW_NOTE, name)
        val target = if (leaf == null || name.trim() == item.title) item.path else moveTarget(leaf, item.parent)
        val field = requireNotNull(editor).also { it.newNote = true }.field
        val direct = editingCreation
        val body = draft?.body.orEmpty()
        if (direct) {
            val next = Draft(target, "", body, Input.NOTE)
            pendingNote = next
            draft = next
            current = note(target)
            checkpoint(next)
            rememberFile()
        } else draft = Draft(item.path, source, source, Input.NOTE)
        if (!fromKeyboard) field.edit { replace(0, length, source) }
        // The Return edit must commit before we discard the title's undo history.
        scope.launch { yield(); field.undoState.clearHistory() }
        if (direct) {
            publishNote()
            return
        }
        if (target == item.path || leaf == null) {
            checkpoint(requireNotNull(draft))
            return
        }
        val pending = requireNotNull(draft).copy(renamingTo = target)
        draft = pending
        checkpoint(pending)
        perform(leave = false) { recoverLegacyTitle(item.path, target) }
    }

    private suspend fun recoverLegacyTitle(original: String, target: String) {
        val provider = requireNotNull(folder)
        var renamed: Relocation? = null
        try {
            indexing?.join()
            providerStep("title-ready")
            provider.legacyTitle = original to target
            mutateIndexed(target) { index ->
                index.renameItem(original, target.substringAfterLast('/')).also { renamed = it }.path
            }
            providerStep("title-renamed")
            val failures = renamed?.failed.orEmpty()
            if (failures.isNotEmpty()) error = text(TextKey.PARTIAL_FAILURE) + "\n" + failures.joinToString("\n")
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = if (e.cause is VaultException.Conflict) text(TextKey.OCCUPIED_PATH) + target
            else text(TextKey.UNAVAILABLE) + "\n" + target
        } finally {
            provider.legacyTitle = null
            if (currentCoroutineContext().isActive) {
                // A successful rename can be followed by a failed directory read.
                val destination = renamed?.path
                val updated = if (destination != null) {
                    entries.find { it.path == destination }
                        ?: fileTree(listOf(destination), emptyList()).first { it.path == destination }
                } else entries.find { it.path == original } ?: entries.find { it.path == target }
                if (updated != null) {
                    val latest = requireNotNull(draft).copy(path = updated.path, renamingTo = null)
                    current = updated
                    draft = latest
                    checkpoint(latest)
                    rememberFile()
                    providerStep("title-applied")
                    background()
                } else conflict = true
            }
        }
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
        editor?.newNote = editing
    }

    fun recoverCreation() = perform {
        val active = pendingNote ?: return@perform
        creationError = null
        openCreation(active)
        if (editing || readOnly || creationFile?.restored == true) conflict = true
    }

    private fun publishNote(reopening: Boolean = false) {
        val session = requireNotNull(core)
        val provider = requireNotNull(folder)
        val journal = requireNotNull(creationFile)
        val initial = requireNotNull(pendingNote)
        val path = initial.path
        creationJob = scope.launch {
            var created = false
            try {
                val entry = note(path)
                val existing = reopening && entries.any { it.path == path }
                var saved = withContext(Dispatchers.IO) {
                    if (existing) {
                        if (!journal.created(path)) throw VaultException.Conflict()
                        created = true
                        session.readText(path).also {
                            if (it != initial.expected && it != initial.saving && it != initial.value) throw VaultException.Conflict()
                        }
                    } else {
                        providerStep("before-create")
                        provider.onNoteCreated = { if (it == path) journal.recordCreation(path) }
                        try {
                            check(session.createItem(entry.parent, TextKey.NEW_NOTE, path.substringAfterLast('/')) == path)
                        } finally {
                            provider.onNoteCreated = null
                        }
                        created = true
                        providerStep("note-created")
                        ""
                    }
                }
                if (core !== session) return@launch
                if (entries.none { it.path == path }) entries = entries + entry
                generation++
                while (true) {
                    val latest = requireNotNull(pendingNote)
                    val value = latest.value
                    if (value == saved) {
                        journal.clear()
                        if (editingCreation) {
                            draft = latest.copy(expected = saved, saving = null)
                            source = saved
                        }
                        pendingNote = null
                        break
                    }
                    val saving = latest.copy(expected = saved, saving = value)
                    if (editingCreation) draft = saving
                    pendingNote = saving
                    journal.write(saving)
                    withContext(Dispatchers.IO) { session.save(path, saved, value) }
                    if (core !== session) return@launch
                    saved = value
                    generation++
                }
                settle()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (core !== session) return@launch
                val latest = pendingNote ?: return@launch
                val message = if (e is VaultException.Conflict) text(TextKey.OCCUPIED_PATH) + path
                    else text(TextKey.UNAVAILABLE) + "\n" + path
                val attached = editingCreation
                if (!created) {
                    val parent = note(path).parent
                    val fallback = freeName(parent, TextKey.NEW_NOTE, text(TextKey.NEW_NOTE))
                    val retry = Draft(moveTarget("$fallback.md", parent), "", note(path).title, Input.NAME, body = latest.value)
                    pendingNote = retry
                    checkpoint(retry)
                }
                if (attached) {
                    if (!created) openCreation(requireNotNull(pendingNote)) else conflict = true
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
        display(entry, 0)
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

    private fun freeName(parent: String, kind: TextKey, input: String): String {
        val names = entries.filter { it.parent == parent }.map { it.path.substringAfterLast('/') }.toSet()
        var name = input
        var number = 2
        while (childName(kind, name) in names) name = "$input ${number++}"
        return name
    }

    fun create(kind: TextKey, input: String, parent: String) = perform {
        val name = freeName(parent, kind, input)
        if (kind == TextKey.NEW_NOTE) {
            if (creating) return@perform
            val path = moveTarget(requireNotNull(childName(kind, name)), parent)
            current?.let { back.add(it); forward.clear() }
            val active = Draft(path, "", name, Input.NAME)
            pendingNote = active
            checkpoint(active)
            openCreation(active)
        } else {
            val path = mutate { it.createItem(parent, kind, name) }
            if (parent.isNotEmpty() && parent !in expanded) expanded.add(parent)
            entries.find { it.path == path && it.readable }?.let { display(it, 0) }
        }
    }

    fun relocate(item: Entry, value: String, move: Boolean = false) = perform(leave = !naming) {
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
            val mapped = stack.mapNotNull { byPath[newPath(it.path)] }
            stack.clear()
            stack.addAll(mapped)
        }
        expanded.replaceAll(::newPath)
        rememberFolders()
        current?.let { active ->
            val updated = byPath[newPath(active.path)]
            current = updated
            if (updated != null) {
                source = if (updated.icon == "image") "" else withContext(Dispatchers.IO) { read(updated.path) }
                reveal(updated)
            }
        }
        rememberFile()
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
                back.removeAll { it.path !in remaining }
                forward.removeAll { it.path !in remaining }
                expanded.removeAll { it !in remaining }
                if (current?.path !in remaining) {
                    current = null
                    source = ""
                    rememberFile()
                }
            }
        }
    }

    fun undoDelete(option: UndoOption) = perform {
        try {
            mutateIndexed { index -> index.undoDeleteById(option.id) }
            deleted = null
        } catch (e: VaultException) {
            val latest = undoOptions.find { it.id == option.id } ?: throw e
            error = latest.occupiedPath?.let { text(TextKey.OCCUPIED_PATH) + it }
                ?: latest.missingParent?.let { text(TextKey.MISSING_PARENT) + it } ?: throw e
        }
    }

}
