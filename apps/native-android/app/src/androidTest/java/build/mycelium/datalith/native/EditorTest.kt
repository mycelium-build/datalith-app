package build.mycelium.datalith.native

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.SystemClock
import android.util.Log
import android.view.KeyEvent
import android.view.ViewTreeObserver
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextRange
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.EditorStyle
import build.mycelium.datalith.core.EditorStyleRole
import build.mycelium.datalith.native.parity.EditorLink
import build.mycelium.datalith.native.ui.note.Tint
import java.io.File
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import org.junit.After
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

/**
 * The note editor on the core's EditorSession (S3A, architecture §2.6, §2.7): the keyboard bar's
 * keys, the core's Undo and Redo, Return's list rules inside the input transaction, hardware
 * shortcuts, an input method's composition, a widget created again, suggestions, and the typing
 * budget on a 20 000-character note.
 */
@OptIn(ExperimentalTestApi::class)
class EditorTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    @After
    fun stopMeasuring() {
        EditorLink.onTextReport = null
    }

    private fun field() = ui.onNode(hasSetTextAction())

    /** What the widget shows. */
    private fun shown(): String =
        field().fetchSemanticsNode().config[SemanticsProperties.EditableText].text

    /** The text the core holds, once it is [text] and the widget shows the same. */
    private fun awaitText(text: String) {
        ui.waitUntil(5000) { Core.editor()?.text() == text && runCatching { shown() }.getOrNull() == text }
    }

    /** The keyboard bar's item for [command], by its catalog key. */
    private fun key(command: CommandId): SemanticsNodeInteraction {
        ui.waitUntil(5000) {
            Core.app.store.keyboard.value.let { bar ->
                bar.visible && bar.bar.items.any { it.command == command }
            }
        }
        val item = Core.app.store.keyboard.value.bar.items.first { it.command == command }
        val node = ui.onNodeWithTag(item.key)
        // The keys scroll; ✓ is pinned outside the scrolling row.
        runCatching { node.performScrollTo() }
        return node
    }

    private fun enabled(command: CommandId) =
        Core.app.store.keyboard.value.bar.items.firstOrNull { it.command == command }?.enabled == true

    /** A note of the writable docs copy in editing, keyboard up, holding [text], the caret at [caret]. */
    private fun start(text: String, caret: Int = text.length) {
        Core.show("note.editing.keyboard")
        ui.waitUntil(15000) { Core.editor() != null && Core.app.store.keyboard.value.visible }
        ui.waitUntilAtLeastOneExists(hasSetTextAction(), 5000)
        field().performTextReplacement(text)
        field().performTextInputSelection(TextRange(caret))
        awaitText(text)
        ui.waitUntil(5000) { Core.editor()?.selection()?.end?.toInt() == caret }
    }

    private fun ctrl(code: Int, shift: Boolean = false) {
        val meta = KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON or
            (if (shift) KeyEvent.META_SHIFT_ON or KeyEvent.META_SHIFT_LEFT_ON else 0)
        val now = SystemClock.uptimeMillis()
        instrumentation.sendKeySync(KeyEvent(now, now, KeyEvent.ACTION_DOWN, code, 0, meta))
        instrumentation.sendKeySync(KeyEvent(now, now, KeyEvent.ACTION_UP, code, 0, meta))
        ui.waitForIdle()
    }

    @Test
    fun barKeysApplyTheCoreCommandsAndItsUndo() {
        start("hello world")
        assertFalse(enabled(CommandId.EDITOR_REDO))
        field().performTextInputSelection(TextRange(6, 11))
        key(CommandId.EDITOR_BOLD).performClick()
        awaitText("hello **world**")
        ui.waitUntil(5000) { enabled(CommandId.EDITOR_UNDO) }
        key(CommandId.EDITOR_UNDO).performClick()
        awaitText("hello world")
        ui.waitUntil(5000) { enabled(CommandId.EDITOR_REDO) }
        key(CommandId.EDITOR_REDO).performClick()
        awaitText("hello **world**")
        // Bold again inside the run removes it (§11, decision 5).
        key(CommandId.EDITOR_BOLD).performClick()
        awaitText("hello world")
        // Task, then ✓: back to reading, with the text.
        key(CommandId.EDITOR_TASK).performClick()
        awaitText("- [ ] hello world")
        key(CommandId.EDITOR_DONE).performClick()
        Core.awaitDocument { it.body is DocumentBody.NoteReading }
        assertTrue(
            Core.reader().blocks.any { block -> block.spans.any { it.text.contains("hello world") } }
        )
    }

    @Test
    fun returnFollowsTheListRulesInsideTheInputTransaction() {
        start("- [ ] milk")
        // Typed through the input method.
        field().performTextInput("\n")
        awaitText("- [ ] milk\n- [ ] ")
        // A hardware Return on the empty item ends the list.
        instrumentation.sendKeyDownUpSync(KeyEvent.KEYCODE_ENTER)
        awaitText("- [ ] milk\n")
        // Plain text: a plain line break.
        field().performTextInput("plain")
        field().performTextInput("\n")
        awaitText("- [ ] milk\nplain\n")
        // One undo step per Return.
        key(CommandId.EDITOR_UNDO).performClick()
        awaitText("- [ ] milk\nplain")
    }

    @Test
    fun hardwareShortcutsAreTheCoreCommands() {
        start("abc def")
        field().performTextInputSelection(TextRange(0, 3))
        ctrl(KeyEvent.KEYCODE_B)
        awaitText("**abc** def")
        ctrl(KeyEvent.KEYCODE_Z)
        awaitText("abc def")
        ctrl(KeyEvent.KEYCODE_Z, shift = true)
        awaitText("**abc** def")
        ctrl(KeyEvent.KEYCODE_Z)
        awaitText("abc def")
        ctrl(KeyEvent.KEYCODE_Y)
        awaitText("**abc** def")
        field().performTextInputSelection(TextRange(11))
        // Typed on the hardware keyboard, then undone as one burst.
        for (code in listOf(KeyEvent.KEYCODE_X, KeyEvent.KEYCODE_Y, KeyEvent.KEYCODE_Z))
            instrumentation.sendKeyDownUpSync(code)
        awaitText("**abc** defxyz")
        ctrl(KeyEvent.KEYCODE_Z)
        awaitText("**abc** def")
        field().performTextInputSelection(TextRange(8, 11))
        ctrl(KeyEvent.KEYCODE_I)
        awaitText("**abc** *def*")
    }

    /**
     * An input method's composition (pinyin), driven through the field's own InputConnection as
     * an IME drives it: marked text is reported as composing, so Return inserts a plain line break
     * and the core plans nothing over it; a committed character is ordinary text.
     */
    @Test
    fun aCompositionIsReportedAndReturnWaitsForIt() {
        start("- item")
        // The system keyboard ends a composition it did not start: this test's connection is
        // the only one composing while it runs. Disabling the default input method binds the
        // next one (the voice input) a moment after `ime disable` returns; its input restart
        // could end the composition mid-test (the flake seen once in a full run), so the test
        // waits until the switch is over.
        val ime = shell("settings get secure default_input_method").trim()
        shell("ime disable $ime")
        try {
            ui.waitUntil(10000) {
                val state = shell("dumpsys input_method")
                "mCurMethodId=$ime" !in state && "mBoundToMethod=true" in state
            }
            ui.waitForIdle()
            compose()
        } finally {
            shell("ime enable $ime")
            shell("ime set $ime")
        }
    }

    private fun shell(command: String): String =
        android.os.ParcelFileDescriptor.AutoCloseInputStream(
                instrumentation.uiAutomation.executeShellCommand(command)
            )
            .use { it.readBytes().decodeToString() }

    private fun compose() {
        val connection: InputConnection =
            ui.runOnUiThread {
                val view = requireNotNull(ui.activity.window.decorView.findFocus())
                requireNotNull(view.onCreateInputConnection(EditorInfo()))
            }
        fun enter() {
            connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_ENTER))
            connection.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_ENTER))
        }
        // Return over marked text, in the same turn: the core plans nothing while it composes
        // (§2.7), so the line break stays plain.
        ui.runOnUiThread {
            connection.setComposingText("ni", 1)
            enter()
        }
        awaitText("- itemni\n")
        // Committed text is ordinary text: Return continues the list.
        ui.runOnUiThread { connection.commitText("- 你", 1) }
        awaitText("- itemni\n- 你")
        ui.runOnUiThread { enter() }
        awaitText("- itemni\n- 你\n- ")
        ui.runOnUiThread { connection.setComposingText("hao", 1) }
        awaitText("- itemni\n- 你\n- hao")
        // A bar key applies over a composition: Compose commits it and restarts the input.
        key(CommandId.EDITOR_TASK).performClick()
        awaitText("- itemni\n- 你\n- [ ] hao")
    }

    /** The file of the note in editing, in the walk's writable copy. */
    private fun noteFile(): File {
        val session = requireNotNull(Core.app.store.shell.value.vaultSession)
        return File(ui.activity.cacheDir, "parity-walk/$session/Datalith Documentation/${Core.document.path}")
    }

    /**
     * S3A review: an action that leaves the editor in the UI turn right after an edit, before the
     * frame in which the widget reports it, still saves the edit. Read, Ctrl+E, another note and
     * Back, each right after ` and milk` is inserted, in the same turn, keyboard down.
     */
    @Test
    fun anActionRightAfterAnEditSavesTheEdit() {
        fun ctrlE() {
            val now = SystemClock.uptimeMillis()
            val meta = KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON
            for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP))
                ui.activity.dispatchKeyEvent(KeyEvent(now, now, action, KeyEvent.KEYCODE_E, 0, meta))
        }
        val leaves =
            listOf<Pair<String, () -> Unit>>(
                "Read" to { Core.dispatch(Action.Command(CommandId.NOTE_READ)) },
                "Ctrl+E" to ::ctrlE,
                "another note" to { Core.dispatch(Action.FileOpened("Basics.md")) },
                "Back" to { ui.activity.onBackPressedDispatcher.onBackPressed() },
            )
        val lost = mutableListOf<String>()
        for ((name, leave) in leaves) {
            start("- eggs")
            // The keyboard down, as the widget reports it: Read is on the content bar, and Back
            // reaches the app.
            ui.runOnUiThread { ui.activity.window.insetsController?.hide(android.view.WindowInsets.Type.ime()) }
            Core.editor()?.keyboardChanged(false)
            Core.awaitDocument { Core.offers(CommandId.NOTE_READ) }
            val file = noteFile()
            val insert = field().fetchSemanticsNode().config[SemanticsActions.InsertTextAtCursor]
            ui.runOnUiThread {
                insert.action?.invoke(AnnotatedString(" and milk"))
                leave()
                // The UI thread held until the core has left editing: the widget's own report,
                // a frame later, comes too late for the save of the leave.
                val left = SystemClock.elapsedRealtime() + 10000
                while (Core.editing && SystemClock.elapsedRealtime() < left) SystemClock.sleep(5)
            }
            assertFalse("$name leaves editing", Core.editing)
            val until = SystemClock.elapsedRealtime() + 10000
            while (file.readText() != "- eggs and milk" && SystemClock.elapsedRealtime() < until)
                SystemClock.sleep(50)
            file.readText().takeIf { it != "- eggs and milk" }?.let { lost += "$name saved \"$it\"" }
        }
        assertEquals(emptyList<String>(), lost)
    }

    /**
     * S3A review: a paste is one undo step of its own, even one character: `Price `, `€` pasted,
     * `25` typed; Undo takes back `25`, then `€`.
     */
    @Test
    fun aOneCharacterPasteIsItsOwnUndoStep() {
        start("Price ")
        ui.runOnUiThread {
            val clipboard = ui.activity.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            clipboard.setPrimaryClip(ClipData.newPlainText("price", "€"))
        }
        field().performSemanticsAction(SemanticsActions.PasteText)
        awaitText("Price €")
        field().performTextInput("2")
        field().performTextInput("5")
        awaitText("Price €25")
        key(CommandId.EDITOR_UNDO).performClick()
        awaitText("Price €")
        key(CommandId.EDITOR_UNDO).performClick()
        awaitText("Price ")
    }

    @Test
    fun aRecreatedActivityKeepsWhatWasTyped() {
        start("draft")
        field().performTextInput(" kept")
        awaitText("draft kept")
        ui.activityRule.scenario.recreate()
        ui.waitUntilAtLeastOneExists(hasSetTextAction(), 10000)
        awaitText("draft kept")
        ui.waitUntil(5000) { Core.editor()?.selection()?.end?.toInt() == "draft kept".length }
    }

    @Test
    fun aSuggestionReplacesTheWikiLinkBeingTyped() {
        Core.show("note.editing.suggestions")
        ui.waitUntil(15000) { Core.app.store.keyboard.value.suggestions.isNotEmpty() }
        val bar = Core.app.store.keyboard.value
        // Only ✓ is left of the keys.
        assertEquals(listOf(CommandId.EDITOR_DONE), bar.bar.items.map { it.command })
        val suggestion = bar.suggestions.first()
        ui.onAllNodesWithText(suggestion.label, substring = true).onFirst().performClick()
        ui.waitUntil(5000) { Core.editor()?.text()?.endsWith("[[${suggestion.target}]]") == true }
        ui.waitUntil(5000) { Core.app.store.keyboard.value.suggestions.isEmpty() }
    }

    /**
     * The field is named in the core's words, and its text is drawn tinted with the core's runs:
     * the heading and strong text bold, links and wiki links in the accent, code on its
     * background, the syntax muted. The runs are the ones the frame drew for the text on screen.
     */
    @Test
    fun theFieldIsTintedAndLabelled() {
        val drawn = AtomicReference<Pair<String, List<EditorStyle>>?>(null)
        Tint.onDrawn = { text, runs -> drawn.set(text to runs) }
        val text = "# Plan\n**Ship** [[Basics]] and [docs](https://x.org) `cargo`"
        try {
            start(text)
            ui.waitUntil(5000) { drawn.get()?.let { (shown, runs) -> shown == text && runs.size >= 6 } == true }
        } finally {
            Tint.onDrawn = null
        }
        val runs = requireNotNull(drawn.get()).second
        fun run(part: String) =
            runs.firstOrNull { text.substring(it.start.toInt(), it.end.toInt()) == part }
                ?: error("no run for $part in $runs")
        assertEquals(EditorStyleRole.MARKUP, run("# ").role)
        assertTrue(run("Plan").bold)
        assertTrue(run("Ship").bold)
        assertEquals(EditorStyleRole.LINK, run("Basics").role)
        assertEquals(EditorStyleRole.LINK, run("docs").role)
        assertTrue(run("cargo").code)
        val label = (Core.document.body as DocumentBody.NoteEditing).editor.label
        assertEquals("Markdown editor", label)
        ui.onNodeWithContentDescription(label).assertExists()
    }

    /**
     * The typing budget (§2.7, S3A): a key press to the frame that shows it, on a 20 000-character
     * note whose whole text goes to `text_changed` on each keystroke. Logged under
     * `DatalithBudget`; a regression shows as a failure only past a generous bound.
     */
    @Test
    fun typingBudgetOnA20kNote() {
        val line = "- [ ] a task line with **bold** and a [[Link]] in it, 64 chars.\n"
        val text = buildString { while (length < 20000) append(line) }
        start(text)
        val core = mutableListOf<Long>()
        val reported = AtomicLong(0L)
        EditorLink.onTextReport = { length, nanos ->
            if (length >= 20000) {
                synchronized(core) { core += nanos }
                reported.set(System.nanoTime())
            }
        }
        val drawn = LinkedBlockingQueue<Long>()
        val listener =
            ViewTreeObserver.OnDrawListener {
                if (reported.getAndSet(0L) != 0L) {
                    drawn.offer(System.nanoTime())
                }
            }
        val decor = ui.activity.window.decorView
        ui.runOnUiThread { decor.viewTreeObserver.addOnDrawListener(listener) }
        val frames = mutableListOf<Long>()
        try {
            repeat(120) { index ->
                drawn.clear()
                val pressed = System.nanoTime()
                instrumentation.sendKeyDownUpSync(
                    if (index % 10 == 9) KeyEvent.KEYCODE_SPACE else KeyEvent.KEYCODE_A
                )
                val frame = drawn.poll(2, TimeUnit.SECONDS) ?: return@repeat
                // The first keystrokes warm the JIT.
                if (index >= 20) frames += frame - pressed
            }
        } finally {
            ui.runOnUiThread { decor.viewTreeObserver.removeOnDrawListener(listener) }
            EditorLink.onTextReport = null
        }
        fun List<Long>.ms(p: Double) = sorted()[((size - 1) * p).toInt()] / 1e6
        val coreMs = synchronized(core) { core.drop(20) }
        val report =
            "20k note, ${text.length} chars: key→frame p50 %.2f p95 %.2f max %.2f ms (n=%d); core text_changed p50 %.3f p95 %.3f max %.3f ms (n=%d)"
                .format(
                    frames.ms(.5), frames.ms(.95), frames.ms(1.0), frames.size,
                    coreMs.ms(.5), coreMs.ms(.95), coreMs.ms(1.0), coreMs.size,
                )
        Log.i("DatalithBudget", report)
        assertTrue("too few frames measured: $report", frames.size >= 80)
        assertTrue("the core's text_changed is far over budget: $report", coreMs.ms(.95) < 50.0)
    }
}
