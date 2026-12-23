package build.mycelium.datalith

import android.net.Uri
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Supply -e scratchTree <persisted SAF tree URI> for real provider integration tests. */
@RunWith(Parameterized::class)
class ProviderTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val folder = Folder(context.contentResolver, tree)

    @Test fun hiddenChildProtectsTheEntireDirectory() {
        start(context.filesDir.path)
        val parent = UUID.randomUUID().toString()
        val data = "must survive".toByteArray()
        folder.create(parent, true, byteArrayOf())
        folder.create("$parent/Visible.md", false, data)
        folder.create("$parent/.hidden", false, data)
        MobileVault(folder, false).use { session ->
            session.openCatalog(tree.toString()).use { catalog ->
                assertFalse(session.entries().any { it.path == "$parent/.hidden" })
                while (catalog.state() == IndexState.LOADING) Thread.sleep(5)
                assertThrows(VaultException.UnlistedChildren::class.java) { catalog.deleteItem(parent) }
                assertArrayEquals(data, folder.read("$parent/Visible.md"))
                assertArrayEquals(data, folder.read("$parent/.hidden"))
            }
        }
        folder.delete("$parent/Visible.md", data)
        folder.delete("$parent/.hidden", data)
        folder.delete(parent, null)
    }

    @Test fun aNameTheProviderAdjustsIsPutBack() {
        val parent = UUID.randomUUID().toString()
        val data = "must keep its name".toByteArray()
        folder.create(parent, true, byteArrayOf())
        folder.create("$parent/note.md", false, data)
        folder.create("$parent/taken.md", false, data)
        val before = folder.list().map { it.path }.toSet()
        for (name in listOf("Note.md", "Taken.md", "Why?.md")) {
            assertThrows(VaultException.Conflict::class.java) { folder.rename("$parent/note.md", "$parent/$name") }
            assertEquals(name, before, folder.list().map { it.path }.toSet())
        }
        assertArrayEquals(data, folder.read("$parent/note.md"))
        folder.delete("$parent/note.md", data)
        folder.delete("$parent/taken.md", data)
        folder.delete(parent, null)
    }
}
