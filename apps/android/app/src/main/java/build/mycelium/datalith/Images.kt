package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import build.mycelium.datalith.core.Run
import kotlinx.coroutines.CancellationException

@Composable
fun EmbeddedImage(reader: Reader, run: Run) {
    val path = run.path
    val ratios = reader.folder.ui.aspectRatios
    var image by remember(path) { mutableStateOf<ImageBitmap?>(null) }
    var failed by remember(path) { mutableStateOf(false) }
    LaunchedEffect(path) {
        if (path == null) return@LaunchedEffect
        try {
            image = reader.folder.image(path).also { ratios[path] = it.width.toFloat() / it.height }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
    }
    val bitmap = image
    when {
        failed || path == null -> Text("Image unavailable · " + run.value.ifEmpty { run.image.orEmpty() },
            color = colors.textMuted, style = Styles.uiSecondary)
        bitmap == null -> {
            val ratio = ratios[path]
            if (ratio == null) LinearProgressIndicator()
            else Box(Modifier.fillMaxWidth().aspectRatio(ratio), Alignment.Center) { LinearProgressIndicator() }
        }
        else -> {
            Image(bitmap, run.value.ifEmpty { path },
                Modifier.fillMaxWidth().aspectRatio(bitmap.width.toFloat() / bitmap.height)
                    .clickable(onClickLabel = "Open image") { reader.follow(path) },
                contentScale = ContentScale.Fit)
            if (run.value.isNotBlank()) Text(run.value, color = colors.textMuted, style = Styles.uiSecondary)
        }
    }
}

@Composable
fun ZoomImage(bitmap: ImageBitmap, title: String, modifier: Modifier) {
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var viewport by remember { mutableStateOf(IntSize.Zero) }
    fun transform(point: Offset, factor: Float, delta: Offset) {
        val old = zoom
        zoom = (zoom * factor).coerceIn(1f, 8f)
        val center = Offset(viewport.width / 2f, viewport.height / 2f)
        val focus = if (point.isSpecified) point - center else Offset.Zero
        val wanted = focus + (pan - focus) * (zoom / old) + delta
        val fit = minOf(viewport.width.toFloat() / bitmap.width, viewport.height.toFloat() / bitmap.height)
        val x = ((bitmap.width * fit * zoom - viewport.width) / 2).coerceAtLeast(0f)
        val y = ((bitmap.height * fit * zoom - viewport.height) / 2).coerceAtLeast(0f)
        pan = Offset(wanted.x.coerceIn(-x, x), wanted.y.coerceIn(-y, y))
    }
    val state = rememberTransformableState { point, scale, move, _ -> transform(point, scale, move) }
    Box(modifier.clipToBounds().onSizeChanged { viewport = it }
        .transformable(state, canPan = { zoom > 1f })
        .pointerInput(bitmap) {
            detectTapGestures(onDoubleTap = { transform(it, if (zoom > 1f) 1f / zoom else 2.5f, Offset.Zero) })
        }) {
        Image(bitmap, title, Modifier.fillMaxSize().graphicsLayer {
            scaleX = zoom
            scaleY = zoom
            translationX = pan.x
            translationY = pan.y
        })
    }
}
