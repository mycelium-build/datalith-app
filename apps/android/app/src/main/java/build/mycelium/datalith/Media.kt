package build.mycelium.datalith

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.SystemClock
import android.util.LruCache
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import build.mycelium.datalith.core.*
import java.io.ByteArrayOutputStream
import java.net.CookieHandler
import java.net.URI
import javax.net.ssl.HttpsURLConnection
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit

private const val MAX_BYTES = 12 * 1024 * 1024
private const val MAX_DIMENSION = 2048

private val imageSlots = Semaphore(2)

internal class Images {
    private val cache = object : LruCache<Destination, Bitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: Destination, value: Bitmap) = value.allocationByteCount
    }
    val requested = mutableStateMapOf<Destination, Int>()

    suspend fun load(index: MobileCatalog, target: Destination): Bitmap = load(target) {
        when (target) {
            is Destination.Local -> index.imageBytes(target.path)
            is Destination.External -> download(target.url)
            else -> throw VaultException.Unavailable()
        }
    }

    internal suspend fun load(target: Destination, read: suspend () -> ByteArray): Bitmap = withContext(Dispatchers.IO) {
        cache.get(target)?.let { return@withContext it }
        imageSlots.withPermit {
            try {
                cache.get(target) ?: decode(read()).also { cache.put(target, it) }
            } catch (_: OutOfMemoryError) {
                cache.evictAll()
                throw VaultException.Unavailable()
            }
        }
    }

    private fun decode(bytes: ByteArray): Bitmap {
        require(bytes.size <= MAX_BYTES)
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        require(options.outWidth in 1..16384 && options.outHeight in 1..16384)
        while (maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) > MAX_DIMENSION) {
            options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
        }
        options.inJustDecodeBounds = false
        return requireNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options))
    }

    private suspend fun download(address: String): ByteArray {
        var url = URI(address)
        val deadline = SystemClock.elapsedRealtime() + 15_000
        fun remaining() = (deadline - SystemClock.elapsedRealtime()).toInt().also { require(it > 0) }
        repeat(5) {
            currentCoroutineContext().ensureActive()
            require(url.scheme.equals("https", true) && url.host != null && url.userInfo == null)
            require(CookieHandler.getDefault() == null)
            val connection = url.toURL().openConnection() as HttpsURLConnection
            try {
                connection.instanceFollowRedirects = false
                connection.useCaches = false
                connection.connectTimeout = minOf(5000, remaining())
                connection.readTimeout = minOf(5000, remaining())
                connection.setRequestProperty("User-Agent", "Image")
                connection.setRequestProperty("Accept", "image/*")
                when (connection.responseCode) {
                    301, 302, 303, 307, 308 -> url = url.resolve(requireNotNull(connection.getHeaderField("Location")))
                    200 -> {
                        require(connection.contentLengthLong <= MAX_BYTES)
                        val result = ByteArrayOutputStream()
                        connection.inputStream.use { input ->
                            val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                            while (true) {
                                currentCoroutineContext().ensureActive()
                                remaining()
                                val count = input.read(buffer)
                                if (count < 0) break
                                require(result.size() + count <= MAX_BYTES)
                                result.write(buffer, 0, count)
                            }
                        }
                        return result.toByteArray()
                    }
                    else -> throw VaultException.Unavailable()
                }
            } finally {
                connection.disconnect()
            }
        }
        throw VaultException.Unavailable()
    }
}

@Composable
internal fun Media(vault: Vault, images: Images, target: Destination, label: String,
    layout: BaseCardLayout? = null, longPress: (() -> Unit)? = null) {
    val external = target as? Destination.External
    val uri = remember(external) { external?.let { runCatching { URI(it.url) }.getOrNull() } }
    val attempt = images.requested[target] ?: 0
    val index = vault.catalog ?: return
    val inNote = layout == null && vault.current?.icon == "note"
    val remote = inNote && uri?.scheme.equals("https", true)
    var visible by remember(target) { mutableStateOf(false) }
    val load = external == null || (remote && visible && vault.foreground && !vault.showFiles && !vault.showOutline)
    val result = key(images, target, attempt) {
        produceState<Result<Bitmap>?>(null, load) {
            if (load && value == null) value = try {
                Result.success(images.load(index, target))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Result.failure(e)
            }
        }.value
    }
    val handler = LocalUriHandler.current
    val bitmap = result?.getOrNull()
    var full by remember(target) { mutableStateOf(false) }
    val description = label.ifBlank { uri?.host ?: (target as? Destination.Local)?.path.orEmpty() }
    val frame = when {
        layout != null -> Modifier.aspectRatio(layout.aspectRatio)
        remote -> Modifier.onGloballyPositioned { visible = !it.boundsInWindow().isEmpty }
        else -> Modifier
    }
    val action = Modifier.fillMaxWidth().then(frame).combinedClickable(role = Role.Button, onLongClick = longPress) {
        when {
            bitmap != null -> full = true
            uri?.scheme.equals("http", true) || (!inNote && uri?.scheme.equals("https", true)) ->
                runCatching { handler.openUri(external!!.url) }
                .onFailure { vault.error = text(TextKey.IMAGE_UNAVAILABLE) }
            target is Destination.Missing || target is Destination.Failed -> vault.refreshIndex()
            external == null || remote -> images.requested[target] = attempt + 1
            else -> vault.error = text(TextKey.IMAGE_UNAVAILABLE)
        }
    }
    if (bitmap == null) {
        Column(action.background(rgba(colors().surfaceSunken)).padding(Tokens.space4)) {
            if (description.isNotEmpty()) Text(description)
            uri?.host?.takeIf { it != description }?.let { Text(it, color = rgba(colors().textMuted)) }
            if (result?.isFailure == true) Text(text(TextKey.IMAGE_UNAVAILABLE))
            else if (load) LinearProgressIndicator()
        }
        return
    }
    Image(bitmap.asImageBitmap(), description,
        if (layout == null) action.aspectRatio(bitmap.width.toFloat() / bitmap.height) else action,
        contentScale = if (layout?.contain == false) ContentScale.Crop else ContentScale.Fit)
    if (full) Dialog({ full = false }, DialogProperties(usePlatformDefaultWidth = false)) {
        var scale by remember { mutableFloatStateOf(1f) }
        var offset by remember { mutableStateOf(Offset.Zero) }
        val state = rememberTransformableState { _, zoom, pan, _ ->
            scale = (scale * zoom).coerceIn(1f, 6f)
            offset = if (scale == 1f) Offset(0f, (offset.y + pan.y).coerceAtLeast(0f)) else offset + pan
        }
        val threshold = with(LocalDensity.current) { (Tokens.rowAndroid * 2).toPx() }
        LaunchedEffect(state.isTransformInProgress) {
            if (!state.isTransformInProgress && scale == 1f) {
                if (offset.y > threshold) full = false
                offset = Offset.Zero
            }
        }
        val dark = palette(true)
        Box(Modifier.fillMaxSize().background(rgba(dark.surface))) {
            Image(bitmap.asImageBitmap(), description, Modifier.fillMaxSize().transformable(state)
                .graphicsLayer { scaleX = scale; scaleY = scale; translationX = offset.x; translationY = offset.y })
            Box(Modifier.align(Alignment.TopEnd).safeDrawingPadding()) {
                IconButton({ full = false }, Modifier.named(TextKey.CLOSE).background(rgba(dark.surfaceSunken))) {
                    Pixel("close", tint = rgba(dark.text))
                }
            }
        }
    }
}
