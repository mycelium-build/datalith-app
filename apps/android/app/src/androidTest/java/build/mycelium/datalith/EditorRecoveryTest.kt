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
}
