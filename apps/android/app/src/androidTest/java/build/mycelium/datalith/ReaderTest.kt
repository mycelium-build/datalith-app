package build.mycelium.datalith

import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ReaderTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun checkboxTableAndImages() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val path = "$name.md"
        val image = "$name.png"
        val source = """
            ---
            tags: [travel]
            ---
            # Trip 🌿

            - [ ] Pack
              - Lunch

            | Country | Classic | City | Miles |
            | --- | --- | --- | --- |
            | Italy | Pasta | Roma | 153 |

            > [!NOTE]
            > Walk slowly

            ![Local logo]($image)

            ![Never load before tap](https://example.invalid/file.png)

            ```text
            12   34
            ```
        """.trimIndent()
        val bytes = context.assets.open("logo/stable/datalith.png").use { it.readBytes() }
        folder.create(image, false, bytes)
        folder.create(path, false, source.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { FileDrawer(vault, files = {}, page = { Document(vault) }) }
                }
            }
            fun await(matcher: SemanticsMatcher) {
                compose.waitUntil(10_000) { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() }
            }
            val checkbox = isToggleable() and hasContentDescription("Pack")
            await(checkbox)
            compose.onNodeWithText("travel", substring = true).assertIsDisplayed()
            compose.onNodeWithText("Lunch").assertIsDisplayed()
            compose.onNode(checkbox).assertIsOff().performClick()
            val expected = source.replace("[ ]", "[x]")
            compose.waitUntil(15_000) { !vault.busy && vault.source == expected }
            assertEquals(expected, String(folder.read(path)))
            await(checkbox)
            compose.onNode(checkbox).assertIsOn()
            val table = compose.onNode(hasScrollAction() and !hasScrollToIndexAction() and hasAnyDescendant(hasText("Country")))
            table.performTouchInput { swipeLeft() }
            compose.onNodeWithText("Miles").assertIsDisplayed()
            table.performTouchInput { swipeRight() }
            assertFalse(vault.showFiles)
            compose.onNodeWithText("Country").assertIsDisplayed()
            val list = compose.onNode(hasScrollToIndexAction())
            list.performScrollToNode(hasContentDescription("Local logo"))
            val logo = hasContentDescription("Local logo")
            await(logo)
            compose.onNode(logo).performClick()
            compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
            list.performScrollToNode(hasText("example.invalid"))
            compose.onNodeWithText("example.invalid").assertIsDisplayed()
            compose.onNodeWithText(text(TextKey.IMAGE_UNAVAILABLE)).assertDoesNotExist()
            list.performScrollToNode(hasText("12   34", substring = true))
            list.performScrollToNode(hasText("Country"))
            table.performTouchInput { swipe(Offset(width * .2f, height * .5f), Offset(width * .8f, height * .5f), 250) }
            compose.waitUntil(5_000) { vault.showFiles }
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
            folder.delete(image, bytes)
        }
    }
}
