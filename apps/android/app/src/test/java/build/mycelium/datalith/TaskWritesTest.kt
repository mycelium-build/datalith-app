package build.mycelium.datalith

import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class TaskWritesTest {
    @Test fun rapidChangesAccumulateWhileStorageIsBusy() = runBlocking {
        var disk = "0000"
        val page = Page(Entry("T.todotxt", "", "T", "todo", false, true), text = disk)
        val ready = CompletableDeferred<Unit>()
        val writes = TaskWrites(this, { _, before, after ->
            ready.await()
            assertEquals(disk, before)
            disk = after
        }, { listOf(page) }, { fail(it.text) })
        repeat(4) { i ->
            writes.change(page) { it.replaceRange(i, i + 1, "1") }
            yield()
        }
        assertEquals("1111", page.text)
        assertEquals("0000", disk)
        ready.complete(Unit)
        writes.flush()
        assertEquals("1111", disk)
    }
}
