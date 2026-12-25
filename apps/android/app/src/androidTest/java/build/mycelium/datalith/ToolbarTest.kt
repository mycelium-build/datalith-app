package build.mycelium.datalith

import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Rule
import org.junit.Test

class ToolbarTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun hidesOffScreenAndReturnsAtEndAndOnTitleTap() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val name = "Test" + UUID.randomUUID().toString().take(6)
        val path = "$name.md"
        val source = (1..80).joinToString("\n\n") { "Section $it with ample text to read" }
        folder.create(path, false, source.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            val list = compose.onNode(hasScrollToIndexAction())
            val search = compose.onNodeWithContentDescription(text(TextKey.SEARCH))
            val edit = compose.onNodeWithContentDescription(text(TextKey.EDIT))
            compose.waitUntil(10_000) { compose.onAllNodesWithText(name).fetchSemanticsNodes().isNotEmpty() }
            fun hide() {
                search.assertIsDisplayed()
                edit.assertIsDisplayed()
                list.performTouchInput { swipeUp(startY = height * .65f, endY = height * .35f, durationMillis = 420) }
                compose.waitForIdle()
                search.assertIsNotDisplayed()
                edit.assertIsNotDisplayed()
            }
            hide()
            list.performScrollToIndex(0)
            compose.onNodeWithText(name).performTouchInput { click() }
            compose.onNodeWithText(text(TextKey.FIND_IN_NOTE)).assertIsDisplayed()
            compose.onNodeWithText(text(TextKey.FIND_IN_NOTE)).performClick()
            compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
            hide()
            list.performScrollToIndex(80)
            compose.waitForIdle()
            search.assertIsDisplayed()
            edit.assertIsDisplayed()
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, source.toByteArray())
        }
    }
}
