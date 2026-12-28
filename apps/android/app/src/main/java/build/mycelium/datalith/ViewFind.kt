@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.focus.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.*
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.roundToInt
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.layout.layout
import androidx.compose.animation.core.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color

val searchKeyboard = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Search)

class TextMatches(query: String) {
    private val pattern = query.takeIf { it.isNotEmpty() }?.let { Regex(Regex.escape(it), RegexOption.IGNORE_CASE) }
    private var index by mutableIntStateOf(0)
    fun find(text: CharSequence) = pattern?.findAll(text)?.map { it.range }?.toList().orEmpty()
    fun position(matches: List<IntRange>) = index.coerceAtMost(matches.lastIndex)
    fun current(matches: List<IntRange>) = matches.getOrNull(position(matches))
    fun selectAfter(text: String, cursor: Int) {
        index = find(text).indexOfFirst { it.first >= cursor }.coerceAtLeast(0)
    }
    fun step(matches: List<IntRange>, delta: Int) {
        if (matches.isNotEmpty()) index = (position(matches) + delta).mod(matches.size)
    }
}

data class Match(val item: Int, val range: IntRange, val group: Pair<Int, Int> = 0 to 0)
val LocalGroup = compositionLocalOf { 0 to 0 }
val LocalFind = staticCompositionLocalOf<ViewFind> { error("View missing") }
val LocalItem = compositionLocalOf { -1 }

class ViewFind(val page: Page?) {
    var pull by mutableStateOf<Float?>(null)
    private var childBusy = false
    val canPull get() = !childBusy

    fun startGesture() { childBusy = false }

    fun insideColumn() { childBusy = true }

    fun release(elapsed: Long, distance: Float, writer: BaseWriter) {
        if (pull != null && elapsed >= 200 && distance > 110f) writer.finishCell { visible = true }
    }
    var supportsPull by mutableStateOf(true)
    var visible by mutableStateOf(false)
    var query by mutableStateOf("")
    var index by mutableIntStateOf(0)
    val opacity = Animatable(0f)
    var flash by mutableStateOf<Passage?>(null)
    val terms get() = flash?.excerpt ?: query
    private fun results(note: NoteLayout, title: String): List<Match> = buildList {
        val regex = TextMatches(terms)
        fun collect(text: String, item: Int, group: Pair<Int, Int> = 0 to 0) {
            regex.find(text).forEach { add(Match(item, it, group)) }
        }
        collect(title, 0)
        note.properties.forEachIndexed { index, field ->
            collect(field.name, 0, index + 1 to 0)
            field.items.forEachIndexed { part, value -> collect(value.value, 0, index + 1 to part + 1) }
        }
        note.paragraphs.forEachIndexed { i, p ->
            collect(p.runs.joinToString("") { it.value }, i + 1)
            p.table.forEachIndexed { row, cells ->
                cells.forEachIndexed { col, cell -> collect(cell.joinToString("") { it.value }, i + 1, row to col) }
            }
        }
    }

    val matches by derivedStateOf {
        val note = page?.note
        if (note == null || terms.isEmpty()) return@derivedStateOf emptyList()
        results(note, page.entry.displayTitle)
    }
    val current get() = matches.getOrNull(index)

    fun close() { visible = false; query = ""; index = 0 }
    fun step(by: Int) { if (matches.isNotEmpty()) index = (index + by).mod(matches.size) }
}

@Composable
fun Modifier.pullForFind(find: ViewFind, scroll: LazyListState): Modifier {
    if (!find.supportsPull || find.page == null || find.page.entry.icon == "image" || find.visible) return this
    val writer = LocalFiles.current.bases
    return pointerInput(find, scroll) {
        awaitEachGesture {
            val down = awaitFirstDown(false, PointerEventPass.Initial)
            find.startGesture()
            if (scroll.layoutInfo.orientation == Orientation.Vertical &&
                (scroll.canScrollBackward || scroll.isScrollInProgress)) return@awaitEachGesture
            trackPull(find, down, writer)
        }
    }
}

private suspend fun AwaitPointerEventScope.trackPull(find: ViewFind, down: PointerInputChange, writer: BaseWriter) {
    try {
        while (true) {
            val point = awaitPointerEvent(PointerEventPass.Initial).changes.singleOrNull() ?: break
            if (!find.canPull || point.isConsumed) break
            val delta = point.position - down.position
            if (abs(delta.x) > 32.dp.toPx() || delta.y < -viewConfiguration.touchSlop) break
            val elapsed = point.uptimeMillis - down.uptimeMillis
            if (delta.y > 24.dp.toPx() && delta.y > elapsed * 1.1.dp.toPx()) break
            if (!point.pressed) {
                find.release(elapsed, delta.y / density, writer)
                break
            }
            if (delta.y < viewConfiguration.touchSlop && find.pull == null) continue
            find.pull = 1f - exp(-delta.y.coerceAtLeast(0f) / 90.dp.toPx())
            point.consume()
        }
    } finally {
        find.pull = null
    }
}

@Composable
fun FindField(find: ViewFind) {
    val reveal by animateFloatAsState(find.pull ?: if (find.visible) 1f else 0f,
        animationSpec = if (find.pull == null) MaterialTheme.motionScheme.fastSpatialSpec() else snap())
    if (reveal == 0f && !find.visible) return
    Box(Modifier.clipToBounds().layout { measurable, constraints ->
        val field = measurable.measure(constraints)
        val height = (field.height * reveal.coerceIn(0f, 1f)).roundToInt()
        layout(field.width, height) { field.placeRelative(0, height - field.height) }
    }) {
        FindInput(find)
    }
}

@Composable
private fun FindInput(find: ViewFind) {
    val focus = remember { FocusRequester() }
    BackHandler(enabled = find.visible) { find.close() }
    Row(Modifier.fillMaxWidth().padding(horizontal = Tokens.fib8)
        .background(colors.surfaceControl, androidx.compose.foundation.shape.CircleShape),
        verticalAlignment = Alignment.CenterVertically) {
        TextField(find.query, { find.query = it; find.index = 0 }, Modifier.weight(1f).focusRequester(focus),
            keyboardOptions = searchKeyboard, keyboardActions = KeyboardActions(onSearch = { find.step(1) }),
            enabled = find.visible, singleLine = true, colors = findColors(), shape = androidx.compose.foundation.shape.CircleShape,
            leadingIcon = { PixelIcon("search", small = true) }, placeholder = { Text("Find") })
        if (find.page?.note != null) {
            Text(if (find.current == null) "0/0" else "${find.index + 1}/${find.matches.size}", style = styles.caption)
            IconButton({ find.step(-1) }, enabled = find.matches.isNotEmpty()) { PixelIcon("chevron-up", "Previous") }
            IconButton({ find.step(1) }, enabled = find.matches.isNotEmpty()) { PixelIcon("chevron-down", "Next") }
        }
        IconButton(find::close) { PixelIcon("close", "Close find") }
    }
    LaunchedEffect(find.visible) { if (find.visible) focus.requestFocus() }
}

@Composable
fun HighlightPassage(tab: Tab, find: ViewFind) {
    val insetPx = with(LocalDensity.current) { 90.dp.roundToPx() }
    LaunchedEffect(tab.passage, find) {
        val passage = tab.passage ?: return@LaunchedEffect
        if (passage.path != find.page?.entry?.path) return@LaunchedEffect
        find.close()
        find.flash = passage
        val paragraphs = find.page.note?.paragraphs.orEmpty()
        val exact = paragraphs.indexOfFirst { p ->
            passage.snippet.isNotBlank() && p.runs.joinToString("") { it.value }.contains(passage.snippet, true)
        }
        val index = find.matches.indexOfFirst { it.item == exact + 1 }
        find.index = index.coerceAtLeast(0)
        find.opacity.snapTo(.25f)
        if (find.page.note != null) {
            withFrameNanos { }
            val inset = (tab.scroll.layoutInfo.viewportSize.height * .35f).toInt()
            tab.scroll.scrollToItem(find.current?.item ?: 0, if (find.current == null) 0 else -inset)
        }
        find.opacity.animateTo(0f, tween(durationMillis = 688, delayMillis = 562, easing = LinearOutSlowInEasing))
        find.flash = null
        tab.passage = null
    }
    LaunchedEffect(find.current, find.visible) {
        val match = find.current ?: return@LaunchedEffect
        if (!find.visible) return@LaunchedEffect
        val layout = tab.scroll.layoutInfo
        val row = layout.visibleItemsInfo.firstOrNull { it.index == match.item }
        if (row == null || row.offset < 0 || row.offset > layout.viewportEndOffset - insetPx) {
            tab.scroll.scrollToItem(match.item, -insetPx)
        }
    }
}

@Composable
fun Modifier.passageTint(find: ViewFind): Modifier {
    val accent = colors.accent
    return drawBehind { drawRect(accent.copy(alpha = find.opacity.value)) }
}

@Composable
fun highlighted(text: AnnotatedString): AnnotatedString {
    val find = LocalFind.current
    val item = LocalItem.current
    val current = find.current
    val group = LocalGroup.current
    if (find.terms.isEmpty() || find.flash != null) return text
    val palette = colors
    return remember(text, find.terms, current, item, group, palette) {
        buildAnnotatedString {
            append(text)
            Regex(Regex.escape(find.terms), RegexOption.IGNORE_CASE).findAll(text).forEach { match ->
                val selected = current == Match(item, match.range, group)
                val style = if (selected) SpanStyle(color = Color(0xff131313),
                    background = if (palette.dark) Color(0xffffd60a) else Color(0xffffc600))
                else SpanStyle(background = palette.highlight)
                addStyle(style, match.range.first, match.range.last + 1)
            }
        }
    }
}
