package build.mycelium.datalith

import build.mycelium.datalith.core.Entry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class DraftTest {
    @Test fun failedSaveDoesNotAdvanceTheExpectedText() = runBlocking {
        val page = Page(Entry("A.md", "", "A", "note", false, true), source = "first")
        val draft = Draft(page, 0)
        draft.change("second")
        assertTrue(runCatching { draft.save { _, _ -> error("write failed") } }.isFailure)
        draft.save { previous, next ->
            assertEquals("first", previous)
            assertEquals("second", next)
            draft.change("third")
        }
        draft.save { previous, next ->
            assertEquals("second", previous)
            assertEquals("third", next)
        }
    }
}
