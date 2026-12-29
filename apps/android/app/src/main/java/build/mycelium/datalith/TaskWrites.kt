package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

class TaskWrites(
    private val scope: CoroutineScope,
    private val save: suspend (String, String, String) -> Unit,
    private val pages: () -> List<Page>,
    private val notice: (Notice) -> Unit,
    private val reload: suspend (String) -> String? = { null },
) {
    private class Write(val path: String, val before: String, val after: String, val saved: () -> Unit, val failed: (() -> Unit)?)
    private val queue = ArrayDeque<Write>()
    private var worker: Job? = null
    internal val busy get() = worker?.isActive == true

    private fun publish(path: String, value: String) {
        pages().filter { it.entry.path == path }.forEach { it.text = value }
    }

    fun change(page: Page, edit: (String) -> String?) {
        val path = page.entry.path
        val before = pages().firstOrNull { it.entry.path == path }?.text ?: page.text.orEmpty()
        val after = edit(before)
        if (after == null) notice(Notice("The task list changed. Check the list and try again.", true))
        else if (after != before) enqueue(path, before, after, {}, {
            val current = page.text.orEmpty()
            val retry = if (current != before) reapplyTick(before, after, current) else null
            if (retry != null) enqueue(path, current, retry, {})
            else notice(Notice("Couldn’t save $path. Unsaved task changes were reverted.", true))
        })
    }

    private fun reapplyTick(before: String, after: String, current: String): String? {
        val old = before.split('\n')
        val next = after.split('\n')
        if (old.size != next.size) return null
        val index = old.indices.singleOrNull { old[it] != next[it] } ?: return null
        val lines = current.split('\n').toMutableList()
        val target = unchangedTask(old, index, lines) ?: return null
        lines[target] = next[index]
        return lines.joinToString("\n")
    }

    fun delete(page: Page, source: String, row: TaskRow, result: (Boolean) -> Unit) {
        val deletion = deleteTask(source, row.line)
        if (deletion == null || page.text != source) {
            result(false)
            return
        }
        enqueue(page.entry.path, source, deletion.source, {
            result(true)
            val title = row.description.ifBlank { row.tags }
            val children = deletion.removed.size - 1
            val suffix = when (children) {
                0 -> ""
                1 -> " and 1 subtask"
                else -> " and $children subtasks"
            }
            notice(Notice("Deleted “$title”$suffix", false) { done ->
                val path = page.entry.path
                val current = pages().firstOrNull { it.entry.path == path }?.text ?: page.text.orEmpty()
                val restored = undoTaskDeletion(current, deletion)
                if (restored == null) notice(Notice("The list changed. This task couldn’t be restored.", true))
                else enqueue(path, current, restored, done)
            })
        }, { result(false) })
    }

    fun submit(page: Page, before: String, after: String, result: (Boolean) -> Unit) {
        when {
            page.text != before -> result(false)
            before == after -> result(true)
            else -> enqueue(page.entry.path, before, after, { result(true) }, { result(false) })
        }
    }

    private fun enqueue(path: String, before: String, after: String, saved: () -> Unit, failed: (() -> Unit)? = null) {
        queue.addLast(Write(path, before, after, saved, failed))
        publish(path, after)
        if (!busy) worker = scope.launch { drain() }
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
                val dropped = listOf(write) + queue.filter { it.path == write.path }
                queue.removeAll { it.path == write.path }
                publish(write.path, latest(write))
                dropped.forEach { it.failed?.invoke() }
                if (dropped.any { it.failed == null })
                    notice(Notice("Couldn’t save " + write.path + ". Unsaved task changes were reverted.", true))
            }
        }
    }

    private suspend fun latest(write: Write): String = try {
        reload(write.path) ?: write.before
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        write.before
    }

    suspend fun flush() { worker?.join() }
    fun whenFinished(close: () -> Unit) {
        worker?.invokeOnCompletion { close() } ?: close()
    }
}
