package build.mycelium.datalith

import android.graphics.Bitmap
import androidx.core.graphics.createBitmap
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Matrix
import android.graphics.Paint
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties

@Composable
private fun CaptureDialog(
    title: String, close: () -> Unit, confirm: (() -> Unit)?, content: @Composable ColumnScope.() -> Unit,
) {
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize(), color = colors.surface) {
            Column(Modifier.safeDrawingPadding()) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    IconButton(close) { PixelIcon("close", "Cancel") }
                    Text(title, Modifier.weight(1f), style = styles.uiStrong)
                    ConfirmButton("Attach", enabled = confirm != null) { confirm?.invoke() }
                }
                content()
            }
        }
    }
}

@Composable
fun Drawing(close: () -> Unit, attach: (Bitmap) -> Unit) {
    val strokes = remember { mutableStateListOf<List<Offset>>() }
    var active by remember { mutableStateOf(emptyList<Offset>()) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    val confirm = if (strokes.isEmpty()) null else { { attach(drawBitmap(size, strokes)) } }
    CaptureDialog("Drawing", close, confirm) {
        Canvas(Modifier.weight(1f).fillMaxWidth().background(Color.White).onSizeChanged { size = it }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val points = mutableListOf(down.position)
                    active = points.toList()
                    drag(down.id) {
                        it.consume()
                        points.add(it.position)
                        active = points.toList()
                    }
                    strokes.add(points)
                    active = emptyList()
                }
            }) {
            (strokes + listOf(active)).forEach { line ->
                line.firstOrNull()?.let { drawCircle(Color.Black, 3f, it) }
                line.zipWithNext { a, b -> drawLine(Color.Black, a, b, 6f, StrokeCap.Round) }
            }
        }
        IconButton({ strokes.removeAt(strokes.lastIndex) }, enabled = strokes.isNotEmpty()) { PixelIcon("undo", "Undo stroke") }
    }
}

private fun drawBitmap(size: IntSize, strokes: List<List<Offset>>): Bitmap {
    val result = createBitmap(size.width, size.height, Bitmap.Config.ARGB_8888)
    val canvas = android.graphics.Canvas(result)
    canvas.drawColor(android.graphics.Color.WHITE)
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply { strokeWidth = 6f; strokeCap = Paint.Cap.ROUND }
    for (points in strokes) {
        canvas.drawPoint(points.first().x, points.first().y, paint)
        points.zipWithNext { a, b -> canvas.drawLine(a.x, a.y, b.x, b.y, paint) }
    }
    return result
}

@Composable
fun Scan(bitmap: Bitmap, close: () -> Unit, attach: (Bitmap) -> Unit) {
    val corners = remember(bitmap) {
        mutableStateListOf(Offset(.05f, .05f), Offset(.95f, .05f), Offset(.95f, .95f), Offset(.05f, .95f))
    }
    val tint = colors.accent
    var mono by remember { mutableStateOf(true) }
    val valid = corners.indices.all { i ->
        val a = corners[(i + 1) % 4] - corners[i]
        val b = corners[(i + 2) % 4] - corners[(i + 1) % 4]
        a.x * b.y - a.y * b.x > .01f
    }
    val confirm = if (valid) { { attach(rectify(bitmap, corners, mono)) } } else null
    CaptureDialog("Scan", close, confirm) {
        Text("Drag the corners to the edges of the page.", Modifier.padding(Tokens.fib13))
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
            Canvas(Modifier.aspectRatio(bitmap.width.toFloat() / bitmap.height).pointerInput(bitmap) {
                fun normalized(p: Offset) = Offset((p.x / size.width).coerceIn(0f, 1f), (p.y / size.height).coerceIn(0f, 1f))
                var index = 0
                detectDragGestures(onDragStart = { start ->
                    index = corners.indices.minBy { (corners[it] - normalized(start)).getDistance() }
                }) { change, _ -> corners[index] = normalized(change.position) }
            }) {
                drawImage(bitmap.asImageBitmap(), dstSize = IntSize(size.width.toInt(), size.height.toInt()))
                val points = corners.map { Offset(it.x * size.width, it.y * size.height) }
                points.forEachIndexed { index, p ->
                    drawLine(tint, p, points[(index + 1) % 4], 2.dp.toPx())
                    drawCircle(tint, 9.dp.toPx(), p)
                }
            }
        }
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.padding(Tokens.fib13)) {
            Switch(mono, { mono = it })
            Text("Grayscale", Modifier.padding(start = Tokens.fib13))
        }
    }
}

private fun rectify(source: Bitmap, corners: List<Offset>, mono: Boolean): Bitmap {
    val p = corners.map { Offset(it.x * source.width, it.y * source.height) }
    val w = maxOf((p[1] - p[0]).getDistance(), (p[2] - p[3]).getDistance())
    val h = maxOf((p[2] - p[1]).getDistance(), (p[3] - p[0]).getDistance())
    val matrix = Matrix()
    val from = p.flatMap { listOf(it.x, it.y) }.toFloatArray()
    matrix.setPolyToPoly(from, 0, floatArrayOf(0f, 0f, w, 0f, w, h, 0f, h), 0, 4)
    val output = createBitmap(w.toInt().coerceAtLeast(1), h.toInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
    val paint = Paint(Paint.FILTER_BITMAP_FLAG)
    if (mono) paint.colorFilter = ColorMatrixColorFilter(ColorMatrix().apply { setSaturation(0f) })
    android.graphics.Canvas(output).drawBitmap(source, matrix, paint)
    return output
}
