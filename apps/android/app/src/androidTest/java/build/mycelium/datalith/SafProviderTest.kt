package build.mycelium.datalith

import android.net.Uri
import android.provider.DocumentsContract
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import org.junit.Assert.*
import org.junit.Test

class SafProviderTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val tree = Uri.parse(requireNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")) {
        "Pass the URI of a disposable folder opened with the document picker as scratchTree."
    })
    private val files = SafProvider(context, tree)
    private val directory = File(context.noBackupFilesDir, "provider-journal")
    private val path = "test-${UUID.randomUUID()}.md"
    private val old = "First".toByteArray()
    private val next = "Second".toByteArray()

    @Test fun replaceRenameAndDelete() {
        val moved = "moved-$path"
        files.create(path, false, old)
        files.write(path, old, next)
        assertArrayEquals(next, files.read(path))
        files.rename(path, moved)
        assertArrayEquals(next, files.read(moved))
        files.delete(moved, next)
        assertFalse(files.list().any { it.path == path || it.path == moved })
        assertNull(FileJournal(directory, tree).pending())
    }

    @Test fun interruptedReplacementRestoresTheBackup() {
        files.create(path, false, old)
        val record = FileJournal(directory, tree).begin(path, old, next)
        checkNotNull(DocumentsContract.renameDocument(context.contentResolver, files.uri(path), record.getString("backup")))
        checkRestored()
    }

    @Test fun interruptedDeletionRestoresJournalBytes() {
        files.create(path, false, old)
        FileJournal(directory, tree).begin(path, old, null)
        assertTrue(DocumentsContract.deleteDocument(context.contentResolver, files.uri(path)))
        checkRestored()
    }

    private fun checkRestored() {
        val reopened = SafProvider(context, tree)
        reopened.list()
        assertArrayEquals(old, reopened.read(path))
        assertNull(FileJournal(directory, tree).pending())
        reopened.delete(path, old)
    }

    @Test fun sharingAndEditingSerializeOnTheSameTree() {
        val share = SafProvider(context, Uri.parse(tree.toString()))
        assertSame(files.lock, share.lock)
    }
}
