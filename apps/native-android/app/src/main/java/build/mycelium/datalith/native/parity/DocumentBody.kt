package build.mycelium.datalith.native.parity

import android.graphics.Bitmap
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.DocumentBody
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.TodoRow
import build.mycelium.datalith.core.TodoView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.shell.TaskCheckbox
import build.mycelium.datalith.native.shell.taskLabelAlignment
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel

// The registry of DocumentBody (architecture §12.7): what the content area shows for each body the
// core describes. A new body fails this build until it is shown here.

/**
 * Where on screen the last double tap in reading landed, so the editor it opens keeps that line in
 * place (spec §5.2). Window coordinates; null once used.
 */
class TapAnchor {
    var windowY: Float? = null
}

/**
 * What the content area needs from the shell around it: the visit's scroll, the old image loader
 * (until S9C), where wide tables are (the drawer gesture leaves them alone), the note editor's
 * native widget (its text and commands are the core's, S3), a todo list's scroll and whether one of
 * its fields has the keyboard, a Base's list and covers, a graph's canvas over its core session, and
 * the screen not moved to the core yet (the image viewer until S9).
 */
class DocumentFrame(
    val scroll: ScrollState,
    val hold: build.mycelium.datalith.native.workspace.ScrollHold,
    val loadImage: suspend (String) -> Bitmap?,
    val tableBounds: (Int, Rect?) -> Unit,
    val anchor: TapAnchor,
    val editor: @Composable () -> Unit,
    val todoList: LazyListState,
    val todoTyping: (Boolean) -> Unit,
    /** The bottom bar's height over the content, which a todo list's add field stays above. */
    val bottom: androidx.compose.ui.unit.Dp,
    /** The visit's place: a board's page. */
    val viewport: build.mycelium.datalith.native.workspace.DocumentViewport,
    /** A Base's rows. */
    val baseList: LazyListState,
    /** A card's cover, about [Int] pixels wide. */
    val cover: suspend (String, Int) -> Bitmap?,
    /** A Base's graph view, by its session's number (`App.graph()`). */
    val graph: @Composable (ULong) -> Unit,
    val image: @Composable () -> Unit,
)

/** The content of the file the core shows, or its empty state. */
@Composable
fun DocumentHost(
    view: DocumentView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    val content = ScreenContent.Document(view, frame)
    when (val body = view.body) {
        is DocumentBody.Empty -> ScreenHost(ScreenId.EMPTY, content, dispatch, modifier)
        // Read in a moment: nothing, rather than a flash of a spinner.
        DocumentBody.Loading -> Box(modifier.fillMaxSize())
        is DocumentBody.NoteReading -> ScreenHost(ScreenId.NOTE_READING, content, dispatch, modifier)
        is DocumentBody.NoteEditing -> ScreenHost(ScreenId.NOTE_EDITING, content, dispatch, modifier)
        is DocumentBody.Todo -> ScreenHost(ScreenId.TODO, content, dispatch, modifier)
        is DocumentBody.Base -> ScreenHost(body.base.screen, content, dispatch, modifier)
        is DocumentBody.BaseDefinition ->
            ScreenHost(ScreenId.BASE_DEFINITION, content, dispatch, modifier)
        is DocumentBody.Image -> ScreenHost(ScreenId.IMAGE, content, dispatch, modifier)
        is DocumentBody.Unavailable ->
            Box(modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
                Text(body.text, color = colors.muted, fontFamily = pixel, fontSize = 13.sp)
            }
    }
}

/**
 * A todo list (§11, decision 8): the caption and title, the "Search tasks…" field, the chips of the
 * active filters, the progress, then the tasks, and the add field under the list in a writable
 * vault. Everything the user can trigger goes to the core; the fields' text stays here as typed.
 */
@Composable
internal fun TodoList(
    view: DocumentView,
    todo: TodoView,
    frame: DocumentFrame,
    dispatch: (Action) -> Unit,
    modifier: Modifier,
) {
    Column(
        modifier.fillMaxSize().padding(bottom = frame.bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        LazyColumn(
            state = frame.todoList,
            modifier = Modifier.weight(1f).widthIn(max = 680.dp).fillMaxWidth(),
        ) {
            item("header") {
                DocumentCaption(view)
                Text(
                    view.title,
                    Modifier.padding(horizontal = 16.dp, vertical = 12.dp).semantics { heading() },
                    fontFamily = pixel,
                    fontSize = 20.sp,
                    color = colors.fg,
                )
                TodoField(
                    todo.query,
                    todo.labels.search,
                    Modifier.testTag("todo.search"),
                    frame.todoTyping,
                    search = true,
                    clearLabel = todo.labels.clearSearch,
                    change = { dispatch(Action.TodoQueryChanged(it)) },
                )
                if (todo.chips.isNotEmpty())
                    FlowRow(
                        Modifier.padding(horizontal = 16.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        for (chip in todo.chips)
                            Box(
                                Modifier.testTag("todo.chip.${chip.key}")
                                    .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                    .semantics(mergeDescendants = true) {
                                        contentDescription = chip.clearLabel
                                        role = Role.Button
                                    }
                                    .clickable { dispatch(Action.TodoChipCleared(chip.key)) },
                                contentAlignment = Alignment.Center,
                            ) {
                                Row(
                                    Modifier.background(colors.accent.copy(alpha = .15f), RoundedCornerShape(8.dp))
                                        .padding(horizontal = 8.dp, vertical = 2.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Text(chip.label, color = colors.fg, fontSize = 13.sp)
                                    Glyph(IconId.CLOSE.drawable, points = 12f)
                                }
                            }
                    }
                val progress = if (todo.total == 0u) 0f else todo.done.toFloat() / todo.total.toFloat()
                Box(
                    Modifier.fillMaxWidth().height(2.dp).background(colors.hairline).semantics {
                        progressBarRangeInfo = ProgressBarRangeInfo(progress, 0f..1f)
                        contentDescription = todo.progress
                    }
                ) {
                    Spacer(Modifier.fillMaxWidth(progress).fillMaxHeight().background(colors.success))
                }
                todo.error?.let {
                    Text(
                        it,
                        Modifier.fillMaxWidth().background(colors.warning).padding(8.dp),
                        color = colors.bg,
                        fontSize = 13.sp,
                    )
                }
            }
            todo.empty?.let { empty ->
                item("empty") {
                    Text(
                        empty,
                        Modifier.fillMaxWidth().padding(24.dp),
                        fontFamily = pixel,
                        color = colors.muted,
                        fontSize = 16.sp,
                        textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                    )
                }
            }
            items(todo.rows, key = { it.id.toLong() }) { row ->
                TodoTaskRow(row, todo, dispatch)
                HorizontalDivider(thickness = .5.dp, color = colors.hairline)
            }
        }
        if (todo.canAdd) {
            HorizontalDivider(thickness = .5.dp, color = colors.hairline)
            Box(Modifier.widthIn(max = 680.dp).fillMaxWidth()) {
                var text by remember { mutableStateOf("") }
                TodoField(
                    text,
                    todo.labels.add,
                    Modifier.testTag("todo.add"),
                    frame.todoTyping,
                    change = { text = it },
                    submit = {
                        if (text.isNotBlank()) {
                            dispatch(Action.TodoAdded(text))
                            text = String()
                        }
                    },
                )
            }
        }
    }
}

/** A field of the list: the search (its text goes to the core as typed) or the add field. */
@Composable
private fun TodoField(
    value: String,
    hint: String,
    modifier: Modifier,
    typing: (Boolean) -> Unit,
    search: Boolean = false,
    clearLabel: String? = null,
    change: (String) -> Unit,
    submit: (() -> Unit)? = null,
) {
    var text by remember { mutableStateOf(value) }
    if (submit != null) text = value
    BasicTextField(
        text,
        {
            text = it
            change(it)
        },
        modifier =
            modifier.fillMaxWidth()
                .onFocusChanged { typing(it.isFocused) }
                .semantics { contentDescription = hint }
                .onPreviewKeyEvent {
                    if (submit != null && (it.key == Key.Enter || it.key == Key.NumPadEnter)) {
                        if (it.type == KeyEventType.KeyUp) submit()
                        true
                    } else false
                },
        singleLine = true,
        cursorBrush = SolidColor(colors.accent),
        textStyle =
            TextStyle(
                color = colors.fg,
                fontSize = 16.sp,
                fontFamily = if (search) fonts.chrome else fonts.reading,
            ),
        keyboardOptions =
            KeyboardOptions(imeAction = if (search) ImeAction.Search else ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { submit?.invoke() }),
        decorationBox = { field ->
            Row(
                Modifier.heightIn(min = 48.dp).padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (search) Glyph(IconId.SEARCH.drawable)
                Box(Modifier.weight(1f).padding(vertical = 8.dp)) {
                    if (text.isEmpty()) Text(hint, fontSize = 16.sp, color = colors.muted)
                    field()
                }
                if (clearLabel != null && text.isNotEmpty())
                    Box(
                        Modifier.size(48.dp)
                            .semantics { contentDescription = clearLabel }
                            .clickable(role = Role.Button) {
                                text = String()
                                change("")
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Glyph(IconId.CLOSE.drawable)
                    }
            }
        },
    )
}

private fun tint(rgb: UInt?) = rgb?.let { Color(0xFF000000.toInt() or it.toInt()) } ?: Color(0xff9ca3af)

/** A badge: a priority (tinted, bold) or a tag. */
@Composable
private fun TodoPill(text: String, tint: Color, priority: Boolean = false) {
    Text(
        text,
        Modifier.background(tint.copy(alpha = if (priority) .18f else .10f), RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = tint,
        fontSize = 13.sp,
        lineHeight = 18.sp,
        fontWeight = if (priority) FontWeight.SemiBold else FontWeight.Normal,
    )
}

/** A task: its checkbox, its priority, date and description (a tap opens its sheet), its tags (a
 * tap filters on one), and a parent's disclosure. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TodoTaskRow(row: TodoRow, todo: TodoView, dispatch: (Action) -> Unit) {
    val large = LocalDensity.current.fontScale >= 1.5f
    BoxWithConstraints(Modifier.fillMaxWidth()) {
        val indent = minOf((24 * row.depth.toInt()).dp, maxWidth / 3)
        Row(Modifier.fillMaxWidth().padding(start = 4.dp + indent, end = 12.dp).heightIn(min = 48.dp)) {
            Box(Modifier.testTag("todo.check.${row.id}")) {
                Row {
                    TaskCheckbox(
                        row.done,
                        todo.canToggle,
                        if (row.done) todo.labels.incomplete else todo.labels.complete,
                    ) {
                        dispatch(Action.TodoToggled(row.id))
                    }
                }
            }
            Column(
                taskLabelAlignment()
                    .weight(1f)
                    .testTag("todo.row.${row.id}")
                    .clickable { dispatch(Action.TodoOpened(row.id)) }
                    .padding(vertical = 8.dp)
            ) {
                Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (!large)
                        row.priority?.let {
                            Box(Modifier.alignByBaseline()) { TodoPill("($it)", tint(row.tint), true) }
                        }
                    val label = buildAnnotatedString {
                        if (!large && row.date != null) {
                            withStyle(SpanStyle(color = colors.muted, fontSize = 13.sp)) {
                                append(row.date)
                                append("  ")
                            }
                        }
                        withStyle(
                            SpanStyle(textDecoration = if (row.done) TextDecoration.LineThrough else null)
                        ) {
                            append(row.description)
                        }
                    }
                    Text(
                        label,
                        Modifier.alignByBaseline(),
                        fontFamily = fonts.reading,
                        fontSize = 16.sp,
                        lineHeight = 24.sp,
                        color = if (row.done) colors.muted else colors.fg,
                    )
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (large) {
                        row.priority?.let { TodoPill("($it)", tint(row.tint), true) }
                        row.date?.let { Text(it, color = colors.muted, fontSize = 13.sp) }
                    }
                    for (tag in row.tags)
                        Box(
                            Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                                .testTag("todo.tag.$tag")
                                .clickable(role = Role.Button) { dispatch(Action.TodoTagTapped(tag)) },
                            contentAlignment = Alignment.Center,
                        ) {
                            TodoPill(tag, colors.muted)
                        }
                }
            }
            if (row.hasChildren)
                Box(
                    Modifier.alignBy { it.measuredHeight / 2 }
                        .size(48.dp)
                        .semantics {
                            contentDescription = todo.labels.subtasks
                            stateDescription = if (row.collapsed) todo.labels.collapsed else todo.labels.expanded
                        }
                        .clickable(role = Role.Button) { dispatch(Action.TodoCollapsed(row.id)) },
                    contentAlignment = Alignment.Center,
                ) {
                    Glyph((if (row.collapsed) IconId.CHEVRON_RIGHT else IconId.CHEVRON_DOWN).drawable)
                }
        }
    }
}
