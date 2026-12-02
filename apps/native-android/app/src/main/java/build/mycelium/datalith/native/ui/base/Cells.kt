package build.mycelium.datalith.native.ui.base

import android.app.DatePickerDialog
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.shell.systemBarIcons
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.workspace.Workspace
import java.time.LocalDate
import kotlinx.coroutines.*
import uniffi.datalith_android_ffi.*

internal data class CellDraft(val path: String, val column: BaseColumn, val cell: BaseCell)

internal class CellEditor(
    private val path: String,
    private val vm: Workspace,
    private val scope: CoroutineScope,
) {
    var draft by mutableStateOf<CellDraft?>(null)
        private set

    var field by mutableStateOf(TextFieldValue())
    var items by mutableStateOf(emptyList<BaseListItem>())
    var error by mutableStateOf<String?>(null)
    var busy by mutableStateOf(false)
    var bounds: Rect? = null
    val isInline
        get() = draft?.cell?.kind in listOf(CellType.TEXT, CellType.NUMBER, CellType.LINK)

    fun begin(row: ViewRow, column: BaseColumn, cell: BaseCell) {
        if (busy) return
        draft = CellDraft(row.path, column, cell)
        error = null
        field = TextFieldValue(cell.text, TextRange(0, cell.text.length))
        items = cell.items
        if (cell.kind == CellType.BOOLEAN) save((cell.text != "true").toString())
    }

    fun cancel() {
        if (busy) return
        draft = null
        bounds = null
        error = null
    }

    fun save(value: String = field.text) {
        val active = draft ?: return
        if (busy) return
        if (active.cell.text == value && active.cell.items == items) {
            cancel()
            return
        }
        busy = true
        scope.launch {
            try {
                vm.writeCell(path, active.path, active.column.key, active.cell.kind, value, items)
                draft = null
                bounds = null
                error = null
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = (e as? FfiException.Failure)?.reason ?: "Couldn’t save this cell"
            } finally {
                busy = false
            }
        }
    }
}

@Composable
internal fun rememberCellEditor(path: String, vm: Workspace): CellEditor {
    val scope = rememberCoroutineScope()
    val editor = remember(path, vm) { CellEditor(path, vm, scope) }
    BackHandler(editor.draft != null) { editor.cancel() }
    // IME Back is consumed before Activity Back on Android.
    val ime = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    var sawIme by remember(editor.draft) { mutableStateOf(false) }
    LaunchedEffect(editor.isInline, ime) {
        if (editor.isInline && ime) sawIme = true
        else if (editor.isInline && sawIme && !ime) editor.cancel()
    }
    return editor
}

@Composable
internal fun ValueCell(
    row: ViewRow,
    col: BaseColumn,
    cell: BaseCell,
    writable: Boolean,
    editor: CellEditor,
    vm: Workspace,
    size: TextUnit = 15.sp,
) {
    val active = editor.draft?.let { it.path == row.path && it.column == col } == true
    val canEdit = writable && cell.editable
    val click = { if (canEdit) editor.begin(row, col, cell) }
    if (active && editor.isInline) {
        val focus = remember { FocusRequester() }
        val ime = LocalSoftwareKeyboardController.current
        Column(Modifier.fillMaxWidth().onGloballyPositioned { editor.bounds = it.boundsInRoot() }) {
            BasicTextField(
                editor.field,
                {
                    editor.field = it
                    editor.error = null
                },
                Modifier.fillMaxWidth().focusRequester(focus).semantics {
                    contentDescription = col.label
                },
                singleLine = true,
                readOnly = editor.busy,
                textStyle =
                    TextStyle(color = colors.fg, fontSize = size, fontFamily = fonts.reading),
                cursorBrush = SolidColor(colors.accent),
                keyboardOptions =
                    KeyboardOptions(
                        keyboardType =
                            if (cell.kind == CellType.NUMBER) KeyboardType.Decimal
                            else KeyboardType.Text,
                        imeAction = ImeAction.Done,
                    ),
                keyboardActions = KeyboardActions(onDone = { editor.save() }),
            )
            HorizontalDivider(
                thickness = 1.dp,
                color = if (editor.error == null) colors.accent else MaterialTheme.colorScheme.error,
            )
            editor.error?.let {
                Text(it, color = MaterialTheme.colorScheme.error, fontSize = 12.sp)
            }
        }
        LaunchedEffect(Unit) {
            focus.requestFocus()
            ime?.show()
        }
    } else if (cell.kind == CellType.BOOLEAN) {
        Row { TaskCheckbox(cell.text == "true", canEdit, col.label, click) }
        if (active) editor.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
    } else {
        Text(
            cell.text,
            Modifier.fillMaxWidth()
                .semantics { contentDescription = "${col.label}, ${cell.text.ifBlank { "Empty" }}" }
                .then(
                    if (canEdit)
                        Modifier.combinedClickable(
                            onClick = click,
                            onLongClick = { vm.baseRowActions(row.path) },
                        )
                    else Modifier
                )
                .heightIn(min = 32.dp)
                .wrapContentHeight(Alignment.CenterVertically),
            fontFamily = fonts.reading,
            color =
                if (cell.kind == CellType.LINK || cell.items.any { it.text.startsWith("[[") })
                    colors.accent
                else colors.fg,
            fontSize = size,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun CellEditor.Dialogs() {
    val active = draft ?: return
    when (active.cell.kind) {
        CellType.DATE -> {
            val context = LocalContext.current
            val light = colors.bg.luminance() > .179f
            DisposableEffect(active) {
                val date =
                    runCatching { LocalDate.parse(active.cell.text) }.getOrDefault(LocalDate.now())
                val dialog =
                    DatePickerDialog(
                        context,
                        if (light) android.R.style.Theme_Material_Light_Dialog_Alert
                        else android.R.style.Theme_Material_Dialog_Alert,
                        { _, y, m, d -> save(LocalDate.of(y, m + 1, d).toString()) },
                        date.year,
                        date.monthValue - 1,
                        date.dayOfMonth,
                    )
                dialog.setOnCancelListener { cancel() }
                dialog.show()
                dialog.window?.systemBarIcons(light, light)
                onDispose { dialog.dismiss() }
            }
        }
        CellType.LIST ->
            build.mycelium.datalith.native.shell.AdaptiveSheet(
                onDismissRequest = ::cancel,
                sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
            ) {
                Column(
                    Modifier.fillMaxWidth()
                        .imePadding()
                        .verticalScroll(rememberScrollState())
                        .padding(16.dp)
                ) {
                    Text(active.column.label, color = colors.fg)
                    items.forEachIndexed { index, item ->
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            TextField(
                                item.text,
                                { text ->
                                    items =
                                        items.toMutableList().apply {
                                            set(index, item.copy(text = text))
                                        }
                                },
                                Modifier.weight(1f),
                                singleLine = true,
                            )
                            Tool(R.drawable.close, "Delete item", followsText = true) {
                                items = items.filterIndexed { i, _ -> i != index }
                            }
                        }
                    }
                    TextButton(onClick = { items = items + BaseListItem("", false) }) {
                        Text("Add item")
                    }
                    error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                    TextButton(onClick = { save() }, enabled = !busy) { Text("Done") }
                }
            }
        else -> Unit
    }
}

@Composable
internal fun Modifier.commitOutsideCell(editor: CellEditor?): Modifier {
    if (editor?.isInline != true) return this
    var origin by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    return onGloballyPositioned { origin = it.positionInRoot() }
        .pointerInput(editor) {
            awaitEachGesture {
                val down =
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                if (editor.bounds?.contains(down.position + origin) == false) {
                    var dragged = false
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val p = event.changes.first()
                        if (
                            (p.position - down.position).getDistance() > viewConfiguration.touchSlop
                        )
                            dragged = true
                        if (!p.pressed && !dragged) {
                            p.consume()
                            editor.save()
                        }
                    } while (p.pressed)
                }
            }
        }
}
