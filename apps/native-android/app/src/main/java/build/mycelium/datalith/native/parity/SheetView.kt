package build.mycelium.datalith.native.parity

import androidx.compose.foundation.ExperimentalFoundationApi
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
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.AdaptiveSheet
import build.mycelium.datalith.native.shell.Glyph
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
