package build.mycelium.datalith.native.ui.graph

import android.content.Context
import android.graphics.Rect
import android.os.Bundle
import android.view.MotionEvent
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.customview.widget.ExploreByTouchHelper
import build.mycelium.datalith.android.R
import kotlin.math.ceil
import kotlin.math.floor
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate

/** A virtual descendant per path, including nodes whose circles overlap another node. */
private class NodeMap(context: Context, val scene: GraphScene) : View(context) {
    var open: (String) -> Unit = {}
    var neighbors: (Int) -> Unit = {}

    private fun bounds(i: Int): Rect {
        val camera = scene.camera.value ?: return Rect()
        val p = camera.screen(scene.point(i), scene.viewport)
        val r = maxOf(8f, scene.radius(i) * camera.zoom)
        val d = resources.displayMetrics.density
        return Rect(
            floor((p.x - r) * d).toInt(),
            floor((p.y - r) * d).toInt(),
            ceil((p.x + r) * d).toInt(),
            ceil((p.y + r) * d).toInt(),
        )
    }

    val helper =
        object : ExploreByTouchHelper(this) {
            override fun getVirtualViewAt(x: Float, y: Float): Int =
                scene.model.nodes.indices
                    .filter { bounds(it).contains(x.toInt(), y.toInt()) }
                    .minByOrNull {
                        val rect = bounds(it)
                        val dx = rect.exactCenterX() - x
                        val dy = rect.exactCenterY() - y
                        dx * dx + dy * dy
                    } ?: INVALID_ID

            override fun getVisibleVirtualViews(ids: MutableList<Int>) {
                val viewport = Rect(0, 0, width, height)
                val visible =
                    scene.model.nodes.indices
                        .map { it to bounds(it) }
                        .filter { Rect.intersects(it.second, viewport) }
                        .sortedWith(compareBy({ it.second.centerY() }, { it.second.centerX() }))
                visible.mapTo(ids) { it.first }
            }

            override fun onPopulateNodeForVirtualView(id: Int, info: AccessibilityNodeInfoCompat) {
                val node = scene.model.nodes[id]
                info.contentDescription =
                    listOfNotNull(node.path.substringAfterLast('/'), node.className)
                        .joinToString(", ")
                info.className = "android.widget.Button"
                info.isClickable = true
                info.setBoundsInParent(bounds(id))
                info.addAction(
                    AccessibilityNodeInfoCompat.AccessibilityActionCompat(
                        AccessibilityNodeInfoCompat.ACTION_CLICK,
                        "Open note",
                    )
                )
                info.addAction(
                    AccessibilityNodeInfoCompat.AccessibilityActionCompat(
                        R.id.find_neighbors,
                        "Find neighbors",
                    )
                )
            }

            override fun onPerformActionForVirtualView(
                id: Int,
                action: Int,
                args: Bundle?,
            ): Boolean {
                val node = scene.model.nodes.getOrNull(id) ?: return false
                when (action) {
                    AccessibilityNodeInfoCompat.ACTION_CLICK -> {
                        sendEventForVirtualView(id, AccessibilityEvent.TYPE_VIEW_CLICKED)
                        open(node.path)
                    }
                    R.id.find_neighbors -> neighbors(id)
                    else -> return false
                }
                return true
            }
        }

    init {
        contentDescription = "Graph, ${scene.model.nodes.size} notes"
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        ViewCompat.setAccessibilityDelegate(this, helper)
    }

    override fun dispatchHoverEvent(event: MotionEvent) =
        helper.dispatchHoverEvent(event) || super.dispatchHoverEvent(event)
}

@Composable
internal fun GraphNodeTargets(scene: GraphScene, open: (String) -> Unit, neighbors: (Int) -> Unit) {
    key(scene) {
        var view by remember { mutableStateOf<NodeMap?>(null) }
        AndroidView(
            factory = { NodeMap(it, scene).also { target -> view = target } },
            modifier = Modifier.fillMaxSize(),
            update = {
                it.open = open
                it.neighbors = neighbors
            },
        )
        LaunchedEffect(view) {
            val target = view ?: return@LaunchedEffect
            val accessibility = target.context.getSystemService(AccessibilityManager::class.java)
            snapshotFlow { Triple(scene.camera.value, scene.positions, scene.pin) }
                .conflate()
                .collect {
                    if (accessibility.isEnabled) target.helper.invalidateRoot()
                    delay(120)
                }
        }
    }
}
