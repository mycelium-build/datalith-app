package build.mycelium.datalith

import android.net.Uri
import android.os.Process
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** A save or a delete that stops at any step. kill-test.sh runs [killed] and [reopened] in separate processes. */
@RunWith(Parameterized::class)
class InterruptionTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private val arguments = InstrumentationRegistry.getArguments()
    private val texts = mapOf(
        "old" to "original 📓\n".repeat(2_000), "new" to "updated 🪴\n".repeat(2_000), "outside" to "outside\n",
    ).mapValues { it.value.toByteArray() }
    private val old = texts.getValue("old")
    private val new = texts.getValue("new")

    private fun Folder.run(operation: String, path: String) =
        if (operation == "delete") delete(path, old) else write(path, old, new)

    /** The files of one case, by name, and nothing technical anywhere: folder and private storage. */
    private fun contents(parent: String): Map<String, String> {
        val folder = Folder(context, tree)
        val paths = folder.list().filterNot { it.folder }.map { it.path }
        assertEquals(emptyList<String>(), paths.filter { "Datalith-" in it })
        val journal = File(context.noBackupFilesDir, "provider-journal").list().orEmpty().toList()
        assertEquals(emptyList<String>(), journal)
        return paths.filter { it.startsWith("$parent/") }.associate { path ->
            val data = folder.read(path)
            path.removePrefix("$parent/") to (texts.entries.find { it.value.contentEquals(data) }?.key ?: "damaged")
        }
    }

    private fun discard(parent: String) {
        val folder = Folder(context, tree)
        folder.list().filter { it.path.startsWith("$parent/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
        folder.delete(parent, null)
    }

    @Test fun aFailureAtAnyStepKeepsTheNote() {
        val failing = listOf("prepared", "created", "staged", "backed-up").map { Triple("save", it, "old") } +
            listOf("replay-restored", "cleaned").map { Triple("save", it, "new") } +
            listOf("prepared", "moved", "removed").map { Triple("delete", it, "old") }
        for ((operation, step, expected) in failing) {
            val parent = UUID.randomUUID().toString()
            var reached = false
            val folder = Folder(context, tree) {
                if (it == step && !reached) {
                    reached = true
                    throw OutOfMemoryError(step)
                }
            }
            folder.create(parent, true, byteArrayOf())
            reached = true
            folder.create("$parent/Note.md", false, old)
            reached = false
            if (expected == "new") folder.run(operation, "$parent/Note.md")
            else assertThrows(OutOfMemoryError::class.java) { folder.run(operation, "$parent/Note.md") }
            assertTrue(reached)
            assertArrayEquals(texts[expected], folder.read("$parent/Note.md"))
            assertEquals("$operation at $step", mapOf("Note.md" to expected), contents(parent))
            discard(parent)
        }
    }

    @Test fun aKillWhileWritingTheJournalLeavesNothing() {
        val parent = UUID.randomUUID().toString()
        val folder = Folder(context, tree)
        folder.create(parent, true, byteArrayOf())
        folder.create("$parent/Note.md", false, old)
        val directory = File(context.noBackupFilesDir, "provider-journal").apply { mkdirs() }
        for (suffix in listOf("bin", "new")) File(directory, "${digest(tree.toString().toByteArray())}.$suffix").writeBytes(old)
        assertEquals(mapOf("Note.md" to "old"), contents(parent))
        discard(parent)
    }

    private fun killing(step: String): (String) -> Unit = { if (it == step) Process.killProcess(Process.myPid()) }

    @Test fun killed() {
        val step = arguments.getString("killAt")
        assumeTrue(step != null)
        val parent = arguments.getString("folder")!!
        val operation = arguments.getString("operation")
        if (operation != null) {
            val setup = Folder(context, tree)
            setup.create(parent, true, byteArrayOf())
            setup.create("$parent/Note.md", false, old)
        }
        val folder = Folder(context, tree, killing(step!!))
        folder.list()
        if (operation != null) folder.run(operation, "$parent/Note.md")
    }

    @Test fun reopened() {
        val expected = arguments.getString("expected")
        assumeTrue(expected != null)
        val parent = arguments.getString("folder")!!
        assertEquals(expected, contents(parent).toSortedMap().entries.joinToString(",") { "${it.key}=${it.value}" })
        discard(parent)
    }
}
