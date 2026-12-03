package build.mycelium.datalith.native

import android.accessibilityservice.AccessibilityServiceInfo
import android.app.Instrumentation
import android.content.ClipboardManager
import android.content.Intent
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.input.TextFieldValue
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.ReaderBlockKind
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

    /** The walk's writable copy, open on a note of this test's own: [name] holding [text]. */
    private fun open(name: String = "Reader.md", text: String = source): File {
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
        val file = File(root, name)
        file.writeText(text)
        Core.await { _, sidebar -> sidebar.rows.any { it.path == name } }
        Core.dispatch(Action.FileOpened(name))
        Core.awaitDocument { it.path == name && it.body is DocumentBody.NoteReading }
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
        // Copy link: the link as written, and nothing followed, edited or selected. The finger is
        // held well past the system's long-press time, as a hand does (S2 re-review): the
        // selection's own long press fires then, under the sheet.
        val (text, point) = at("Basics", 2)
        hold(text, point)
        ui.onNodeWithText("Open").assertExists()
        linkRow("link.copy").assertTextEquals("Copy link").performClick()
        ui.waitUntil(5000) {
            ui.runOnIdle { clipboard.primaryClip?.getItemAt(0)?.text?.toString() } == "Basics"
        }
        ui.waitUntil(5000) { Core.app.store.shell.value.sheet == null }
        settle()
        // S2 review: the sheet was the press's only answer, no selection and its Copy left behind.
        assertNull("The long press on a link left a text selection", copyButton(1500))
        assertNull("The long press on a link left selection handles", selectionHandle())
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

    /** The node an image of the vault is drawn in: TalkBack names its tap "Open image". */
    private val openImage =
        SemanticsMatcher("Open image") {
            it.config.getOrNull(SemanticsActions.OnClick)?.label == "Open image"
        }

    /** S2 review, bug 3: an image inside a paragraph of text is drawn, and one tap shows it. */
    @Test
    fun anImageInsideTextIsDrawnAndATapShowsIt() {
        open("Inline.md", "Cover: ![]($image) and more words.\n")
        ui.onNode(hasText("Cover:", substring = true), useUnmergedTree = true).assertExists()
        val drawn = runCatching {
            ui.waitUntil(10000) {
                ui.onAllNodes(openImage, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()
            }
        }
        if (drawn.isFailure) ui.onRoot(useUnmergedTree = true).printToLog("S2-inline")
        drawn.getOrThrow()
        ui.onNode(openImage, useUnmergedTree = true).performScrollTo().performTouchInput { click() }
        settle()
        Core.awaitShown(image)
        assertTrue(Core.document.body is DocumentBody.Image)
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Inline.md")
    }

    /** S2 review, bug 6: struck text is drawn struck through, a #tag in the accent. */
    @Test
    fun struckTextAndTagsKeepTheirLook() {
        open("Plan.md", "~~Friday~~ Monday #planning\n")
        val node = ui.onNode(hasText("Monday", substring = true), useUnmergedTree = true)
        val text = node.fetchSemanticsNode().config[SemanticsProperties.Text].single()
        fun style(word: String) =
            text.spanStyles.single { it.start <= text.indexOf(word) && text.indexOf(word) < it.end }.item
        assertTrue(style("Friday").textDecoration!!.contains(TextDecoration.LineThrough))
        assertNull(style("Monday").textDecoration)
        assertNotEquals(style("Monday").color, style("#planning").color)
        assertNull(style("#planning").textDecoration)
    }

    /** S2 review, bug 8: front matter that cannot be read is shown as written, as code. */
    @Test
    fun unreadableFrontMatterIsShownAsWritten() {
        open("Broken.md", "---\nd:\n 1. a\n 1. b\nloose text\n---\nBody\n")
        ui.onNodeWithTag("reader.properties.source", useUnmergedTree = true).assertExists()
        ui.onNode(hasText("loose text", substring = true), useUnmergedTree = true).assertExists()
        ui.onNode(hasText("Invalid YAML frontmatter", substring = true), useUnmergedTree = true)
            .assertExists()
    }

    /** S2I review, blocker on iOS: a table whose header has a blank cell keeps that cell. */
    @Test
    fun aTableWithABlankHeaderCellIsDrawn() {
        open("Week.md", "# Week\n\n| | Planned | Actual |\n|---|---|---|\n| Mon | 3 | 4 |\n")
        val table =
            (Core.document.body as DocumentBody.NoteReading).reader.blocks.single {
                it.kind == ReaderBlockKind.TABLE
            }
        assertEquals(
            listOf("", "Planned", "Actual", "Mon", "3", "4"),
            table.spans.map { it.text },
        )
        ui.onNode(hasText("Planned"), useUnmergedTree = true).assertIsDisplayed()
        ui.onNode(hasText("Mon"), useUnmergedTree = true).assertIsDisplayed()
    }

    /**
     * S2I review, blocker on iOS: a `mailto:` link goes to the system (no Custom Tab, which shows
     * web pages only), which picks the app that sends mail.
     */
    @Test
    fun aMailtoLinkGoesToTheSystem() {
        open("Contact.md", "# Contact\n\nWrite: [Email Alice](mailto:alice@example.com)\n")
        val started = java.util.concurrent.CopyOnWriteArrayList<Intent>()
        val monitor =
            object : Instrumentation.ActivityMonitor() {
                override fun onStartActivity(intent: Intent): Instrumentation.ActivityResult? {
                    if (intent.data?.scheme != "mailto") return null
                    started += intent
                    // Caught here: no mail app opens over the test.
                    return Instrumentation.ActivityResult(0, null)
                }
            }
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.addMonitor(monitor)
        try {
            val (link, point) = at("Email Alice", 2)
            link.performTouchInput { click(point) }
            settle()
            ui.waitUntil(5000) { started.isNotEmpty() }
        } finally {
            instrumentation.removeMonitor(monitor)
        }
        val intent = started.single()
        assertEquals(Intent.ACTION_VIEW, intent.action)
        assertEquals("mailto:alice@example.com", intent.dataString)
        assertFalse(intent.hasExtra("android.support.customtabs.extra.SESSION"))
        assertEquals("Contact.md", Core.document.path)
    }

    /** S2I review: an image that is no file of the vault shows the target its author wrote. */
    @Test
    fun aMissingImageShowsItsTarget() {
        open("Gone.md", "# Gone\n\n![](gone.png)\n")
        ui.waitUntilAtLeastOneExists(hasText("gone.png"), 10000)
        ui.onNode(hasText("gone.png"), useUnmergedTree = true).assertIsDisplayed()
    }

    /**
     * S2I review (found on iOS): an Undo made while the autosave writes is saved too. The write
     * takes its text; the Undo brings back the text saved before; the next save writes it.
     */
    @Test
    fun anUndoWhileTheAutosaveWritesIsSaved() {
        val file = open("Meet.md", "Meet at 3")
        Core.awaitDocument { Core.offers(CommandId.NOTE_EDIT) }
        Core.dispatch(Action.Command(CommandId.NOTE_EDIT))
        ui.waitUntil(10000) { vm.state.value.editor != null }
        ui.runOnIdle {
            vm.change(TextFieldValue("Meet at 4"))
            // The save starts at once on the main thread, its text taken, and writes on IO...
            vm.pause()
            // ...while the edit is undone.
            vm.change(TextFieldValue("Meet at 3"))
        }
        ui.waitUntil(10000) {
            file.readText() == "Meet at 3" && ui.runOnIdle { vm.state.value.note?.saved } == "Meet at 3"
        }
        Thread.sleep(1500)
        assertEquals("Meet at 3", file.readText())
        ui.runOnIdle { vm.done() }
        Core.awaitDocument { it.body is DocumentBody.NoteReading }
    }

    /** Copy in the system's text toolbar (a window of its own), found through accessibility. */
    private fun copy() {
        val button = copyButton(5000)
        assertNotNull("No Copy in the text toolbar", button)
        assertTrue(button!!.performAction(AccessibilityNodeInfo.ACTION_CLICK))
    }

    /** The accessibility service the tests read nodes through, with every window's. */
    private fun automation() =
        InstrumentationRegistry.getInstrumentation().uiAutomation.also { automation ->
            automation.serviceInfo =
                automation.serviceInfo.apply {
                    flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
                }
        }

    /** The first node under [node] that [matches]. */
    private fun find(
        node: AccessibilityNodeInfo?,
        matches: (AccessibilityNodeInfo) -> Boolean,
    ): AccessibilityNodeInfo? {
        if (node == null) return null
        if (matches(node)) return node
        return (0 until node.childCount).firstNotNullOfOrNull { find(node.getChild(it), matches) }
    }

    /** Copy in the system's text toolbar, if it shows within [timeout] ms. */
    private fun copyButton(timeout: Long): AccessibilityNodeInfo? {
        val automation = automation()
        fun copy(node: AccessibilityNodeInfo) =
            node.isClickable &&
                (node.text?.toString().equals("Copy", ignoreCase = true) ||
                    node.contentDescription?.toString().equals("Copy", ignoreCase = true))
        var button: AccessibilityNodeInfo? = null
        runCatching {
            ui.waitUntil(timeout) {
                button = automation.windows.firstNotNullOfOrNull { find(it.root, ::copy) }
                button != null
            }
        }
        return button
    }

    /**
     * A finger held on [point] of [node] for three times the system's long-press time, through the
     * window system as a hand's is (the sheet's window opens over the press), not Compose's own
     * test input.
     */
    private fun hold(node: SemanticsNodeInteraction, point: Offset) {
        val bounds = node.fetchSemanticsNode().boundsInWindow
        val origin = IntArray(2)
        ui.runOnIdle { ui.activity.window.decorView.getLocationOnScreen(origin) }
        val x = origin[0] + bounds.left + point.x
        val y = origin[1] + bounds.top + point.y
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        val down = android.os.SystemClock.uptimeMillis()
        fun send(action: Int) {
            val event =
                android.view.MotionEvent.obtain(
                    down,
                    android.os.SystemClock.uptimeMillis(),
                    action,
                    x,
                    y,
                    0,
                )
            event.source = android.view.InputDevice.SOURCE_TOUCHSCREEN
            assertTrue(automation.injectInputEvent(event, true))
            event.recycle()
        }
        send(android.view.MotionEvent.ACTION_DOWN)
        val timeout = android.view.ViewConfiguration.getLongPressTimeout().toLong()
        // The reader's clock and the wall's both pass the long-press time, three times over.
        repeat(6) {
            ui.mainClock.advanceTimeBy(timeout / 2)
            Thread.sleep(timeout / 2)
        }
        send(android.view.MotionEvent.ACTION_UP)
        ui.waitForIdle()
    }

    /** A selection handle of the reader's text, if one shows. */
    private fun selectionHandle() =
        ui.onAllNodes(
                SemanticsMatcher("a selection handle") { node ->
                    node.config.any { (key, _) -> key.name == "SelectionHandleInfo" }
                },
                useUnmergedTree = true,
            )
            .fetchSemanticsNodes()
            .firstOrNull()

    /**
     * S2 review: TalkBack's own view of the reader, the accessibility nodes, names editing at a
     * block "Edit here" and the tap on an image of the vault "Open image".
     */
    @Test
    fun talkBackNodesNameEditHereAndOpenImage() {
        open()
        ui.waitUntilAtLeastOneExists(hasContentDescription("Deep work"), 10000)
        ui.onNodeWithContentDescription("Deep work").performScrollTo()
        ui.waitForIdle()
        val automation = automation()
        fun labels(node: AccessibilityNodeInfo) = node.actionList.mapNotNull { it.label?.toString() }
        var text: AccessibilityNodeInfo? = null
        var picture: AccessibilityNodeInfo? = null
        ui.waitUntil(5000) {
            val root = automation.rootInActiveWindow
            text = find(root) { it.text?.toString()?.contains("Plain words") == true }
            picture = find(root) { it.contentDescription?.toString() == "Deep work" }
            text != null && picture != null
        }
        assertTrue(labels(text!!).toString(), "Edit here" in labels(text!!))
        val click = picture!!.actionList.single { it.id == AccessibilityNodeInfo.ACTION_CLICK }
        assertEquals("Open image", click.label?.toString())
        assertTrue(picture!!.performAction(AccessibilityNodeInfo.ACTION_CLICK))
        Core.awaitShown(image)
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Reader.md")
    }

    /** The top of the text node holding [text], in the root's coordinates. */
    private fun top(text: String) =
        ui.onNode(hasText(text, substring = true), useUnmergedTree = true)
            .fetchSemanticsNode()
            .boundsInRoot
            .top

    /** The images of the vault the reader draws, once [count] are. */
    private fun awaitImages(count: Int) {
        ui.waitUntil(10000) {
            ui.onAllNodes(openImage, useUnmergedTree = true).fetchSemanticsNodes().size == count
        }
        ui.waitForIdle()
    }

    /**
     * S2 review, Android: ← and → bring a note back where it was left, its last line where it was
     * above the bar, although its images load after its text.
     */
    @Test
    fun backAndForwardRestoreTheNoteWhereItWasLeft() {
        val paragraphs = (1..30).joinToString("\n\n") { "Paragraph $it fills the note." }
        val long =
            open(
                "Long.md",
                "# Long\n\n![One]($image)\n\nWords ![Two]($image) between.\n\n![Three]($image)" +
                    "\n\n$paragraphs\n\n[[Basics|Go further]]\n\nLast words here.\n",
            )
        // Reached by a link, so that ← leaves it and → comes back (the tree starts a new history).
        File(long.parentFile, "Hub.md").writeText("# Hub\n\n[[Long|To the long note]]\n")
        Core.await { _, sidebar -> sidebar.rows.any { it.path == "Hub.md" } }
        Core.dispatch(Action.FileOpened("Hub.md"))
        Core.awaitShown("Hub.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()
        val (hub, to) = at("To the long note", 2)
        hub.performTouchInput { click(to) }
        settle()
        Core.awaitShown("Long.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        awaitImages(3)
        val scroll = vm.state.value.viewport.scroll
        repeat(20) {
            if (ui.runOnIdle { scroll.value < scroll.maxValue })
                ui.onRoot().performTouchInput { swipeUp(startY = bottom * .8f, endY = top + height * .2f) }
        }
        assertEquals(ui.runOnIdle { scroll.maxValue }, ui.runOnIdle { scroll.value })
        ui.waitForIdle()
        val before = top("Last words here.")
        // Past the debounce (on the test's clock): the core keeps where the visit was left.
        ui.mainClock.advanceTimeBy(800)
        ui.waitForIdle()

        // ← then →: the note comes back by the forward history.
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Hub.md")
        ui.onNodeWithContentDescription("Forward").performClick()
        Core.awaitShown("Long.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        awaitImages(3)
        val now = vm.state.value.viewport.scroll
        assertEquals(
            "→ restored the note elsewhere: ${ui.runOnIdle { now.value to now.maxValue }} " +
                "${Core.document.restore?.encoded} was ${scroll.value}",
            before,
            top("Last words here."),
            1f,
        )

        // A link followed, then ←.
        val (link, point) = at("Go further", 2)
        link.performTouchInput { click(point) }
        settle()
        Core.awaitShown("Basics.md")
        ui.onNodeWithContentDescription("Back").performClick()
        Core.awaitShown("Long.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        awaitImages(3)
        assertEquals("← restored the note elsewhere", before, top("Last words here."), 1f)
    }

    /**
     * S2 review, Android: an image among words is drawn in their line, as on iOS, not on a line of
     * its own that splits the sentence.
     */
    @Test
    fun anImageAmongWordsStaysInTheirLine() {
        open("Inline.md", "Inline before ![Cover]($image) and after.\n")
        awaitImages(1)
        // One text holds both sides of the image, on one line.
        val node = ui.onNode(hasText("Inline before", substring = true), useUnmergedTree = true)
        val shown = node.fetchSemanticsNode().config[SemanticsProperties.Text].single().text
        assertTrue(shown, shown.contains("and after."))
        val layouts = mutableListOf<TextLayoutResult>()
        node.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
        assertEquals(1, layouts.single().lineCount)
        // The image sits inside that line, after "Inline before".
        val line = node.fetchSemanticsNode().boundsInRoot
        val picture = ui.onNode(openImage, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
        assertTrue("$picture outside $line", picture.top >= line.top && picture.bottom <= line.bottom)
        val start = layouts.single().layoutInput.text.text.indexOf("Inline before")
        assertTrue(picture.left > line.left + layouts.single().getBoundingBox(start + 12).right)
    }

    /**
     * S2 re-review: the Documentation's Welcome (no H1) is titled "Welcome", its name without the
     * extension, once: the caption above it holds the folder (none at the root) and the read-only
     * chip, never the file's name, as on iOS and the desktop. A note in a folder shows its folders;
     * a note with an H1 is not titled with its name.
     */
    @Test
    fun aNoteIsTitledOnceWithItsNameWithoutExtension() {
        Core.openDocumentation("Welcome.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()
        ui.onNode(hasText("Welcome") and isHeading()).assertExists()
        ui.onNodeWithText("Read only").assertExists()
        assertEquals(0, ui.onAllNodes(hasText("Welcome.md", substring = true)).fetchSemanticsNodes().size)
        // In a folder, without an H1: the folders above, the name below.
        val queue = "examples/bases/notes/projects/Reading Queue.md"
        Core.dispatch(Action.FileOpened(queue))
        Core.awaitShown(queue)
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()
        ui.onNode(hasText("Reading Queue") and isHeading()).assertExists()
        ui.onNodeWithText("examples › bases › notes › projects").assertExists()
        assertEquals(0, ui.onAllNodes(hasText("Reading Queue.md", substring = true)).fetchSemanticsNodes().size)
        // With an H1: no title of its name, its own headings only.
        Core.dispatch(Action.FileOpened("formats/Markdown.md"))
        Core.awaitShown("formats/Markdown.md")
        ui.waitUntil(5000) { vm.state.value.visit == Core.document.visit }
        ui.waitForIdle()
        ui.onNodeWithText("Core syntax").assertExists()
        assertEquals(0, ui.onAllNodes(hasText("Markdown") and isHeading()).fetchSemanticsNodes().size)
        ui.onNodeWithText("formats").assertExists()
        assertEquals(0, ui.onAllNodes(hasText("Markdown.md", substring = true)).fetchSemanticsNodes().size)
    }

    /**
     * S2 review: the properties card comes before the note's first heading, in the core's order,
     * as on the desktop and iOS.
     */
    @Test
    fun thePropertiesCardComesBeforeTheFirstHeading() {
        open("Card.md", "---\nstatus: reviewing\n---\n\n# Card heading\n\nBody words.\n")
        val card = top("reviewing")
        assertTrue(card < top("Card heading"))
        assertTrue(top("Card heading") < top("Body words."))
    }
}
