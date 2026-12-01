package build.mycelium.datalith.native.workspace

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.ui.graph.CameraState
import build.mycelium.datalith.native.ui.graph.GraphCamera

/** Live controls for one visit. History retains only their values. */
class DocumentViewport(private val initial: ViewPosition = ViewPosition()) {
    val scroll by lazy { ScrollState(initial.scroll) }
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

    fun snapshot() =
        ViewPosition(
            scroll.value,
            initial.lists +
                activeLists.mapValues { (_, list) ->
                    ListPosition(list.firstVisibleItemIndex, list.firstVisibleItemScrollOffset)
                },
            page,
            camera.value?.let { CameraPosition(it.center.x, it.center.y, it.zoom, camera.fitted) },
        )
}
