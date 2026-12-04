package build.mycelium.datalith.native.parity

import build.mycelium.datalith.core.ShortcutId
import android.app.DatePickerDialog
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import java.time.LocalDate
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.SheetView
import build.mycelium.datalith.core.TodoEdit
import build.mycelium.datalith.core.TodoTaskView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.AdaptiveSheet
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel

// The registry of SheetView (architecture §12.7): how each kind of sheet the core opens is drawn on
// Android, as a modal bottom sheet (a centred dialog on wide windows). Text typed in a sheet stays
// in the native field and goes back in SheetSubmit; a new kind fails this build until drawn here.

/** The core's sheet. [toasts] shows the core's toasts above it, as the sheet covers the screen. */
@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun SheetHost(sheet: SheetView, dispatch: (Action) -> Unit, toasts: @Composable () -> Unit) {
    AdaptiveSheet(onDismissRequest = { dispatch(Action.SheetDismissed) }) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).imePadding()) {
            when (sheet) {
                is SheetView.Actions -> {
                    val title = sheet.title
                    if (title != null)
                        Row(
                            Modifier.fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 12.dp)
                                .semantics { heading() },
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            sheet.icon?.let { Glyph(it.drawable) }
                            Text(
                                title,
                                fontFamily = pixel,
                                fontSize = 16.sp,
                                color = colors.fg,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    SurfaceHost(sheet.actions, dispatch, hold = null)
                }
                is SheetView.Name -> NameField(sheet, dispatch)
                is SheetView.GraphFind -> GraphFind(sheet, dispatch)
                is SheetView.MoveTo -> {
                    SheetTitle(sheet.title)
                    for (folder in sheet.folders) {
                        Choice(
                            IconId.FOLDER,
                            folder.name,
                            folder.depth.toInt(),
                            folder.enabled,
                            Modifier.testTag("sheet.move_to.row"),
                        ) {
                            dispatch(Action.RowDropped(sheet.path, folder.path))
                        }
                    }
                }
                is SheetView.TodoFilter -> {
                    SheetTitle(sheet.title)
                    SurfaceHost(sheet.actions, dispatch, hold = null)
                }
                is SheetView.TodoSort -> {
                    SheetTitle(sheet.title)
                    SurfaceHost(sheet.actions, dispatch, hold = null)
                }
                is SheetView.TodoTask -> TaskForm(sheet.task, dispatch)
                is SheetView.BaseViews -> {
                    SheetTitle(sheet.title)
                    for (view in sheet.views)
                        Choice(
                            if (view.selected) IconId.CHECK else view.icon,
                            view.name,
                            0,
                            true,
                            Modifier.testTag("sheet.base_views.row").semantics {
                                if (view.selected) selected = true
                            },
                        ) {
                            dispatch(Action.BaseViewSelected(view.name))
                        }
                }
                is SheetView.KanbanMove -> {
                    SheetTitle(sheet.title)
                    if (sheet.columns.isNotEmpty()) {
                        Text(
                            sheet.moveTitle,
                            Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
                            color = colors.muted,
                            fontSize = 13.sp,
                        )
                        for (column in sheet.columns)
                            Choice(
                                IconId.ARROW_RIGHT,
                                column.label,
                                0,
                                column.enabled,
                                Modifier.testTag("kanban.move.${column.label}"),
                            ) {
                                dispatch(Action.KanbanCardMoved(sheet.path, column.key))
                            }
                        HorizontalDivider(color = colors.hairline)
                    }
                    SurfaceHost(
                        sheet.actions,
                        dispatch,
                        action = { Action.RowCommand(sheet.path, it.command) },
                        hold = null,
                    )
                }
                is SheetView.Vaults -> {
                    for (row in sheet.rows) VaultRow(row, sheet, dispatch)
                    if (sheet.rows.isNotEmpty()) HorizontalDivider(color = colors.hairline)
                    SurfaceHost(sheet.actions, dispatch, hold = null)
                }
            }
            Box(Modifier.align(Alignment.CenterHorizontally).padding(bottom = 8.dp)) { toasts() }
        }
    }
}

@Composable
private fun SheetTitle(title: String) {
    Text(
        title,
        Modifier.padding(horizontal = 16.dp, vertical = 12.dp).semantics { heading() },
        fontFamily = pixel,
        fontSize = 16.sp,
        color = colors.fg,
    )
}

/** A row of a sheet's own list: a folder to move to, a recent vault. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Choice(
    icon: IconId,
    name: String,
    depth: Int,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    hold: (() -> Unit)? = null,
    select: () -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .alpha(if (enabled) 1f else .45f)
            .combinedClickable(
                enabled = enabled,
                role = Role.Button,
                onLongClick = hold,
                onClick = select,
            )
            .padding(start = (16 + 16 * depth).dp, end = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon.drawable, tint = colors.muted)
        Text(
            name,
            Modifier.weight(1f),
            color = colors.fg,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** A recent vault: a tap opens it; its actions (Remove) are its long-press menu. */
@Composable
private fun VaultRow(
    row: build.mycelium.datalith.core.VaultRow,
    sheet: SheetView.Vaults,
    dispatch: (Action) -> Unit,
) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Choice(
            if (row.current) IconId.CHECK else IconId.FOLDER,
            row.name,
            0,
            true,
            Modifier.testTag("sheet.vaults.recent")
                .alpha(if (row.stale) .6f else 1f)
                .semantics {
                    if (row.current) selected = true
                    // The menu's actions, for a screen reader, without the long press.
                    customActions =
                        sheet.rowActions.items.map { item ->
                            CustomAccessibilityAction(item.label) {
                                dispatch(Action.VaultRowCommand(row.grant, item.command))
                                true
                            }
                        }
                },
            hold = { menu = true },
        ) {
            dispatch(Action.VaultSelected(row.grant))
        }
        DropdownMenu(menu, { menu = false }) {
            SurfaceHost(
                sheet.rowActions,
                {
                    menu = false
                    dispatch(it)
                },
                action = { Action.VaultRowCommand(row.grant, it.command) },
                hold = null,
            )
        }
    }
}

/** The name field: keyboard up, the core's selection, Return submits. */
@Composable
private fun NameField(sheet: SheetView.Name, dispatch: (Action) -> Unit) {
    // Typed text stays here while the core answers with an error; a new sheet starts afresh.
    var value by
        rememberSaveable(sheet.title, sheet.text, stateSaver = TextFieldValue.Saver) {
            mutableStateOf(
                TextFieldValue(
                    sheet.text,
                    TextRange(sheet.selectionStart.toInt(), sheet.selectionEnd.toInt()),
                )
            )
        }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    Column(
        Modifier.fillMaxWidth().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            sheet.title,
            Modifier.semantics { heading() },
            fontFamily = pixel,
            fontSize = 16.sp,
            color = colors.fg,
        )
        BasicTextField(
            value,
            { value = it },
            Modifier.fillMaxWidth()
                .focusRequester(focus)
                .heightIn(min = 48.dp)
                .testTag("sheet.name.field")
                .semantics { contentDescription = sheet.title },
            singleLine = true,
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.chrome, fontSize = 18.sp),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.SheetSubmit(value.text)) }),
        )
        sheet.error?.let {
            Text(
                it,
                Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                color = colors.danger,
                fontSize = 14.sp,
            )
        }
    }
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
}

/** The graph's Find: a field the core filters by, then the matching nodes, label over path. */
@Composable
private fun GraphFind(sheet: SheetView.GraphFind, dispatch: (Action) -> Unit) {
    var value by rememberSaveable { mutableStateOf(sheet.query) }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    Column(
        Modifier.fillMaxWidth().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            sheet.title,
            Modifier.semantics { heading() },
            fontFamily = pixel,
            fontSize = 16.sp,
            color = colors.fg,
        )
        BasicTextField(
            value,
            {
                value = it
                dispatch(Action.GraphFindQueryChanged(it))
            },
            Modifier.fillMaxWidth()
                .focusRequester(focus)
                .heightIn(min = 48.dp)
                .border(.5.dp, colors.hairline, RoundedCornerShape(6.dp))
                .padding(horizontal = 12.dp, vertical = 12.dp)
                .testTag("graph.query")
                .semantics { contentDescription = sheet.title },
            singleLine = true,
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.chrome, fontSize = 18.sp),
        )
    }
    for (row in sheet.rows)
        Column(
            Modifier.fillMaxWidth()
                .clickable { dispatch(Action.GraphFindChosen(row.path)) }
                .heightIn(min = 52.dp)
                .padding(horizontal = 16.dp, vertical = 6.dp)
                .testTag("graph.result"),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(row.label, color = colors.fg, fontSize = 16.sp)
            Text(row.path, color = colors.muted, fontSize = 12.sp)
        }
    sheet.empty?.let { Text(it, Modifier.padding(16.dp), color = colors.muted) }
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
}

/**
 * A task's sheet: its description (as typed, kept by the core until the sheet closes), its
 * priority (⌥↑ ⌥↓ step it, as on the desktop), its creation date, then the core's actions.
 */
@Composable
private fun TaskForm(task: TodoTaskView, dispatch: (Action) -> Unit) {
    val edit = { change: TodoEdit -> dispatch(Action.TodoTaskEdited(change)) }
    var text by remember(task.id) { mutableStateOf(task.description) }
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    Column(
        Modifier.fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .testTag("todo.taskForm")
            .onPreviewKeyEvent { event ->
                // ⌥↑ ⌥↓: the core's priority steps (`TodoTask` scope).
                val step = priorityKeys.firstOrNull { it.matches(event.nativeKeyEvent) }
                if (task.editable && step != null) {
                    if (event.type == KeyEventType.KeyDown)
                        edit(TodoEdit.PriorityStep(step.id == ShortcutId.PRIORITY_UP))
                    true
                } else false
            },
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(task.title, Modifier.semantics { heading() }, fontFamily = pixel, fontSize = 16.sp, color = colors.fg)
        Text(task.descriptionLabel, color = colors.muted, fontSize = 14.sp)
        BasicTextField(
            text,
            {
                text = it
                edit(TodoEdit.Text(it))
            },
            Modifier.fillMaxWidth()
                .heightIn(min = 48.dp)
                .focusRequester(focus)
                .testTag("todo.description")
                .semantics { contentDescription = task.descriptionLabel },
            enabled = task.editable,
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.reading, fontSize = 16.sp),
            minLines = 2,
        )
        // The priority's title, with its steps beside it (⌥↑ ⌥↓, the core's `TodoTask` scope),
        // as on iOS.
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(task.priorityLabel, Modifier.weight(1f), color = colors.muted, fontSize = 14.sp)
            for (step in priorityKeys) {
                val up = step.id == ShortcutId.PRIORITY_UP
                Box(
                    Modifier.testTag(if (up) "todo.priority.up" else "todo.priority.down")
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .clickable(enabled = task.editable, role = Role.Button) {
                            edit(TodoEdit.PriorityStep(up))
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Glyph(
                        (if (up) IconId.ARROW_UP else IconId.ARROW_DOWN).drawable,
                        if (up) task.priorityUp else task.priorityDown,
                        tint = if (task.editable) colors.accent else colors.muted,
                    )
                }
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            for (choice in task.priorities) {
                val tint = choice.tint?.let { Color(0xFF000000.toInt() or it.toInt()) } ?: colors.muted
                val shape = RoundedCornerShape(8.dp)
                Box(
                    Modifier.testTag("todo.priority." + (choice.priority ?: "none"))
                        .selectable(choice.selected, enabled = task.editable, role = Role.RadioButton) {
                            edit(TodoEdit.Priority(choice.priority))
                        }
                        .sizeIn(minWidth = 48.dp, minHeight = 48.dp)
                        .border(1.dp, if (choice.selected) colors.accent else Color.Transparent, shape),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        choice.label,
                        Modifier.background(tint.copy(alpha = .15f), shape).padding(horizontal = 8.dp, vertical = 2.dp),
                        color = tint,
                        fontWeight = if (choice.priority != null) FontWeight.SemiBold else FontWeight.Normal,
                    )
                }
            }
        }
        Text(task.dateLabel, color = colors.muted, fontSize = 14.sp)
        var picking by remember(task.id) { mutableStateOf(false) }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            DateButton(task.date ?: task.setDate, task.editable, "todo.date") { picking = true }
            if (task.date != null)
                DateButton(task.clearDate, task.editable, "todo.date.clear") { edit(TodoEdit.Date(null)) }
        }
        if (picking) {
            val context = LocalContext.current
            val light = colors.bg.luminance() > .179f
            DisposableEffect(Unit) {
                val date = task.date?.let(LocalDate::parse) ?: LocalDate.now()
                val dialog =
                    DatePickerDialog(
                        context,
                        if (light) android.R.style.Theme_Material_Light_Dialog_Alert
                        else android.R.style.Theme_Material_Dialog_Alert,
                        { _, year, month, day ->
                            edit(TodoEdit.Date(LocalDate.of(year, month + 1, day).toString()))
                            picking = false
                        },
                        date.year,
                        date.monthValue - 1,
                        date.dayOfMonth,
                    )
                dialog.setOnDismissListener { picking = false }
                dialog.show()
                onDispose { dialog.dismiss() }
            }
        }
    }
    HorizontalDivider(color = colors.hairline)
    SurfaceHost(task.actions, dispatch, hold = null)
    LaunchedEffect(task.id) {
        if (task.focus) {
            focus.requestFocus()
            keyboard?.show()
        }
    }
}

/** The date's button: the date (or Set date) opens the picker; Clear date clears it. */
@Composable
private fun DateButton(label: String, enabled: Boolean, tag: String, click: () -> Unit) {
    Box(
        Modifier.testTag(tag)
            .sizeIn(minHeight = 48.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = click)
            .padding(horizontal = 8.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = if (enabled) colors.accent else colors.muted)
    }
}

/** The task sheet's keys, from the core's table. */
private val priorityKeys =
    Keys.scope(build.mycelium.datalith.core.ShortcutScope.TODO_TASK)
