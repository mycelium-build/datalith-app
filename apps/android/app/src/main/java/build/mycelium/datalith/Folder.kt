package build.mycelium.datalith

import android.graphics.ImageDecoder
import android.os.Build
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import build.mycelium.datalith.core.*
import java.nio.ByteBuffer
import kotlinx.coroutines.*

class Folder(private val provider: SafProvider) : AutoCloseable {
    private val vault = MobileVault(provider, readOnly = true)
    val name = provider.name
    val expanded = androidx.compose.runtime.mutableStateSetOf<String>()
    val treeScroll = androidx.compose.foundation.lazy.LazyListState()
    val tabs = NoteTabs()
    private val entries = try {
        vault.entries().filter { it.folder || it.readable || it.supportedImage() }
    } catch (e: Exception) {
        close()
        throw e
    }
    val children = entries.groupBy { it.parent }
    val files = entries.filterNot { it.folder }.associateBy { it.path }

    suspend fun read(entry: Entry): Page = withContext(Dispatchers.IO) {
        when (entry.icon) {
            "image" -> Page(entry, image = image(entry.path))
            "note" -> Page(entry, note = readNoteInFolder(vault.readText(entry.path), entry.path, files.keys.toList()))
            else -> Page(entry, text = vault.readText(entry.path))
        }
    }

    suspend fun image(path: String): ImageBitmap = withContext(Dispatchers.IO) {
        val source = ImageDecoder.createSource(ByteBuffer.wrap(provider.read(path)))
        ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
            val edge = maxOf(info.size.width, info.size.height)
            decoder.setTargetSampleSize((edge / 2048).coerceAtLeast(1))
        }.asImageBitmap()
    }

    override fun close() = vault.close()
}

private fun Entry.supportedImage(): Boolean = icon == "image" && when (path.substringAfterLast('.').lowercase()) {
    "tiff" -> false
    "avif" -> Build.VERSION.SDK_INT >= 31
    else -> true
}

class Page(val entry: Entry, val note: Reading? = null, val text: String? = null, val image: ImageBitmap? = null)
