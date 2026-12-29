package build.mycelium.datalith

import build.mycelium.datalith.core.start
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class CloudListingTest : CloudFixture() {
    @Test fun skippedFilesAreReportedOnce() = runBlocking {
        start(context.filesDir.path)
        cloud("duplicate")
        cloud("partial")
        cloud("slash")
        Folder(open()).use { folder ->
            folder.loadTree()
            assertEquals(setOf("Note.md"), folder.files.keys)
            folder.refresh()
            assertEquals(setOf("Note.md"), folder.files.keys)
            assertEquals(1, folder.ui.notices.size)
        }
    }

    @Test fun ambiguousOrPartialItemsCannotHideOtherFilesOrBeReplaced() {
        for (scenario in listOf("duplicate", "partial", "slash")) {
            cloud("reset")
            cloud(scenario)
            val files = open()
            assertArrayEquals(old, files.read("Note.md"))
            val listing = files.list()
            val path = when (scenario) {
                "duplicate" -> "Double.md"
                "partial" -> "Partial.md"
                else -> "a/b.md"
            }
            if (scenario == "slash") {
                assertFalse(listing.any { it.path == path })
                assertTrue(listing.any { it.path == ".unlisted" })
            } else {
                assertFalse(listing.single { it.path == path }.available)
            }
            val expected = if (scenario == "partial") "Downloading" else "One"
            assertTrue(runCatching { files.write(path, expected.toByteArray(), next) }.isFailure)
            assertTrue(runCatching { files.create(path, false, next) }.isFailure)
            assertNotEquals("Second", cloud("flush").getString(path))
        }
    }
}
