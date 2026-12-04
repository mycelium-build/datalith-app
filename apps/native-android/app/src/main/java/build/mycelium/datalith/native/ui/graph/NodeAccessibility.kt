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
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.GraphFrame
import build.mycelium.datalith.core.GraphModel
import kotlin.math.ceil
import kotlin.math.floor
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate

/** A virtual descendant per node, including nodes whose circles overlap another node. */
private class NodeMap(context: Context, val model: GraphModel, val frame: () -> GraphFrame) :
    View(context) {
    var dispatch: (Action) -> Unit = {}

    private fun bounds(i: Int): Rect {
        val current = frame()
        if (2 * i + 1 >= current.centers.size) return Rect()
        val p = current.center(i)
        val r = maxOf(8f, current.radii[i])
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
                model.nodes.indices
                    .filter { bounds(it).contains(x.toInt(), y.toInt()) }
                    .minByOrNull {
                        val rect = bounds(it)
                        val dx = rect.exactCenterX() - x
                        val dy = rect.exactCenterY() - y
                        dx * dx + dy * dy
                    } ?: INVALID_ID

            override fun getVisibleVirtualViews(ids: MutableList<Int>) {
                val viewport = Rect(0, 0, width, height)
                model.nodes.indices
                    .map { it to bounds(it) }
                    .filter { Rect.intersects(it.second, viewport) }
                    .sortedWith(compareBy({ it.second.centerY() }, { it.second.centerX() }))
                    .mapTo(ids) { it.first }
            }

            override fun onPopulateNodeForVirtualView(id: Int, info: AccessibilityNodeInfoCompat) {
                val node = model.nodes[id]
                info.contentDescription = node.description
                info.className = "android.widget.Button"
                info.isClickable = true
                info.isSelected = frame().selected?.toInt() == id
                info.setBoundsInParent(bounds(id))
                info.addAction(
                    AccessibilityNodeInfoCompat.AccessibilityActionCompat(
                        AccessibilityNodeInfoCompat.ACTION_CLICK,
                        model.labels.open,
                    )
                )
                info.addAction(
                    AccessibilityNodeInfoCompat.AccessibilityActionCompat(
                        R.id.find_neighbors,
                        model.labels.neighbours,
                    )
                )
            }

            override fun onPerformActionForVirtualView(
                id: Int,
                action: Int,
                args: Bundle?,
            ): Boolean {
                val node = model.nodes.getOrNull(id) ?: return false
                when (action) {
                    AccessibilityNodeInfoCompat.ACTION_CLICK -> {
                        sendEventForVirtualView(id, AccessibilityEvent.TYPE_VIEW_CLICKED)
                        dispatch(Action.BaseRowOpened(node.path))
                    }
                    R.id.find_neighbors -> dispatch(Action.GraphNeighboursShown(node.path))
                    else -> return false
                }
                return true
            }
        }

    init {
        contentDescription = model.labels.canvas
        tag = "graph.canvas"
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        ViewCompat.setAccessibilityDelegate(this, helper)
    }

    override fun dispatchHoverEvent(event: MotionEvent) =
        helper.dispatchHoverEvent(event) || super.dispatchHoverEvent(event)
}

/** The nodes for TalkBack: open on a double tap, and Find neighbors in the actions menu. */
@Composable
internal fun GraphNodeTargets(
    model: GraphModel,
    frame: () -> GraphFrame,
    dispatch: (Action) -> Unit,
) {
    key(model) {
        var view by remember { mutableStateOf<NodeMap?>(null) }
        AndroidView(
            factory = { NodeMap(it, model, frame).also { target -> view = target } },
            modifier = Modifier.fillMaxSize(),
            update = { it.dispatch = dispatch },
        )
        LaunchedEffect(view) {
            val target = view ?: return@LaunchedEffect
            val accessibility = target.context.getSystemService(AccessibilityManager::class.java)
            snapshotFlow { frame() }
                .conflate()
                .collect {
                    if (accessibility.isEnabled) target.helper.invalidateRoot()
                    delay(120)
                }
        }
    }
}
