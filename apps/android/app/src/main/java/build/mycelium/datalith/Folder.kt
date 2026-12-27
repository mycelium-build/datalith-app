package build.mycelium.datalith

import android.graphics.ImageDecoder
import android.os.Build
import androidx.compose.runtime.*
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import build.mycelium.datalith.core.*
import java.nio.ByteBuffer
import kotlinx.coroutines.*

class LibraryState(folder: Folder) {
    val expanded = mutableStateSetOf<String>()
    val treeScroll = androidx.compose.foundation.lazy.LazyListState()
    val tabs = NoteTabs()
    val recent = mutableStateListOf<String>()
    fun record(entry: Entry) {
        recent.remove(entry.path)
        recent.add(0, entry.path)
        if (recent.size > 30) recent.removeAt(recent.lastIndex)
    }
    val editing = Editing(folder)
    val aspectRatios = mutableMapOf<String, Float>()
}

class Folder(val provider: SafProvider) : AutoCloseable {
    val writable = provider.writable
    val vault = MobileVault(provider, readOnly = !writable)
    val name = provider.name
    val ui = LibraryState(this)
    private fun listing() = vault.entries().filter { it.folder || it.readable || it.supportedImage() }
    var entries by mutableStateOf(try {
        listing()
    } catch (e: Exception) {
        vault.close()
        throw e
    })
        private set
    val children by derivedStateOf { entries.groupBy { it.parent } }
    val files by derivedStateOf { entries.filterNot { it.folder }.associateBy { it.path } }
    val catalog = vault.openCatalog(provider.tree.toString())

    suspend fun refresh() {
        entries = withContext(Dispatchers.IO) { listing() }
    }

    suspend fun read(entry: Entry): Page = withContext(Dispatchers.IO) {
        when (entry.icon) {
            "image" -> Page(entry, image = image(entry.path))
            "note" -> {
                val source = vault.readText(entry.path)
                Page(entry, note = readNoteInFolder(source, entry.path, files.keys.toList()), source = source,
                    positions = catalog.reader(entry.path, source))
            }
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

    override fun close() {
        catalog.close()
        vault.close()
    }
}

private fun Entry.supportedImage(): Boolean = icon == "image" && when (path.substringAfterLast('.').lowercase()) {
    "tiff" -> false
    "avif" -> Build.VERSION.SDK_INT >= 31
    else -> true
}

class Page(val entry: Entry, val note: Reading? = null, text: String? = null, val image: ImageBitmap? = null,
    val source: String = "", val positions: ReaderModel? = null) {
    var text by mutableStateOf(text)
}
