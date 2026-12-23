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
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class TasksTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun actionsKeepTheOriginalLineAndUnreadableText() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.todotxt"
        val initial = "(B) 2025-02-28 Parent\r\n\tChild\r\n2025-02-29 broken\r\nOther"
        folder.create(path, false, initial.toByteArray())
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
            fun button(key: TextKey) = compose.onNodeWithContentDescription(text(key))
            fun pick(key: TextKey) = compose.onNode(hasText(text(key)) and hasClickAction()).performClick()
            fun await(label: String) {
                compose.waitUntil(10_000) { compose.onAllNodesWithText(label).fetchSemanticsNodes().isNotEmpty() }
            }
            fun expect(next: String) {
                compose.waitUntil(12_000) { !vault.busy && vault.source == next }
                assertEquals(next, String(folder.read(path)))
                await(text(TextKey.UNREADABLE_LINES))
                compose.onNodeWithText("2025-02-29 broken", substring = true).assertExists()
            }
            fun action(key: TextKey) {
                compose.onNodeWithText("Parent").performTouchInput { longClick() }
                pick(key)
            }
            expect(initial)
            button(TextKey.COLLAPSE).performClick()
            compose.waitUntil(5_000) { compose.onAllNodesWithText("Child").fetchSemanticsNodes().isEmpty() }
            button(TextKey.FILTER).performClick()
            pick(TextKey.SEARCH_LIST)
            compose.onNode(hasSetTextAction()).performTextInput("Child")
            await("Child")
            compose.onNodeWithText("Parent").assertExists()
            compose.onNodeWithText("Other").assertDoesNotExist()
            button(TextKey.CLOSE).performClick()
            button(TextKey.EXPAND).performClick()
            await("Child")
            compose.onNodeWithText("Parent").performClick()
            pick(TextKey.PRIORITY)
            compose.onNodeWithText("A").performClick()
            compose.waitUntil(5_000) { vault.draft?.value?.startsWith("(A)") == true }
            assertEquals(initial, String(folder.read(path)))
            compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
            pick(TextKey.DISCARD)
            expect(initial)
            action(TextKey.PRIORITY)
            compose.onNodeWithText("A").performClick()
            val urgent = initial.replace("(B)", "(A)")
            expect(urgent)
            action(TextKey.CREATED)
            pick(TextKey.REMOVE)
            val undated = urgent.replace("2025-02-28 ", "")
            expect(undated)
            action(TextKey.ADD_SUBTASK)
            compose.onNode(hasSetTextAction()).performTextInput("New child")
            val draft = requireNotNull(DraftFile(context.noBackupFilesDir, tree).read())
            assertEquals(Input.SUBTASK, draft.input)
            assertEquals("New child", draft.value)
            val withChild = draft.document()
            assertTrue(withChild.contains("\tChild\r\n"))
            pick(TextKey.SAVE)
            expect(withChild)
            await("New child")
            action(TextKey.DELETE)
            pick(TextKey.DELETE)
            val deleted = requireNotNull(deleteTask(withChild, 0u)).source
            assertEquals("2025-02-29 broken\r\nOther", deleted)
            expect(deleted)
            pick(TextKey.UNDO)
            expect(withChild)
            assertNull(undoTaskDeletion("elsewhere", requireNotNull(deleteTask(withChild, 0u))))
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun discardShowsTheExternallyChangedListWithoutACopy() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val id = UUID.randomUUID().toString()
        val path = "$id.todotxt"
        val initial = "Before"
        val latest = "After"
        folder.create(path, false, initial.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault); Recovery(vault) }
                }
            }
            compose.waitUntil(10_000) { compose.onAllNodesWithText(initial).fetchSemanticsNodes().isNotEmpty() }
            folder.write(path, initial.toByteArray(), latest.toByteArray())
            compose.onNode(isToggleable()).performClick()
            compose.waitUntil(10_000) { !vault.busy && vault.conflict }
            val discard = hasText(text(TextKey.DISCARD)) and hasClickAction()
            compose.onNode(discard).performClick()
            compose.onNode(discard and hasAnyAncestor(hasAnyDescendant(hasText(text(TextKey.DISCARD_CHANGES))))).performClick()
            compose.waitUntil(10_000) { !vault.busy && !vault.conflict }
            assertEquals(latest, vault.source)
            assertEquals(listOf(path), folder.list().map { it.path }.filter { it.startsWith(id) })
            compose.waitUntil(10_000) { compose.onAllNodesWithText(latest).fetchSemanticsNodes().isNotEmpty() }
            compose.onNode(isToggleable()).performClick()
            compose.waitUntil(10_000) { !vault.busy }
            assertFalse(vault.conflict)
            assertTrue(vault.source.startsWith("x ") && vault.source.endsWith(latest))
            assertEquals(vault.source, String(folder.read(path)))
        } finally {
            compose.runOnUiThread { if (vault.draft?.path == path) vault.endInput(); vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
        }
    }
}
