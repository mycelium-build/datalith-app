package build.mycelium.datalith

import android.net.Uri
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

/** Supply -e scratchTree <persisted SAF tree URI>, as for [ProviderTest]. */
@RunWith(Parameterized::class)
class VaultTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    private fun <T> onMain(action: () -> T): T {
        var result: Result<T>? = null
        instrumentation.runOnMainSync { result = runCatching(action) }
        return result!!.getOrThrow()
    }

    private fun await(what: String, condition: () -> Boolean) {
        val limit = System.currentTimeMillis() + 15_000
        while (!onMain(condition)) {
            assertTrue(what, System.currentTimeMillis() < limit)
            Thread.sleep(5)
        }
    }

    @Test fun changesReachTheSearchWithoutRereadingTheFolder() {
        val context = instrumentation.targetContext
        start(context.filesDir.path)
        val word = "w" + UUID.randomUUID().toString().filter { it.isLetterOrDigit() }
        val scope = MainScope()
        val vault = onMain { Vault(context, scope) }
        try {
            onMain { vault.open(tree) }
            await("opened") { vault.name.isNotEmpty() && !vault.busy }
            onMain { vault.create(TextKey.NEW_NOTE, word, "") }
            await("created") { vault.current?.title == word && !vault.busy }
            await("indexed") { vault.indexState == IndexState.READY }
            onMain { vault.save("$word in the text") }
            await("saved") { vault.source.startsWith(word) && !vault.busy }
            assertEquals(IndexState.READY, onMain { vault.indexState })
            val note = onMain { vault.current!! }
            val hits = kotlinx.coroutines.runBlocking { vault.search(word) }
            assertEquals(listOf(note.path), hits.map { it.item.path })
            assertTrue(hits.single().snippet.contains("in the text"))
            onMain { vault.refreshIndex(); vault.delete(note) }
            await("answered") { !vault.busy }
            // Refused while loading, or done. Never something in between.
            val refused = onMain { vault.error } == text(TextKey.STILL_LOADING)
            assertEquals(refused, onMain { vault.entries.any { it.path == note.path } })
            await("ready again") { vault.indexState != IndexState.LOADING }
            if (refused) onMain { vault.delete(note) }
            await("deleted") { vault.entries.none { it.path == note.path } && !vault.busy }
        } finally {
            onMain { vault.close(); scope.cancel() }
        }
    }
}
