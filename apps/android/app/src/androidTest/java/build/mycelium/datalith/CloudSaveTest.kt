package build.mycelium.datalith

import build.mycelium.datalith.core.VaultException
import org.junit.Assert.*
import org.junit.Test

class CloudSaveTest : CloudFixture() {
    @Test fun anUploadKeepsOnlyTheIncomingBytesAndOriginalDigest() {
        journal.beginUpload("Note.md", open().uri("Note.md"), old, next)
        val pending = checkNotNull(journal.pending())
        assertEquals(digest(old), pending.getString("old"))
        assertArrayEquals(next, journal.uploadBytes(pending))
        assertThrows(java.io.FileNotFoundException::class.java) { journal.deletedBytes() }
    }

    @Test fun delayedUploadUpdatesTheSameDocument() {
        val files = open()
        val original = files.uri("Note.md")
        files.write("Note.md", old, next)
        assertArrayEquals(next, files.read("Note.md"))
        val remote = cloud("flush")
        assertEquals("Second", remote.getString("Note.md"))
        assertEquals(setOf("Note.md"), remote.keySet())
        assertEquals(original, files.uri("Note.md"))
        assertNull(journal.pending())
    }

    @Test fun staleListingAfterRenameCannotBlockSaving() {
        val files = open()
        cloud("lag")
        files.write("Note.md", old, next)
        assertEquals("Second", cloud("flush").getString("Note.md"))
    }

    @Test fun anExternalEditIsNeverOverwritten() {
        val files = open()
        cloud("outside")
        assertThrows(VaultException.Conflict::class.java) { files.write("Note.md", old, next) }
        assertEquals("Outside", files.read("Note.md").decodeToString())
    }

    @Test fun interruptedUploadRecoversAfterReopening() {
        val files = open()
        cloud("cut")
        assertTrue(runCatching { files.write("Note.md", old, next) }.isFailure)
        assertNotNull(journal.pending())
        cloud("online")
        assertArrayEquals(next, open().read("Note.md"))
        assertEquals("Second", cloud("flush").getString("Note.md"))
        assertNull(journal.pending())
    }

    @Test fun failedCreationNeverReappearsOrDeletesAnotherWritersText() {
        val files = open()
        for (mode in listOf("refuse", "rename", "filled")) {
            cloud(mode)
            val path = "$mode.md"
            assertTrue(runCatching { files.create(path, false, next) }.isFailure)
            assertNull(journal.pending())
            files.list()
            val remote = cloud("flush")
            assertEquals(if (mode == "refuse") null else "Existing", remote.getString(path))
            assertEquals(if (mode == "filled") "Other" else null, remote.getString("Adjusted.md"))
            assertFalse("Second" in remote.keySet().map { remote.getString(it) })
        }
    }

    @Test fun createUploadsToItsFinalName() {
        val files = open()
        files.create("New.md", false, next)
        val remote = cloud("flush")
        assertEquals("Second", remote.getString("New.md"))
        assertEquals(setOf("Note.md", "New.md"), remote.keySet())
    }

    @Test fun deleteDoesNotRequireRenamePermission() {
        cloud("fixed")
        val files = open()
        files.delete("Note.md", old)
        assertTrue(cloud("flush").isEmpty)
    }

    @Test fun recoveryKeepsAnOutsideEditAndACopyOfTheDraft() {
        val files = open()
        cloud("cut")
        assertTrue(runCatching { files.write("Note.md", old, next) }.isFailure)
        cloud("online")
        cloud("outside")
        val reopened = open()
        assertEquals("Outside", reopened.read("Note.md").decodeToString())
        assertArrayEquals(next, reopened.read("Note 1.md"))
        assertNull(journal.pending())
    }
}
