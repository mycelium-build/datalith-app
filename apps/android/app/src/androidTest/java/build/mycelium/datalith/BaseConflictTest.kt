package build.mycelium.datalith

import build.mycelium.datalith.core.*
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class BaseConflictTest : CloudFixture() {
    @Test fun changedBaseCanBeReloadedOrSavedBesideTheOriginal() = runBlocking {
        start(context.filesDir.path)
        val files = open()
        val path = "Garden.base"
        val original = "views:\n  - type: table\n    name: Seeds\n"
        val other = original.replace("Seeds", "Flowers")
        val mine = original.replace("Seeds", "Bulbs")
        files.create(path, false, original.toByteArray())
        Folder(files).use { folder ->
            folder.refresh()
            val page = folder.read(folder.files.getValue(path))
            folder.ui.tabs.show(page, Visit.Open)
            val writer = BaseWriter(folder, this)
            files.write(path, original.toByteArray(), other.toByteArray())
            var failure: Any? = null
            writer.saveYaml(page, original, mine, { fail() }) { failure = it }
            while (writer.busy) delay(5)
            assertTrue(failure is VaultException.Conflict)
            assertEquals(other, folder.vault.readText(path))
            writer.resolveYaml(page, null, {}, { fail(it.message) })
            while (writer.busy) delay(5)
            assertEquals(other, page.text)
            assertEquals(setOf("Note.md", path), cloud("flush").keySet())
            writer.resolveYaml(page, mine, {}, { fail(it.message) })
            while (writer.busy) delay(5)
            val copy = checkNotNull(folder.ui.tabs.current.page)
            assertNotEquals(path, copy.entry.path)
            assertEquals(mine, folder.vault.readText(copy.entry.path))
            assertEquals(other, folder.vault.readText(path))
        }
    }
}
