package build.mycelium.datalith.native

import android.os.ParcelFileDescriptor.AutoCloseInputStream
import android.os.ParcelFileDescriptor.AutoCloseOutputStream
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
private const val CAPTURES = "/data/local/tmp/datalith-captures"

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
        await { it.readOnly && Core.document.path == "Welcome.md" }
        Core.tap("Basics")
        Core.awaitShown("Basics.md")
        Core.awaitShown("Basics.md")
        openDrawer()
        for (key in listOf("file.new_note", "file.new_folder", "file.rename"))
            tag(key).assertIsDisplayed().assertIsNotEnabled()
        tag("settings.open").assertIsEnabled().performClick()
        Core.await { shell, _ -> shell.settings.isNotEmpty() }
        // S2 review: "Open notes in" in the core's words, first, under General as on iOS.
        fun top(text: String) =
            ui.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot.top
        ui.onNodeWithText("Open notes in", useUnmergedTree = true).assertIsDisplayed()
        assertTrue(top("General") < top("Open notes in"))
        assertTrue(top("Open notes in") < top("Appearance"))
        back()
        Core.await { shell, _ -> shell.settings.isEmpty() }
        icon("Back").assertIsEnabled()
        openDrawer()
        ui.onAllNodes(isRoot()).onFirst().performTouchInput { swipeLeft() }
        Core.await { shell, _ -> !shell.drawerOpen }
        openDrawer()
        back()
        Core.await { shell, _ -> !shell.drawerOpen }
        Core.awaitShown("Basics.md")
        ui.onAllNodes(isRoot()).onFirst().performTouchInput {
            swipe(Offset(centerX, height * .16f), Offset(centerX, height * .65f), 400)
        }
        Core.await { shell, _ -> shell.searchOpen }
        // The core's panel: its hint, then the desktop's results for a query (S4).
        ui.waitUntilAtLeastOneExists(hasText("Start typing to search your vault") or hasTestTag("recent.Basics.md"), 10000)
        ui.onNodeWithTag("search.field").performTextInput("search")
        ui.waitUntilAtLeastOneExists(hasTestTag("result.Search.md"), 10000)
        back()
        Core.await { shell, _ -> !shell.searchOpen }
        await { !it.search && Core.document.path == "Basics.md" }
        icon("Back").performClick()
        Core.awaitShown("Welcome.md")
        icon("Forward").performClick()
        Core.awaitShown("Basics.md")
        // History first (kept across launches, so earlier visits may remain), then nothing left:
        // the core's LeaveApp sends the task to the back.
        back()
        Core.awaitShown("Welcome.md")
        fun started() = ui.activityRule.scenario.state.isAtLeast(Lifecycle.State.STARTED)
        repeat(20) {
            if (!started()) return@repeat
            val visit = Core.document.visit
            back()
            val until = android.os.SystemClock.elapsedRealtime() + 3000
            while (
                started() &&
                    Core.document.visit == visit &&
                    android.os.SystemClock.elapsedRealtime() < until
            )
                android.os.SystemClock.sleep(50)
        }
        assertFalse(started())
    }

    /** §11 #1: a file opened from the tree after a followed link starts a new trail. */
    @Test
    fun openingFromTheTreeClearsLinkHistory() {
        Core.openDocumentation("Welcome.md")
        Core.awaitShown("Welcome.md")
        Core.tap("Basics")
        await { Core.document.path == "Basics.md" && Core.offers(build.mycelium.datalith.core.CommandId.NAV_BACK) }
        icon("Back").assertIsEnabled()
        openDrawer()
        ui.onAllNodesWithTag("sidebar.row", useUnmergedTree = true)
            .filterToOne(hasAnyDescendant(hasText("Search.md")))
            .performClick()
        Core.awaitShown("Search.md")
        assertFalse(Core.offers(build.mycelium.datalith.core.CommandId.NAV_BACK))
        assertFalse(Core.offers(build.mycelium.datalith.core.CommandId.NAV_FORWARD))
        icon("Back").assertIsNotEnabled()
        icon("Forward").assertIsNotEnabled()
    }

    @Test
    fun createRenameMoveDeleteAndUndoThroughTheSidebar() {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading &&
                Core.document.path == "Welcome.md" && shell.drawerOpen
        }
        await { Core.document.path == "Welcome.md" && !it.readOnly }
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
        Core.awaitShown("Created.md")
        // A new note opens in editing, keyboard up (spec §5.12).
        await { Core.document.path == "Created.md" && Core.editor() != null }
        ui.onNode(hasSetTextAction()).assertIsDisplayed()
        // Focused, so the keyboard comes up.
        ui.waitUntilAtLeastOneExists(isFocused() and hasSetTextAction(), 5000)
        ui.runOnIdle { vm.done() }
        await { !Core.editing }

        // Rename a linked note: the link that points to it follows.
        Core.dispatch(build.mycelium.datalith.core.Action.FileOpened("Search.md"))
        Core.awaitShown("Search.md")
        openDrawer()
        tag("file.rename").performClick()
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.name.field"), 5000)
        tag("sheet.name.field").assertTextEquals("Search.md")
        name("Finding.md")
        Core.awaitShown("Finding.md")
        Core.awaitShown("Finding.md")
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
        Core.awaitShown("Subfolder/Finding.md")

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
        Core.awaitShown("Subfolder/Finding.md")
        Core.awaitShown("Subfolder/Finding.md")
    }

    /** A finger held on Undo's toast stops its clock (8 s); letting go restarts it. */
    @Test
    fun holdingAToastKeepsItsUndo() {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading &&
                sidebar.rows.any { it.path == "Shortcuts.md" }
        }
        // Shortcuts.md: the other tests of the walk copy use Search.md and Welcome.md.
        Core.dispatch(build.mycelium.datalith.core.Action.RowLongPressed("Shortcuts.md"))
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
        ui.onNode(
                hasTestTag("file.delete") and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
            .performClick()
        Core.await { _, sidebar -> sidebar.rows.none { it.path == "Shortcuts.md" } }
        ui.waitUntilAtLeastOneExists(hasTestTag("toast"), 5000)
        val toast = ui.onAllNodesWithTag("toast", useUnmergedTree = true).onLast()
        toast.performTouchInput { down(centerLeft + androidx.compose.ui.geometry.Offset(24f, 0f)) }
        // Compose runs frames only while the test waits: let the touch reach the core.
        ui.waitForIdle()
        Thread.sleep(10_000)
        ui.waitForIdle()
        assertTrue("the toast expired under the finger", shell().toasts.any { it.action != null })
        toast.assertExists()
        toast.performTouchInput { up() }
        ui.waitForIdle()
        // Let go: the clock runs again, so it ends on its own.
        Core.await(12000) { shell, _ -> shell.toasts.none { it.action != null } }
    }

    /** Two delete toasts never cover the next file sheet's actions (third review, item 4). */
    @Test
    fun toastsLeaveTheSheetActionsReachable() {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading &&
                sidebar.rows.any { it.path == "Local Server.md" }
        }
        fun sheetRow(key: String) =
            ui.onNode(
                hasTestTag(key) and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
        // Files the other tests of the walk copy leave alone.
        for (file in listOf("Clipper.md", "FileTypes.md", "Local Server.md")) {
            Core.dispatch(build.mycelium.datalith.core.Action.RowLongPressed(file))
            ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
            if (file == "Local Server.md") break
            sheetRow("file.delete").performClick()
            Core.await { _, sidebar -> sidebar.rows.none { it.path == file } }
        }
        ui.waitUntil(5000) {
            ui.onAllNodesWithTag("toast", useUnmergedTree = true).fetchSemanticsNodes().size == 2
        }
        capture("sheet-under-two-toasts")
        val delete = sheetRow("file.delete").assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        for (toast in ui.onAllNodesWithTag("toast", useUnmergedTree = true).fetchSemanticsNodes())
            assertFalse("a toast covers Delete", toast.boundsInRoot.overlaps(delete))
        sheetRow("file.delete").performClick()
        Core.await { _, sidebar -> sidebar.rows.none { it.path == "Local Server.md" } }
    }

    /**
     * At the largest system text size the drawer's header keeps the vault's name whole, in at most
     * two lines above the tree, beside or above its Read only badge (third review, item 5).
     */
    @Test
    fun largestTextKeepsTheVaultNameReadable() {
        val automation = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
            .uiAutomation
        fun scale(value: String) =
            automation.executeShellCommand("settings put system font_scale $value").close()
        scale("2.0")
        try {
            Core.openDocumentation("Welcome.md")
            Core.awaitShown("Welcome.md")
            openDrawer()
            ui.waitUntil(5000) { ui.activity.resources.configuration.fontScale >= 2f }
            ui.waitForIdle()
            val name = tag("sidebar.vault_name").assertIsDisplayed()
            ui.onNode(
                    hasText("Read only") and hasAnyAncestor(hasTestTag("sidebar")),
                    useUnmergedTree = true,
                )
                .assertIsDisplayed()
            val layout = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
            name.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layout) }
            assertFalse("the name is cut", layout.single().hasVisualOverflow)
            assertTrue(layout.single().lineCount <= 2)
            val bounds = name.fetchSemanticsNode().boundsInRoot
            val sidebar = tag("sidebar").fetchSemanticsNode().boundsInRoot
            assertTrue("the name is squeezed", bounds.width >= sidebar.width * .5f)
            val firstRow =
                ui.onAllNodesWithTag("sidebar.row", useUnmergedTree = true)
                    .fetchSemanticsNodes()
                    .minOf { it.boundsInRoot.top }
            assertTrue("the header runs over the tree", bounds.bottom <= firstRow + 1)
            assertTrue("the header runs out of the drawer", bounds.top >= sidebar.top)
        } finally {
            scale("1.0")
        }
    }

    /** The screen, every window, as evidence: /data/local/tmp/datalith-captures/[name].png. */
    private fun capture(name: String) {
        val automation =
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
        val png = java.io.ByteArrayOutputStream()
        automation.takeScreenshot()?.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, png)
        AutoCloseInputStream(automation.executeShellCommand("mkdir -p $CAPTURES")).use {
            it.readBytes()
        }
        val (output, input) = automation.executeShellCommandRw("tee $CAPTURES/$name.png")
        val drain = Thread { AutoCloseInputStream(output).use { it.readBytes() } }
        drain.start()
        AutoCloseOutputStream(input).use { it.write(png.toByteArray()) }
        drain.join()
    }

    private fun shell() = Core.app.store.shell.value
}
