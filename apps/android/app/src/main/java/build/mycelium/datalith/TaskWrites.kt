package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.*

internal class TaskSaveProblem(
    message: String, val local: String, val retry: (() -> Unit)? = null, val leave: () -> Unit = {},
) : Notice(message, true)

class TaskWrites(
    private val scope: CoroutineScope,
    private val save: suspend (String, String, String) -> Unit,
    private val pages: () -> List<Page>,
    private val notice: (Notice) -> Unit,
    private val reload: suspend (String) -> String? = { null },
) {
    private class Pending(val path: String) {
        val writes = MobileTaskWrites()
        val callbacks = ArrayDeque<(Boolean) -> Unit>()
        var paused = false

        fun complete(count: Int, saved: Boolean) {
            repeat(count) { callbacks.removeFirst()(saved) }
        }
    }

    private val pending = linkedMapOf<String, Pending>()
    private var worker: Job? = null
    internal val busy get() = pending.isNotEmpty()
    internal fun local(path: String) = pending[path]?.writes?.batch()?.data

    private fun publish(path: String, value: String) {
        pages().filter { it.entry.path == path }.forEach { it.text = value }
    }

    fun change(page: Page, line: ULong, edit: (String, ULong) -> String?) {
        val path = page.entry.path
        val before = pages().firstOrNull { it.entry.path == path }?.text ?: page.text.orEmpty()
        val after = edit(before, line)
        if (after == null) notice(Notice("The task list changed. Check the list and try again.", true))
        else if (after != before) enqueue(path, before, after, { source ->
            unchangedTaskLine(before, line, source)?.let { edit(source, it) }
        }) {}
    }

    fun delete(page: Page, source: String, row: TaskRow, result: (Boolean) -> Unit) {
        val original = deleteTask(source, row.line)
        if (original == null || page.text != source) {
            result(false)
            return
        }
        var deletion: TaskDeletion = original
        val path = page.entry.path
        enqueue(path, source, original.source, { latest ->
            val replay = matchingDeletion(original, row.line, latest)
            if (replay != null) deletion = replay
            replay?.source
        }) { saved ->
            result(saved)
            if (saved) deleted(path, page, row, deletion)
        }
    }

    private fun deleted(path: String, page: Page, row: TaskRow, deletion: TaskDeletion) {
        val title = row.description.ifBlank { row.tags }
        val suffix = when (val children = deletion.removed.size - 1) {
            0 -> ""
            1 -> " and 1 subtask"
            else -> " and $children subtasks"
        }
        notice(Notice("Deleted “$title”$suffix", false) { done ->
            val current = pages().firstOrNull { it.entry.path == path }?.text ?: page.text.orEmpty()
            val restored = undoTaskDeletion(current, deletion)
            if (restored == null) notice(Notice("The list changed. This task couldn’t be restored.", true))
            else enqueue(path, current, restored, { undoTaskDeletion(it, deletion) }) { if (it) done() }
        })
    }

    fun submit(page: Page, before: String, after: String, edit: (String) -> String?, result: (Boolean) -> Unit) {
        when {
            page.text != before -> result(false)
            before == after -> result(true)
            else -> enqueue(page.entry.path, before, after, edit, result)
        }
    }

    private fun enqueue(path: String, before: String, after: String, edit: (String) -> String?, result: (Boolean) -> Unit) {
        val file = pending.getOrPut(path) { Pending(path) }
        file.writes.submit(before, after, object : TaskReapply {
            override fun apply(source: String) = edit(source)
        })
        file.callbacks.addLast(result)
        publish(path, after)
        start()
    }

    private fun start() {
        if (worker?.isActive == true) return
        worker = scope.launch(start = CoroutineStart.LAZY) { drain() }
        worker?.start()
    }

    private suspend fun drain() {
        while (true) {
            val file = pending.values.firstOrNull { !it.paused } ?: return
            try {
                persist(file)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                pause(file)
            }
        }
    }

    private suspend fun persist(file: Pending) {
        val writes = file.writes
        var retried = false
        while (!writes.isEmpty()) {
            val batch = checkNotNull(writes.batch())
            try {
                save(file.path, batch.expected, batch.data)
            } catch (_: VaultException.Conflict) {
                reconcile(file, checkNotNull(reload(file.path)))
                if (pending[file.path] !== file) return
                if (retried) return pause(file)
                retried = true
                continue
            }
            writes.confirm(batch.count)
            complete(file, batch.count.toInt())
            return
        }
    }

    private fun reconcile(file: Pending, latest: String) {
        val writes = file.writes
        when (writes.reconcile(latest)) {
            TaskReconciliation.SAVED -> {
                publish(file.path, latest)
                complete(file, file.callbacks.size)
            }
            TaskReconciliation.RETRY -> {
                val remaining = checkNotNull(writes.batch())
                publish(file.path, remaining.data)
                complete(file, file.callbacks.size - remaining.count.toInt())
            }
            TaskReconciliation.CONFLICT -> {
                val local = checkNotNull(writes.batch()).data
                abandon(file, latest)
                notice(TaskSaveProblem("A task in ${file.path} changed elsewhere. Your list wasn’t saved.", local))
            }
        }
    }

    private fun complete(file: Pending, count: Int) {
        if (file.writes.isEmpty()) remove(file)
        file.complete(count, true)
    }

    private fun remove(file: Pending) {
        pending.remove(file.path)
        file.writes.close()
    }

    private fun abandon(file: Pending, latest: String) {
        remove(file)
        publish(file.path, latest)
        file.complete(file.callbacks.size, false)
    }

    private fun pause(file: Pending) {
        val batch = checkNotNull(file.writes.batch())
        file.paused = true
        notice(TaskSaveProblem("Couldn’t save ${file.path}.", batch.data,
            retry = { file.paused = false; start() },
            leave = { abandon(file, batch.expected) }))
    }

    suspend fun flush() { worker?.join() }
    fun whenFinished(close: () -> Unit) {
        worker?.invokeOnCompletion { close() } ?: close()
    }
}
