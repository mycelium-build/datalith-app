package build.mycelium.datalith.native

import android.app.Activity
import android.app.Instrumentation
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.BaseBody
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.SheetView
import build.mycelium.datalith.core.SurfaceId
import build.mycelium.datalith.native.workspace.*
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import androidx.compose.ui.unit.dp

/**
 * Journeys the S1 review walked and found broken on Android (and checked on iOS): each through
 * the running app on the core.
 */
@OptIn(ExperimentalTestApi::class)
class JourneyTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[ShellModel::class.java] }
    }

    private fun tag(key: String) = ui.onNodeWithTag(key, useUnmergedTree = true)

    private fun await(condition: (ShellState) -> Boolean) {
        ui.waitUntil(15000) { condition(vm.state.value) }
        ui.waitForIdle()
    }

    private fun shell() = Core.app.store.shell.value

    /** The walk's writable copy of the documentation, open on [file], the drawer closed. */
    private fun copy(file: String) {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && sidebar.readOnly == null && !sidebar.loading
        }
        Core.dispatch(Action.FileOpened(file))
        Core.dispatch(Action.DrawerSettled(false))
        Core.await { shell, _ -> !shell.drawerOpen }
        Core.awaitShown(file)
        await { Core.document.path == file && !it.readOnly }
    }

    /** The open walk copy's folder on disk. */
    private fun copyRoot(): File =
        File(ui.activity.cacheDir, "parity-walk").walk().first {
            it.name == "Datalith Documentation" && File(it, "Welcome.md").exists()
        }

    /** Bug 1: a task's Undo dies with its vault; a stale one never writes into the next vault. */
    @Test
    fun taskUndoDiesWithItsVault() {
        copy("Tour.todotxt")
        Core.awaitDocument { it.body is build.mycelium.datalith.core.DocumentBody.Todo }
        val line = File(copyRoot(), "Tour.todotxt").readLines()[1]
        Core.dispatch(Action.TodoOpened(1u))
        Core.dispatch(Action.Command(CommandId.TODO_DELETE))
        Core.await { shell, _ -> shell.toasts.any { it.action == "Undo" } }
        val undo = shell().toasts.last { it.action == "Undo" }.id
        // Another vault, then a fresh copy of the first: the Undo must not follow.
        Core.dispatch(Action.Command(CommandId.VAULT_SWITCH))
        Core.dispatch(Action.Command(CommandId.VAULT_OPEN_DOCUMENTATION))
        Core.await { shell, sidebar -> sidebar.readOnly != null && !sidebar.loading }
        assertTrue("the Undo outlived its vault", shell().toasts.none { it.id == undo })
        copy("Tour.todotxt")
        val todo = File(copyRoot(), "Tour.todotxt")
        val before = todo.readText()
        assertEquals(1, before.lines().count { it == line })
        Core.dispatch(Action.ToastAction(undo))
        Thread.sleep(1500)
        ui.waitForIdle()
        assertEquals(before, todo.readText())
    }

    /**
     * A checkbox's accessibility click toggles only its task, written to the file, and publishes
     * its state; the task's sheet does not open.
     */
    @Test
    fun accessibilityClickTogglesOnlyTheCheckbox() {
        copy("Tour.todotxt")
        Core.awaitDocument { it.body is build.mycelium.datalith.core.DocumentBody.Todo }
        val box = tag("todo.check.1").onChildren().filter(isToggleable()).onFirst()
        box.assertIsOff().performSemanticsAction(SemanticsActions.OnClick)
        Core.awaitDocument {
            (it.body as? build.mycelium.datalith.core.DocumentBody.Todo)
                ?.todo?.rows?.firstOrNull { row -> row.id == 1u }?.done == true
        }
        ui.waitForIdle()
        box.assertIsOn()
        assertNull(shell().sheet)
    }

    /** Bug 2: Back after renaming the file it leads to opens the renamed file. */
    @Test
    fun backFollowsARename() {
        copy("Welcome.md")
        Core.tap("Basics")
        await { Core.document.path == "Basics.md" && Core.offers(build.mycelium.datalith.core.CommandId.NAV_BACK) }
        Core.dispatch(Action.RowLongPressed("Welcome.md"))
        Core.dispatch(Action.Command(CommandId.FILE_RENAME))
        Core.await { shell, _ -> shell.sheet is SheetView.Name }
        Core.dispatch(Action.SheetSubmit("Hello.md"))
        Core.await { _, sidebar -> sidebar.rows.any { it.path == "Hello.md" } }
        Core.awaitDocument { Core.offers(CommandId.NAV_BACK) }
        Core.dispatch(Action.Command(CommandId.NAV_BACK))
        Core.awaitShown("Hello.md")
    }

    /**
     * Bug 3: with a vault open, a link to a vault not on the device offers Open folder…, which
     * opens the folder picker; a link into the documentation opens it on its file.
     */
    @Test
    fun linksOpenFromAnyScreenAndRecover() {
        fun view(url: String) = Intent(Intent.ACTION_VIEW, Uri.parse(url))
        copy("Welcome.md")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val picker =
            instrumentation.addMonitor(
                IntentFilter(Intent.ACTION_OPEN_DOCUMENT_TREE),
                Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null),
                true,
            )
        try {
            ui.runOnIdle { ui.activity.receive(view("datalith://open?vault=Elsewhere&path=Note.md")) }
            Core.await { shell, _ -> shell.toasts.any { it.action == "Open folder…" } }
            ui.waitUntilAtLeastOneExists(hasText("Open folder…"), 5000)
            ui.onNodeWithText("Open folder…").performClick()
            ui.waitUntil(5000) { picker.hits > 0 }
        } finally {
            instrumentation.removeMonitor(picker)
        }
        ui.runOnIdle {
            ui.activity.receive(
                view("datalith://open?vault=Datalith%20Documentation&path=formats/Markdown.md")
            )
        }
        Core.await { shell, sidebar ->
            sidebar.readOnly != null && Core.document.path == "formats/Markdown.md"
        }
        await { it.readOnly && Core.document.path == "formats/Markdown.md" }
    }

    /** Bug 5: a kanban card's long press offers the columns it moves to and the card file's actions. */
    @Test
    fun kanbanCardOffersItsFileActions() {
        copy("examples/bases/Library.base")
        Core.dispatch(Action.BaseViewSelected("Reading board"))
        fun board() =
            ((Core.document.body as? DocumentBody.Base)?.base?.body as? BaseBody.Kanban)?.grid
        Core.awaitDocument { board()?.groups?.isNotEmpty() == true }
        val card = requireNotNull(board()?.groups?.flatMap { it.rows }?.firstOrNull()?.path) { "no card" }
        ui.waitUntilAtLeastOneExists(hasTestTag("kanban.card.$card"), 10000)
        tag("kanban.card.$card").performTouchInput { longClick() }
        Core.await { shell, _ -> shell.sheet is SheetView.KanbanMove }
        fun row(key: String) =
            ui.onNode(
                hasTestTag(key) and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
        for (key in
            listOf(
                "file.rename",
                "file.move",
                "file.duplicate",
                "file.share",
                "file.copy_path",
                "file.delete",
            ))
            row(key).assertExists()
        val columns = (shell().sheet as SheetView.KanbanMove).columns
        assertEquals(board()?.groups?.size, columns.size)
        row("file.rename").performClick()
        Core.await { shell, _ -> shell.sheet is SheetView.Name }
        val name = (shell().sheet as SheetView.Name).text
        assertEquals(card.substringAfterLast('/'), name)
    }

    /**
     * X3: a long press then a drag onto another column's tab moves the card there, as Move to…
     * does; the sheet stays closed.
     */
    @Test
    fun kanbanCardDragsToAColumnTab() {
        copy("examples/bases/Library.base")
        Core.dispatch(Action.BaseViewSelected("Reading board"))
        fun board() =
            ((Core.document.body as? DocumentBody.Base)?.base?.body as? BaseBody.Kanban)?.grid
        Core.awaitDocument { board()?.groups?.size?.let { it > 1 } == true }
        val groups = requireNotNull(board()).groups
        val from = groups.first { it.rows.any { row -> row.movable } }
        val card = from.rows.first { it.movable }.path
        val to = groups.first { it.key != from.key }
        ui.waitUntilAtLeastOneExists(hasTestTag("kanban.card.$card"), 10000)
        val tab = tag("kanban.tab.${to.heading.orEmpty()}").fetchSemanticsNode().boundsInRoot
        val start = tag("kanban.card.$card").fetchSemanticsNode().boundsInRoot
        tag("kanban.card.$card").performTouchInput {
            down(center)
            advanceEventTime(1000)
            val target = tab.center - start.topLeft
            for (step in 1..20) {
                moveTo(center + (target - center) * (step / 20f))
                advanceEventTime(30)
            }
            up()
        }
        Core.awaitDocument {
            board()?.groups?.firstOrNull { it.key == to.key }?.rows?.any { it.path.endsWith(card.substringAfterLast('/')) } == true
        }
        assertNull(shell().sheet)
    }

    /** X3: the task sheet steps the priority with its buttons, as on iOS. */
    @Test
    fun taskSheetStepsThePriority() {
        copy("Tour.todotxt")
        fun rows() = (Core.document.body as? DocumentBody.Todo)?.todo?.rows.orEmpty()
        Core.awaitDocument { rows().any { it.priority == "B" } }
        val id = rows().first { it.priority == "B" }.id
        fun priority() = rows().firstOrNull { it.id == id }?.priority
        Core.dispatch(Action.TodoOpened(id))
        ui.waitUntilAtLeastOneExists(hasTestTag("todo.priority.up"), 5000)
        tag("todo.priority.up").performClick()
        Core.awaitDocument { priority() == "A" }
        tag("todo.priority.down").performClick()
        Core.awaitDocument { priority() == "B" }
        tag("todo.priority.down").performClick()
        Core.awaitDocument { priority() == "C" }
        // The core outlives the test: its sheet closes for the next ones.
        Core.dispatch(Action.SheetDismissed)
        Core.await { shell, _ -> shell.sheet == null }
    }

    /** X3: a nested note in editing shows its name under its folder, as iOS does. */
    @Test
    fun editingShowsTheNoteTitle() {
        copy("examples/bases/notes/reading/Slow Productivity.md")
        Core.awaitDocument { Core.offers(CommandId.NOTE_EDIT) }
        Core.dispatch(Action.Command(CommandId.NOTE_EDIT))
        await { Core.editing }
        ui.waitUntilAtLeastOneExists(hasTestTag("documentTitle"), 5000)
        tag("documentTitle").assertTextEquals("Slow Productivity")
    }

    /**
     * Second review, bug 1 (blocker): switching vault after a failed save keeps the vault and the
     * unsaved text, and says why; the core asks the shell to save before it leaves.
     */
    @Test
    fun aFailedSaveKeepsTheVaultAndTheText() {
        copy("Welcome.md")
        val root = copyRoot()
        val file = File(root, "Welcome.md")
        try {
            assertTrue(file.setWritable(false) && root.setWritable(false))
            Core.awaitDocument { Core.offers(CommandId.NOTE_EDIT) }
            Core.dispatch(Action.Command(CommandId.NOTE_EDIT))
            await { Core.editor() != null }
            val typed = "Typed " + Core.editor()!!.text()
            ui.onNode(hasSetTextAction()).performTextReplacement(typed)
            // The autosave fails.
            Thread.sleep(1500)
            ui.waitForIdle()
            val session = shell().vaultSession
            Core.dispatch(Action.Command(CommandId.VAULT_SWITCH))
            Core.dispatch(Action.Command(CommandId.VAULT_OPEN_DOCUMENTATION))
            Core.await { shell, _ ->
                shell.toasts.any { it.text.startsWith("Your changes couldn't be saved, so ") }
            }
            assertEquals(session, shell().vaultSession)
            assertNull(Core.app.store.sidebar.value.readOnly)
            assertEquals(null, shell().sheet)
            await { Core.editor()?.text() == typed && Core.document.path == "Welcome.md" }
        } finally {
            root.setWritable(true)
            file.setWritable(true)
        }
        // Saved, the switch goes on.
        ui.runOnIdle { vm.done() }
        await { !Core.editing }
        Core.dispatch(Action.Command(CommandId.VAULT_SWITCH))
        Core.dispatch(Action.Command(CommandId.VAULT_OPEN_DOCUMENTATION))
        Core.await { _, sidebar -> sidebar.readOnly != null && !sidebar.loading }
    }

    /**
     * Second review, bug 2: tapping the selected row shows its file again, as a sidebar open does,
     * even when the core's current file is unchanged.
     */
    @Test
    fun theSelectedRowShowsItsFileAgain() {
        copy("Welcome.md")
        val shown = Core.document.visit
        Core.dispatch(Action.FileOpened("Welcome.md"))
        Core.awaitDocument { it.visit != shown && it.path == "Welcome.md" }
        await { it.visit == Core.document.visit }
        // A followed link is one visit, shown once and not opened again.
        Core.tap("Basics")
        Core.awaitShown("Basics.md")
        val followed = Core.document.visit
        Thread.sleep(500)
        ui.waitForIdle()
        assertEquals(followed, Core.document.visit)
        assertEquals(followed, vm.state.value.visit)
    }

    /** Second review, bug 3: Share… in a file row's sheet opens the system share sheet. */
    @Test
    fun fileActionsShareTheFile() {
        copy("Welcome.md")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val chooser =
            instrumentation.addMonitor(
                IntentFilter(Intent.ACTION_CHOOSER),
                Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null),
                true,
            )
        try {
            Core.dispatch(Action.RowLongPressed("Basics.md"))
            ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
            ui.onNode(
                    hasTestTag("file.share") and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                    useUnmergedTree = true,
                )
                .performClick()
            ui.waitUntil(5000) { chooser.hits > 0 }
        } finally {
            instrumentation.removeMonitor(chooser)
        }
        Core.await { shell, _ -> shell.sheet == null }
    }

    /**
     * Differences 9, 11, 12: a long press only where the core declares one, named for TalkBack, a
     * tree row's long press named too, and the vault's name opens the switcher.
     */
    @Test
    fun longPressesAndTheVaultName() {
        copy("Welcome.md")
        Core.dispatch(Action.DrawerSettled(true))
        Core.await { shell, _ -> shell.drawerOpen }
        fun longClick(key: String) =
            ui.onNode(hasTestTag(key), useUnmergedTree = true)
                .fetchSemanticsNode()
                .config
                .getOrNull(SemanticsActions.OnLongClick)
        ui.waitUntilAtLeastOneExists(hasTestTag("file.new_note"), 5000)
        assertEquals("Other new items", longClick("file.new_note")?.label)
        for (key in listOf("file.new_folder", "file.rename", "settings.open"))
            assertNull("$key takes a long press", longClick(key))
        val row =
            ui.onAllNodesWithTag("sidebar.row", useUnmergedTree = true)
                .onFirst()
                .fetchSemanticsNode()
                .config
                .getOrNull(SemanticsActions.OnLongClick)
        assertEquals("Actions", row?.label)
        // TalkBack's named action does what the long press does: the row's and New note's sheets.
        fun sheet() = Core.app.store.shell.value.sheet as? SheetView.Actions
        ui.onAllNodesWithTag("sidebar.row", useUnmergedTree = true)
            .filterToOne(hasAnyDescendant(hasText("Welcome.md")))
            .performSemanticsAction(SemanticsActions.OnLongClick)
        Core.await { _, _ -> sheet()?.actions?.surface == SurfaceId.FILE_ACTIONS }
        Core.dispatch(Action.SheetDismissed)
        Core.await { shell, _ -> shell.sheet == null }
        ui.onNode(hasTestTag("file.new_note"), useUnmergedTree = true)
            .performSemanticsAction(SemanticsActions.OnLongClick)
        Core.await { _, _ -> sheet()?.actions?.surface == SurfaceId.NEW_ITEM }
        Core.dispatch(Action.SheetDismissed)
        Core.await { shell, _ -> shell.sheet == null }
        ui.onNodeWithText(Core.app.store.sidebar.value.vaultName).performClick()
        Core.await { shell, _ -> shell.sheet is SheetView.Vaults }
    }

    /**
     * Re-check 9ffd62d1: at the largest font and display sizes the grouped table's column
     * labels break only between words ("Auth|or" before), and the first row shows on the first
     * screen under the group's summary.
     */
    @Test
    fun groupedTableAtLargestTextKeepsWordsAndShowsFirstRow() {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        fun shell(command: String) = automation.executeShellCommand(command).close()
        // Settings' largest Display size: 160 dpi per 320 dp across the narrow side.
        val metrics = ui.activity.resources.displayMetrics
        val narrow = minOf(metrics.widthPixels, metrics.heightPixels)
        val largest = 160 * narrow / 320
        shell("settings put system font_scale 2.0")
        shell("wm density $largest")
        try {
            ui.waitUntil(15000) {
                ui.activity.resources.configuration.let { it.fontScale >= 2f && it.densityDpi == largest }
            }
            ui.waitForIdle()
            copy("examples/bases/Library.base")
            fun table() = ((Core.document.body as? DocumentBody.Base)?.base?.body as? BaseBody.Table)?.grid
            Core.awaitDocument { table()?.groups?.isNotEmpty() == true }
            val grid = requireNotNull(table())
            val first = grid.groups.first { it.rows.isNotEmpty() }.rows.first().path
            ui.waitForIdle()
            capture("table-max")
            ui.waitUntilAtLeastOneExists(hasTestTag("base.row.$first"), 2000)
            for (column in grid.columns.filter { it.key != "title" && it.key != "file.name" }.take(3)) {
                val label = tag("base.column.${column.key}")
                val layout = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
                label.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layout) }
                val text = layout.single()
                for (line in 1 until text.lineCount) {
                    val start = text.getLineStart(line)
                    assertTrue(
                        "${column.label} breaks inside a word at $start",
                        column.label[start - 1].isWhitespace() || column.label[start].isWhitespace(),
                    )
                }
            }
            val row = tag("base.row.$first").fetchSemanticsNode().boundsInRoot
            val screen = ui.activity.window.decorView.height
            // Above the bottom bar.
            val bar = with(ui.density) { 80.dp.toPx() }
            assertTrue("the first row is under the first screen", row.bottom <= screen - bar)
        } finally {
            shell("settings put system font_scale 1.0")
            shell("wm density reset")
        }
    }

    /** The screen, every window, as evidence: /data/local/tmp/datalith-captures/[name].png. */
    private fun capture(name: String) {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        val png = java.io.ByteArrayOutputStream()
        automation.takeScreenshot()?.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, png)
        android.os.ParcelFileDescriptor.AutoCloseInputStream(
                automation.executeShellCommand("mkdir -p /data/local/tmp/datalith-captures")
            )
            .use { it.readBytes() }
        val (output, input) =
            automation.executeShellCommandRw("tee /data/local/tmp/datalith-captures/$name.png")
        val drain = Thread { android.os.ParcelFileDescriptor.AutoCloseInputStream(output).use { it.readBytes() } }
        drain.start()
        android.os.ParcelFileDescriptor.AutoCloseOutputStream(input).use { it.write(png.toByteArray()) }
        drain.join()
    }
}
