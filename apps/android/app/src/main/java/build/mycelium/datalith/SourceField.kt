package build.mycelium.datalith

import android.content.Context
import androidx.compose.runtime.*
import android.graphics.Typeface
import android.text.*
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputConnectionWrapper
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import androidx.compose.ui.graphics.toArgb
import build.mycelium.datalith.core.*
import kotlin.math.max
import kotlin.math.min

/** The system field owns composition, selection, suggestions and undo. */
class SourceField(context: Context) : EditText(context) {
    private var draft: Draft? = null
    private var yaml = false
    private var historyCommand = 0
    private var redos by mutableIntStateOf(0)
    val canRedo get() = redos > 0
    var undoAvailable by mutableStateOf(false)
        private set
    private var palette: Colors? = null

    constructor(context: Context, draft: Draft, yaml: Boolean = false) : this(context) {
        this.draft = draft
        this.yaml = yaml
        positioning = !yaml
        val initial = draft.source
        background = null
        setPadding(0, 0, 0, 0)
        gravity = Gravity.TOP or Gravity.START
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
            InputType.TYPE_TEXT_FLAG_CAP_SENTENCES or InputType.TYPE_TEXT_FLAG_AUTO_CORRECT
        if (yaml) inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        typeface = resources.getFont(R.font.jetbrainsmono_regular)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, Styles.body.fontSize.value)
        setLineSpacing(0f, 1.3f)
        setText(draft.source)
        setSelection(draft.start, draft.end)
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence, start: Int, count: Int, after: Int) = Unit
            override fun onTextChanged(s: CharSequence, start: Int, before: Int, count: Int) = Unit
            override fun afterTextChanged(s: Editable) {
                redos = when (historyCommand) {
                    android.R.id.undo -> redos + 1
                    android.R.id.redo -> (redos - 1).coerceAtLeast(0)
                    else -> 0
                }
                val next = s.toString()
                undoAvailable = historyCommand != android.R.id.undo || next != initial
                draft.change(next)
                palette?.let { highlight(s, it, yaml) }
            }
        })
    }

    // Only an Enter command continues a list. Restoring a newline via undo is a text change.
    private fun continueAtCursor(input: CharSequence?): Boolean {
        if (yaml && input?.toString() == "\n" && selectionStart >= 0) {
            applyChange(yamlEnter(text.toString(), minOf(selectionStart, selectionEnd), maxOf(selectionStart, selectionEnd)))
            return true
        }
        if (!listEnter(input, selectionStart, selectionEnd, yaml)) return false
        val change = continueList(text.toString(), selectionStart.toUInt()) ?: return false
        applyChange(change)
        return true
    }

    override fun onTextContextMenuItem(id: Int): Boolean {
        historyCommand = id
        return try {
            super.onTextContextMenuItem(id)
        } finally {
            historyCommand = 0
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (keyCode == KeyEvent.KEYCODE_ENTER && continueAtCursor("\n")) return true
        return super.onKeyDown(keyCode, event)
    }

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
        val connection = super.onCreateInputConnection(outAttrs) ?: return null
        return object : InputConnectionWrapper(connection, false) {
            override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean =
                continueAtCursor(text) || super.commitText(text, newCursorPosition)
        }
    }

    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        if (isAttachedToWindow && selStart >= 0 && selEnd >= 0) {
            draft?.start = selStart
            draft?.end = selEnd
        }
    }

    fun style(c: Colors) {
        if (palette === c) return
        palette = c
        setTextColor(c.text.toArgb())
        setHighlightColor(c.textSelection.toArgb())
        highlight(text, c, yaml)
    }

    var positioning = false

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        if (!positioning || !changed || selectionEnd < 0) return
        val lines = layout ?: return
        val lineTop = lines.getLineTop(lines.getLineForOffset(selectionEnd))
        scrollTo(0, (lineTop - height * .45f).toInt().coerceIn(0, max(0, lines.height - height)))
    }

    fun keyboard(show: Boolean) {
        val ime = context.getSystemService(InputMethodManager::class.java)
        showSoftInputOnFocus = show
        if (show) {
            requestFocus()
            post { ime.showSoftInput(this, 0) }
        } else ime.hideSoftInputFromWindow(windowToken, 0)
    }

    fun applyChange(change: EditorChange?) {
        change ?: return
        val before = text.toString()
        val after = change.source
        val left = before.commonPrefixWith(after).length
        val right = before.drop(left).commonSuffixWith(after.drop(left)).length
        beginBatchEdit()
        try {
            text.replace(left, before.length - right, after, left, after.length - right)
            setSelection(change.start.toInt(), change.end.toInt())
        } finally {
            endBatchEdit()
        }
    }

    fun action(action: NoteAction) {
        applyChange(applyNoteAction(text.toString(), min(selectionStart, selectionEnd).toUInt(),
            max(selectionStart, selectionEnd).toUInt(), action))
    }

    fun insert(value: String) {
        val start = min(selectionStart, selectionEnd)
        val end = max(selectionStart, selectionEnd)
        val next = (start + value.length).toUInt()
        applyChange(EditorChange(text.toString().replaceRange(start, end, value), next, next))
    }
}

private class Ink(color: Int) : ForegroundColorSpan(color)
private class Strong : StyleSpan(Typeface.BOLD)

private val syntax = Regex("""(?m)^#{1,6} |^[-*] (?:\[[xX ]\] )?|\[\[.*?]]|\*\*.+?\*\*|^---$""")

private val yamlTokens = Regex("""(?m)(#.*$)|("[^"\n]*"|'[^'\n]*')|([\w.-]+)(?=:\s|:$)|\b(true|false|null|ASC|DESC|\d+(\.\d+)?)\b""")

private fun yamlColors(text: Editable, colors: Colors) {
    yamlTokens.findAll(text).forEach { token ->
        val color = when {
            token.groups[1] != null -> colors.textMuted
            token.groups[2] != null -> colors.success
            token.groups[3] != null -> colors.textLink
            else -> colors.warning
        }
        text.setSpan(Ink(color.toArgb()), token.range.first, token.range.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

private fun highlight(text: Editable, c: Colors, yaml: Boolean) {
    text.getSpans(0, text.length, Ink::class.java).forEach(text::removeSpan)
    text.getSpans(0, text.length, Strong::class.java).forEach(text::removeSpan)
    if (yaml) return yamlColors(text, c)
    fun span(tag: Any, start: Int, end: Int) {
        if (end > start) text.setSpan(tag, start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    val raw = text.toString()
    val front = if (raw.startsWith("---\n")) raw.indexOf("\n---", 4) else -1
    if (front > 0) {
        Regex("""(?m)(?<=:).*""").findAll(raw.take(front)).forEach {
            span(Ink(c.success.toArgb()), it.range.first, it.range.last + 1)
        }
    }
    syntax.findAll(raw).forEach {
        val from = it.range.first
        val to = it.range.last + 1
        span(Ink(c.textMuted.toArgb()), from, to)
        when {
            it.value.startsWith("[[") -> span(Ink(c.textLink.toArgb()), from + 2, to - 2)
            it.value.startsWith("**") -> {
                span(Ink(c.text.toArgb()), from + 2, to - 2)
                span(Strong(), from + 2, to - 2)
            }
            it.value.startsWith("#") -> span(Strong(), to, raw.indexOf('\n', to).let { e -> if (e < 0) raw.length else e })
        }
    }
}
