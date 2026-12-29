package build.mycelium.datalith

import build.mycelium.datalith.core.VaultException
import build.mycelium.datalith.core.start
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class CloudRetryTest : CloudFixture() {
    @Test fun typingAtTheStartPreservesTheUtf8ByteOrderMark() = runBlocking {
        start(context.filesDir.path)
        val files = open()
        val path = "Garden.md"
        files.create(path, false, "\uFEFFSeeds\n".toByteArray())
        Folder(files).use { folder ->
            folder.refresh()
            val page = folder.read(folder.files.getValue(path))
            folder.ui.editing.begin(page, 0)
            val draft = checkNotNull(folder.ui.editing.draft)
            draft.change(draft.source.replaceRange(draft.start, draft.end, "New "))
            assertTrue(draft.flush(folder))
            assertArrayEquals("\uFEFFNew Seeds\n".toByteArray(), files.read(path))
        }
    }

    @Test fun continueAfterFailedReadback() = retry(listOf("miss"))

    @Test fun continueAfterThreeInterruptions() = retry(listOf("short", "miss", "short"))

    @Test fun anotherWriterStillCausesAConflict() = retry(listOf("short"), outside = true)

    private fun retry(failures: List<String>, outside: Boolean = false) = runBlocking {
        start(context.filesDir.path)
        Folder(open()).use { folder ->
            folder.loadTree()
            val page = folder.read(folder.files.getValue("Note.md"))
            val editing = folder.ui.editing
            editing.begin(page, page.source.length)
            val draft = checkNotNull(editing.draft)
            try {
                for ((index, failure) in failures.withIndex()) {
                    cloud(failure)
                    draft.change(draft.source + " change $index")
                    assertFalse(draft.flush(folder))
                    assertTrue("Unexpected conflict after failure $index: ${draft.error}", draft.canAutosave)
                }
                if (outside) cloud("outside")
                val latest = draft.source + " final"
                draft.change(latest)
                val saved = draft.flush(folder)
                assertEquals(latest, draft.source)
                if (outside) {
                    assertFalse(saved)
                    assertTrue(draft.error is VaultException.Conflict)
                } else {
                    assertTrue("Retry failed: ${draft.error}", saved)
                    assertNull(draft.error)
                }
                val expected = if (outside) "Outside" else latest
                assertEquals(expected, folder.vault.readText("Note.md"))
                val remote = cloud("flush")
                assertEquals(setOf("Note.md"), remote.keySet())
                assertEquals(expected, remote.getString("Note.md"))
                assertNull(journal.pending())
            } finally {
                draft.clearLocal()
            }
        }
        Unit
    }
}
