package build.mycelium.datalith

import android.net.Uri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class EditorRecoveryTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val tree = Uri.parse(requireNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")))
    private val files = SafProvider(context, tree)

    @Test fun textTypedAfterAFailureSurvivesReopening() = runBlocking {
        start(context.filesDir.path)
        val path = "test-${UUID.randomUUID()}.md"
        files.create(path, false, "start".toByteArray())
        Folder(files).use { folder ->
            folder.loadTree()
            folder.refresh()
            val page = folder.read(folder.files.getValue(path))
            val editor = folder.ui.editing
            editor.begin(page, 0)
            val draft = checkNotNull(editor.draft)
            draft.change("next")
            files.rename(path, "away-$path")
            try {
                assertFalse(draft.flush(folder))
                draft.change("continued")
            } finally {
                files.rename("away-$path", path)
            }
            val restored = Editing(folder)
            restored.begin(page, 0)
            val current = checkNotNull(restored.draft)
            assertEquals("continued", current.source)
            assertTrue(current.flush(folder))
            assertNull(current.error)
            assertEquals("continued", folder.vault.readText(path))
            files.delete(path, "continued".toByteArray())
        }
    }

    @Test fun refreshedTaskListUsesOnlyTheUnchangedTask() = runBlocking {
        val initial = "Mint\nRose\nSun\n"
        val entry = fileTree(listOf("Sample.todotxt"), emptyList()).single()
        val page = Page(entry, text = initial)
        val row = tasks(initial, TextKey.ALL, "", TextKey.FILE_ORDER, false, "").rows[1]
        var closed = false
        var disk = "New\n$initial"
        val writes = TaskWrites(this, { _, before, after ->
            assertEquals(disk, before)
            disk = after
        }, { listOf(page) }, {})
        fun form() = TaskForm(page, row, writes) { closed = true }
        val untouched = form()
        val modified = form()
        val deletion = form()
        page.text = disk
        untouched.save(true)
        assertTrue(closed)
        modified.fields = modified.fields.copy(title = "Lake")
        modified.save(true)
        writes.flush()
        assertEquals("New\nMint\nLake\nSun\n", disk)
        closed = false
        deletion.delete()
        writes.flush()
        assertFalse(closed)
        assertEquals("New\nMint\nLake\nSun\n", disk)
    }
}
