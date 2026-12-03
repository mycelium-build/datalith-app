package build.mycelium.datalith.native.workspace

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.native.ui.graph.CameraState
import build.mycelium.datalith.native.ui.graph.GraphCamera
import org.json.JSONArray
import org.json.JSONObject

data class ListPosition(val index: Int, val offset: Int)

data class CameraPosition(val x: Float, val y: Float, val zoom: Float, val fitted: Boolean)

/**
 * Where a visit was left: the note's scroll, the anchors of its lists, a kanban page, a graph
 * camera, and a Base's view. The core keeps it with the visit and in ← → as an opaque string
 * (`ViewPosition.encoded`, architecture §11 decision 3) and hands it back in `DocumentView.restore`.
 */
data class Place(
    val scroll: Int = 0,
    val lists: Map<String, ListPosition> = emptyMap(),
    val page: Int = 0,
    val camera: CameraPosition? = null,
    val view: String? = null,
) {
    fun encode(): String =
        JSONObject()
            .apply {
                put("scroll", scroll)
                put("page", page)
                view?.let { put("view", it) }
                put(
                    "lists",
                    JSONObject().apply {
                        for ((key, anchor) in lists) {
                            put(key, JSONArray().put(anchor.index).put(anchor.offset))
                        }
                    },
                )
                camera?.let {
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
            .toString()

    companion object {
        /** A place this shell encoded; anything else (another build's, damaged) is the top. */
        fun decode(encoded: String?): Place =
            encoded
                ?.let { runCatching { JSONObject(it) }.getOrNull() }
                ?.let { json ->
                    runCatching {
                            val lists = json.optJSONObject("lists") ?: JSONObject()
                            val camera = json.optJSONObject("camera")
                            Place(
                                json.optInt("scroll"),
                                lists.keys().asSequence().associateWith { key ->
                                    val pair = lists.getJSONArray(key)
                                    ListPosition(pair.getInt(0), pair.getInt(1))
                                },
                                json.optInt("page"),
                                camera?.let {
                                    CameraPosition(
                                        it.getDouble("x").toFloat(),
                                        it.getDouble("y").toFloat(),
                                        it.getDouble("zoom").toFloat(),
                                        it.getBoolean("fitted"),
                                    )
                                },
                                json.optString("view").takeIf { json.has("view") },
                            )
                        }
                        .getOrNull()
                } ?: Place()
    }
}

/**
 * A note's restored scroll, held until the reader is touched. Its images load after the text, so
 * the first layouts are shorter than the one the place was taken in: the scroll would stop short
 * at their end, and the note show lower than it was left (S2 review, 88 px). The reader keeps the
 * scroll at [target] as the content grows; the first touch hands it to the user.
 */
class ScrollHold(target: Int) {
    var target by mutableStateOf(target.takeIf { it > 0 })
}

/** Live controls for one visit, started where it was left. */
class DocumentViewport(private val initial: Place = Place()) {
    val scroll by lazy { ScrollState(initial.scroll) }
    val hold = ScrollHold(initial.scroll)
    private val activeLists = mutableMapOf<String, LazyListState>()
    var page = initial.page
    internal val camera =
        initial.camera?.let { CameraState(GraphCamera(Offset(it.x, it.y), it.zoom), it.fitted) }
            ?: CameraState()

    fun list(key: String): LazyListState =
        activeLists.getOrPut(key) {
            val anchor = initial.lists[key]
            LazyListState(anchor?.index ?: 0, anchor?.offset ?: 0)
        }

    /** Where the view is now, with the Base [view] shown, if any. */
    fun snapshot(view: String? = null) =
        Place(
            hold.target ?: scroll.value,
            initial.lists +
                activeLists.mapValues { (_, list) ->
                    ListPosition(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
                },
            page,
            camera.value?.let { CameraPosition(it.center.x, it.center.y, it.zoom, camera.fitted) },
            view,
        )
}
