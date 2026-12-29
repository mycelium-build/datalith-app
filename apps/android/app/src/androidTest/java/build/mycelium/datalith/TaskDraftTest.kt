package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class TaskDraftTest : CloudFixture() {
    @Test fun backKeepsTheDraftForItsOwnTaskOrAdd() = runBlocking {
        start(context.filesDir.path)
        val files = open()
        val text = "Plant\nWater\n"
        files.create("Garden.todotxt", false, text.toByteArray())
        Folder(files).use { folder ->
            folder.refresh()
            val page = folder.read(folder.files.getValue("Garden.todotxt"))
            val rows = tasks(text, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows
            val editor = TaskEditor(page, folder)
            editor.select(rows.first())
            editor.form!!.update(TaskFields("Plant roses"))
            editor.hide()
            editor.select(rows.last())
            assertEquals("Water", editor.form!!.fields.title)
            editor.select(rows.last())
            folder.ui.tasks.flush()
            assertEquals(text, folder.vault.readText(page.entry.path))
            editor.form!!.discard()
            editor.select(rows.first())
            assertEquals("Plant roses", editor.form!!.fields.title)
            editor.hide()
            editor.select()
            assertEquals("Plant roses", editor.form!!.fields.title)
            editor.form!!.discard()
        }
    }
}
