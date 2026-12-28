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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.semantics.*
import androidx.compose.animation.core.*
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.unit.dp
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.core.view.WindowCompat
import kotlinx.coroutines.launch
import kotlin.math.abs
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.CancellationException

@Composable
fun EmbeddedImage(reader: Reader, run: Inline) {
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
        failed || path == null -> UnavailableImage((path ?: run.image.orEmpty()).substringAfterLast('/').ifBlank { run.value },
            missing = path == null)
        bitmap == null -> {
            val ratio = ratios[path]
            if (ratio == null) LinearProgressIndicator()
            else Box(Modifier.fillMaxWidth().aspectRatio(ratio), Alignment.Center) { LinearProgressIndicator() }
        }
        else -> {
            PhotoThumbnail(bitmap, run.value.ifEmpty { path },
                Modifier.fillMaxWidth().aspectRatio(bitmap.width.toFloat() / bitmap.height))
        }
    }
    if (!failed && path != null && run.value.isNotBlank()) Text(run.value, color = colors.textMuted, style = styles.uiSecondary)
}

@Composable
fun UnavailableImage(filename: String, missing: Boolean) {
    Row(Modifier.fillMaxWidth().background(colors.surfaceSunken).padding(Tokens.fib13),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
        PixelIcon("image", tint = colors.textMuted)
        Column {
            Text(filename, style = styles.uiStrong, color = colors.text)
            Text(if (missing) "Image not found." else "Can’t read this image. The file may be damaged.",
                style = styles.uiSecondary, color = colors.textMuted)
        }
    }
}

class Photo(val bitmap: ImageBitmap, val label: String)
val LocalOpenPhoto = staticCompositionLocalOf<(Photo) -> Unit> { error("No image viewer") }

@Composable
fun PhotoThumbnail(bitmap: ImageBitmap, label: String, modifier: Modifier) {
    val open = LocalOpenPhoto.current
    Image(bitmap, label, modifier.clickable(onClickLabel = "Open image") { open(Photo(bitmap, label)) },
        contentScale = ContentScale.Fit)
}

private class PhotoTransform(val bitmap: ImageBitmap) {
    var zoom by mutableFloatStateOf(1f)
    var pan by mutableStateOf(Offset.Zero)
    var pull by mutableFloatStateOf(0f)
    var viewport = IntSize.Zero

    fun transform(point: Offset, scale: Float, delta: Offset) {
        val old = zoom
        zoom = (zoom * scale).coerceIn(1f, 8f)
        val focus = point - Offset(viewport.width / 2f, viewport.height / 2f)
        val wanted = focus + (pan - focus) * (zoom / old) + delta
        val fit = minOf(viewport.width.toFloat() / bitmap.width, viewport.height.toFloat() / bitmap.height)
        val x = ((bitmap.width * fit * zoom - viewport.width) / 2).coerceAtLeast(0f)
        val y = ((bitmap.height * fit * zoom - viewport.height) / 2).coerceAtLeast(0f)
        pan = Offset(wanted.x.coerceIn(-x, x), wanted.y.coerceIn(-y, y))
    }

    suspend fun toggle(point: Offset) {
        val target = if (zoom > 1f) 1f else 2.5f
        animate(zoom, target, animationSpec = tween(220, easing = LinearOutSlowInEasing)) { value, _ ->
            transform(point, value / zoom, Offset.Zero)
        }
        transform(point, target / zoom, Offset.Zero)
    }
}

@Composable
fun PhotoViewer(photo: Photo, onTop: Boolean, close: () -> Unit) {
    val window = LocalActivity.current?.window
    if (window != null && onTop) DisposableEffect(window) {
        val bars = WindowCompat.getInsetsController(window, window.decorView)
        val previous = bars.isAppearanceLightStatusBars
        bars.isAppearanceLightStatusBars = false
        onDispose { bars.isAppearanceLightStatusBars = previous }
    }
    val picture = remember(photo) { PhotoTransform(photo.bitmap) }
    val scope = rememberCoroutineScope()
    var movement by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    val dismiss by rememberUpdatedState(close)
    BackHandler(enabled = onTop, onBack = close)
    Box(Modifier.fillMaxSize().clipToBounds()
        .drawBehind { drawRect(Color.Black.copy(alpha = (1 - picture.pull / 400.dp.toPx()).coerceAtLeast(.35f))) }
        .onSizeChanged { picture.viewport = it }
        .pointerInput(picture) {
            detectTapGestures(onDoubleTap = { point ->
                movement?.cancel()
                movement = scope.launch { picture.toggle(point) }
            })
        }
        .pointerInput(picture) {
            awaitEachGesture {
                val down = awaitFirstDown(false)
                movement?.cancel()
                trackPhoto(picture, down.position)
                if (picture.pull > 90.dp.toPx()) dismiss()
                else if (picture.pull > 0) movement = scope.launch {
                    animate(picture.pull, 0f, animationSpec = spring()) { value, _ -> picture.pull = value.coerceAtLeast(0f) }
                }
            }
        }) {
        Image(photo.bitmap, photo.label, Modifier.fillMaxSize().graphicsLayer {
            scaleX = picture.zoom
            scaleY = picture.zoom
            translationX = picture.pan.x
            translationY = picture.pan.y + picture.pull
        }.semantics { stateDescription = "${(picture.zoom * 100).toInt()}%" })
        FilledIconButton(close, Modifier.align(Alignment.BottomEnd).safeDrawingPadding().padding(16.dp)
            .size(Tokens.barAndroid), colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = Color.White.copy(alpha = .92f), contentColor = Color.Black)) {
            PixelIcon("close", "Close image", tint = Color.Black)
        }
    }
}

private suspend fun AwaitPointerEventScope.trackPhoto(picture: PhotoTransform, start: Offset) {
    var captured = false
    do {
        val event = awaitPointerEvent()
        val point = event.changes.first()
        if (point.isConsumed) break
        val delta = point.position - start
        val multiple = event.changes.size > 1
        if (!captured && !multiple) {
            if (delta.getDistance() <= viewConfiguration.touchSlop) continue
            if (picture.zoom == 1f && abs(delta.x) > abs(delta.y)) return
        }
        captured = true
        if (multiple || picture.zoom > 1f) {
            picture.pull = 0f
            val center = event.calculateCentroid(false)
            if (center.isSpecified) picture.transform(center, event.calculateZoom(), event.calculatePan())
        } else picture.pull = (picture.pull + event.calculatePan().y).coerceAtLeast(0f)
        event.changes.forEach { it.consume() }
    } while (event.changes.any { it.pressed })
}
