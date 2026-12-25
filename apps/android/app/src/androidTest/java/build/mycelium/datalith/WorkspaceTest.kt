package build.mycelium.datalith

import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.text.TextLayoutResult
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.util.UUID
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

    @Test fun deepFileNameWrapsAtLargestTextSize() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val fonts = Fonts(context)
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val title = "Atelier de peinture - Mercredi après-midi"
        val dirs = mutableListOf<String>()
        val first = "Atelier-" + UUID.randomUUID().toString().take(6)
        var parent = ""
        try {
            for (name in listOf(first) + (1..10).map { "Dossier $it" }) {
                parent = if (parent.isEmpty()) name else "$parent/$name"
                folder.create(parent, true, byteArrayOf())
                dirs.add(parent)
            }
            val path = "$parent/$title.md"
            folder.create(path, false, byteArrayOf())
            try {
                compose.runOnIdle { vault.open(tree) }
                compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
                compose.runOnIdle { vault.expanded.addAll(dirs) }
                compose.setContent {
                    CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides Density(1f, 2f)) {
                        MaterialExpressiveTheme { Workspace(vault) {} }
                    }
                }
                compose.onNodeWithContentDescription(text(TextKey.SEARCH)).assertIsDisplayed()
                compose.onAllNodes(hasScrollToIndexAction())[0]
                    .performScrollToNode(hasText(title))
                val label = compose.onNodeWithText(title, useUnmergedTree = true)
                label.assertIsDisplayed()
                val results = mutableListOf<TextLayoutResult>()
                label.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
                val layout = results.single()
                assertFalse(layout.hasVisualOverflow)
                assertTrue("Wrapped to ${layout.lineCount} lines", layout.lineCount in 2..6)
                assertEquals(title.length, layout.getLineEnd(layout.lineCount - 1, visibleEnd = true))
                val evidence = File(context.filesDir, "evidence").apply { mkdirs() }
                File(evidence, "expanded.png").outputStream().use {
                    compose.onRoot().captureToImage().asAndroidBitmap().compress(Bitmap.CompressFormat.PNG, 100, it)
                }
                compose.runOnIdle { vault.expanded.removeAll(dirs.toSet()); vault.home() }
                compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
            } finally {
                folder.delete(path, byteArrayOf())
            }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            for (dir in dirs.asReversed()) folder.delete(dir, null)
        }
    }
}
