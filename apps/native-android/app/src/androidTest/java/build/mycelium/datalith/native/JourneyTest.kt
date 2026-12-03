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
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.SheetView
import build.mycelium.datalith.native.workspace.*
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import uniffi.datalith_android_ffi.TodoEdit

/**
 * Journeys the S1 review walked and found broken on Android (and checked on iOS): each through
 * the running app on the core.
 */
@OptIn(ExperimentalTestApi::class)
class JourneyTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[Workspace::class.java] }
    }

    private fun tag(key: String) = ui.onNodeWithTag(key, useUnmergedTree = true)

    private fun await(condition: (WorkspaceState) -> Boolean) {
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
        Core.await { shell, _ -> shell.currentFile == file && !shell.drawerOpen }
        await { it.document?.path == file && !it.readOnly }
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
        val doc = requireNotNull(vm.state.value.document)
        val line = doc.source.lines()[1]
        ui.runOnIdle { vm.editTask(doc, 1, TodoEdit.Delete) }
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

    /** Bug 2: Back after renaming the file it leads to opens the renamed file. */
    @Test
    fun backFollowsARename() {
        copy("Welcome.md")
        ui.runOnIdle { vm.follow("Basics") }
        await { it.document?.path == "Basics.md" && it.history.back.isNotEmpty() }
        Core.dispatch(Action.RowLongPressed("Welcome.md"))
        Core.dispatch(Action.Command(CommandId.FILE_RENAME))
        Core.await { shell, _ -> shell.sheet is SheetView.Name }
        Core.dispatch(Action.SheetSubmit("Hello.md"))
        Core.await { _, sidebar -> sidebar.rows.any { it.path == "Hello.md" } }
        await { it.history.back.lastOrNull()?.path == "Hello.md" }
        ui.runOnIdle { vm.history(false) }
        await { it.document?.path == "Hello.md" }
        Core.await { shell, _ -> shell.currentFile == "Hello.md" }
    }

    /**
     * Bug 3: with a vault open, a link to a vault not on the device offers Open folder…, which
     * opens the folder picker; a link into the documentation opens it on its file.
     */
    @Test
    fun linksOpenFromAnyScreenAndRecover() {
        copy("Welcome.md")
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val picker =
            instrumentation.addMonitor(
                IntentFilter(Intent.ACTION_OPEN_DOCUMENT_TREE),
                Instrumentation.ActivityResult(Activity.RESULT_CANCELED, null),
                true,
            )
        try {
            ui.runOnIdle { vm.viewUri(Uri.parse("datalith://open?vault=Elsewhere&path=Note.md")) }
            Core.await { shell, _ -> shell.toasts.any { it.action == "Open folder…" } }
            ui.waitUntilAtLeastOneExists(hasText("Open folder…"), 5000)
            ui.onNodeWithText("Open folder…").performClick()
            ui.waitUntil(5000) { picker.hits > 0 }
        } finally {
            instrumentation.removeMonitor(picker)
        }
        ui.runOnIdle {
            vm.viewUri(
                Uri.parse("datalith://open?vault=Datalith%20Documentation&path=formats/Markdown.md")
            )
        }
        Core.await { shell, sidebar ->
            sidebar.readOnly != null && shell.currentFile == "formats/Markdown.md"
        }
        await { it.readOnly && it.document?.path == "formats/Markdown.md" }
    }

    /** Bug 5: a kanban card's long press offers the board's actions and the card file's own. */
    @Test
    fun kanbanCardOffersItsFileActions() {
        copy("examples/bases/Library.base")
        ui.runOnIdle { vm.selectBaseView("Reading board") }
        await { it.document?.base?.selected?.name == "Reading board" && it.document?.base?.loading == false }
        val card =
            requireNotNull(
                vm.state.value.document?.base?.page?.groups?.flatMap { it.rows }?.firstOrNull()?.path
            ) {
                "no card"
            }
        ui.runOnIdle { vm.cardActions(card, null) }
        await { it.sheet == Sheet.BaseRow }
        fun row(key: String) =
            ui.onNode(
                hasTestTag(key) and hasAnyAncestor(hasTestTag("sheet.file_actions")),
                useUnmergedTree = true,
            )
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.file_actions"), 5000)
        for (key in
            listOf("file.rename", "file.move", "file.duplicate", "file.copy_path", "file.delete"))
            row(key).assertExists()
        row("file.rename").performClick()
        Core.await { shell, _ -> shell.sheet is SheetView.Name }
        await { it.sheet == null }
        val name = (shell().sheet as SheetView.Name).text
        assertEquals(card.substringAfterLast('/'), name)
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
        ui.onNodeWithText(Core.app.store.sidebar.value.vaultName).performClick()
        Core.await { shell, _ -> shell.sheet is SheetView.Vaults }
    }
}
