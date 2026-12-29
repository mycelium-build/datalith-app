package build.mycelium.datalith

import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

class BaseWriter(private val folder: Folder, private val scope: CoroutineScope) {
    var busy by mutableStateOf(false)
        private set

    var cell by mutableStateOf<CellDraft?>(null)
    var generation by mutableIntStateOf(0)
        private set

    fun finishCell(next: () -> Unit = {}) {
        val edit = cell
        if (edit == null) return next()
        if (busy) return
        val replacement = edit.value.text.toString()
        if (replacement == edit.original) {
            cell = null
            return next()
        }
        val expected = edit.expected ?: return
        edit.validation?.let {
            edit.failure = it
            return
        }
        edit.failure = null
        val key = edit.input
        perform {
            saveEdit(key.row.path) {
                edit.data.request.editCell(key.row.index, key.column.toUInt(), expected, replacement)
            }
            cell = null
            next()
        }
    }

    private fun perform(failure: ((Exception) -> Unit)? = null, action: suspend () -> Unit) {
        if (busy) {
            folder.ui.notices.add(Notice("Wait for the current edit to finish.", true))
            return
        }
        busy = true
        scope.launch(start = CoroutineStart.UNDISPATCHED) {
            try {
                action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val message = e.vaultMessage()
                val editing = cell
                when {
                    failure != null -> failure(e)
                    editing != null -> editing.failure = message
                    else -> folder.ui.notices.add(Notice(message, true))
                }
            } finally {
                busy = false
            }
        }
    }

    fun saveYaml(page: Page, expected: String, next: String, done: () -> Unit, failure: (Exception) -> Unit) = perform(failure) {
        val issue = withContext(Dispatchers.IO) {
            val error = validateBase(next)
            if (error == null) folder.vault.editBase(page.entry.path, expected, next).use { it.save() }
            else folder.vault.save(page.entry.path, expected, next)
            error
        }
        if (issue != null) folder.ui.notices.add(Notice("Saved with a YAML error.", false))
        folder.ui.tabs.all.mapNotNull { it.page }.filter { it.entry == page.entry }.forEach { it.text = next }
        done()
    }

    fun resolveYaml(page: Page, copy: String?, done: () -> Unit, failure: (Exception) -> Unit) = perform(failure) {
        val path = page.entry.path
        val latest = withContext(Dispatchers.IO) { folder.vault.readText(path) }
        val created = copy?.let { withContext(Dispatchers.IO) { folder.vault.saveCopy(path, it) } }
        val replacement = created?.let {
            folder.refresh()
            folder.read(folder.files.getValue(it))
        }
        folder.ui.tabs.all.mapNotNull { it.page }.filter { it.entry == page.entry }.forEach { it.text = latest }
        if (replacement != null) folder.ui.tabs.show(replacement, Visit.Open)
        done()
    }

    fun moveCard(data: BaseData, row: BaseRecord, column: Int, saved: () -> Unit, reset: () -> Unit) = perform(failure = {
        reset()
        folder.ui.notices.add(Notice("Couldn’t move the card. ${it.vaultMessage()}", true))
    }) {
        saveEdit(row.path) { data.request.moveCard(row.index, column.toUInt(), folder.vault.readText(row.path)) }
        saved()
    }

    private suspend fun saveEdit(path: String, prepare: () -> BaseEdit) {
        val destination = withContext(Dispatchers.IO) {
            prepare().use { edit ->
                edit.save()
                edit.path()
            }
        }
        if (destination != path) folder.reconcile(path, destination)
        else {
            val tabs = folder.ui.tabs.all.filter { it.page?.entry?.path == path }
            if (tabs.isNotEmpty()) {
                val next = folder.read(folder.files.getValue(path))
                tabs.forEach { it.reload(next) }
            }
        }
        generation++
    }

    fun newCard(actions: BaseActions, column: UInt) = perform {
        val path = withContext(Dispatchers.IO) { actions.data.request.createCard(column) }
        folder.refresh()
        generation++
        actions.open(path)
    }
}
