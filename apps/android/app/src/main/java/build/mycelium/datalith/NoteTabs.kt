package build.mycelium.datalith

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import build.mycelium.datalith.core.Entry
import org.json.JSONArray
import org.json.JSONObject

enum class Visit { Open, NewTab, Back, Forward }

class Tab {
    val id = java.util.UUID.randomUUID().toString()
    var passage by mutableStateOf<Passage?>(null)
    var readingOffset by mutableStateOf<Int?>(null)
    var anchor by mutableStateOf<Pair<String, String>?>(null)
    private data class Place(val entry: Entry, val index: Int, val offset: Int, val view: String?, val options: BaseOptions?)
    private val taskFilters = mutableMapOf<String, TaskOptions>()
    fun taskOptions(path: String) = taskFilters.getOrPut(path) { TaskOptions() }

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

    private fun place() = page?.let {
        Place(it.entry, scroll.firstVisibleItemIndex, scroll.firstVisibleItemScrollOffset, baseView.value, options)
    }

    private fun Place.json() = JSONObject().put("path", entry.path).put("item", index)
        .put("offset", offset).put("view", view)

    fun snapshot() = (place()?.json() ?: JSONObject())
        .put("past", JSONArray(past.map { it.json() }))
        .put("future", JSONArray(future.map { it.json() }))

    fun resume(state: JSONObject, files: Map<String, Entry>) {
        fun read(value: JSONObject): Place? {
            val entry = files[value.optString("path")] ?: return null
            return Place(entry, value.optInt("item"), value.optInt("offset"), value.optString("view").ifBlank { null }, null)
        }
        fun history(key: String) = state.getJSONArray(key).let { items ->
            (0 until items.length()).mapNotNull { read(items.getJSONObject(it)) }
        }
        past.addAll(history("past"))
        future.addAll(history("future"))
        val saved = read(state) ?: return
        scroll = LazyListState(saved.index, saved.offset)
        baseView.value = saved.view
        page = Page(saved.entry, pending = true)
    }

    fun updateHistory(resolve: (Entry) -> Entry?) {
        for (stack in listOf(past, future)) {
            val changed = stack.mapNotNull { place -> resolve(place.entry)?.let { place.copy(entry = it) } }
            stack.clear()
            stack.addAll(changed)
        }
    }

    fun reload(next: Page?) { page = next }

    fun show(next: Page, action: Visit) {
        val old = place()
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

    fun snapshot() = JSONObject().put("active", tabs.indexOf(current))
        .put("tabs", JSONArray(tabs.map { it.snapshot() })).toString()

    fun resume(raw: String, files: Map<String, Entry>) {
        val state = JSONObject(raw)
        val items = state.getJSONArray("tabs")
        val saved = (0 until items.length()).mapNotNull { index ->
            val item = items.getJSONObject(index)
            if (item.has("path") && item.getString("path") !in files) null
            else index to Tab().apply { resume(item, files) }
        }
        if (saved.isEmpty()) return
        tabs.clear()
        tabs.addAll(saved.map { it.second })
        current = saved.firstOrNull { it.first == state.optInt("active") }?.second ?: tabs.first()
    }

    fun select(tab: Tab) { current = tab }
    fun add() { current = Tab().also { tabs.add(it) } }
    fun close(tab: Tab) {
        val index = tabs.indexOf(tab)
        if (index < 0) return
        tabs.removeAt(index)
        if (tabs.isEmpty()) add()
        else if (current === tab) current = tabs[minOf(index, tabs.lastIndex)]
    }

    fun restore(index: Int, tab: Tab) {
        if (tabs.size == 1 && current.page == null) tabs.clear()
        tabs.add(index.coerceAtMost(tabs.size), tab)
        current = tab
    }

    fun show(page: Page, action: Visit) {
        if (action == Visit.NewTab) add()
        current.show(page, action)
    }
}
