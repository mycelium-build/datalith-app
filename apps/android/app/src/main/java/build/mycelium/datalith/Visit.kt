package build.mycelium.datalith

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.runtime.*
import androidx.compose.ui.text.TextLayoutResult
import build.mycelium.datalith.core.Entry
import kotlin.math.roundToInt

internal data class Visit(val entry: Entry, val page: Page)

internal class Page {
    val tasks = TaskOptions()
    val list = LazyListState()
    val image = ScrollState(0)
    var baseView by mutableStateOf<String?>(null)
    private val views = mutableMapOf<String, BasePosition>()
    fun base(name: String) = views.getOrPut(name) { BasePosition() }
    val lines = mutableStateMapOf<Int, TextLayoutResult>()
    var anchor: LineAnchor? = null
}

internal class BasePosition {
    val list = LazyListState()
    val horizontal = ScrollState(0)
    val cards = LazyGridState()
    var landing: String? = null
    val board = LazyListState()
    val columns = mutableMapOf<String, LazyListState>()
}

internal data class LineAnchor(val item: Int, val start: Int, val inset: Int, val width: Int)
internal val LocalPage = compositionLocalOf<Page?> { null }
internal val LocalRow = compositionLocalOf { -1 }

// LazyListState preserves the block. When text wraps differently, also
// preserve the first character of its visible line and the partial line inset.
@Composable
internal fun RememberLine(page: Page, padding: Int) {
    val list = page.list
    val width by remember(list) { derivedStateOf { list.layoutInfo.viewportSize.width } }
    LaunchedEffect(page, width, padding) {
        if (width <= 0) return@LaunchedEffect
        val saved = page.anchor
        if (saved != null && saved.width != width && !list.isScrollInProgress) {
            list.scrollToItem(saved.item)
            withFrameNanos {}
            page.lines[saved.item]?.let { layout ->
                val line = layout.getLineForOffset(saved.start.coerceAtMost(layout.layoutInput.text.length))
                list.scrollToItem(saved.item, layout.getLineTop(line).roundToInt() + padding + saved.inset)
            }
        }
        snapshotFlow {
            val item = list.firstVisibleItemIndex
            val offset = list.firstVisibleItemScrollOffset - padding
            page.lines[item]?.let { layout ->
                val line = layout.getLineForVerticalPosition(offset.toFloat())
                LineAnchor(item, layout.getLineStart(line), offset - layout.getLineTop(line).roundToInt(), width)
            }
        }.collect {
            if (list.layoutInfo.viewportSize.width != width) return@collect
            if (it != null || list.firstVisibleItemIndex != page.anchor?.item) page.anchor = it
        }
    }
}
