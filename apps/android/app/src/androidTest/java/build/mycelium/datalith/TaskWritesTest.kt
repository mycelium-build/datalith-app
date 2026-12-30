package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class TaskWritesTest : CloudFixture() {
    @Test fun retryOnlyAnUnchangedUniqueTaskAfterReload() = runBlocking {
        suspend fun tick(other: String, expected: String, warnings: Int) {
            var disk = other
            val page = Page(Entry("T.todotxt", "", "T", "todo", false, true), text = "Plant\nWater\n")
            val notices = mutableListOf<Notice>()
            val writes = TaskWrites(this, { _, before, after ->
                if (before != disk) throw build.mycelium.datalith.core.VaultException.Conflict()
                disk = after
            }, { listOf(page) }, { notices.add(it) }, { disk })
            writes.change(page, 1uL) { text, _ -> text.replace("Water", "x Water") }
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
            writes.change(page, 0uL) { text, _ -> text.replaceRange(i, i + 1, "1") }
            yield()
        }
        assertEquals("1111", page.text)
        assertEquals("0000", disk)
        ready.complete(Unit)
        writes.flush()
        assertEquals("1111", disk)
    }

    @Test fun queuedEditsReconcileWithTheFileAndKeepTheLocalCopy() = runBlocking {
        start(context.filesDir.path)
        val files = open()
        val path = "Garden.todotxt"
        val initial = "Plant\nWater\nWeed\n"
        files.create(path, false, initial.toByteArray())
        Folder(files).use { folder ->
            folder.refresh()
            val vault = folder.vault
            val page = folder.read(folder.files.getValue(path))
            val notices = mutableListOf<Notice>()
            val gate = CompletableDeferred<Unit>()
            var loseConfirmation = false
            val writes = TaskWrites(this, { name, before, after ->
                gate.await()
                vault.save(name, before, after)
                if (loseConfirmation) throw java.io.IOException()
            }, { listOf(page) }, { notices.add(it) }, { vault.readText(it) })
            fun add(title: String) {
                val form = TaskForm(page, null, writes) {}
                form.update(TaskFields(title))
                form.save(true)
            }
            fun tick() = writes.change(page, 1uL) { source, line -> toggleTask(source, line, "2026-03-01") }
            add("Mulch")
            yield()
            add("Mulch")
            tick()
            val weed = tasks(page.text!!, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows.single { it.description == "Weed" }
            TaskForm(page, weed, writes) {}.delete()
            assertEquals(initial, vault.readText(path))
            gate.complete(Unit)
            writes.flush()
            val added = java.time.LocalDate.now().toString() + " Mulch\n"
            val saved = "Plant\nx 2026-03-01 Water\n" + added + added
            assertEquals(saved, vault.readText(path))
            assertEquals(saved, page.text)

            val outside = "Dig\n" + saved
            files.write(path, saved.toByteArray(), outside.toByteArray())
            tick()
            writes.flush()
            val merged = "Dig\nPlant\nWater\n" + added + added
            assertEquals(merged, vault.readText(path))
            assertEquals(merged, page.text)

            val removed = merged.replace("Plant\n", "")
            files.write(path, merged.toByteArray(), removed.toByteArray())
            tick()
            writes.flush()
            assertEquals(removed, vault.readText(path))
            assertEquals(removed, page.text)
            val conflict = notices.filterIsInstance<TaskSaveProblem>().single()
            assertEquals(merged.replace("Plant", "x 2026-03-01 Plant"), conflict.local)

            loseConfirmation = true
            add("Mulch")
            writes.flush()
            assertEquals(removed + added, vault.readText(path))
            assertEquals(removed + added, writes.local(path))
            loseConfirmation = false
            checkNotNull((notices.last() as TaskSaveProblem).retry).invoke()
            writes.flush()
            assertEquals(removed + added, vault.readText(path))
            assertFalse(writes.busy)
        }
    }
}
