package build.mycelium.datalith

import android.net.Uri
import android.provider.DocumentsContract
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.text.Normalizer
import java.util.UUID
import java.util.concurrent.Executors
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
    private val folder = Folder(context, tree)

    @Test fun aWriterRecreatingTheOriginalNameWins() {
        val parent = UUID.randomUUID().toString()
        val path = "$parent/Note.md"
        folder.create(parent, true, byteArrayOf())
        folder.create(path, false, "start".toByteArray())
        val resolver = context.contentResolver
        var raced = false
        val saving = Folder(context, tree) { step ->
            if (step == "backed-up") {
                val outside = requireNotNull(DocumentsContract.createDocument(
                    resolver, folder.uri(parent), "application/octet-stream", "Note.md"))
                requireNotNull(resolver.openOutputStream(outside, "wt")).use { it.write("outside".toByteArray()) }
                raced = true
            }
        }
        saving.list()
        assertThrows(VaultException.Conflict::class.java) {
            saving.write(path, "start".toByteArray(), "inside".toByteArray())
        }
        assertTrue(raced)
        val more = folder.list().filter { it.path.startsWith("$parent/") }
        assertEquals("outside", String(folder.read(path)))
        assertTrue(more.none { "Datalith-" in it.path })
        assertTrue(more.any { String(folder.read(it.path)) == "start" })
        more.forEach { folder.delete(it.path, folder.read(it.path)) }
        folder.delete(parent, null)
    }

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

    @Test fun accentedNamesAreKeptExactly() {
        val data = "accents".toByteArray()
        val changed = "accents changed".toByteArray()
        for (form in listOf(Normalizer.Form.NFC, Normalizer.Form.NFD)) {
            fun name(text: String) = Normalizer.normalize(text, form)
            val parent = "${UUID.randomUUID()}"
            val inner = "$parent/${name("Réservé")}"
            fun names() = folder.list().map { it.path }.filter { it.startsWith("$parent/") }.toSet()
            folder.create(parent, true, byteArrayOf())
            folder.create(inner, true, byteArrayOf())
            val first = "$parent/${name("Été.md")}"
            val second = "$parent/${name("Réunion.md")}"
            val moved = "$inner/${name("Réunion.md")}"
            folder.create(first, false, data)
            assertEquals(setOf(inner, first), names())
            folder.write(first, data, changed)
            assertArrayEquals(changed, folder.read(first))
            folder.rename(first, second)
            assertEquals(setOf(inner, second), names())
            folder.rename(second, moved)
            assertEquals(setOf(inner, moved), names())
            assertArrayEquals(changed, folder.read(moved))
            // A name the provider may refuse or change: exactly this one, or nothing at all.
            val question = "$inner/Pourquoi ?.md"
            val renamed = runCatching { folder.rename(moved, question) }.isSuccess
            assertEquals(setOf(inner, if (renamed) question else moved), names())
            if (renamed) folder.rename(question, moved)
            val created = runCatching { folder.create(question, false, data) }.isSuccess
            assertEquals(setOf(inner, moved) + if (created) setOf(question) else emptySet(), names())
            if (created) folder.delete(question, data)
            folder.delete(moved, changed)
            assertEquals(setOf(inner), names())
            folder.delete(inner, null)
            folder.delete(parent, null)
        }
    }

    @Test fun theCoreRenamesDeletesAndRestoresAccentedNames() {
        start(context.filesDir.path)
        val parent = UUID.randomUUID().toString()
        folder.create(parent, true, byteArrayOf())
        MobileVault(folder, false).use { session ->
            session.openCatalog(tree.toString()).use { catalog ->
                while (catalog.state() == IndexState.LOADING) Thread.sleep(5)
                fun names() = session.entries().map { it.path }.filter { it.startsWith("$parent/") }
                for (form in listOf(Normalizer.Form.NFC, Normalizer.Form.NFD)) {
                    fun name(text: String) = Normalizer.normalize(text, form)
                    folder.create("$parent/${name("Été.md")}", false, "accents".toByteArray())
                    val renamed = catalog.renameItem("$parent/${name("Été.md")}", name("Réunion")).path
                    assertEquals(listOf(renamed), names())
                    assertThrows(VaultException::class.java) { catalog.renameItem(renamed, "Pourquoi ?") }
                    assertEquals(listOf(renamed), names())
                    catalog.deleteItem(renamed)
                    assertEquals(emptyList<String>(), names())
                    catalog.undoDelete()
                    assertEquals(listOf(renamed), names())
                    assertEquals("accents", session.readText(renamed))
                    catalog.deleteItem(renamed)
                }
                catalog.deleteItem(parent)
            }
        }
    }

    @Test fun overlappingCallsNeverShowATemporaryState() {
        val parent = UUID.randomUUID().toString()
        val path = "$parent/Note.md"
        val texts = List(2) { version -> "version $version ".repeat(2_000).toByteArray() }
        folder.create(parent, true, byteArrayOf())
        folder.create(path, false, texts[0])
        // A second instance on the same tree, as when a vault is reopened.
        val other = Folder(context, tree)
        other.list()
        val threads = Executors.newFixedThreadPool(4)
        val saving = threads.submit { repeat(20) { folder.write(path, texts[it % 2], texts[(it + 1) % 2]) } }
        val watching = listOf(folder, folder, other).map { reader ->
            threads.submit {
                while (!saving.isDone) {
                    assertEquals(listOf(path), reader.list().map { it.path }.filter { it.startsWith("$parent/") })
                    val text = reader.read(path)
                    assertTrue(texts.any { it.contentEquals(text) })
                }
            }
        }
        (watching + saving).forEach { it.get() }
        threads.shutdown()
        folder.delete(path, texts[0])
        folder.delete(parent, null)
    }

    @Test fun changedNameIsRefusedBeforeStaging() {
        if (!folder.local) return
        val steps = mutableListOf<String>()
        val writer = Folder(context, tree) { steps.add(it) }
        val invalid = "Pourquoi ${UUID.randomUUID()}?.md"
        assertThrows(VaultException.ReadOnly::class.java) {
            writer.write(invalid, byteArrayOf(), "new".toByteArray())
        }
        assertTrue(steps.isEmpty())
    }

    @Test fun oldBackupRecoversUnderTheNameAssignedByStorage() {
        if (!folder.local) return
        val root = UUID.randomUUID().toString()
        val path = "$root/Pourquoi ?.md"
        val bytes = "original".toByteArray()
        val journal = FileJournal(java.io.File(context.noBackupFilesDir, "provider-journal"), tree)
        folder.create(root, true, byteArrayOf())
        val op = journal.begin(path, bytes, "draft".toByteArray())
        try {
            val resolver = context.contentResolver
            val backup = requireNotNull(DocumentsContract.createDocument(
                resolver, folder.uri(root), "application/octet-stream", op.getString("backup")))
            requireNotNull(resolver.openOutputStream(backup, "wt")).use { it.write(bytes) }
            val reopened = Folder(context, tree)
            val actual = reopened.list().single { it.path.startsWith("$root/") }
            assertEquals("$root/Pourquoi _.md", actual.path)
            assertArrayEquals(bytes, reopened.read(actual.path))
            assertNull(journal.pending())
            reopened.write(actual.path, bytes, "recovered".toByteArray())
            assertEquals("recovered", String(reopened.read(actual.path)))
        } finally {
            if (journal.pending()?.getString("backup") == op.getString("backup")) journal.finish()
            folder.list().filter { it.path.startsWith("$root/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
            folder.delete(root, null)
        }
    }

    @Test fun ambiguousPathsLoseBothHandlesAndLocksAreScopedToTheTree() {
        val listing = DocumentListing()
        val path = "Mixed.md"
        val first = DocumentsContract.buildDocumentUriUsingTree(tree, "one")
        val second = DocumentsContract.buildDocumentUriUsingTree(tree, "two")
        listing.add(described(path, false, 0, true), first)
        listing.add(described("Readable.md", false, 0, true), DocumentsContract.buildDocumentUriUsingTree(tree, "other"))
        listing.add(described(path, false, 0, true), second)
        listing.add(described(path, false, 0, true), DocumentsContract.buildDocumentUriUsingTree(tree, "three"))
        assertEquals(2, listing.entries.size)
        assertFalse(listing.entries.getValue(path).available)
        assertEquals(false, listing.entries.getValue(path).canRecreate)
        assertEquals(setOf(path), listing.duplicates)
        assertEquals(setOf("Readable.md"), listing.files.keys)
        assertTrue(listing.entries.getValue("Readable.md").available)
        assertSame(treeLock(tree), treeLock(tree.toString().toUri()))
        val other = DocumentsContract.buildTreeDocumentUri(requireNotNull(tree.authority), UUID.randomUUID().toString())
        assertNotSame(treeLock(tree), treeLock(other))
    }

    @Test fun imageLoadsShareTwoSlotsAcrossNotesAndCovers() {
        start(context.filesDir.path)
        val active = java.util.concurrent.atomic.AtomicInteger()
        val maximum = java.util.concurrent.atomic.AtomicInteger()
        val gate = java.util.concurrent.CountDownLatch(3)
        val pool = Executors.newFixedThreadPool(6)
        val paths = List(6) { UUID.randomUUID().toString() + ".png" }
        val bytes = java.io.ByteArrayOutputStream().use { output ->
            val image = android.graphics.Bitmap.createBitmap(128, 64, android.graphics.Bitmap.Config.ARGB_8888)
            check(image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, output))
            output.toByteArray()
        }
        val provider = object : DocumentProvider by folder {
            override fun read(path: String): ByteArray {
                if (path !in paths) return folder.read(path)
                val count = active.incrementAndGet()
                try {
                    maximum.updateAndGet { maxOf(it, count) }
                    gate.countDown()
                    gate.await(500, java.util.concurrent.TimeUnit.MILLISECONDS)
                    return folder.read(path)
                } finally {
                    active.decrementAndGet()
                }
            }
        }
        try {
            paths.forEach { folder.create(it, false, bytes) }
            MobileVault(provider, false).use { session ->
                session.openCatalog(tree.toString()).use { index ->
                    while (index.state() == IndexState.LOADING) Thread.sleep(5)
                    val notes = listOf(Images(), Images())
                    assertThrows(VaultException.Unavailable::class.java) {
                        kotlinx.coroutines.runBlocking {
                            notes.first().load(Destination.Local(paths.first())) { throw OutOfMemoryError() }
                        }
                    }
                    val widths = paths.mapIndexed { i, path ->
                        pool.submit<Int> {
                            kotlinx.coroutines.runBlocking { notes[i % 2].load(index, Destination.Local(path)).width }
                        }
                    }
                    widths.forEach { assertEquals(128, it.get(10, java.util.concurrent.TimeUnit.SECONDS)) }
                    assertTrue("Concurrent image loads: " + maximum.get(), maximum.get() in 1..2)
                }
            }
        } finally {
            pool.shutdownNow()
            folder.list().filter { it.path in paths }.forEach { folder.delete(it.path, bytes) }
        }
    }
}
