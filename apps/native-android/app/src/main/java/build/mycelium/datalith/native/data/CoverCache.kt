package build.mycelium.datalith.native.data

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.ThumbnailUtils
import android.util.LruCache
import java.io.File
import java.security.MessageDigest
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/** Called on IO. Files contain cell-sized thumbnails, scoped to the source vault and version. */
internal class CoverCache(private val directory: File) {
    private val memory =
        object : LruCache<String, Bitmap>(12 * 1024 * 1024) {
            override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
        }
    private val locks = Array(16) { Mutex() }

    private val lastVersion = java.util.concurrent.ConcurrentHashMap<String, String>()

    fun preview(path: String, width: Int): Bitmap? {
        val source = lastVersion[path] ?: return null
        memory.get("$source/$width")?.let {
            return it
        }
        // Keep the previous pixel size on screen while the exact thumbnail loads.
        return memory
            .snapshot()
            .entries
            .lastOrNull { it.key.substringBeforeLast('/') == source }
            ?.value
    }

    suspend fun load(path: String, source: String, width: Int, bytes: () -> ByteArray?): Bitmap? {
        lastVersion[path] = source
        val key = "$source/$width"
        memory.get(key)?.let {
            return it
        }
        return locks[key.hashCode() and 15].withLock {
            memory.get(key)?.let {
                return@withLock it
            }
            val hash =
                MessageDigest.getInstance("SHA-256").digest(key.toByteArray()).joinToString("") {
                    "%02x".format(it)
                }
            val file = File(directory, "$hash.png")
            val cached = if (file.isFile) BitmapFactory.decodeFile(file.path) else null
            val bitmap =
                cached ?: thumbnail(bytes() ?: return@withLock null, width) ?: return@withLock null
            memory.put(key, bitmap)
            if (cached == null) write(file, bitmap)
            else file.setLastModified(System.currentTimeMillis())
            bitmap
        }
    }

    private fun thumbnail(bytes: ByteArray, width: Int): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        val height = (width * 2 / 3).coerceAtLeast(1)
        options.inSampleSize = 1
        while (
            options.outWidth / (2 * options.inSampleSize) >= width &&
                options.outHeight / (2 * options.inSampleSize) >= height
        ) options.inSampleSize *= 2
        options.inJustDecodeBounds = false
        val image = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: return null
        if (image.width <= width && image.height <= height) return image
        return ThumbnailUtils.extractThumbnail(
            image,
            width,
            height,
            ThumbnailUtils.OPTIONS_RECYCLE_INPUT,
        )
    }

    private fun write(file: File, bitmap: Bitmap) {
        runCatching {
            directory.mkdirs()
            val temp = File.createTempFile("cover-", ".tmp", directory)
            try {
                if (temp.outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) })
                    temp.renameTo(file)
            } finally {
                temp.delete()
            }
            val files = directory.listFiles { f -> f.extension == "png" }.orEmpty()
            var size = files.sumOf { it.length() }
            if (size > 48L * 1024 * 1024)
                for (entry in files.sortedBy { it.lastModified() }) {
                    val length = entry.length()
                    if (entry.delete()) size -= length
                    if (size <= 40L * 1024 * 1024) break
                }
        }
    }
}
