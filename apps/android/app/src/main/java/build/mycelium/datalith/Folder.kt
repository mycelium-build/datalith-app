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
    var incomingPath by mutableStateOf<String?>(null)
    var lastSearch = ""
    val recent = mutableStateListOf<String>()
    fun record(entry: Entry) {
        recent.remove(entry.path)
        recent.add(0, entry.path)
        if (recent.size > 20) recent.removeAt(recent.lastIndex)
    }
    val notices = mutableStateListOf<Notice>()
    val tasks = TaskWrites(CoroutineScope(Dispatchers.Main.immediate),
        { path, before, after -> withContext(Dispatchers.IO) { folder.vault.save(path, before, after) } },
        { tabs.all.mapNotNull { it.page } }, { notices.add(it) },
        { path -> withContext(Dispatchers.IO) { folder.vault.readText(path) } })
    val editing = Editing(folder)
    val aspectRatios = mutableStateMapOf<String, Float>()
}

class Folder private constructor(val provider: SafProvider?, previous: Folder?) : AutoCloseable {
    constructor(provider: SafProvider?) : this(provider, null)

    // Transfer the open handles without retaining the old tabs, editor or activity.
    internal fun transferScan() = Folder(provider, this)

    val writable = provider?.writable == true
    val documentation get() = provider == null
    private val storage: MobileVault? = previous?.storage ?: provider?.let { MobileVault(it, readOnly = !writable) }
    val vault get() = checkNotNull(storage)
    val name = provider?.name ?: "Documentation"
    val ui = LibraryState(this)
    private var reportedOmissions = false

    private fun listing(scanned: List<Entry>? = null): List<Entry> {
        val source = scanned ?: storage?.entries() ?: fileTree(documentationPaths(), emptyList())
        val omitted = provider?.omitted.orEmpty()
        if (omitted.isNotEmpty() && !reportedOmissions) {
            reportedOmissions = true
            ui.notices.add(Notice("Some items couldn’t be shown.", true))
        }
        return source.filter { it.path !in omitted && (it.folder || it.readable || it.supportedImage()) }
    }
    var entries by mutableStateOf(emptyList<Entry>())
        private set

    suspend fun loadTree() {
        var tree = catalog.scanTree()
        while (!documentation && tree == null && catalog.state() == IndexState.LOADING) {
            delay(25)
            tree = catalog.scanTree()
        }
        entries = listing(tree)
    }

    val children by derivedStateOf { entries.groupBy { it.parent } }
    val files by derivedStateOf { entries.filterNot { it.folder }.associateBy { it.path } }
    val catalog: MobileCatalog = previous?.catalog ?: try { provider?.let { vault.openCatalog(it.tree.toString()) } ?: documentationCatalog() }
        catch (e: Exception) { storage?.close(); throw e }

    suspend fun refresh() {
        entries = withContext(Dispatchers.IO) { listing() }
    }

    private fun source(path: String) = storage?.readText(path) ?: requireNotNull(documentationFile(path))

    suspend fun read(entry: Entry): Page {
        if (entry.icon == "todo") ui.tasks.flush()
        return load(entry)
    }

    private suspend fun load(entry: Entry): Page = withContext(Dispatchers.IO) {
        when (entry.icon) {
            "image" -> try {
                Page(entry, image = image(entry.path))
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                Page(entry)
            }
            "note" -> {
                val source = source(entry.path)
                val indexing = catalog.state() == IndexState.LOADING
                Page(entry, note = NoteLayout(catalog.reader(entry.path, source)), source = source, indexing = indexing)
            }
            else -> Page(entry, text = source(entry.path))
        }
    }

    suspend fun finishLinks(page: Page) {
        while (catalog.state() == IndexState.LOADING) delay(200)
        val ready = withContext(Dispatchers.Default) {
            Page(page.entry, note = NoteLayout(catalog.reader(page.entry.path, page.source)), source = page.source)
        }
        ui.tabs.all.filter { it.page === page }.forEach { it.reload(ready) }
    }

    var catalogRevision by mutableIntStateOf(0)
        private set

    suspend fun reloadDocuments() {
        catalogRevision++
        ui.editing.draft?.let {
            if (!it.finishing) it.checkForChanges(this)
        }
        val opened = ui.tabs.all.mapNotNull { it.page }.filter {
            it.image == null && it.entry != ui.editing.draft?.page?.entry
        }.groupBy { it.entry }
        for ((entry, pages) in opened) {
            if (entry.path !in files) continue
            val previous = pages.associateWith { it.text }
            val updated = try {
                read(entry)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                ui.notices.add(Notice("Couldn’t reload " + entry.title, true))
                continue
            }
            if (ui.editing.draft?.page?.entry == entry) continue
            ui.tabs.all.forEach { tab ->
                val page = tab.page ?: return@forEach
                if (page !in pages || page.text != previous[page]) return@forEach
                if (page.source != updated.source) tab.reload(updated)
                else page.text = updated.text
            }
        }
    }

    suspend fun prepareAnchor(page: Page, index: Int) {
        val lines = page.note?.paragraphs ?: return
        val paths = lines.take(index - 1).takeLast(2).flatMap { it.runs }
            .filter { it.media }.mapNotNull { it.path }
        for (path in paths) {
            if (path in ui.aspectRatios) continue
            val bounds = withContext(Dispatchers.IO) {
                val options = android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
                val bytes = runCatching { catalog.imageBytes(path) }.getOrNull() ?: return@withContext null
                android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
                options
            } ?: continue
            if (bounds.outHeight > 0) ui.aspectRatios[path] = bounds.outWidth.toFloat() / bounds.outHeight
        }
    }

    suspend fun image(path: String): ImageBitmap = withContext(Dispatchers.IO) {
        val source = ImageDecoder.createSource(ByteBuffer.wrap(catalog.imageBytes(path)))
        ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
            val edge = maxOf(info.size.width, info.size.height)
            decoder.setTargetSampleSize((edge / 2048).coerceAtLeast(1))
        }.asImageBitmap()
    }

    override fun close() {
        ui.tasks.whenFinished {
            catalog.close()
            storage?.close()
        }
    }
}

private fun Entry.supportedImage(): Boolean = icon == "image" && when (path.substringAfterLast('.').lowercase()) {
    "tiff" -> false
    "avif" -> Build.VERSION.SDK_INT >= 31
    else -> true
}

class Page(val entry: Entry, val note: NoteLayout? = null, text: String? = null, val image: ImageBitmap? = null,
    val source: String = "", val indexing: Boolean = false, val pending: Boolean = false) {
    var text by mutableStateOf(text)
}
