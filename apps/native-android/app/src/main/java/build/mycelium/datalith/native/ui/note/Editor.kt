package build.mycelium.datalith.native.ui.note

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.EditorStart
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.parity.EditorField
import build.mycelium.datalith.native.parity.EditorLink
import build.mycelium.datalith.native.parity.TapAnchor
import build.mycelium.datalith.native.shell.LocalWindowLayout
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import kotlinx.coroutines.launch

/**
 * Where the keyboard bar finds the editor on screen: the note editor sets it while it is shown.
 * The bar's keys and chips go to it, so their plans land in the widget in the same turn.
 */
class EditorHolder {
    var link by mutableStateOf<EditorLink?>(null)

    /**
     * A keyboard bar key of the session [generation] (`KeyboardBarView.generation`). With no
     * widget on screen for it, the key still reaches the session (✓ leaves editing); a plan then
     * has nowhere to go and is dropped.
     */
    fun command(app: DatalithApp, generation: ULong, id: CommandId) {
        val shown = link?.takeIf { it.session.generation() == generation }
        if (shown != null) shown.command(id)
        else app.core.editor()?.takeIf { it.generation() == generation }?.command(id)
    }

    /** A suggestion chip of the session [generation]: `[[target]]` at the caret. */
    fun accept(generation: ULong, target: String) {
        link?.takeIf { it.session.generation() == generation }?.accept(target)
    }
}

/**
 * A note in editing (architecture §2.7): the caption, then the raw source in the code font.
 *
 * The widget loads its text once per generation, from the session the core holds for it (its live
 * text, so a widget composed again never starts over from a stale copy), and reports every change
 * back. It starts with the caret where the core put it (a double tap) and, when [anchor] knows where
 * that tap was, keeps the tapped line where it was on screen; leaving it goes back to where reading
 * was. The keyboard's rise and fall are the core's to know: the keyboard bar shows while it is up.
 */
@Composable
fun NoteEditor(
    start: EditorStart,
    holder: EditorHolder,
    scroll: ScrollState,
    anchor: TapAnchor,
    caption: @Composable () -> Unit,
) {
    val app = LocalContext.current.applicationContext as DatalithApp
    // The session of this generation; a newer one means the next DocumentView is on its way.
    val session =
        remember(start.generation) {
            app.core.editor()?.takeIf { it.generation() == start.generation }
        } ?: return
    val link =
        remember(session) {
            val text = session.text()
            val selection = session.selection()
            val anchorAt = selection.start.toInt().coerceIn(0, text.length)
            val end = selection.end.toInt().coerceIn(0, text.length)
            EditorLink(session, TextFieldState(text, TextRange(anchorAt, end)))
        }
    DisposableEffect(link) {
        holder.link = link
        app.editor = link
        onDispose {
            // The last input reaches the session before the widget goes (an activity recreated).
            link.report()
            if (holder.link === link) holder.link = null
            if (app.editor === link) app.editor = null
        }
    }
    // Every change of the widget, in the frame after it happens: text, selection, composition.
    // An action dispatched before that frame reports it first (DatalithApp.dispatch).
    LaunchedEffect(link) {
        snapshotFlow { Triple(link.state.text, link.state.selection, link.state.composition) }
            .collect { link.report() }
    }
    val density = LocalDensity.current
    val ime = WindowInsets.ime.getBottom(density) > 0
    // The first report waits for the keyboard a focusing start raises; later ones are each change.
    val firstReport = remember(link) { booleanArrayOf(true) }
    LaunchedEffect(link, ime) {
        val first = firstReport[0]
        firstReport[0] = false
        if (ime || !(first && start.focus)) session.keyboardChanged(ime)
    }
    val scheme = colors
    val scope = rememberCoroutineScope()
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    var editorWindowY by remember { mutableFloatStateOf(0f) }
    var caretAligned by remember { mutableStateOf(false) }
    val readingOffset = remember { scroll.value }
    val wide = LocalWindowLayout.current.width == WindowWidthSizeClass.Expanded
    // The syntax tint, painted from the field's own layout (EditorTint.kt).
    val tint by rememberTint(link)
    var layout by remember(link) { mutableStateOf<(() -> TextLayoutResult?)?>(null) }
    val window = LocalWindowInfo.current
    val fontSize = 15.sp
    val boldStroke = with(density) { fontSize.toPx() } / 24f
    Column(
        Modifier.fillMaxSize().verticalScroll(scroll),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Column(Modifier.widthIn(max = if (wide) 720.dp else 680.dp).fillMaxWidth()) {
            caption()
            // A text size changed while editing lays the field out again (its state is the link's).
            key(density.fontScale) {
                EditorField(
                    link,
                    Modifier.fillMaxWidth()
                        .padding(horizontal = 16.dp)
                        .heightIn(min = 100.dp)
                        .focusRequester(focus)
                        .onGloballyPositioned { editorWindowY = it.positionInWindow().y }
                        .semantics { contentDescription = start.label }
                        .drawWithContent {
                            drawContent()
                            val result = layout?.invoke() ?: return@drawWithContent
                            // The lines on screen, and a screen's height around them for a scroll.
                            val screen = window.containerSize.height.toFloat()
                            drawTinted(
                                result,
                                tint,
                                scheme,
                                boldStroke,
                                -editorWindowY - screen,
                                -editorWindowY + 2 * screen,
                            )
                        },
                    TextStyle(
                        // Drawn by the tint, in its colours.
                        color = Color.Transparent,
                        fontFamily = fonts.code,
                        fontSize = fontSize,
                        lineHeight = 23.sp,
                    ),
                    SolidColor(scheme.accent),
                ) { result ->
                    layout = result
                    val targetY = anchor.windowY
                    val laid = result()
                    if (!caretAligned && targetY != null && laid != null) {
                        caretAligned = true
                        val caret =
                            laid.getCursorRect(
                                link.state.selection.end.coerceIn(0, laid.layoutInput.text.length)
                            )
                        scope.launch {
                            withFrameNanos {}
                            scroll.scrollTo(
                                (scroll.value + editorWindowY + caret.top - targetY)
                                    .toInt()
                                    .coerceAtLeast(0)
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.height(64.dp))
        }
    }
    // The field laid out again for a new text size keeps the focus it had, keyboard up.
    val fontScale = density.fontScale
    val firstScale = remember(link) { fontScale }
    LaunchedEffect(link, fontScale) {
        if (fontScale != firstScale && ime) focus.requestFocus()
    }
    LaunchedEffect(link) {
        if (start.focus) {
            focus.requestFocus()
            keyboard?.show()
        }
    }
    DisposableEffect(Unit) {
        onDispose {
            anchor.windowY = null
            scope.launch { scroll.scrollTo(readingOffset) }
        }
    }
}
