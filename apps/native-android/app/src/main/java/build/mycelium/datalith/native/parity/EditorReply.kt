package build.mycelium.datalith.native.parity

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.content.MediaType
import androidx.compose.foundation.content.contentReceiver
import androidx.compose.foundation.content.hasMediaType
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldBuffer
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.Density
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.EditPlan
import build.mycelium.datalith.core.EditorInput
import build.mycelium.datalith.core.EditorReply
import build.mycelium.datalith.core.EditorSession
import androidx.compose.ui.text.TextRange as FieldRange
import build.mycelium.datalith.core.TextRange as CoreRange

// The registry of EditorReply (architecture §2.6, §2.7, §12.7), with the note editor's widget: a
// BasicTextField on a TextFieldState that reports every change to the core's EditorSession and
// applies the plans the session hands back, in the same UI-thread turn. The widget's text is the
// truth; the core writes into it only through a plan the shell asked for. A new reply fails this
// build until it is handled here.

private fun FieldRange.core() = CoreRange(start.toUInt(), end.toUInt())

private fun CoreRange.field() = FieldRange(start.toInt(), end.toInt())

/**
 * One note in editing: the session of its generation and the widget's state. Every report and
 * every command for this widget goes through it.
 */
@OptIn(ExperimentalFoundationApi::class)
class EditorLink(val session: EditorSession, val state: TextFieldState) {
    /** The text the session holds, as this link last reported it (or loaded it). */
    private var reported: String = state.text.toString()
    private var seen: CharSequence = state.text
    private var reportedSelection = state.selection
    private var reportedComposing = false

    /**
     * Tells the session what the widget shows now: the whole text when it changed, the selection
     * or the composition otherwise. Called after every change, and before every command, so a plan
     * is always computed against the text on screen.
     */
    fun report() {
        val text = state.text
        val selection = state.selection
        val composing = state.composition != null
        if (text === seen || text.contentEquals(reported)) {
            seen = text
            if (selection == reportedSelection && composing == reportedComposing) return
            reportedSelection = selection
            reportedComposing = composing
            session.selectionChanged(selection.core(), composing)
            return
        }
        report(text.toString(), selection, composing)
        seen = text
    }

    /**
     * Reports [text] with [selection]: the widget shows it, or is about to in this edit. A
     * [paste] is one undo step of its own in the core, however short.
     */
    internal fun report(text: String, selection: FieldRange, composing: Boolean, paste: Boolean = false) {
        val started = System.nanoTime()
        session.textChanged(EditorInput(text, selection.core(), composing, null, paste))
        onTextReport?.invoke(text.length, System.nanoTime() - started)
        reported = text
        reportedSelection = selection
        reportedComposing = composing
    }

    /**
     * Pasted or dropped [text] (the field's content receiver): it replaces the selection and is
     * reported at once as a paste, so the core keeps it apart from the typing around it.
     */
    fun paste(text: String) {
        report()
        val at = state.selection
        state.edit {
            replace(at.min, at.max, text)
            selection = FieldRange(at.min + text.length)
        }
        val shown = state.text
        report(shown.toString(), state.selection, state.composition != null, paste = true)
        seen = shown
    }

    /** A key of the keyboard bar, or its hardware shortcut: the reply is applied at once. */
    fun command(id: CommandId) {
        report()
        handle(session.command(id))
    }

    /** A suggestion chip: `[[target]]` replaces the wiki link being typed at the caret. */
    fun accept(target: String) {
        report()
        session.acceptSuggestion(target)?.let(::apply)
    }

    private fun handle(reply: EditorReply) {
        when (reply) {
            is EditorReply.Apply -> apply(reply.plan)
            // The widget's own history, where the platform owns it (iOS). Android's is the core's
            // (UndoOwner.Core), whose Undo and Redo come back as plans.
            EditorReply.SystemUndo -> {
                state.undoState.undo()
                report()
            }
            EditorReply.SystemRedo -> {
                state.undoState.redo()
                report()
            }
            // Nothing to change in the text: ✓ goes back to reading through the core.
            EditorReply.Nothing -> report()
        }
    }

    /**
     * Applies [plan] as one edit (its edits in descending order, then its selection) and reports
     * the text it leads to, which the core recognises as its own (one undo step). A plan that no
     * longer fits the text is dropped.
     */
    fun apply(plan: EditPlan) {
        if (!plan.fits(state.text.length)) return
        state.edit {
            for (edit in plan.edits) replace(edit.start.toInt(), edit.end.toInt(), edit.replacement)
            selection = plan.selection.field()
        }
        report()
    }

    companion object {
        /** Each text report's length and the time the core's `text_changed` took (the S3A budget). */
        @Volatile var onTextReport: ((Int, Long) -> Unit)? = null
    }
}

/** Every edit inside a text of [length], in descending order, and the selection inside the result. */
private fun EditPlan.fits(length: Int): Boolean {
    var limit = length.toLong()
    var after = length.toLong()
    for (edit in edits) {
        val start = edit.start.toLong()
        val end = edit.end.toLong()
        if (start > end || end > limit) return false
        limit = start
        after += edit.replacement.length - (end - start)
    }
    return selection.start.toLong() <= after && selection.end.toLong() <= after
}

/**
 * Return (§2.7): when the transaction is a single line break typed at a caret, with no
 * composition, the core's list rules decide (continue the item, step out of an empty nested one,
 * end the list). The change is reverted and the plan applied to the same buffer, so it is atomic
 * inside the input method's transaction. With no plan the plain line break stays.
 */
private class ReturnTransformation(private val link: EditorLink) : InputTransformation {
    override fun TextFieldBuffer.transformInput() {
        val original = originalText
        val caret = originalSelection
        if (!caret.collapsed || length != original.length + 1) return
        val at = caret.start
        if (at !in 0..original.length || charAt(at) != '\n' || selection != FieldRange(at + 1)) return
        val text = asCharSequence()
        for (index in 0 until at) if (text[index] != original[index]) return
        for (index in at until original.length) if (text[index + 1] != original[index]) return
        link.report(original.toString(), caret, link.state.composition != null)
        val plan = link.session.planReturn() ?: return
        revertAllChanges()
        if (!plan.fits(length)) return
        for (edit in plan.edits) replace(edit.start.toInt(), edit.end.toInt(), edit.replacement)
        selection = plan.selection.field()
        link.report(toString(), selection, false)
    }
}

/** A hardware shortcut of the editor: Ctrl with [key], and Shift when [shift]. */
private class EditorShortcut(val key: Key, val shift: Boolean, val command: CommandId)

private val shortcuts =
    listOf(
        EditorShortcut(Key.Z, false, CommandId.EDITOR_UNDO),
        EditorShortcut(Key.Z, true, CommandId.EDITOR_REDO),
        EditorShortcut(Key.Y, false, CommandId.EDITOR_REDO),
        EditorShortcut(Key.B, false, CommandId.EDITOR_BOLD),
        EditorShortcut(Key.I, false, CommandId.EDITOR_ITALIC),
        EditorShortcut(Key.K, false, CommandId.EDITOR_WIKILINK),
    )

/**
 * The note's text field. Ctrl+Z and Ctrl+Shift+Z (or Ctrl+Y) are the core's Undo and Redo, caught
 * before the field's own undo; Ctrl+B, Ctrl+I and Ctrl+K are Bold, Italic and Wiki link.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun EditorField(
    link: EditorLink,
    modifier: Modifier,
    textStyle: TextStyle,
    cursorBrush: Brush,
    onTextLayout: Density.(getResult: () -> TextLayoutResult?) -> Unit,
) {
    val transformation = remember(link) { ReturnTransformation(link) }
    val context = LocalContext.current
    BasicTextField(
        state = link.state,
        modifier =
            modifier
                // Paste (the menu, Ctrl+V) and drag and drop: text the field inserts through the
                // link, flagged as a paste. Other content goes on to the field.
                .contentReceiver { content ->
                    if (!content.hasMediaType(MediaType.Text)) return@contentReceiver content
                    val clip = content.clipEntry.clipData
                    val text =
                        (0 until clip.itemCount).joinToString("\n") {
                            clip.getItemAt(it).coerceToText(context).toString()
                        }
                    link.paste(text)
                    null
                }
                .onPreviewKeyEvent { event ->
                val shortcut =
                    shortcuts.firstOrNull {
                        event.type == KeyEventType.KeyDown &&
                            event.isCtrlPressed &&
                            !event.isAltPressed &&
                            it.key == event.key &&
                            it.shift == event.isShiftPressed
                    }
                shortcut?.let { link.command(it.command) }
                shortcut != null
            },
        inputTransformation = transformation,
        textStyle = textStyle,
        cursorBrush = cursorBrush,
        onTextLayout = onTextLayout,
    )
}
