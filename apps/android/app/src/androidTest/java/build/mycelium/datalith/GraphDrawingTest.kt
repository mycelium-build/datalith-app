package build.mycelium.datalith

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.compose.ui.geometry.Offset
import build.mycelium.datalith.core.*
import org.junit.Assert.*
import org.junit.Test

class GraphDrawingTest {
    @Test fun motionBatchesVisibleGeometryAndRestRestoresDetail() {
        val stroke = GraphStroke(1f, null)
        val node = GraphNode("", "", null, false, 1f, null, stroke, 1f, null, stroke)
        val nodes = List(5000) { node }
        val model = GraphModel(nodes, listOf(GraphEdge(0u, 1u, false), GraphEdge(1u, 2u, false)),
            true, stroke, stroke, stroke, stroke, emptyList(), emptyList())
        val points = FloatArray(nodes.size * 2)
        points[0] = -100f
        points[2] = 100f
        points[4] = 120f
        val frame = Picture(points, GraphCamera(1f, 0f, 0f), null, false, emptySet(), emptyList())
        val target = object : Canvas(Bitmap.createBitmap(100, 100, Bitmap.Config.ARGB_8888)) {
            var lines = 0
            var groups = 0
            var circles = 0
            override fun drawLines(pts: FloatArray, offset: Int, count: Int, paint: Paint) {
                lines += count / 4
                super.drawLines(pts, offset, count, paint)
            }
            override fun drawPoints(pts: FloatArray, offset: Int, count: Int, paint: Paint) {
                groups++
                assertEquals(4997, count / 2)
                super.drawPoints(pts, offset, count, paint)
            }
            override fun drawCircle(cx: Float, cy: Float, radius: Float, paint: Paint) {
                circles++
                super.drawCircle(cx, cy, radius, paint)
            }
        }
        fun draw(moving: Boolean) = GraphDrawing(frame.copy(moving = moving), model, Colors(false), target,
            Paint(), 100f, 100f, Lighting(), IntArray(nodes.size), FloatArray(points.size)).draw(Offset.Zero)
        draw(true)
        assertEquals(1, target.lines)
        assertEquals(1, target.groups)
        assertEquals(0, target.circles)
        draw(false)
        assertEquals(4997 * 2, target.circles)
    }
}
