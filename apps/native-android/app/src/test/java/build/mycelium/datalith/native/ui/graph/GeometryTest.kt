package build.mycelium.datalith.native.ui.graph

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.*
import org.junit.Test
import uniffi.datalith_android_ffi.GraphPoint

class GeometryTest {
    @Test
    fun hitTestingUsesPaintOrderAndLeavesBlankSpaceToTheShell() {
        val points = listOf(GraphPoint(0f, 0f), GraphPoint(7f, 0f), GraphPoint(7f, 0f))
        val radii = floatArrayOf(5f, 2f, 2f)
        assertEquals(0, hitNode(points, Offset(4.5f, 0f), radii::get))
        assertEquals(2, hitNode(points, Offset(7f, 0f), radii::get))
        assertEquals(0, hitNode(points, Offset(-5f, 0f), radii::get))
        assertNull(hitNode(points, Offset(-5.1f, 0f), radii::get))
    }

    @Test
    fun thinningKeepsPriorityAndNeverOverlapsInADenseViewport() {
        val labels =
            List(120) { i ->
                val x = (i % 12) * 9f
                val y = (i / 12) * 8f
                Rect(x, y, x + 24f, y + 15f)
            }
        val viewport = Rect(0f, 0f, 90f, 60f)
        val pressed = 14
        val order = listOf(pressed) + labels.indices.filter { it != pressed }
        val visible = mutableListOf<Int>()
        thinLabels(order, viewport, labels::get) { i, _ -> visible.add(i) }
        assertEquals(pressed, visible.first())
        assertTrue(visible.size > 1)
        for ((n, i) in visible.withIndex()) {
            assertTrue(viewport.overlaps(labels[i]))
            assertFalse(visible.drop(n + 1).any { labels[i].overlaps(labels[it]) })
        }
    }

    @Test
    fun pinchKeepsTheWorldPointUnderTheMovingCentroid() {
        val viewport = Offset(360f, 520f)
        val camera = GraphCamera(Offset(20f, -70f), 1.4f)
        val previous = Offset(30f, 66f)
        val current = Offset(41f, 83f)
        val world = camera.world(previous, viewport)
        val next = camera.transform(previous, current, 2f, viewport)
        assertEquals(2.8f, next.zoom, .001f)
        assertEquals(0f, (next.screen(world, viewport) - current).getDistance(), .001f)
    }

    @Test
    fun fitIncludesNodeRadiiAndGutters() {
        val points = listOf(GraphPoint(-300f, -30f), GraphPoint(400f, 50f))
        val radii = floatArrayOf(5f, 14f)
        val viewport = Offset(400f, 600f)
        val camera = fitCamera(points, radii, viewport)
        val left = camera.screen(points.first().offset(), viewport).x - radii[0] * camera.zoom
        val right = camera.screen(points.last().offset(), viewport).x + radii[1] * camera.zoom
        assertEquals(32f, left, .001f)
        assertEquals(viewport.x - 32f, right, .001f)
    }
}
