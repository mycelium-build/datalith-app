package build.mycelium.datalith.native

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ClipboardManager
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.native.workspace.*
import java.io.File
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/**
 * A note in reading drawn from the core's blocks (S2A; spec §5.13, review grid criterion 4): one
 * tap follows a link, shows an image or toggles a checkbox and does nothing else, two taps edit at
 * the character, a long press on a link offers Open and Copy link, elsewhere it selects the text
 * and offers Copy; TalkBack offers "Edit here". On the walk's writable copy of the docs vault.
 */
@OptIn(ExperimentalTestApi::class)
class NoteReaderTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[Workspace::class.java] }
    }

    private val body = "An 🦀 accurate offset"
    private val image = "examples/bases/notes/covers/deep-work.png"
    private val source =
        "# Reader\n\nPlain words then [[Basics]] here.\n\n- [ ] Verify\n\n$body\n\n" +
            "![Deep work]($image)\n"

    /** The walk's writable copy, open on a note of this test's own. */
    private fun open(): File {
        // A fresh copy: other tests change the one they leave open.
        Core.openDocumentation()
        val documentation = Core.app.store.shell.value.vaultSession
        Core.show("note.reading")
        Core.await { shell, sidebar ->
            shell.vaultSession != documentation && sidebar.readOnly == null && !sidebar.loading
        }
        Core.awaitShown("Welcome.md")
        val session = requireNotNull(Core.app.store.shell.value.vaultSession)
        val root = File(ui.activity.cacheDir, "parity-walk/$session/Datalith Documentation")
        val file = File(root, "Reader.md")
        file.writeText(source)
        Core.await { _, sidebar -> sidebar.rows.any { it.path == "Reader.md" } }
        Core.dispatch(Action.FileOpened("Reader.md"))
        Core.awaitDocument { it.path == "Reader.md" && it.body is DocumentBody.NoteReading }
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()
        return file
    }

    /** The node showing [text] and the centre of its character [char], in its coordinates. */
    private fun at(text: String, char: Int): Pair<SemanticsNodeInteraction, Offset> {
        val node = ui.onNode(hasText(text, substring = true), useUnmergedTree = true)
        val layouts = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val layout = layouts.single()
        val start = layout.layoutInput.text.text.indexOf(text)
        return node to layout.getBoundingBox(start + char).center
    }

    private fun settle() {
        // Past the double-tap time (on the test's clock), so a single tap has been reported.
        ui.mainClock.advanceTimeBy(700)
        ui.waitForIdle()
    }

    @Test
    fun tapsFollowLinksToggleTasksAndTwoTapsEditAtTheCharacter() {
        val file = open()
        val visit = Core.document.visit
        // One tap on plain text does nothing.
        val (plain, word) = at("Plain words", 2)
        plain.performTouchInput { click(word) }
        settle()
        assertEquals(visit, Core.document.visit)
        assertTrue(Core.document.body is DocumentBody.NoteReading)

        // One tap on a checkbox toggles the task in the file, still reading.
        ui.onNodeWithContentDescription("Verify").assertIsOff().performClick()
        ui.waitUntil(10000) { file.readText().contains("- [x] Verify") }
        Core.awaitDocument { doc ->
            (doc.body as? DocumentBody.NoteReading)?.reader?.blocks?.any { it.task == true } == true
        }
        assertNull(vm.state.value.editor)

        // One tap on a wiki link follows it; ← comes back.
        val (link, basics) = at("Basics", 2)
        link.performTouchInput { click(basics) }
        settle()
        Core.awaitShown("Basics.md")
        assertTrue(Core.offers(CommandId.NAV_BACK))
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Reader.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()

        // Two taps edit, the caret within one character of the one tapped.
        val char = body.indexOf("rate")
        val (text, point) = at(body, char)
        text.performTouchInput { doubleClick(point) }
        ui.waitUntil(10000) { vm.state.value.editor != null }
        val caret = vm.state.value.editor!!.selection
        val expected = source.indexOf("rate")
        assertTrue(
            "Expected caret $expected, got $caret",
            caret.collapsed && kotlin.math.abs(caret.start - expected) <= 1,
        )
        ui.runOnIdle { vm.done() }
        Core.awaitDocument { it.body is DocumentBody.NoteReading }
        ui.waitUntil(5000) { vm.state.value.editor == null }
    }

    @Test
    fun aLongPressElsewhereSelectsAndCopiesWithoutFollowingOrEditing() {
        open()
        val visit = Core.document.visit
        val clipboard = ui.activity.getSystemService(ClipboardManager::class.java)
        ui.runOnIdle { clipboard.clearPrimaryClip() }
        val (text, point) = at("Plain words", 2)
        text.performTouchInput { longClick(point) }
        ui.waitForIdle()
        assertEquals(0, ui.onAllNodesWithTag("sheet.link_actions").fetchSemanticsNodes().size)
        copy()
        ui.waitUntil(5000) {
            ui.runOnIdle { clipboard.primaryClip?.getItemAt(0)?.text?.toString() } == "Plain"
        }
        settle()
        assertEquals(visit, Core.document.visit)
        assertTrue(Core.document.body is DocumentBody.NoteReading)
        assertNull(vm.state.value.editor)
    }

    /** The link sheet's row [key], once the sheet shows. */
    private fun linkRow(key: String): SemanticsNodeInteraction {
        ui.waitUntilAtLeastOneExists(hasTestTag("sheet.link_actions"), 5000)
        return ui.onNode(hasTestTag(key) and hasAnyAncestor(hasTestTag("sheet.link_actions")))
    }

    @Test
    fun aLongPressOnALinkOffersOpenAndCopyLink() {
        open()
        val visit = Core.document.visit
        val clipboard = ui.activity.getSystemService(ClipboardManager::class.java)
        ui.runOnIdle { clipboard.clearPrimaryClip() }
        // Copy link: the link as written, and nothing followed, edited or selected.
        val (text, point) = at("Basics", 2)
        text.performTouchInput { longClick(point) }
        ui.onNodeWithText("Open").assertExists()
        linkRow("link.copy").assertTextEquals("Copy link").performClick()
        ui.waitUntil(5000) {
            ui.runOnIdle { clipboard.primaryClip?.getItemAt(0)?.text?.toString() } == "Basics"
        }
        ui.waitUntil(5000) { Core.app.store.shell.value.sheet == null }
        settle()
        assertEquals(visit, Core.document.visit)
        assertNull(vm.state.value.editor)
        // Open follows it; ← comes back.
        val (again, there) = at("Basics", 2)
        again.performTouchInput { longClick(there) }
        linkRow("link.open").performClick()
        Core.awaitShown("Basics.md")
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Reader.md")
    }

    @Test
    fun aTappedImageShowsItAndBackReturns() {
        open()
        ui.waitUntilAtLeastOneExists(hasContentDescription("Deep work"), 10000)
        ui.onNodeWithContentDescription("Deep work").performScrollTo().performTouchInput { click() }
        settle()
        Core.awaitShown(image)
        assertTrue(Core.document.body is DocumentBody.Image)
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Reader.md")
    }

    @Test
    fun talkBackNamesOpenImage() {
        open()
        ui.waitUntilAtLeastOneExists(hasContentDescription("Deep work"), 10000)
        val node = ui.onNodeWithContentDescription("Deep work").performScrollTo()
        val click = node.fetchSemanticsNode().config[SemanticsActions.OnClick]
        assertEquals("Open image", click.label)
        ui.runOnIdle { click.action?.invoke() }
        Core.awaitShown(image)
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Reader.md")
    }

    @Test
    fun talkBackOffersEditHere() {
        open()
        val (node, _) = at("Plain words", 0)
        val actions = node.fetchSemanticsNode().config[SemanticsActions.CustomActions]
        val edit = actions.single { it.label == "Edit here" }
        ui.runOnIdle { edit.action() }
        ui.waitUntil(10000) { vm.state.value.editor != null }
        ui.runOnIdle { vm.done() }
        Core.awaitDocument { it.body is DocumentBody.NoteReading }
    }

    /** Copy in the system's text toolbar (a window of its own), found through accessibility. */
    private fun copy() {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        automation.serviceInfo =
            automation.serviceInfo.apply {
                flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
            }
        fun find(node: AccessibilityNodeInfo?): AccessibilityNodeInfo? {
            if (node == null) return null
            if (node.text?.toString().equals("Copy", ignoreCase = true) && node.isClickable)
                return node
            if (node.contentDescription?.toString().equals("Copy", ignoreCase = true) && node.isClickable)
                return node
            return (0 until node.childCount).firstNotNullOfOrNull { find(node.getChild(it)) }
        }
        var button: AccessibilityNodeInfo? = null
        ui.waitUntil(5000) {
            button = automation.windows.firstNotNullOfOrNull { find(it.root) }
            button != null
        }
        assertTrue(button!!.performAction(AccessibilityNodeInfo.ACTION_CLICK))
    }
}
