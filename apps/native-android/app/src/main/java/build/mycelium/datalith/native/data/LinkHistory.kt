package build.mycelium.datalith.native.data

import org.json.JSONArray
import org.json.JSONObject

data class ListPosition(val index: Int, val offset: Int)

data class CameraPosition(val x: Float, val y: Float, val zoom: Float, val fitted: Boolean)

data class ViewPosition(
    val scroll: Int = 0,
    val lists: Map<String, ListPosition> = emptyMap(),
    val page: Int = 0,
    val camera: CameraPosition? = null,
)

data class HistoryEntry(
    val path: String,
    val view: String? = null,
    val position: ViewPosition = ViewPosition(),
) {
    internal fun json() =
        JSONObject().apply {
            put("path", path)
            put("view", view)
            put("scroll", position.scroll)
            put("page", position.page)
            put(
                "lists",
                JSONObject().apply {
                    for ((key, anchor) in position.lists) {
                        put(key, JSONArray().put(anchor.index).put(anchor.offset))
                    }
                },
            )
            position.camera?.let {
                put(
                    "camera",
                    JSONObject()
                        .put("x", it.x.toDouble())
                        .put("y", it.y.toDouble())
                        .put("zoom", it.zoom.toDouble())
                        .put("fitted", it.fitted),
                )
            }
        }

    companion object {
        internal fun fromJson(json: JSONObject): HistoryEntry {
            val lists = json.getJSONObject("lists")
            val positions =
                lists.keys().asSequence().associateWith { key ->
                    val pair = lists.getJSONArray(key)
                    ListPosition(pair.getInt(0), pair.getInt(1))
                }
            val camera =
                json.optJSONObject("camera")?.let {
                    CameraPosition(
                        it.getDouble("x").toFloat(),
                        it.getDouble("y").toFloat(),
                        it.getDouble("zoom").toFloat(),
                        it.getBoolean("fitted"),
                    )
                }
            return HistoryEntry(
                json.getString("path"),
                if (json.isNull("view")) null else json.getString("view"),
                ViewPosition(json.getInt("scroll"), positions, json.getInt("page"), camera),
            )
        }
    }
}

enum class Navigation {
    /** Shown again on reopening the vault: the trail kept across launches comes back (§11 #2). */
    Restore,
    /** Opened from the sidebar or search: a new trail, ← → cleared (§11 #1). */
    Browse,
    Link,
    Back,
    Forward,
}

data class LinkHistory(
    val back: List<HistoryEntry> = emptyList(),
    val forward: List<HistoryEntry> = emptyList(),
) {
    fun navigate(kind: Navigation, current: HistoryEntry?): LinkHistory {
        fun List<HistoryEntry>.push() =
            if (current == null) this else (this + current).takeLast(LIMIT)
        return when (kind) {
            Navigation.Restore -> this
            Navigation.Browse -> LinkHistory()
            Navigation.Link -> LinkHistory(back.push(), emptyList())
            Navigation.Back -> LinkHistory(back.dropLast(1), forward.push())
            Navigation.Forward -> LinkHistory(back.push(), forward.dropLast(1))
        }
    }

    fun mapPaths(map: (String) -> String?): LinkHistory {
        fun List<HistoryEntry>.rewrite() = mapNotNull { entry ->
            map(entry.path)?.let { entry.copy(path = it) }
        }
        return LinkHistory(back.rewrite(), forward.rewrite())
    }

    fun encode(): String {
        fun entries(stack: List<HistoryEntry>) =
            JSONArray().apply { stack.takeLast(LIMIT).forEach { put(it.json()) } }
        return JSONObject().put("back", entries(back)).put("forward", entries(forward)).toString()
    }

    companion object {
        const val LIMIT = 50

        fun decode(raw: String?): LinkHistory {
            if (raw == null) return LinkHistory()
            val json = JSONObject(raw)
            fun entries(key: String) = buildList {
                val stack = json.getJSONArray(key)
                for (i in maxOf(0, stack.length() - LIMIT) until stack.length()) {
                    add(HistoryEntry.fromJson(stack.getJSONObject(i)))
                }
            }
            return LinkHistory(entries("back"), entries("forward"))
        }
    }
}
