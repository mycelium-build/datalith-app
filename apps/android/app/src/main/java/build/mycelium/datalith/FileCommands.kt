package build.mycelium.datalith

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import androidx.compose.material3.*
import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

sealed interface FileCommand {
    data class Create(val parent: String, val kind: TextKey) : FileCommand
    data class Rename(val entry: Entry) : FileCommand
    data class Move(val entry: Entry) : FileCommand
    data class Delete(val entry: Entry) : FileCommand
}

val LocalFiles = staticCompositionLocalOf<FileCommands> { error("Folder not open") }

class FileCommands(
    val folder: Folder,
    private val scope: CoroutineScope,
    private val closePanel: () -> Unit,
) {
    var dialog by mutableStateOf<FileCommand?>(null)
    val messages = SnackbarHostState()
    var busy by mutableStateOf(false)
        private set

    private fun perform(action: suspend () -> Unit) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                if (folder.ui.editing.draft != null) folder.ui.editing.finish()
                if (folder.ui.editing.draft == null) action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                notifyUser(when (e) {
                    is VaultException.Conflict -> "The file changed or that name is already in use."
                    is VaultException.Indexing -> "The folder is still loading."
                    else -> "Could not complete the file operation."
                })
            } finally {
                busy = false
            }
        }
    }

    fun notifyUser(message: String) {
        scope.launch { messages.showSnackbar(message, withDismissAction = true) }
    }

    fun openNew(entry: Entry) = perform {
        val next = folder.read(entry)
        folder.ui.tabs.show(next, Visit.NewTab)
        folder.openPreferred(next, openingPreference().mode)
        closePanel()
    }

    fun create(request: FileCommand.Create, name: String) = perform {
        val path = withContext(Dispatchers.IO) { folder.vault.createItem(request.parent, request.kind, name) }
        folder.refresh()
        dialog = null
        if (request.parent.isNotEmpty()) folder.ui.expanded.add(request.parent)
        val file = folder.files[path] ?: return@perform
        val page = folder.read(file)
        folder.ui.tabs.show(page, Visit.Open)
        closePanel()
        if (page.note != null) folder.ui.editing.begin(page, 0)
    }

    fun updateList(page: Page, before: String, after: String, deletion: TaskDeletion? = null): Unit = perform {
        val path = page.entry.path
        withContext(Dispatchers.IO) { folder.vault.save(path, before, after) }
        folder.ui.tabs.all.mapNotNull { it.page }.filter { it.entry.path == path }.forEach { it.text = after }
        if (deletion != null) scope.launch {
            val result = messages.showSnackbar("Task deleted", "Undo", duration = SnackbarDuration.Long)
            if (result == SnackbarResult.ActionPerformed) {
                val restored = undoTaskDeletion(page.text.orEmpty(), deletion)
                if (restored != null) updateList(page, after, restored)
                else notifyUser("The list changed after this deletion.")
            }
        }
    }

    fun saveYaml(page: Page, expected: String, next: String, done: () -> Unit) = perform {
        withContext(Dispatchers.IO) {
            folder.vault.editBase(page.entry.path, expected, next).use { it.save() }
        }
        folder.ui.tabs.all.mapNotNull { it.page }.filter { it.entry == page.entry }.forEach { it.text = next }
        done()
    }

    fun applyEdit(actions: BaseActions, path: String, prepare: (String) -> BaseEdit) = perform {
        val edit = withContext(Dispatchers.IO) {
            prepare(folder.vault.readText(path)).also { it.save() }
        }
        actions.selected = null
        val destination = edit.path()
        if (destination != path) folder.reconcile(path, destination)
        else {
            val tabs = folder.ui.tabs.all.filter { it.page?.entry?.path == path }
            if (tabs.isNotEmpty()) {
                val next = folder.read(folder.files.getValue(path))
                tabs.forEach { it.reload(next) }
            }
        }
        actions.generation++
        edit.close()
    }

    fun newCard(actions: BaseActions, column: UInt) = perform {
        val path = withContext(Dispatchers.IO) { actions.data.request.createCard(column) }
        folder.refresh()
        actions.generation++
        actions.open(path)
    }

    fun duplicate(entry: Entry) = perform {
        val path = withContext(Dispatchers.IO) { folder.catalog.duplicate(entry.path) }
        folder.refresh()
        notifyUser("Created " + path.substringAfterLast('/'))
    }

    fun relocate(entry: Entry, name: String? = null, parent: String = "") = perform {
        val result = withContext(Dispatchers.IO) {
            if (name == null) folder.catalog.moveItem(entry.path, parent)
            else folder.catalog.renameItem(entry.path, name)
        }
        dialog = null
        folder.reconcile(entry.path, result.path)
        if (result.failed.isNotEmpty()) notifyUser("Some links could not be updated.")
    }

    fun delete(entry: Entry) = perform {
        val id = withContext(Dispatchers.IO) {
            folder.catalog.deleteItem(entry.path)
            folder.catalog.undoOptions().firstOrNull { it.path == entry.path }?.id
        }
        dialog = null
        folder.reconcile(entry.path, null)
        scope.launch {
            val result = messages.showSnackbar("Deleted " + entry.title, if (id == null) null else "Undo",
                withDismissAction = true, duration = SnackbarDuration.Long)
            if (result == SnackbarResult.ActionPerformed && id != null) restore(id)
        }
    }

    private fun restore(id: String) = perform {
        withContext(Dispatchers.IO) { folder.catalog.undoDeleteById(id) }
        folder.refresh()
    }

    fun copy(context: Context, value: String) {
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        clipboard.setPrimaryClip(ClipData.newPlainText("Datalith", value))
    }

    fun share(context: Context, entry: Entry) = perform {
        val uri = requireNotNull(folder.provider).uri(entry.path)
        val send = Intent(Intent.ACTION_SEND).apply {
            type = context.contentResolver.getType(uri) ?: "application/octet-stream"
            putExtra(Intent.EXTRA_STREAM, uri)
            clipData = ClipData.newRawUri(entry.title, uri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        context.startActivity(Intent.createChooser(send, entry.title))
    }
}

private suspend fun Folder.reconcile(old: String, next: String?) {
    refresh()
    fun moved(path: String): String? {
        if (path != old && !path.startsWith("$old/")) return path
        return next?.plus(path.removePrefix(old))
    }
    val directories = ui.expanded.mapNotNull(::moved)
    ui.expanded.clear()
    ui.expanded.addAll(directories)
    ui.tabs.all.forEach { tab ->
        tab.updateHistory { entry -> moved(entry.path)?.let(files::get) }
        val path = tab.page?.entry?.path ?: return@forEach
        val entry = moved(path)?.let(files::get)
        tab.reload(entry?.let { read(it) })
    }
}
