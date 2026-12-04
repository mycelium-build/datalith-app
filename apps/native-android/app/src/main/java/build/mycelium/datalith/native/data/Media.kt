package build.mycelium.datalith.native.data

import android.graphics.*
import java.io.InputStream
import kotlin.math.*

private val imageExtensions =
    setOf("png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "tif", "avif")

fun isTodoPath(path: String) =
    path.endsWith(".todotxt", true) || path.substringAfterLast('/').equals("todo.txt", true)

fun isImagePath(path: String) = path.substringAfterLast('.', "").lowercase() in imageExtensions

fun isReadablePath(path: String) =
    isImagePath(path) ||
        isTodoPath(path) ||
        path.endsWith(".md", true) ||
        path.endsWith(".base", true)

class MediaSource(private val open: () -> InputStream) {
    val width: Int
    val height: Int

    init {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        open().use { BitmapFactory.decodeStream(it, null, bounds) }
        width = bounds.outWidth
        height = bounds.outHeight
        require(width > 0 && height > 0)
    }

    private fun sample(w: Int, h: Int, targetWidth: Int): BitmapFactory.Options {
        var step = 1
        while (
            w.toLong() * h / step / step > 1_500_000L ||
                w / step / 2 >= targetWidth.coerceAtLeast(1)
        ) step *= 2
        return BitmapFactory.Options().apply { inSampleSize = step }
    }

    fun preview(target: Int): Bitmap =
        open().use {
            requireNotNull(BitmapFactory.decodeStream(it, null, sample(width, height, target)))
        }

    @Suppress("DEPRECATION")
    fun region(rect: Rect, target: Int): Bitmap? =
        open().use {
            val decoder = BitmapRegionDecoder.newInstance(it, false) ?: return null
            try {
                decoder.decodeRegion(rect, sample(rect.width(), rect.height(), target))
            } finally {
                decoder.recycle()
            }
        }
}
