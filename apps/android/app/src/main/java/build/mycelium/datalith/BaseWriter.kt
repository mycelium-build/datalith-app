package build.mycelium.datalith

import androidx.compose.runtime.*
import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

class BaseWriter(private val folder: Folder, private val scope: CoroutineScope) {
    var busy by mutableStateOf(false)
        private set

    private fun perform(action: suspend () -> Unit) {
        if (busy) {
            folder.ui.notices.add(Notice("Wait for the current edit to finish.", true))
            return
        }
        busy = true
        scope.launch {
            try {
                action()
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                val message = if (e is VaultException.Conflict) "The file changed. Reopen it before saving."
                    else "Could not save this edit."
                folder.ui.notices.add(Notice(message, true))
            } finally {
                busy = false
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
        val destination = withContext(Dispatchers.IO) {
            prepare(folder.vault.readText(path)).use { edit ->
                edit.save()
                edit.path()
            }
        }
        actions.selected = null
        if (destination != path) folder.reconcile(path, destination)
        else {
            val tabs = folder.ui.tabs.all.filter { it.page?.entry?.path == path }
            if (tabs.isNotEmpty()) {
                val next = folder.read(folder.files.getValue(path))
                tabs.forEach { it.reload(next) }
            }
        }
        actions.generation++
    }

    fun newCard(actions: BaseActions, column: UInt) = perform {
        val path = withContext(Dispatchers.IO) { actions.data.request.createCard(column) }
        folder.refresh()
        actions.generation++
        actions.open(path)
    }
}
