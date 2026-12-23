package build.mycelium.datalith

import android.content.Context
import androidx.core.content.edit
import android.content.Intent
import android.net.Uri
import androidx.core.net.toUri
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import org.json.JSONArray
import java.io.IOException

data class Recent(val tree: Uri, val name: String)

class Vault(private val context: Context, private val scope: CoroutineScope) {
    private val resolver = context.contentResolver
    private val prefs = context.getSharedPreferences("vaults", Context.MODE_PRIVATE)
    private var folder by mutableStateOf<Folder?>(null)
    private var core: MobileVault? = null
    private var catalog: MobileCatalog? = null
    private var indexing: Job? = null
    var indexState by mutableStateOf(IndexState.LOADING)
        private set

    fun refreshIndex() {
        if (name.isEmpty()) return
        val session = core
        val identity = activeTree
        val previous = catalog
        results = null
        indexing?.cancel()
        indexState = IndexState.LOADING
        indexing = scope.launch {
            try {
                val (index, tree) = withContext(Dispatchers.IO) {
                    val opened = when {
                        previous != null -> previous.also { if (session != null) it.refresh() }
                        session != null -> session.openCatalog(identity.toString())
                        else -> documentationCatalog()
                    }
                    opened to session?.entries()
                }
                catalog = index
                if (tree != null) entries = tree
                indexState = withContext(Dispatchers.IO) {
                    while (index.state() == IndexState.LOADING) delay(50)
                    index.state()
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                indexState = IndexState.ERROR
            }
        }
    }

    val activeTree get() = folder?.tree
    var name by mutableStateOf("")
    var current by mutableStateOf<Entry?>(null)
    var entries by mutableStateOf(emptyList<Entry>())
    var source by mutableStateOf("")
    var error by mutableStateOf<String?>(null)
    var failedSave by mutableIntStateOf(0)
    val hasHistory get() = back.isNotEmpty()
    var busy by mutableStateOf(false)
    var query by mutableStateOf("")
    var passage by mutableStateOf<RankedHit?>(null)
    var results by mutableStateOf<List<RankedHit>?>(null)
    var searching by mutableStateOf(false)
    var adding by mutableStateOf(false)
    var editing by mutableStateOf(false)
    var naming by mutableStateOf(false)
    var deleted by mutableStateOf<Entry?>(null)
    var showFiles by mutableStateOf(false)
    val expanded = mutableStateListOf<String>()
    private val back = mutableStateListOf<Entry>()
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

    fun remove(item: Recent) {
        update(recents - item)
        val grant = resolver.persistedUriPermissions.firstOrNull { it.uri == item.tree } ?: return
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or
            (if (grant.isWritePermission) Intent.FLAG_GRANT_WRITE_URI_PERMISSION else 0)
        resolver.releasePersistableUriPermission(item.tree, flags)
    }

    private fun perform(action: suspend () -> Unit) {
        if (busy) return
        scope.launch {
            busy = true
            try {
                action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: VaultException) {
                error = text(when (e) {
                    is VaultException.Conflict -> TextKey.CONFLICT
                    is VaultException.UnlistedChildren -> TextKey.UNLISTED_CHILDREN
                    is VaultException.CannotRestore -> TextKey.CANNOT_RESTORE
                    is VaultException.ReadOnly -> TextKey.READ_ONLY
                    is VaultException.Indexing -> TextKey.STILL_LOADING
                    else -> TextKey.UNAVAILABLE
                })
            } catch (e: Exception) {
                error = e.localizedMessage ?: text(TextKey.UNAVAILABLE)
            } finally {
                busy = false
            }
        }
    }

    fun close() {
        results = null
        indexing?.cancel()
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
        naming = false
        deleted = null
        editing = false
        adding = false
        searching = false
        query = ""
        passage = null
    }

    fun open(tree: Uri) = perform {
        val (newFolder, session, loaded) = withContext(Dispatchers.IO) {
            try {
                resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            } catch (_: SecurityException) {
                resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val value = Folder(context, tree)
            val opened = MobileVault(value, !value.writable)
            Triple(value, opened, opened.entries())
        }
        close()
        core = session
        folder = newFolder
        name = newFolder.name
        entries = loaded
        update(listOf(Recent(tree, name)) + recents.filterNot { it.tree == tree })
        showFiles = true
        refreshIndex()
    }

    fun documentation() = perform {
        val (note, tree) = withContext(Dispatchers.IO) {
            openDocumentation() to fileTree(documentationPaths(), emptyList())
        }
        close()
        entries = tree
        name = note.vault
        current = entries.first { it.path == "Welcome.md" }
        source = note.text
        refreshIndex()
    }

    private fun read(path: String) = core?.readText(path) ?: documentationFile(path)
        ?: throw IOException(text(TextKey.UNAVAILABLE))

    suspend fun search(query: String): List<RankedHit> {
        val index = catalog ?: return emptyList()
        return withContext(Dispatchers.Default) { index.search(query) }
    }

    fun openHit(hit: RankedHit) = perform {
        display(hit.item, 0)
        passage = hit
        searching = false
    }

    fun follow(target: String) = perform {
        val path = withContext(Dispatchers.Default) {
            linkPath(entries.filter { it.readable }.map { it.path }, current?.path.orEmpty(), target)
        }
        entries.find { it.path == path }?.let { display(it, 0) } ?: run { error = text(TextKey.UNAVAILABLE) }
    }

    fun previous() { back.lastOrNull()?.let { select(it, -1) } }
    fun next() { forward.lastOrNull()?.let { select(it, 1) } }

    fun select(entry: Entry, travel: Int = 0) = perform { display(entry, travel) }

    private suspend fun display(entry: Entry, travel: Int) {
        val content = withContext(Dispatchers.IO) { read(entry.path) }
        current?.takeIf { it != entry }?.let {
            if (travel < 0) {
                forward.add(it)
                back.removeAt(back.lastIndex)
            } else {
                back.add(it)
                if (travel > 0) forward.removeAt(forward.lastIndex) else forward.clear()
            }
        }
        passage = null
        source = content
        current = entry
        reveal(entry)
        showFiles = false
    }

    private fun reveal(entry: Entry) {
        var parent = entry.parent
        while (parent.isNotEmpty()) {
            if (parent !in expanded) expanded.add(parent)
            parent = parent.substringBeforeLast('/', "")
        }
    }

    fun save(value: String, onSaved: () -> Unit = {}) = perform {
        val target = core ?: return@perform
        val file = current ?: return@perform
        try {
            withContext(Dispatchers.IO) { target.save(file.path, source, value) }
        } catch (e: Exception) {
            failedSave++
            throw e
        }
        source = value
        settle()
        editing = false
        onSaved()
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

    private suspend fun mutate(operation: (MobileVault) -> String): String {
        val session = core ?: throw VaultException.Unavailable()
        val result = runCatching { withContext(Dispatchers.IO) { operation(session) } }
        val failure = result.exceptionOrNull()
        // Refused before any change.
        if (failure is VaultException.Indexing || failure is CancellationException) throw failure
        try {
            entries = withContext(Dispatchers.IO) { session.entries() }
        } finally {
            settle(uncertain = failure != null)
        }
        return result.getOrThrow()
    }

    private suspend fun mutateIndexed(operation: (MobileCatalog) -> String) = mutate {
        operation(catalog ?: throw if (indexState == IndexState.LOADING) VaultException.Indexing() else VaultException.Unavailable())
    }

    fun create(kind: TextKey, input: String, parent: String) = perform {
        val path = mutate { session ->
            val names = entries.filter { it.parent == parent }.map { it.path.substringAfterLast('/') }.toSet()
            var name = input
            var number = 2
            while (childName(kind, name) in names) name = "$input ${number++}"
            session.createItem(parent, kind, name)
        }
        if (parent.isNotEmpty() && parent !in expanded) expanded.add(parent)
        entries.find { it.path == path && it.readable }?.let {
            display(it, 0)
            if (kind == TextKey.NEW_NOTE) {
                naming = true
                editing = true
            }
        }
    }

    fun relocate(item: Entry, value: String, move: Boolean = false) = perform {
        var failures = emptyList<String>()
        val path = mutateIndexed { index ->
            val result = if (move) index.moveItem(item.path, value) else index.renameItem(item.path, value)
            failures = result.failed
            result.path
        }
        if (failures.isNotEmpty()) error = text(TextKey.PARTIAL_FAILURE) + "\n" + failures.joinToString("\n")
        fun newPath(old: String) = when {
            old == item.path -> path
            old.startsWith(item.path + "/") -> path + old.removePrefix(item.path)
            else -> old
        }
        val byPath = entries.associateBy { it.path }
        for (stack in listOf(back, forward)) {
            val mapped = stack.mapNotNull { byPath[newPath(it.path)] }
            stack.clear()
            stack.addAll(mapped)
        }
        expanded.replaceAll(::newPath)
        current?.let { active ->
            val updated = byPath[newPath(active.path)]
            current = updated
            if (updated != null) {
                source = withContext(Dispatchers.IO) { read(updated.path) }
                reveal(updated)
            }
        }
        naming = false
    }

    fun duplicate(item: Entry) = perform {
        val path = mutateIndexed { index -> index.duplicate(item.path) }
        entries.find { it.path == path && it.readable }?.let { display(it, 0) }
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
                }
            }
        }
    }

    fun undoDelete() = perform {
        mutateIndexed { index -> index.undoDelete() }
        deleted = null
    }
}
