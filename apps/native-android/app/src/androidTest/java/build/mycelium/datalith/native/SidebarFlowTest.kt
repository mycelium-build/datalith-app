package build.mycelium.datalith.native

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ViewModelProvider
import build.mycelium.datalith.native.workspace.*
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/**
 * The drawer, system Back and the file actions in the running app, reading the core (S1A; review
 * grid criteria 1 and 8). Moved from ToolbarTest, which drove the legacy workspace directly.
 */
@OptIn(ExperimentalTestApi::class)
class SidebarFlowTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[Workspace::class.java] }
    }

    private fun tag(key: String) = ui.onNodeWithTag(key, useUnmergedTree = true)

    private fun icon(label: String) = ui.onNodeWithContentDescription(label)

    private fun await(condition: (WorkspaceState) -> Boolean) {
        ui.waitUntil(15000) { condition(vm.state.value) }
        ui.waitForIdle()
    }

    private fun back() =
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().runOnMainSync {
            ui.activity.onBackPressedDispatcher.onBackPressed()
        }

    private fun openDrawer() {
        ui.onAllNodes(isRoot()).onFirst().performTouchInput {
            swipe(Offset(width * .18f, centerY), Offset(width * .88f, centerY), 400)
        }
        Core.await { shell, _ -> shell.drawerOpen }
        ui.waitForIdle()
    }

    private fun name(text: String) {
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.name.field"), 5000)
        tag("sheet.name.field").performTextReplacement(text)
        tag("sheet.name.field").performImeAction()
    }

    @Test
    fun docsDrawerGesturesBackAndHistory() {
        Core.openDocumentation("Welcome.md")
        await { it.readOnly && it.document?.path == "Welcome.md" }
        ui.runOnIdle { vm.follow("Basics") }
        await { it.document?.path == "Basics.md" }
        Core.await { shell, _ -> shell.currentFile == "Basics.md" }
        openDrawer()
        for (key in listOf("file.new_note", "file.new_folder", "file.rename"))
            tag(key).assertIsDisplayed().assertIsNotEnabled()
        tag("settings.open").assertIsEnabled().performClick()
        await { it.settings }
        back()
        await { !it.settings }
        icon("Back").assertIsEnabled()
        openDrawer()
        ui.onAllNodes(isRoot()).onFirst().performTouchInput { swipeLeft() }
        Core.await { shell, _ -> !shell.drawerOpen }
        openDrawer()
        back()
        Core.await { shell, _ -> !shell.drawerOpen }
        await { it.document?.path == "Basics.md" }
        ui.onAllNodes(isRoot()).onFirst().performTouchInput {
            swipe(Offset(centerX, height * .16f), Offset(centerX, height * .65f), 400)
        }
        Core.await { shell, _ -> shell.searchOpen }
        back()
        Core.await { shell, _ -> !shell.searchOpen }
        await { !it.search && it.document?.path == "Basics.md" }
        icon("Back").performClick()
        await { it.document?.path == "Welcome.md" }
        icon("Forward").performClick()
        await { it.document?.path == "Basics.md" }
        // History first (kept across launches, so earlier visits may remain), then nothing left:
        // the core's LeaveApp sends the task to the back.
        back()
        await { it.document?.path == "Welcome.md" }
        fun started() = ui.activityRule.scenario.state.isAtLeast(Lifecycle.State.STARTED)
        repeat(20) {
            if (!started()) return@repeat
            val history = vm.state.value.history.back.size
            back()
            val until = android.os.SystemClock.elapsedRealtime() + 3000
            while (
                started() &&
                    vm.state.value.history.back.size == history &&
                    android.os.SystemClock.elapsedRealtime() < until
            )
                android.os.SystemClock.sleep(50)
        }
        assertFalse(started())
    }

    @Test
    fun createRenameMoveDeleteAndUndoThroughTheSidebar() {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading &&
                shell.currentFile == "Welcome.md" && shell.drawerOpen
        }
        await { it.document?.path == "Welcome.md" && !it.readOnly }
        // New note's long press offers the other new items; Back closes that sheet only.
        tag("file.new_note").performTouchInput { longClick() }
        ui.waitUntilAtLeastOneExists(hasTestTag("file.new_base"), 5000)
        tag("file.new_todo").assertIsDisplayed()
        back()
        Core.await { shell, _ -> shell.sheet == null && shell.drawerOpen }

        tag("file.new_folder").performClick()
        name("Subfolder")
        Core.await { shell, sidebar ->
            shell.sheet == null && sidebar.rows.any { it.path == "Subfolder" }
        }
        tag("file.new_note").performClick()
        name("Created")
        Core.await { shell, _ -> shell.currentFile == "Created.md" }
        // A new note opens in editing, keyboard up (spec §5.12).
        await { it.document?.path == "Created.md" && it.editor != null }
        icon("Markdown editor").assertIsDisplayed()
        // Focused, so the keyboard comes up.
        ui.waitUntilAtLeastOneExists(isFocused() and hasSetTextAction(), 5000)
        ui.runOnIdle { vm.done() }
        await { it.editor == null }

        // Rename a linked note: the link that points to it follows.
        Core.dispatch(build.mycelium.datalith.core.Action.FileOpened("Search.md"))
        await { it.document?.path == "Search.md" }
        openDrawer()
        tag("file.rename").performClick()
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.name.field"), 5000)
        tag("sheet.name.field").assertTextEquals("Search.md")
        name("Finding.md")
        Core.await { shell, _ -> shell.currentFile == "Finding.md" }
        await { it.document?.path == "Finding.md" }
        val welcome =
            File(ui.activity.cacheDir, "parity-walk").walk().first {
                it.name == "Welcome.md" && it.parentFile?.name == "Datalith Documentation"
            }
        ui.waitUntil(10000) { "[[Finding]]" in welcome.readText() }

        // Move it into the new folder through its sheet.
        openDrawer()
        ui.onAllNodesWithTag("sidebar.row", useUnmergedTree = true)
            .filterToOne(hasAnyDescendant(hasText("Finding.md")))
            .performSemanticsAction(SemanticsActions.OnLongClick)
        fun row(key: String) =
            ui.onNode(
                hasTestTag(key) and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
        for (key in
            listOf("file.rename", "file.move", "file.duplicate", "file.copy_path", "file.delete"))
            row(key).assertExists()
        row("file.move").performClick()
        ui.waitUntilAtLeastOneExists(hasText("Subfolder"), 5000)
        ui.onAllNodesWithTag("sheet.move_to.row", useUnmergedTree = true)
            .filterToOne(hasAnyDescendant(hasText("Subfolder")))
            .performClick()
        Core.await { shell, _ -> shell.currentFile == "Subfolder/Finding.md" }

        // Delete from its sheet, then Undo from the toast: it comes back, current again.
        Core.dispatch(build.mycelium.datalith.core.Action.RowLongPressed("Subfolder/Finding.md"))
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
        ui.onNode(
                hasTestTag("file.delete") and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
            .performClick()
        Core.await { shell, sidebar ->
            sidebar.rows.none { it.path == "Subfolder/Finding.md" } && shell.toasts.isNotEmpty()
        }
        ui.waitUntilAtLeastOneExists(hasText(shell().toasts.last().action!!), 5000)
        ui.onNodeWithText(shell().toasts.last().action!!).performClick()
        Core.await { shell, _ -> shell.currentFile == "Subfolder/Finding.md" }
        await { it.document?.path == "Subfolder/Finding.md" }
    }

    private fun shell() = Core.app.store.shell.value
}
