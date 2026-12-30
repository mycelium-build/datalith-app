package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.boundsInRoot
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
import androidx.compose.ui.platform.LocalContext
import build.mycelium.datalith.core.Destination

@Composable
fun EmbeddedImage(reader: Reader, run: Inline) {
    val source = run.destination
    if (source !is Destination.Local && source !is Destination.External) {
        if (reader.page.indexing) Spacer(Modifier.height(Tokens.barAndroid))
        else UnavailableImage(run.image.orEmpty().substringAfterLast('/').ifBlank { run.value }, missing = true)
        return
    }
    VisibleImage(reader.folder, source) { bitmap, path ->
        PhotoThumbnail(bitmap, run.value.ifEmpty { path },
            Modifier.fillMaxWidth().aspectRatio(bitmap.width.toFloat() / bitmap.height))
        if (run.value.isNotBlank()) Text(run.value, color = colors.textMuted, style = styles.uiSecondary)
    }
}

@Composable
fun VisibleImage(folder: Folder, source: Destination, cover: Boolean = false,
    content: @Composable (ImageBitmap, String) -> Unit) {
    val path = when (source) {
        is Destination.Local -> source.path
        is Destination.External -> source.url
        else -> return
    }
    val cache = LocalContext.current.cacheDir
    val ratios = folder.ui.aspectRatios
    var image by remember(folder, source) { mutableStateOf<ImageBitmap?>(null) }
    var failed by remember(folder, source) { mutableStateOf(false) }
    LaunchedEffect(folder, source) {
        try {
            val bitmap = if (source is Destination.External) webImage(path, cache) else folder.image(path)
            ratios[path] = bitmap.width.toFloat() / bitmap.height
            image = bitmap
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            failed = true
        }
    }
    val bitmap = image
    when {
        bitmap != null -> content(bitmap, path)
        failed && source is Destination.External -> UnavailableImage(path, missing = false, remote = true)
        failed && !cover -> UnavailableImage(path.substringAfterLast('/'), missing = false)
        !cover -> {
            val ratio = ratios[path]
            if (ratio == null) LinearProgressIndicator()
            else Box(Modifier.fillMaxWidth().aspectRatio(ratio), Alignment.Center) { LinearProgressIndicator() }
        }
    }
}

@Composable
fun UnavailableImage(filename: String, missing: Boolean, remote: Boolean = false) {
    Row(Modifier.fillMaxWidth().background(colors.surfaceSunken).padding(Tokens.fib13),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib13)) {
        PixelIcon("image", tint = colors.textMuted)
        Column {
            Text(filename, style = styles.uiStrong, color = colors.text)
            Text(when {
                remote -> "Image unavailable"
                missing -> "Image not found."
                else -> "Can’t read this image. The file may be damaged."
            },
                style = styles.uiSecondary, color = colors.textMuted)
        }
    }
}

class Photo(val bitmap: ImageBitmap, val label: String, val bounds: Rect)
val LocalViewedImage = compositionLocalOf<ImageBitmap?> { null }
val LocalOpenPhoto = staticCompositionLocalOf<(Photo) -> Unit> { error("No image viewer") }

@Composable
fun PhotoThumbnail(bitmap: ImageBitmap, label: String, modifier: Modifier,
    scale: ContentScale = ContentScale.Fit, openNote: (() -> Unit)? = null) {
    val open = LocalOpenPhoto.current
    var bounds by remember { mutableStateOf(Rect.Zero) }
    val viewed = LocalViewedImage.current === bitmap
    val view = { open(Photo(bitmap, label, bounds)) }
    val gesture = if (openNote == null) Modifier.clickable(onClickLabel = "Open image", onClick = view)
        else Modifier.combinedClickable(onClickLabel = "Open note", onClick = openNote,
            onLongClickLabel = "Open image", onLongClick = view)
    Image(bitmap, label, modifier.graphicsLayer { alpha = if (viewed) 0f else 1f }
        .onGloballyPositioned { bounds = it.boundsInRoot() }.then(gesture), contentScale = scale)
}

private class PhotoTransform(val bitmap: ImageBitmap) {
    var zoom by mutableFloatStateOf(1f)
    var pan by mutableStateOf(Offset.Zero)
    var pull by mutableFloatStateOf(0f)
    var viewport = IntSize.Zero
    private var stretched = 1f
    fun pinch(point: Offset, scale: Float, delta: Offset) {
        stretched = (stretched * scale).coerceIn(.25f, 20f)
        val limit = stretched.coerceIn(1f, 8f)
        val excess = stretched - limit
        val resisted = limit + excess / (3f + abs(excess))
        transform(point, resisted / zoom, delta)
    }

    fun begin() { stretched = zoom }


    fun transform(point: Offset, scale: Float, delta: Offset) {
        val old = zoom
        zoom *= scale
        val focus = point - Offset(viewport.width / 2f, viewport.height / 2f)
        val wanted = focus + (pan - focus) * (zoom / old) + delta
        val fit = minOf(viewport.width.toFloat() / bitmap.width, viewport.height.toFloat() / bitmap.height)
        val x = ((bitmap.width * fit * zoom - viewport.width) / 2).coerceAtLeast(0f)
        val y = ((bitmap.height * fit * zoom - viewport.height) / 2).coerceAtLeast(0f)
        pan = Offset(wanted.x.coerceIn(-x, x), wanted.y.coerceIn(-y, y))
    }

    suspend fun settle(point: Offset, target: Float, motion: AnimationSpec<Float>) {
        animate(zoom, target, animationSpec = motion) { value, _ ->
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
    val motion = MaterialTheme.motionScheme.fastSpatialSpec<Float>()
    val reveal = remember(photo) { Animatable(0f) }
    val threshold = thresholdFeedback()
    LaunchedEffect(photo) { reveal.animateTo(1f, motion) }
    fun returnPhoto() {
        movement?.cancel()
        movement = scope.launch {
            reveal.animateTo(0f, motion)
            dismiss()
        }
    }
    BackHandler(enabled = onTop, onBack = ::returnPhoto)
    Box(Modifier.fillMaxSize().clipToBounds()
        .drawBehind { drawRect(Color.Black.copy(alpha = reveal.value.coerceIn(0f, 1f) *
            (1 - picture.pull / 400.dp.toPx()).coerceAtLeast(.35f))) }
        .onSizeChanged { picture.viewport = it }
        .pointerInput(picture) {
            detectTapGestures(onDoubleTap = { point ->
                movement?.cancel()
                movement = scope.launch { picture.settle(point, if (picture.zoom > 1f) 1f else 2.5f, motion) }
            })
        }
        .pointerInput(picture) {
            awaitEachGesture {
                val down = awaitFirstDown(false)
                movement?.cancel()
                if (reveal.value < 1f) scope.launch { reveal.animateTo(1f, motion) }
                picture.begin()
                trackPhoto(picture, down.position, threshold)
                if (picture.pull > 90.dp.toPx()) returnPhoto()
                else if (picture.pull > 0) movement = scope.launch {
                    animate(picture.pull, 0f, animationSpec = motion) { value, _ -> picture.pull = value.coerceAtLeast(0f) }
                } else if (picture.zoom !in 1f..8f) movement = scope.launch {
                    picture.settle(down.position, picture.zoom.coerceIn(1f, 8f), motion)
                }
            }
        }) {
        Image(photo.bitmap, photo.label, Modifier.fillMaxSize().graphicsLayer {
            val progress = reveal.value.coerceIn(0f, 1f)
            val fit = minOf(size.width / photo.bitmap.width, size.height / photo.bitmap.height)
            val from = minOf(photo.bounds.width / photo.bitmap.width, photo.bounds.height / photo.bitmap.height) / fit
            scaleX = from + (picture.zoom - from) * progress
            scaleY = scaleX
            translationX = (photo.bounds.center.x - size.width / 2f) * (1f - progress) + picture.pan.x * progress
            translationY = (photo.bounds.center.y - size.height / 2f) * (1f - progress) + (picture.pan.y + picture.pull) * progress
        }.semantics { stateDescription = "${(picture.zoom * 100).toInt()}%" })
        FilledIconButton(::returnPhoto, Modifier.graphicsLayer { alpha = reveal.value }.align(Alignment.BottomEnd).safeDrawingPadding().padding(16.dp)
            .size(Tokens.barAndroid), colors = IconButtonDefaults.filledIconButtonColors(
                containerColor = Color(0xEB2B2B2B), contentColor = Color.White)) {
            PixelIcon("close", "Close image")
        }
    }
}

private suspend fun AwaitPointerEventScope.trackPhoto(picture: PhotoTransform, start: Offset, threshold: () -> Unit) {
    var captured = false
    var pinching = false
    val origin = picture.pull
    do {
        val event = awaitPointerEvent()
        val point = event.changes.first()
        if (point.isConsumed) break
        val delta = point.position - start
        if (event.changes.size > 1) pinching = true
        if (!captured && !pinching) {
            if (delta.getDistance() <= viewConfiguration.touchSlop) continue
            if (picture.zoom == 1f && abs(delta.x) > abs(delta.y)) return
        }
        captured = true
        if (pinching || picture.zoom > 1f) {
            picture.pull = 0f
            val center = event.calculateCentroid(false)
            if (center.isSpecified) picture.pinch(center, event.calculateZoom(), event.calculatePan())
        } else {
            val limit = 90.dp.toPx()
            val next = (origin + delta.y).coerceAtLeast(0f)
            if ((picture.pull > limit) != (next > limit)) threshold()
            picture.pull = next
        }
        event.changes.forEach { it.consume() }
    } while (event.changes.any { it.pressed })
}
