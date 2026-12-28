package build.mycelium.datalith

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import build.mycelium.datalith.core.Entry

enum class Visit { Open, NewTab, Back, Forward }

class Tab {
    val id = java.util.UUID.randomUUID().toString()
    var passage by mutableStateOf<Passage?>(null)
    var readingOffset by mutableStateOf<Int?>(null)
    var anchor by mutableStateOf<Pair<String, String>?>(null)
    private data class Place(val entry: Entry, val index: Int, val offset: Int, val view: String?, val options: BaseOptions?)
    val baseView = mutableStateOf<String?>(null)
    private var options: BaseOptions? = null

    fun baseOptions(name: String?, source: String): BaseOptions {
        val current = options
        if (current != null && current.name == name && current.source == source) return current
        return BaseOptions(name, source).also { options = it }
    }
    private val past = mutableStateListOf<Place>()
    private val future = mutableStateListOf<Place>()
    val back get() = past.lastOrNull()?.entry
    val forward get() = future.lastOrNull()?.entry
    var page by mutableStateOf<Page?>(null)
        private set
    var scroll by mutableStateOf(LazyListState())
        private set

    fun updateHistory(resolve: (Entry) -> Entry?) {
        for (stack in listOf(past, future)) {
            val changed = stack.mapNotNull { place -> resolve(place.entry)?.let { place.copy(entry = it) } }
            stack.clear()
            stack.addAll(changed)
        }
    }

    fun reload(next: Page?) { page = next }

    fun show(next: Page, action: Visit) {
        val old = page?.let { Place(it.entry, scroll.firstVisibleItemIndex, scroll.firstVisibleItemScrollOffset, baseView.value, options) }
        val restore = when (action) {
            Visit.Back -> past.removeAt(past.lastIndex)
            Visit.Forward -> future.removeAt(future.lastIndex)
            else -> null
        }
        if (old != null) {
            if (action == Visit.Back) future.add(old) else past.add(old)
            if (action == Visit.Open) future.clear()
        }
        scroll = LazyListState(restore?.index ?: 0, restore?.offset ?: 0)
        readingOffset = null
        baseView.value = restore?.view
        options = restore?.options
        page = next
    }
}

class NoteTabs {
    private val tabs = mutableStateListOf(Tab())
    val all: List<Tab> get() = tabs
    var current by mutableStateOf(tabs.first())
        private set

    fun select(tab: Tab) { current = tab }
    fun add() { current = Tab().also { tabs.add(it) } }
    fun close(tab: Tab) {
        val index = tabs.indexOf(tab)
        if (index < 0) return
        tabs.removeAt(index)
        if (tabs.isEmpty()) add()
        else if (current === tab) current = tabs[minOf(index, tabs.lastIndex)]
    }

    fun restore(index: Int, page: Page) {
        if (tabs.size == 1 && current.page == null) tabs.clear()
        val tab = Tab()
        tab.show(page, Visit.Open)
        tabs.add(index.coerceAtMost(tabs.size), tab)
        current = tab
    }

    fun show(page: Page, action: Visit) {
        if (action == Visit.NewTab) add()
        current.show(page, action)
    }
}
