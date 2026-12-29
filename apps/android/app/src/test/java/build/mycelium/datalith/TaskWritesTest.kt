package build.mycelium.datalith

import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class TaskWritesTest {
    @Test fun retryOnlyAnUnchangedUniqueTaskAfterReload() = runBlocking {
        suspend fun tick(other: String, expected: String, warnings: Int) {
            var disk = other
            val page = Page(Entry("T.todotxt", "", "T", "todo", false, true), text = "Plant\nWater\n")
            val notices = mutableListOf<Notice>()
            val writes = TaskWrites(this, { _, before, after ->
                if (before != disk) throw build.mycelium.datalith.core.VaultException.Conflict()
                disk = after
            }, { listOf(page) }, { notices.add(it) }, { disk })
            writes.change(page) { it.replace("Water", "x Water") }
            writes.flush()
            assertEquals(expected, disk)
            assertEquals(disk, page.text)
            assertEquals(warnings, notices.size)
        }
        tick("Dig\nPlant\nWater\n", "Dig\nPlant\nx Water\n", 0)
        tick("Plant\nWater twice\n", "Plant\nWater twice\n", 1)
        tick("Water\nPlant\nWater\n", "Water\nPlant\nWater\n", 1)
    }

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
