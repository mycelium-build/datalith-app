package build.mycelium.datalith

import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import build.mycelium.datalith.core.*
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class WorkspaceTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun expandedFilesAndHistory() {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val fonts = Fonts(context)
        val vault = Vault(context, scope)
        try {
            compose.runOnIdle { vault.documentation() }
            compose.waitUntil(10_000) { !vault.busy && vault.current != null }
            val first = requireNotNull(vault.current)
            val second = vault.entries.first { it.readable && it.icon == "note" && it != first }
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides Density(1f, 2f)) {
                    MaterialExpressiveTheme { Workspace(vault) {} }
                }
            }
            compose.onNodeWithText(text(TextKey.FILES)).assertIsDisplayed()
            compose.onNodeWithContentDescription(text(TextKey.SEARCH)).assertIsDisplayed()
            compose.runOnIdle { vault.select(second) }
            compose.waitUntil(10_000) { !vault.busy && vault.current == second }
            fun travel(key: TextKey, destination: Entry) {
                val control = compose.onNodeWithContentDescription(text(key))
                control.assertIsDisplayed().performTouchInput { longClick() }
                compose.onNode(hasAnyAncestor(isPopup()) and hasText(destination.title)).performClick()
                compose.waitUntil(10_000) { !vault.busy && vault.current == destination }
                assertFalse(vault.showFiles)
            }
            travel(TextKey.BACK, first)
            travel(TextKey.FORWARD, second)
            compose.runOnIdle { vault.select(first) }
            compose.waitUntil(10_000) { !vault.busy && vault.current == first }
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }
}
