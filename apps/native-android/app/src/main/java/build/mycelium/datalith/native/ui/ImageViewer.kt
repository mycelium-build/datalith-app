package build.mycelium.datalith.native.ui

import android.graphics.Bitmap
import android.graphics.Rect
import android.graphics.RectF
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.nestedscroll.*
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.data.MediaSource
import build.mycelium.datalith.native.parity.Glyph
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.ui.note.DocumentCaption
import build.mycelium.datalith.native.workspace.ShellModel
import kotlin.math.*
import kotlinx.coroutines.*

class ImagePan {
    var zoom by mutableFloatStateOf(1f)
    var offset by mutableStateOf(Offset.Zero)
}

@Composable
fun ImageViewer(path: String, unavailable: String, readOnly: Boolean, vm: ShellModel, pan: ImagePan) {
    var viewport by remember { mutableStateOf(IntSize.Zero) }
    var media by remember { mutableStateOf<MediaSource?>(null) }
    var preview by remember { mutableStateOf<Bitmap?>(null) }
    var failed by remember { mutableStateOf(false) }
    LaunchedEffect(path, viewport.width) {
        if (viewport.width <= 0) return@LaunchedEffect
        try {
            val source = vm.media(path) ?: return@LaunchedEffect
            preview = withContext(Dispatchers.IO) { source.preview(viewport.width) }
            media = source
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
    }
    Column(Modifier.fillMaxSize()) {
        DocumentCaption(path, readOnly)
        Box(
            Modifier.fillMaxSize().padding(16.dp).clipToBounds().onSizeChanged { viewport = it },
            contentAlignment = Alignment.Center,
        ) {
            val source = media
            val bitmap = preview
            if (failed) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Glyph(IconId.IMAGE.drawable, tint = colors.muted, points = 24f)
                    Text(unavailable, color = colors.muted)
                }
            } else if (source != null && bitmap != null && viewport.width > 0) {
                val fit = viewport.width.toFloat() / source.width
                val scale = fit * pan.zoom
                fun bound(value: Offset, scale: Float) =
                    Offset(
                        value.x.coerceIn(min(0f, viewport.width - source.width * scale), 0f),
                        value.y.coerceIn(min(0f, viewport.height - source.height * scale), 0f),
                    )
                fun center(scale: Float) =
                    Offset(0f, max(0f, (viewport.height - source.height * scale) / 2))
                val origin = bound(pan.offset, scale) + center(scale)
                val rect =
                    Rect(
                        floor(-origin.x / scale).toInt().coerceIn(0, source.width - 1),
                        floor(-origin.y / scale).toInt().coerceIn(0, source.height - 1),
                        ceil((viewport.width - origin.x) / scale).toInt().coerceIn(1, source.width),
                        ceil((viewport.height - origin.y) / scale)
                            .toInt()
                            .coerceIn(1, source.height),
                    )
                var tile by remember { mutableStateOf<Pair<Rect, Bitmap>?>(null) }
                LaunchedEffect(rect, pan.zoom > 1f, source) {
                    if (pan.zoom == 1f) {
                        tile = null
                        return@LaunchedEffect
                    }
                    delay(90)
                    val detail =
                        withContext(Dispatchers.IO) {
                            runCatching { source.region(rect, viewport.width) }.getOrNull()
                        }
                    tile = detail?.let { rect to it }
                }
                val dispatch = remember { NestedScrollDispatcher() }
                val connection = remember { object : NestedScrollConnection {} }
                fun transform(point: Offset, move: Offset, zoom: Float): Offset {
                    val old = fit * pan.zoom
                    val from = bound(pan.offset, old) + center(old)
                    pan.zoom = (pan.zoom * zoom).coerceIn(1f, 8f)
                    val next = fit * pan.zoom
                    val wanted = point + move - (point - from) * (next / old) - center(next)
                    pan.offset = bound(wanted, next)
                    return wanted - pan.offset
                }
                fun toggleZoom(point: Offset) {
                    transform(point, Offset.Zero, if (pan.zoom > 1f) 1f / pan.zoom else 2.5f)
                }
                val percent = remember { java.text.NumberFormat.getPercentInstance() }
                val paint = remember {
                    android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG)
                }
                Canvas(
                    Modifier.fillMaxSize()
                        .semantics {
                            contentDescription = path
                            role = Role.Image
                            // Adjustable, as on iOS: TalkBack's volume keys or swipes zoom.
                            stateDescription = percent.format(pan.zoom)
                            progressBarRangeInfo = ProgressBarRangeInfo(pan.zoom, 1f..8f)
                            setProgress { target ->
                                val center = Offset(viewport.width / 2f, viewport.height / 2f)
                                transform(center, Offset.Zero, target.coerceIn(1f, 8f) / pan.zoom)
                                true
                            }
                        }
                        .nestedScroll(connection, dispatch)
                        .pointerInput(source, viewport) {
                            detectTapGestures(onDoubleTap = ::toggleZoom) // parity-allow: image-double-tap-zoom
                        }
                        .pointerInput(source, viewport) {
                            detectTransformGestures { point, move, zoom, _ ->
                                val left = transform(point, move, zoom)
                                if (zoom == 1f && left.x > 0)
                                    dispatch.dispatchPostScroll(
                                        Offset(move.x - left.x, 0f),
                                        Offset(left.x, 0f),
                                        NestedScrollSource.UserInput,
                                    )
                            }
                        }
                ) {
                    val canvas = drawContext.canvas.nativeCanvas
                    fun draw(b: Bitmap, l: Float, t: Float, r: Float, bottom: Float) {
                        canvas.drawBitmap(
                            b,
                            null,
                            RectF(
                                origin.x + l * scale,
                                origin.y + t * scale,
                                origin.x + r * scale,
                                origin.y + bottom * scale,
                            ),
                            paint,
                        )
                    }
                    draw(bitmap, 0f, 0f, source.width.toFloat(), source.height.toFloat())
                    tile?.let { (r, b) ->
                        draw(
                            b,
                            r.left.toFloat(),
                            r.top.toFloat(),
                            r.right.toFloat(),
                            r.bottom.toFloat(),
                        )
                    }
                }
            }
        }
    }
}
