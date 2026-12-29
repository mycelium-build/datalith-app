package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class TaskFormTest {
    @Test fun onlyTheFirstProjectAndContextLeaveTheTitle() = runBlocking {
        var disk = "Plan étape:2 file:/tmp/x +dev +urgent @desk @home cost:20\n"
        val entry = fileTree(listOf("Sample.todotxt"), emptyList()).single()
        val page = Page(entry, text = disk)
        val writes = TaskWrites(this, { _, _, after -> disk = after }, { listOf(page) }, {})
        val row = tasks(disk, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows.single()
        val edit = TaskForm(page, row, writes) {}
        assertEquals("Plan étape:2 file:/tmp/x +urgent @home", edit.fields.title)
        edit.update(edit.fields.copy(title = edit.fields.title.replace(" +urgent", "")))
        edit.save(true)
        writes.flush()
        assertEquals("Plan étape:2 file:/tmp/x @home +dev @desk cost:20\n", disk)
    }

    @Test fun editAndAppendSiblingsKeepTheRestOfTheFile() = runBlocking {
        var disk = "(B) 2025-02-01 Buy +Garden +Extra @Home cost:20 id:42\r\n  Soil\r\nNext\r\n"
        val entry = fileTree(listOf("Sample.todotxt"), emptyList()).single()
        val page = Page(entry, text = disk)
        val writes = TaskWrites(this, { _, before, after ->
            assertEquals(disk, before)
            disk = after
        }, { listOf(page) }, {})
        fun rows() = tasks(disk, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows
        val edit = TaskForm(page, rows().first(), writes) {}
        val update = edit.fields.copy(title = edit.fields.title.replace("Buy", "Collect"), priority = "A", due = "2026-03-04", project = "School")
        edit.update(update)
        edit.save(true)
        writes.flush()
        assertTrue(disk.startsWith("(A) 2025-02-01 Collect "))
        for (word in listOf("+School", "+Extra", "@Home", "cost:20", "id:42", "due:2026-03-04")) {
            assertTrue(disk.substringBefore('\r').contains(word))
        }
        val child = TaskForm(page, rows().first(), writes, child = true) {}
        for (name in listOf("Seeds", "Pots", "Water")) {
            child.update(TaskFields(title = name))
            child.save(false)
            writes.flush()
            assertEquals("", child.fields.title)
        }
        assertEquals(listOf("Soil", "Seeds", "Pots", "Water", "Next"), rows().drop(1).map { it.description })
        assertEquals(listOf(0, 1, 1, 1, 1, 0), rows().map { it.depth.toInt() })
        assertEquals(6, Regex("\\r\\n").findAll(disk).count())
        assertTrue(disk.endsWith("\r\nNext\r\n"))
    }
}
