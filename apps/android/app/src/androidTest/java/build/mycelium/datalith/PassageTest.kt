package build.mycelium.datalith

import android.util.Log
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.text.TextLayoutResult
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

class PassageTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun refuseInvalidSourceRanges() {
        val source = "A🌿B"
        assertTrue(source.validSourceRange(1, 3))
        assertFalse(source.validSourceRange(3, 1))
        assertFalse(source.validSourceRange(0, 5))
        assertFalse(source.validSourceRange(-1, 0))
        assertFalse(source.validSourceRange(2, 4))
        assertFalse(source.validSourceRange(1, 2))
    }

    @Test fun normal() = checkPositions(1f)
    @Test fun largest() = checkPositions(2f)

    private fun checkPositions(scale: Float) {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val repeated = "This same passage 🌿 **appears** again and again."
        val source = (1..40).joinToString("\n\n") { "## Section $it\n\n$repeated" }
        folder.create(path, false, source.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                val density = Density(LocalDensity.current.density, scale)
                CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides density) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            val list = compose.onNode(hasScrollToIndexAction())
            val field = compose.onNode(hasSetTextAction())
            compose.waitUntil(10_000) { compose.onAllNodesWithText("Section 1").fetchSemanticsNodes().isNotEmpty() }
            for (section in listOf(2, 4, 6, 9, 12, 16, 20, 23, 26, 30, 7, 27)) {
                val label = "Section $section"
                val body = section == 7 || section == 27
                val heading = if (body) compose.onAllNodesWithText("This same passage", substring = true)[0]
                    else compose.onNodeWithText(label)
                list.performScrollToIndex(if (body) section * 2 else section * 2 - 1)
                val before = heading.fetchSemanticsNode().positionInRoot.y
                compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
                compose.waitUntil(10_000) { vault.editing }
                compose.waitForIdle()
                val cursor = requireNotNull(vault.editor).field.selection.start
                val start = source.indexOf("## $label\n")
                assertEquals(if (body) source.indexOf(repeated, start) else start, cursor)
                val results = mutableListOf<TextLayoutResult>()
                field.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
                val rect = results.single().getCursorRect(cursor)
                val during = field.fetchSemanticsNode().positionInRoot.y + rect.top
                compose.onNodeWithContentDescription(text(TextKey.SAVE)).performClick()
                compose.waitUntil(10_000) { !vault.editing && !vault.busy }
                compose.waitForIdle()
                val after = heading.fetchSemanticsNode().positionInRoot.y
                Log.i("PassageTest", "scale=$scale section=$section before=$before edit=$during after=$after line=${rect.height}")
                assertEquals(label, before, during, rect.height)
                assertEquals(label, before, after, rect.height)
            }
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, source.toByteArray())
        }
    }

    @Test fun escapedTableLinksOpenInEditorAndDeletedNoteCanBeSavedAsACopy() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val source = "| Name | Image |\n|---|---|\n| [[Note\\|Name]] | ![[photo.png\\|200]] |\n\n🌿 [[a)]]\n"
        val mine = source + "My change"
        folder.create(path, false, source.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
            }
            compose.waitUntil(10_000) { compose.onAllNodesWithText("Name").fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
            val field = compose.onNode(hasSetTextAction())
            field.assertIsDisplayed().assertTextEquals(source)
            folder.delete(path, source.toByteArray())
            field.performTextReplacement(mine)
            compose.onNodeWithContentDescription(text(TextKey.SAVE)).performClick()
            compose.waitUntil(15_000) { !vault.busy && vault.conflict }
            assertEquals(mine, DraftFile(context.noBackupFilesDir, tree).read()?.value)
            compose.runOnIdle { vault.resolveConflict(true) }
            compose.waitUntil(15_000) { !vault.busy && !vault.composing && !vault.conflict }
            folder.list()
            val copy = requireNotNull(vault.current).path
            assertEquals(mine, String(folder.read(copy)))
            folder.delete(copy, mine.toByteArray())
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            if (folder.list().any { it.path == path }) folder.delete(path, source.toByteArray())
        }
    }

    @Test fun tapFormattedWordAndDoubleTapToSelect() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val source = "# Trip\n\n🌿 Some **formatted** word.\n\n" + (1..25).joinToString("\n\n") { "More $it" }
        folder.create(path, false, source.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Workspace(vault) {} } }
            }
            val paragraph = "🌿 Some formatted word."
            compose.waitUntil(10_000) { compose.onAllNodesWithText(paragraph).fetchSemanticsNodes().isNotEmpty() }
            val node = compose.onNodeWithText(paragraph)
            val layout = mutableListOf<TextLayoutResult>()
            node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layout) }
            val letter = layout.single().getBoundingBox(paragraph.indexOf("formatted") + 2)
            val target = androidx.compose.ui.geometry.Offset(letter.left + letter.width * .2f, letter.center.y)
            val before = node.fetchSemanticsNode().positionInRoot.y + letter.top
            val baseline = node.fetchSemanticsNode().positionInRoot.y + layout.single().getLineBaseline(
                layout.single().getLineForOffset(paragraph.indexOf("formatted") + 2))
            node.performTouchInput { click(target) }
            compose.waitUntil(5_000) { vault.editing }
            val cursor = requireNotNull(vault.editor).field.selection.start
            assertEquals(source.indexOf("formatted") + 2, cursor)
            val field = compose.onNode(hasSetTextAction())
            val sourceLayout = mutableListOf<TextLayoutResult>()
            field.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(sourceLayout) }
            val caret = sourceLayout.single().getCursorRect(cursor)
            assertEquals(before, field.fetchSemanticsNode().positionInRoot.y + caret.top, caret.height)
            val actual = field.fetchSemanticsNode().positionInRoot.y + sourceLayout.single().getLineBaseline(
                sourceLayout.single().getLineForOffset(cursor))
            Log.i("PassageTest", "tap baseline before=$baseline editing=$actual")
            assertEquals(baseline, actual, 1f)
            compose.onNodeWithContentDescription(text(TextKey.SAVE)).performClick()
            compose.waitUntil(10_000) { !vault.editing && !vault.busy }
            node.performTouchInput { doubleClick(target) }
            compose.waitForIdle()
            assertFalse(vault.editing)
            val selection = node.fetchSemanticsNode().config[androidx.compose.ui.semantics.SemanticsProperties.TextSelectionRange]
            assertEquals("formatted", paragraph.substring(selection.min, selection.max))
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, source.toByteArray())
        }
    }
}
