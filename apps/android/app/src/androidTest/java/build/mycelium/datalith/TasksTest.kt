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

    @Test fun restoredTaskConflictLeavesRecoveryActionsAccessible() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        val prefs = context.getSharedPreferences("vaults", 0)
        val last = prefs.getString("last", null)
        val folder = Folder(context, tree)
        val id = UUID.randomUUID().toString()
        val path = "$id.todotxt"
        val draft = Draft(path, "Original", "Typed locally", Input.NOTE, 0u, saving = "Intermediate")
        val journal = DraftFile(context, tree)
        assertNull(journal.read())
        folder.create(path, false, "External".toByteArray())
        try {
            journal.write(draft)
            prefs.edit().putString("last", tree.toString()).apply()
            androidx.test.core.app.ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                fun checkRecovery() {
                    compose.waitUntil(15_000) {
                        compose.onAllNodesWithText(text(TextKey.CONFLICT), substring = true).fetchSemanticsNodes().isNotEmpty()
                    }
                    compose.onNodeWithText(text(TextKey.EDIT_TASK)).assertDoesNotExist()
                    compose.onNodeWithText(text(TextKey.KEEP_COPY)).assertIsDisplayed().assertIsEnabled()
                }
                checkRecovery()
                scenario.recreate()
                checkRecovery()
                compose.onNodeWithText(text(TextKey.KEEP_COPY)).performTouchInput { click() }
                compose.waitUntil(15_000) { journal.read() == null }
                val copy = folder.list().single { it.path.startsWith(id) && it.path != path }
                assertEquals(draft.value, String(folder.read(copy.path)))
                assertEquals("External", String(folder.read(path)))
                folder.delete(copy.path, draft.value.toByteArray())
            }
        } finally {
            prefs.edit().putString("last", last).apply()
            if (journal.read() == draft) journal.clear()
            folder.delete(path, "External".toByteArray())
        }
    }

    @Test fun restoredCellAndFailedTaskSaveCanReturnHomeWithDraft() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        val prefs = context.getSharedPreferences("vaults", 0)
        val last = prefs.getString("last", null)
        val folder = Folder(context, tree)
        val journal = DraftFile(context, tree)
        assertNull(journal.read())
        fun checkExit(draft: Draft, reason: TextKey) {
            folder.create(draft.path, false, draft.expected.toByteArray())
            val partial = java.io.File(context.noBackupFilesDir, "provider-journal/" + digest(tree.toString().toByteArray()) + ".new")
            val marker = partial.resolve("occupied")
            if (draft.taskSheet) {
                assertTrue(partial.mkdir())
                assertTrue(marker.createNewFile())
            }
            try {
                journal.write(draft)
                prefs.edit().putString("last", tree.toString()).apply()
                androidx.test.core.app.ActivityScenario.launch(MainActivity::class.java).use {
                    compose.waitUntil(15_000) {
                        compose.onAllNodesWithText(text(reason), substring = true).fetchSemanticsNodes().isNotEmpty()
                    }
                    compose.onNodeWithText(text(TextKey.EDIT_TASK)).assertDoesNotExist()
                    compose.onNodeWithText(text(TextKey.HOME)).performTouchInput { click() }
                    compose.waitUntil(10_000) { !prefs.contains("last") }
                    assertEquals(draft, journal.read())
                    assertEquals(draft.expected, String(folder.read(draft.path)))
                }
            } finally {
                prefs.edit().putString("last", last).apply()
                if (journal.read() == draft) journal.clear()
                if (draft.taskSheet) {
                    assertTrue(marker.delete())
                    assertTrue(partial.delete())
                }
                folder.delete(draft.path, draft.expected.toByteArray())
            }
        }
        checkExit(Draft("${UUID.randomUUID()}.md", "---\nrating: 4\n---", "4x", Input.CELL, property = "rating"),
            TextKey.UNSAVED_CELL)
        val task = Draft("${UUID.randomUUID()}.todotxt", "Original", "Typed locally", Input.NOTE, 0u)
        checkExit(task, TextKey.SAVE_FAILED)
    }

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
            val urgent = initial.replace("(B)", "(A)")
            expect(urgent)
            button(TextKey.CLOSE).performClick()
            compose.waitUntil(5_000) { !vault.composing && !vault.busy }
            expect(urgent)
            action(TextKey.PRIORITY)
            compose.onNodeWithText("B").performClick()
            expect(initial)
            action(TextKey.PRIORITY)
            compose.onNodeWithText("A").performClick()
            expect(urgent)
            action(TextKey.CREATED)
            pick(TextKey.REMOVE)
            val undated = urgent.replace("2025-02-28 ", "")
            expect(undated)
            action(TextKey.ADD_SUBTASK)
            compose.onNode(hasSetTextAction()).performTextInput("New child")
            val draft = requireNotNull(DraftFile(context, tree).read())
            assertEquals(Input.SUBTASK, draft.input)
            assertEquals("New child", draft.value)
            val withChild = draft.document()
            assertTrue(withChild.contains("\tChild\r\n"))
            pick(TextKey.SAVE)
            expect(withChild)
            await("New child")
            action(TextKey.DELETE)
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

    @Test fun creationOrderDescriptionAutosaveAndImmediateUndo() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.todotxt"
        val initial = "Undated\r\n2026-03-04 Later\r\n(B) 2025-02-28 Parent +home @desk id:1 id:2  \r\n\t2026-12-01 Child"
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
            fun expect(next: String) {
                compose.waitUntil(12_000) { !vault.busy && vault.source == next }
                assertEquals(next, String(folder.read(path)))
            }
            fun click(key: TextKey) = compose.onNode(hasText(text(key)) and hasClickAction()).performClick()
            val options = TaskOptions()
            assertEquals(listOf(2uL, 3uL, 1uL, 0uL), options.list(initial).rows.map { it.line })
            options.sort = TextKey.PRIORITY
            options.reverse = true
            options.reset()
            assertEquals(TextKey.DATE, options.sort)
            assertFalse(options.reverse)
            compose.onNodeWithContentDescription(text(TextKey.SORT)).performClick()
            compose.onNodeWithText(text(TextKey.FILE_ORDER)).assertDoesNotExist()
            click(TextKey.DATE)
            compose.waitUntil(10_000) { compose.onAllNodesWithText("Parent id:1 id:2").fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithText("Parent id:1 id:2").performClick()
            compose.onNodeWithText(text(TextKey.SAVE)).assertDoesNotExist()
            val field = compose.onNode(hasSetTextAction())
            field.assertTextEquals("Parent +home @desk")
            field.performTextReplacement("Edited +work @here")
            val edited = initial.replace("Parent +home @desk", "Edited +work @here")
            expect(edited)
            field.performTextReplacement("Latest +work @here")
            click(TextKey.DELETE)
            expect("Undated\r\n2026-03-04 Later\r\n")
            click(TextKey.UNDO)
            val latest = edited.replace("Edited", "Latest")
            expect(latest)
            compose.waitUntil(10_000) { compose.onAllNodesWithText("Undated").fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithText("Undated").performClick()
            field.performTextClearance()
            field.assertTextEquals("")
            assertEquals(latest, vault.draft?.document())
            field.performTextReplacement("Restored")
            compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
            expect(latest.replace("Undated", "Restored"))
            assertFalse(vault.composing)
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun blankRestoresTheParentAndSaveFailuresSurfaceInsideTheSheet() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.todotxt"
        val initial = "Previous\r\n(B) 2025-02-28 Parent\r\n\tChild"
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
            fun click(key: TextKey) = compose.onNode(hasText(text(key)) and hasClickAction()).performClick()
            fun open() {
                compose.waitUntil(10_000) { compose.onAllNodesWithText("Parent").fetchSemanticsNodes().isNotEmpty() }
                compose.onNodeWithText("Parent").performClick()
            }
            open()
            val field = compose.onNode(hasSetTextAction())
            field.performTextReplacement("First\r\nSecond\nThird")
            field.assertTextEquals("First Second Third")
            assertNull(vault.error)
            compose.waitUntil(12_000) { vault.source == initial.replace("Parent", "First Second Third") }
            field.performTextReplacement("   ")
            click(TextKey.PRIORITY)
            compose.onNodeWithText("A").performClick()
            compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
            val restored = initial.replace("(B)", "(A)")
            compose.waitUntil(12_000) { !vault.busy && !vault.composing && vault.source == restored }
            assertEquals(restored, String(folder.read(path)))
            assertEquals(1uL, TaskOptions().list(restored).rows.single { it.description == "Child" }.depth)
            open()
            field.assertTextEquals("Parent")
            // Occupy only this test tree's journal staging path to force a real I/O error.
            val partial = java.io.File(context.noBackupFilesDir, "provider-journal/" + digest(tree.toString().toByteArray()) + ".new")
            assertTrue(partial.mkdir())
            val marker = partial.resolve("occupied")
            assertTrue(marker.createNewFile())
            try {
                field.performTextReplacement("Retry")
                compose.waitUntil(12_000) { vault.saveError }
                compose.onNodeWithText(text(TextKey.SAVE_FAILED), substring = true).assertIsDisplayed()
                compose.onNodeWithText(text(TextKey.UNAVAILABLE), substring = true).assertDoesNotExist()
                assertTrue(vault.draft?.taskSheet == true)
                assertEquals(restored, String(folder.read(path)))
            } finally {
                assertTrue(marker.delete())
                assertTrue(partial.delete())
            }
            click(TextKey.KEEP_EDITING)
            field.performTextReplacement("Saved")
            val saved = restored.replace("Parent", "Saved")
            compose.waitUntil(12_000) { vault.source == saved }
            assertFalse(vault.saveError)
            assertFalse(vault.conflict)
            compose.onNodeWithText(text(TextKey.SAVE_FAILED), substring = true).assertDoesNotExist()
            compose.onNodeWithText(text(TextKey.UNAVAILABLE), substring = true).assertDoesNotExist()
            folder.write(path, saved.toByteArray(), "External".toByteArray())
            field.performTextReplacement("Mine")
            compose.waitUntil(12_000) { vault.conflict }
            compose.onNodeWithText(text(TextKey.CONFLICT), substring = true).assertIsDisplayed()
            assertTrue(vault.draft?.taskSheet == true)
            click(TextKey.KEEP_COPY)
            compose.waitUntil(12_000) { !vault.busy && !vault.composing && !vault.conflict }
            val copy = requireNotNull(vault.current).path
            assertNotEquals(path, copy)
            folder.list()
            val local = restored.replace("Parent", "Mine").toByteArray()
            assertArrayEquals(local, folder.read(copy))
            assertEquals("External", String(folder.read(path)))
            folder.delete(copy, local)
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
