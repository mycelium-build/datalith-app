package build.mycelium.datalith

import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class BasesTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private fun await(condition: () -> Boolean) = compose.waitUntil(20_000, condition = condition)
    private fun button(key: TextKey) = compose.onNodeWithContentDescription(text(key))
    private fun visible(value: String) {
        await { compose.onAllNodesWithText(value).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun show(vault: Vault, path: String, expanded: Boolean = false) {
        await { !vault.busy && vault.entries.any { it.path == path } }
        compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
        await { !vault.busy && vault.current?.path == path }
        val fonts = Fonts(compose.activity)
        compose.setContent {
            val density = if (expanded) Density(1f, 2f) else LocalDensity.current
            CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides density) {
                MaterialExpressiveTheme { Workspace(vault) {} }
            }
        }
    }

    private fun session(block: (Vault) -> Unit) {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        try {
            block(vault)
            compose.runOnIdle { vault.home() }
            await { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }

    @Test fun documentationViewsAndHorizontalScroll() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "examples/bases/Library.base")
        visible("Library by status")
        visible("Author")
        button(TextKey.EDIT).assertDoesNotExist()
        button(TextKey.RENAME).assertDoesNotExist()
        val table = compose.onNode(hasScrollAction() and !hasScrollToIndexAction() and hasAnyDescendant(hasText("Author")))
        table.performTouchInput { swipeLeft() }
        table.performTouchInput { swipeRight() }
        assertFalse(vault.showFiles)
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Recently touched").performClick()
        visible("Thinking in Systems")
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Cross references").performClick()
        visible("Book")
        compose.onNode(hasScrollToIndexAction()).performTouchInput {
            swipe(Offset(width * .2f, height * .5f), Offset(width * .8f, height * .5f), 250)
        }
        await { vault.showFiles }
    }

    @Test fun scrollLargeTable() {
        val tree = InstrumentationRegistry.getArguments().getString("measure")?.toUri() ?: return
        session { vault ->
            compose.runOnIdle { vault.open(tree) }
            show(vault, "Pages/Records.base")
            visible("Record 0000")
            val list = compose.onNode(hasScrollToIndexAction())
            for (index in listOf(31, 32, 127, 128, 999, 1999, 0)) {
                list.performScrollToIndex(index + 1)
                val label = "Record " + index.toString().padStart(4, '0')
                compose.onNodeWithText(label).assertIsDisplayed()
            }
            list.performTouchInput { swipeUp() }
            compose.waitForIdle()
            assertFalse(vault.showFiles)
        }
    }

    @Test fun wideDocumentationAtMaximumText() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "Overview.base", expanded = true)
        visible("Wiki")
        compose.onNodeWithText(text(TextKey.FILES)).assertIsDisplayed()
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Notes").performClick()
        visible("category")
        button(TextKey.EDIT).assertDoesNotExist()
    }
}
