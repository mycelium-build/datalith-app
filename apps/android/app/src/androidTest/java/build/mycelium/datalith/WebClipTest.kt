package build.mycelium.datalith

import build.mycelium.datalith.core.MobileVault
import build.mycelium.datalith.core.start
import java.net.URI
import kotlinx.coroutines.*
import org.junit.Assert.*
import org.junit.Test

class WebClipTest : CloudFixture() {
    private suspend fun page(body: String): WebClip? = withContext(Dispatchers.Main) {
        val html = "<!doctype html><title>Seabirds</title><body>$body</body>"
        val page = WebResource(URI("https://example.org/birds"), "text/html", "UTF-8", html.toByteArray())
        withTimeout(15_000) { extractPage(context, page) }
    }

    @Test fun savesScriptGeneratedContentWithTheChosenTitle() = runBlocking {
        start(context.filesDir.path)
        val article = page("""
            <article></article>
            <script>
                document.querySelector("article").innerHTML =
                    "<p>Watch the gulls nesting on the cliffs beside the harbour.</p>" +
                    "<p>The lighthouse stands above the bay, facing the open sea.</p>";
            </script>
        """)
        requireNotNull(article)
        MobileVault(open(), false).use { vault ->
            val path = vault.saveWebClip("", "Field notes", article.properties, article.content)
            assertEquals("Field notes.md", path)
            val note = vault.readText(path)
            assertEquals(7, article.properties.size)
            assertTrue(note.contains("https://example.org/birds"))
            assertTrue(note.contains("Watch the gulls"))
            assertFalse(note.contains("innerHTML"))
        }
    }

    @Test fun declinesLoginAndCredentialedAddresses() = runBlocking {
        assertNull(webAddress("https://user:password@example.org/login"))
        assertNull(webAddress("file:///notes/private"))
        assertNull(page("<form><input type=password></form>"))
    }
}
