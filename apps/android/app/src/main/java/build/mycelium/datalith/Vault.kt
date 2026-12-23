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

class Vault(context: Context, private val scope: CoroutineScope) {
    private val resolver = context.contentResolver
    private val prefs = context.getSharedPreferences("vaults", Context.MODE_PRIVATE)
    private var folder by mutableStateOf<Folder?>(null)
    private var core: MobileVault? = null
    val activeTree get() = folder?.tree
    var name by mutableStateOf("")
    var current by mutableStateOf<Entry?>(null)
    var entries by mutableStateOf(emptyList<Entry>())
    var source by mutableStateOf("")
    var error by mutableStateOf<String?>(null)
    var failedSave by mutableIntStateOf(0)
    val hasHistory get() = back.isNotEmpty()
    var busy by mutableStateOf(false)
    var searching by mutableStateOf(false)
    var adding by mutableStateOf(false)
    var editing by mutableStateOf(false)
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
                    is VaultException.ReadOnly -> TextKey.READ_ONLY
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
        editing = false
        adding = false
        searching = false
    }

    fun open(tree: Uri) = perform {
        val (newFolder, session, loaded) = withContext(Dispatchers.IO) {
            try {
                resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            } catch (_: SecurityException) {
                resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
            val value = Folder(resolver, tree)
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
    }

    fun documentation() {
        close()
        val note = openDocumentation()
        entries = fileTree(documentationPaths(), emptyList())
        name = note.vault
        current = entries.first { it.path == "Welcome.md" }
        source = note.text
    }

    private fun read(path: String) = core?.readText(path) ?: documentationFile(path)
        ?: throw IOException(text(TextKey.UNAVAILABLE))

    suspend fun search(query: String): List<Entry> = withContext(Dispatchers.IO) {
        entries.filter {
            ensureActive()
            it.readable && (it.path.contains(query, true) || read(it.path).contains(query, true))
        }
    }

    fun follow(target: String) {
        val path = linkPath(entries.filter { it.readable }.map { it.path }, current?.path.orEmpty(), target)
        entries.find { it.path == path }?.let { select(it) } ?: run { error = text(TextKey.UNAVAILABLE) }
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
        source = content
        current = entry
        var parent = entry.parent
        while (parent.isNotEmpty()) {
            if (parent !in expanded) expanded.add(parent)
            parent = parent.substringBeforeLast('/', "")
        }
        showFiles = false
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
        editing = false
        onSaved()
    }

    fun create(kind: TextKey, input: String) = perform {
        val target = core ?: return@perform
        val (loaded, path) = withContext(Dispatchers.IO) {
            val created = target.createItem("", kind, input)
            target.entries() to created
        }
        entries = loaded
        loaded.find { it.path == path }?.let { display(it, 0) }
    }
}
