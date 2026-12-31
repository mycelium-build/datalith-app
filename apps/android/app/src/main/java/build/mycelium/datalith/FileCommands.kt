package build.mycelium.datalith

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import java.io.File
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

sealed class FileCommand {
    var error by mutableStateOf<String?>(null)

    class Create(val parent: String, val kind: TextKey) : FileCommand()
    class Rename(val entry: Entry) : FileCommand()
    class Move(val entry: Entry) : FileCommand()
    class Delete(val entry: Entry) : FileCommand()
}

val LocalFiles = staticCompositionLocalOf<FileCommands> { error("Folder not open") }

class FileCommands(
    val folder: Folder,
    private val scope: CoroutineScope,
    private val closePanel: () -> Unit,
) {
    var dialog by mutableStateOf<FileCommand?>(null)
    var findHeight by mutableStateOf(androidx.compose.ui.unit.Dp(0f))
    var reveal by mutableStateOf<String?>(null)
    private val rowIds = mutableMapOf<String, Long>()
    private var nextRow = 0L

    fun rowId(path: String) = rowIds.getOrPut(path) { nextRow++ }

    val bases = BaseWriter(folder, scope)
    val messages = folder.ui.notices
    var busy by mutableStateOf(false)
        private set

    private fun perform(action: suspend () -> Unit) {
        if (busy) return
        val prompt = dialog
        prompt?.error = null
        busy = true
        scope.launch {
            try {
                folder.ui.tasks.flush()
                if (folder.ui.editing.draft != null) folder.ui.editing.finish()
                if (folder.ui.editing.draft == null) action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (prompt != null && dialog === prompt) prompt.error = e.vaultMessage()
                else notifyUser(e.vaultMessage())
            } finally {
                busy = false
            }
        }
    }

    fun readOnly() = notifyUser(
        if (folder.documentation) "Documentation is read-only." else "This vault is read-only.", error = false)

    fun notifyUser(message: String, error: Boolean = true) {
        messages.add(Notice(message, error))
    }

    private val checks = ArrayDeque<Pair<Page, Checkbox>>()

    fun toggle(page: Page, marker: Checkbox) {
        if (!folder.writable) return readOnly()
        if (checks.isNotEmpty()) {
            checks.addLast(page to marker)
            return
        }
        perform {
            checks.addLast(page to marker)
            try {
                while (checks.isNotEmpty()) {
                    val (target, box) = checks.first()
                    val current = folder.ui.tabs.all.firstNotNullOfOrNull { it.page?.takeIf { p -> p.entry == target.entry } }
                    saveCheck(current ?: target, box)
                    checks.removeFirst()
                }
            } finally {
                checks.clear()
            }
        }
    }

    private suspend fun saveCheck(page: Page, marker: Checkbox) {
        val updated = withContext(Dispatchers.IO) {
            val next = toggleCheckbox(page.source, marker.offset) ?: throw VaultException.Conflict()
            val path = page.entry.path
            folder.vault.save(path, page.source, next)
            val indexing = folder.catalog.awaitingListing()
            Page(page.entry, note = NoteLayout(folder.catalog.reader(path, next)), source = next, indexing = indexing)
        }
        folder.ui.tabs.all.filter { it.page?.entry == page.entry }.forEach { it.reload(updated) }
    }

    fun beforeOpeningLink(open: () -> Unit) {
        bases.finishCell { perform { open() } }
    }

    fun openNew(entry: Entry) = perform {
        val next = folder.read(entry)
        folder.ui.tabs.show(next, Visit.NewTab)
        folder.openPreferred(next, openingPreference().mode)
        closePanel()
    }

    private fun expand(path: String) {
        var parent = path
        while (parent.isNotEmpty()) {
            folder.ui.expanded.add(parent)
            parent = parent.substringBeforeLast('/', "")
        }
    }

    fun create(request: FileCommand.Create, name: String) = perform {
        val path = withContext(Dispatchers.IO) { folder.vault.createItem(request.parent, request.kind, name) }
        folder.addItem(path, request.kind == TextKey.NEW_FOLDER)
        dialog = null
        expand(if (request.kind == TextKey.NEW_FOLDER) path else request.parent)
        if (request.kind == TextKey.NEW_FOLDER) reveal = path
        val file = folder.files[path] ?: return@perform
        val page = folder.read(file)
        folder.ui.tabs.show(page, Visit.Open)
        closePanel()
        if (page.note != null) folder.ui.editing.begin(page, 0)
    }

    fun duplicate(entry: Entry) = perform {
        val path = withContext(Dispatchers.IO) { folder.catalog.duplicate(entry.path) }
        folder.refresh()
        if (entry.folder) expand(path)
        else {
            folder.ui.tabs.show(folder.read(folder.files.getValue(path)), Visit.Open)
            closePanel()
        }
    }

    fun relocate(entry: Entry, name: String? = null, parent: String = "", undo: (() -> Unit)? = null) = perform {
        val result = withContext(Dispatchers.IO) {
            if (name == null) folder.catalog.moveItem(entry.path, parent)
            else folder.catalog.renameItem(entry.path, name)
        }
        dialog = null
        rowIds.remove(entry.path)?.let { rowIds[result.path] = it }
        folder.reconcile(entry.path, result.path)
        reveal = result.path
        expand(result.path.substringBeforeLast('/', ""))
        if (name == null) {
            if (undo != null) undo() else moved(entry, result.path, parent)
        } else {
            val count = result.updated.size
            val detail = if (count == 1) "Links updated in 1 file" else "Links updated in $count files"
            notifyUser("Renamed “${entry.title}” to “${result.path.substringAfterLast('/')}” · $detail", false)
        }
        if (result.failed.isNotEmpty()) notifyUser("Some links couldn’t be updated in " + result.failed.joinToString())
    }

    private fun moved(entry: Entry, destination: String, parent: String) {
        val title = parent.substringAfterLast('/').ifEmpty { folder.name }
        val moved = folder.entries.firstOrNull { it.path == destination } ?: return
        messages.add(Notice("“" + entry.title + "” is in " + title, false) { done ->
            if (moved in folder.entries) relocate(moved, parent = entry.parent, undo = done)
            else notifyUser("The item moved again.")
        })
    }

    private data class ClosedTab(val index: Int, val suffix: String, val tab: Tab)

    fun delete(entry: Entry, confirmed: Boolean = false) = perform {
        if (entry.folder && !confirmed && withContext(Dispatchers.IO) { folder.provider?.hasChildren(entry.path) != false }) {
            dialog = FileCommand.Delete(entry)
            return@perform
        }
        val closed = folder.ui.tabs.all.mapIndexedNotNull { index, tab ->
            val path = tab.page?.entry?.path ?: return@mapIndexedNotNull null
            if (path == entry.path || path.startsWith(entry.path + "/")) ClosedTab(index, path.removePrefix(entry.path), tab) else null
        }
        val removed = folder.subtree(entry.path)
        val id = withContext(Dispatchers.IO) { folder.catalog.deleteItem(entry.path) }
        dialog = null
        folder.reconcile(entry.path, null)
        messages.add(Notice("Deleted “${entry.path}”", false) { done -> restore(id, removed, closed, done) })
    }

    private fun restore(id: String, removed: List<Entry>, closed: List<ClosedTab>, done: () -> Unit) = perform {
        val path = withContext(Dispatchers.IO) { folder.catalog.undoDeleteById(id) }
        done()
        folder.changeTree(null, removed)
        expand(path.substringBeforeLast('/', ""))
        reveal = path
        for ((index, suffix, tab) in closed) {
            val file = folder.files[path + suffix] ?: continue
            tab.updateHistory { folder.files[it.path] }
            tab.reload(folder.read(file))
            folder.ui.tabs.restore(index, tab)
        }
    }

    fun copy(context: Context, value: String) {
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        clipboard.setPrimaryClip(ClipData.newPlainText("Datalith", value))
        if (android.os.Build.VERSION.SDK_INT < 33) notifyUser("Copied", error = false)
    }

    fun share(context: Context, entry: Entry) = perform {
        val uri = folder.provider?.uri(entry.path) ?: withContext(Dispatchers.IO) {
            val directory = File(context.cacheDir, "capture/documentation").apply { mkdirs() }
            val file = File(directory, entry.path.substringAfterLast('/'))
            if (entry.icon == "image") file.writeBytes(folder.catalog.imageBytes(entry.path))
            else file.writeText(requireNotNull(documentationFile(entry.path)))
            FileProvider.getUriForFile(context, context.packageName + ".capture", file)
        }
        val send = Intent(Intent.ACTION_SEND).apply {
            type = context.contentResolver.getType(uri) ?: "application/octet-stream"
            putExtra(Intent.EXTRA_STREAM, uri)
            clipData = ClipData.newRawUri(entry.title, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(Intent.createChooser(send, entry.title))
    }
}

fun Exception.vaultMessage(): String = when (this) {
    is VaultException.Conflict -> "A file with that name already exists or was changed elsewhere."
    is VaultException.ReadOnly -> "This vault is read-only."
    is VaultException.UnlistedChildren -> "This folder contains hidden or unsupported files."
    is VaultException.Indexing -> "The folder is still being indexed. Try again in a moment."
    is VaultException.CannotRestore -> "The file couldn’t be backed up. Nothing was deleted."
    is VaultException.CacheBusy -> "The folder is busy. Try again in a moment."
    else -> "The file is unavailable. Check the folder and try again."
}

suspend fun Folder.reconcile(old: String, next: String?) {
    fun moved(path: String): String? {
        if (path != old && !path.startsWith("$old/")) return path
        return next?.plus(path.removePrefix(old))?.takeIf { provider?.listed(it) != false }
    }
    val added = if (next == null) emptyList() else {
        val (dirs, files) = subtree(old).partition { it.folder }
        fileTree(files.mapNotNull { moved(it.path) }, dirs.mapNotNull { moved(it.path) })
    }
    changeTree(old, added)
    val directories = ui.expanded.mapNotNull(::moved)
    ui.expanded.clear()
    ui.expanded.addAll(directories)
    val recent = ui.recent.mapNotNull(::moved)
    ui.recent.clear()
    ui.recent.addAll(recent)
    ui.tabs.all.toList().asReversed().forEach { tab ->
        val path = tab.page?.entry?.path ?: return@forEach
        val entry = moved(path)?.let(files::get)
        if (entry == null) ui.tabs.close(tab)
        else {
            tab.updateHistory { oldEntry -> moved(oldEntry.path)?.let(files::get) }
            tab.reload(read(entry))
        }
    }
}
