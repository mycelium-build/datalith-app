package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

class TaskWrites(
    private val scope: CoroutineScope,
    private val save: suspend (String, String, String) -> Unit,
    private val pages: () -> List<Page>,
    private val notice: (Notice) -> Unit,
) {
    private class Write(val path: String, val before: String, val after: String, val saved: () -> Unit)
    private val queue = ArrayDeque<Write>()
    private var worker: Job? = null

    private fun publish(path: String, value: String) {
        pages().filter { it.entry.path == path }.forEach { it.text = value }
    }

    fun change(page: Page, edit: (String) -> String?) {
        val path = page.entry.path
        val before = pages().firstOrNull { it.entry.path == path }?.text ?: page.text.orEmpty()
        val after = edit(before)
        if (after == null) notice(Notice("The task list changed. Check the list and try again.", true))
        else if (after != before) enqueue(path, before, after) {}
    }

    fun delete(page: Page, source: String, row: TaskRow) {
        val deletion = deleteTask(source, row.line)
        if (deletion == null || page.text != source) {
            notice(Notice("The task could not be deleted.", true))
            return
        }
        enqueue(page.entry.path, source, deletion.source) {
            notice(Notice("Deleted " + row.description.ifBlank { row.tags }, false) {
                change(page) { current -> undoTaskDeletion(current, deletion) }
            })
        }
    }

    private fun enqueue(path: String, before: String, after: String, saved: () -> Unit) {
        queue.addLast(Write(path, before, after, saved))
        publish(path, after)
        if (worker?.isActive != true) worker = scope.launch { drain() }
    }

    private suspend fun drain() {
        while (queue.isNotEmpty()) {
            val write = queue.removeFirst()
            try {
                save(write.path, write.before, write.after)
                write.saved()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                queue.removeAll { it.path == write.path }
                publish(write.path, write.before)
                notice(Notice("Could not save " + write.path + ". Unsaved task changes were reverted.", true))
            }
        }
    }

    suspend fun flush() { worker?.join() }
    fun whenFinished(close: () -> Unit) {
        worker?.invokeOnCompletion { close() } ?: close()
    }
}
