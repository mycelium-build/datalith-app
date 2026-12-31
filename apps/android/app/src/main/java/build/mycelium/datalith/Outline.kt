package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import build.mycelium.datalith.core.headingAnchor

data class Heading(val index: Int, val depth: Int, val title: String)

fun Page.headings(): List<Heading> = buildList {
    add(Heading(0, 0, entry.title))
    val headings = note?.headings.orEmpty()
    val root = headings.minOfOrNull { it.level } ?: return@buildList
    val indices = note?.paragraphs.orEmpty().mapIndexedNotNull { i, p -> if (p.heading > 0u) i + 1 else null }
    headings.zip(indices).forEach { (h, index) ->
        add(Heading(index, (h.level - root).toInt() + 1, h.text))
    }
}

fun Page.anchorIndex(title: String): Int? {
    val outline = headings().drop(1)
    val index = headingAnchor(outline.map { it.title }, title) ?: return null
    return outline[index.toInt()].index
}

@Composable
fun Outline(page: Page, scroll: LazyListState, toolbar: Int, jump: (Int) -> Unit) {
    val headings = remember(page) { page.headings() }
    val active by remember(page, toolbar) {
        derivedStateOf {
            val first = scroll.layoutInfo.visibleItemsInfo.lastOrNull { it.offset <= toolbar }?.index
            headings.indexOfLast { it.index <= (first ?: scroll.firstVisibleItemIndex) }
        }
    }
    val list = rememberLazyListState()
    LaunchedEffect(active) {
        val layout = list.layoutInfo
        val end = layout.viewportEndOffset - layout.afterContentPadding
        if (layout.visibleItemsInfo.none { it.index == active && it.offset >= 0 && it.offset + it.size <= end }) {
            list.scrollToItem(active)
        }
    }
    Column(Modifier.fillMaxSize().listInsets().padding(horizontal = Tokens.fib8)) {
        PanelTitle("Outline")
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = listBottom())) {
            itemsIndexed(headings) { i, heading ->
                val selected = i == active
                Box(
                    Modifier.fillMaxWidth().heightIn(min = Tokens.rowAndroid)
                        .background(if (selected) colors.selection else Color.Transparent)
                        .semantics { this.selected = selected }
                        .clickable { jump(heading.index) }
                        .padding(start = Tokens.fib13 + Tokens.fib21 * heading.depth, end = Tokens.fib8),
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Text(heading.title, color = if (selected) colors.textSelected else colors.text)
                }
            }
        }
    }
}
