package build.mycelium.datalith

import android.graphics.ImageDecoder
import android.net.http.HttpResponseCache
import androidx.compose.ui.graphics.asImageBitmap
import java.io.File
import java.net.HttpURLConnection
import java.net.URI
import java.nio.ByteBuffer
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.math.roundToInt
import kotlinx.coroutines.*

internal fun webAddress(text: String): URI? = runCatching {
    val uri = URI(text.trim())
    val scheme = uri.scheme.lowercase()
    require(scheme == "https" || scheme == "http")
    require(!uri.host.isNullOrEmpty() && uri.rawUserInfo == null)
    val authority = uri.rawAuthority.lowercase().removeSuffix(if (scheme == "https") ":443" else ":80")
    val path = uri.rawPath.ifEmpty { "/" }
    val query = uri.rawQuery?.let { "?$it" }.orEmpty()
    val fragment = uri.rawFragment?.let { "#$it" }.orEmpty()
    URI("$scheme://$authority$path$query$fragment").normalize()
}.getOrNull()

internal data class WebResource(val uri: URI, val type: String, val encoding: String?, val bytes: ByteArray)

private fun HttpURLConnection.resource(address: URI, limit: Int, accepts: (String) -> Boolean): WebResource {
    require(responseCode in 200..299 && contentLengthLong <= limit)
    val mime = contentType.orEmpty().substringBefore(';').trim().lowercase()
    require(accepts(mime))
    val charset = contentType.split(';').drop(1).map { it.trim() }
        .firstOrNull { it.startsWith("charset=", ignoreCase = true) }?.substringAfter('=')?.trim(' ', '"')
    return WebResource(address, mime, charset, inputStream.use { it.bounded(limit) })
}

private suspend fun HttpURLConnection.fetch(
    uri: URI, limit: Int, accepts: (String) -> Boolean,
): WebResource? = suspendCancellableCoroutine { result ->
    result.invokeOnCancellation { Dispatchers.IO.dispatch(result.context) { disconnect() } }
    try {
        instanceFollowRedirects = false
        readTimeout = 8000
        connectTimeout = 8000
        setRequestProperty("User-Agent", "Datalith Mobile (Android)")
        if (responseCode in listOf(301, 302, 303, 307, 308)) result.resume(null)
        else result.resume(resource(uri, limit, accepts))
    } catch (error: Exception) {
        result.resumeWithException(error)
    } finally {
        disconnect()
    }
}

internal suspend fun webResource(
    address: URI, limit: Int, imageCache: File? = null, redirects: Boolean = true, accepts: (String) -> Boolean,
): WebResource = withTimeoutOrNull(15_000) {
    withContext(Dispatchers.IO) {
        if (imageCache != null && HttpResponseCache.getInstalled() == null) {
            runCatching { HttpResponseCache.install(File(imageCache, "web-images"), 32L * 1024 * 1024) }
        }
        var target = address
        repeat(6) {
            ensureActive()
            val connection = target.toURL().openConnection() as HttpURLConnection
            connection.useCaches = imageCache != null
            val response = connection.fetch(target, limit, accepts)
            if (response != null) return@withContext response
            require(redirects)
            val location = requireNotNull(connection.getHeaderField("Location"))
            target = requireNotNull(webAddress(target.resolve(location).toString()))
        }
        error("Too many redirects")
    }
} ?: error("Download timed out")

internal suspend fun webImage(path: String, cache: File) = withContext(Dispatchers.IO) {
    val address = requireNotNull(webAddress(path))
    val bytes = webResource(address, 8 * 1024 * 1024, cache) { it.startsWith("image/") }.bytes
    ensureActive()
    val source = ImageDecoder.createSource(ByteBuffer.wrap(bytes))
    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        val width = info.size.width
        val height = info.size.height
        require(width > 0 && height > 0 && width <= 100_000_000 / height)
        val edge = maxOf(width, height)
        if (edge > 2048) {
            val scale = 2048.0 / edge
            decoder.setTargetSize((width * scale).roundToInt().coerceAtLeast(1),
                (height * scale).roundToInt().coerceAtLeast(1))
        }
    }.asImageBitmap()
}
