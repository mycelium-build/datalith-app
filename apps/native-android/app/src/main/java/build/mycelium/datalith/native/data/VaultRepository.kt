package build.mycelium.datalith.native.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import build.mycelium.datalith.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*


data class Document(
    val path: String,
    val source: String,
    val blocks: List<Block>,
    val todo: TodoPage? = null,
    val base: BaseDocument? = null,
)

data class BaseDocument(
    val views: List<BaseViewInfo> = emptyList(),
    val selected: BaseViewInfo? = null,
    val page: BasePage? = null,
    val error: String? = null,
    val loading: Boolean = false,
    val graph: GraphSession? = null,
    val widthSamples: List<String> = emptyList(),
)

/** Layout coordinates survive navigation with their native simulation. */
class GraphSession(private val page: GraphPage) {
    val model = page.model
    var positions = model.nodes.map { it.position }
        private set

    suspend fun advance(pinned: UInt?, target: GraphPoint?): GraphFrame {
        val frame = withContext(Dispatchers.IO) { page.layout.advance(pinned, target) }
        positions = frame.positions
        return frame
    }
}

fun isTodoPath(path: String) =
    path.endsWith(".todotxt", true) || path.substringAfterLast('/').equals("todo.txt", true)

fun defaultTodoQuery() =
    TodoQuery("", TodoStatus.ALL, null, emptyList(), TodoSort.DATE, false, emptyList())

/**
 * The screens not moved to the core yet, over the old namespace's `Vault` that wraps the core's
 * own catalog (the legacy bridge, architecture §9.1). The core opened the vault and owns it; this
 * only reads and writes documents. [key] names the vault in the old preferences: its grant, or
 * [DOCUMENTATION_KEY].
 */
class VaultRepository
internal constructor(
    val key: String,
    val name: String,
    val readOnly: Boolean,
    private val provider: SafProvider?,
    private val handle: Vault,
    private val covers: CoverCache,
) {
    private val vault: Vault
        get() {
            if (BuildConfig.DEBUG && Looper.myLooper() == Looper.getMainLooper())
                throw IllegalStateException("Vault FFI called on the main thread")
            return handle
        }

    companion object {
        suspend fun persistGrant(context: Context, uri: Uri) =
            withContext(Dispatchers.IO) {
                val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
                try {
                    context.contentResolver.takePersistableUriPermission(
                        uri,
                        read or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                    )
                } catch (_: SecurityException) {
                    context.contentResolver.takePersistableUriPermission(uri, read)
                }
            }

    }

    /** The paths that are no longer files of the vault. */
    suspend fun missingFiles(paths: List<String>): Set<String> =
        withContext(Dispatchers.IO) {
            paths.filterTo(mutableSetOf()) { path ->
                val saf = provider
                if (saf != null) runCatching { saf.isDirectory(path) }.getOrDefault(true)
                else runCatching { vault.readBytes(path) }.isFailure
            }
        }

    suspend fun document(
        path: String,
        query: TodoQuery = defaultTodoQuery(),
        view: String? = null,
        viewIndex: Int = 0,
        metadataOnly: Boolean = false,
        previous: BaseDocument? = null,
    ) =
        withContext(Dispatchers.IO) {
            if (isImagePath(path)) return@withContext Document(path, "", emptyList())
            val text = vault.read(path)
            Document(
                path,
                text,
                if (path.endsWith(".md", true)) vault.renderMarkdown(text) else emptyList(),
                if (isTodoPath(path)) queryTodo(text, query) else null,
                if (path.endsWith(".base", true))
                    baseDefinition(path, view, viewIndex).let {
                        if (metadataOnly) it else evaluateBase(path, it, previous)
                    }
                else null,
            )
        }

    // Keep the live force layout when history returns to the same evaluated graph.
    private val graphs = android.util.LruCache<Pair<String, String>, GraphSession>(4)

    private suspend fun loadGraph(path: String, view: String): GraphSession {
        val fresh = vault.graph(path, view)
        val key = path to view
        val previous = graphs.get(key)
        if (previous != null && previous.model == fresh.model) {
            fresh.layout.close()
            return previous
        }
        return GraphSession(fresh).also { graphs.put(key, it) }
    }

    private fun baseDefinition(path: String, name: String?, index: Int): BaseDocument {
        val views =
            try {
                vault.openBase(path)
            } catch (e: FfiException.Failure) {
                return BaseDocument(error = e.reason)
            }
        val selected =
            views.firstOrNull { it.name == name } ?: views.getOrNull(index) ?: views.firstOrNull()
        return BaseDocument(views, selected, loading = selected != null)
    }

    suspend fun evaluateBase(path: String, definition: BaseDocument, previous: BaseDocument?) =
        withContext(Dispatchers.IO) {
            val base =
                BaseDocument(
                    definition.views,
                    definition.selected,
                    error = if (definition.selected == null) definition.error else null,
                )
            val selected = base.selected ?: return@withContext base
            try {
                if (selected.layout == BaseLayout.GRAPH)
                    return@withContext base.copy(graph = loadGraph(path, selected.name))
                val page = vault.queryView(path, selected.name)
                val samples =
                    if (selected.layout == BaseLayout.TABLE) {
                        val longest = page.columns.map { it.label }.toMutableList()
                        for (group in page.groups) for (row in group.rows) {
                            row.cells.forEachIndexed { index, cell ->
                                if (cell.text.length > longest[index].length)
                                    longest[index] = cell.text
                            }
                        }
                        for (summary in page.footer) {
                            val index = page.columns.indexOfFirst { it.key == summary.key }
                            val sample = "${summary.label} · ${summary.operation}"
                            if (index >= 0 && sample.length > longest[index].length)
                                longest[index] = sample
                        }
                        longest.map { it.take(80) }
                    } else emptyList()
                val retained =
                    if (
                        selected.layout == BaseLayout.KANBAN &&
                            previous?.selected == selected &&
                            previous.page?.groupProperty == page.groupProperty
                    ) {
                        retainEmptyColumns(page.groups, previous.page?.groups.orEmpty())
                    } else page.groups
                base.copy(page = page.copy(groups = retained), widthSamples = samples)
            } catch (e: FfiException.Failure) {
                base.copy(error = e.reason)
            }
        }

    suspend fun setCell(
        note: String,
        key: String,
        kind: CellType,
        value: String,
        items: List<BaseListItem>,
    ) =
        withContext(Dispatchers.IO) {
            check(!readOnly)
            vault.setCell(note, key, kind, value, items)
        }

    suspend fun createCard(
        path: String,
        view: String,
        property: String,
        value: String,
        title: String,
    ) =
        withContext(Dispatchers.IO) {
            check(!readOnly)
            vault.createCard(path, view, property, value, title)
        }

    suspend fun media(path: String) =
        withContext(Dispatchers.IO) {
            MediaSource { provider?.stream(path) ?: vault.readBytes(path).inputStream() }
        }

    /** A share of the file at [path]: a note also as its text. */
    suspend fun share(context: Context, path: String): Intent =
        withContext(Dispatchers.IO) {
            val filename = path.substringAfterLast('/')
            val image = isImagePath(path)
            val bytes = provider?.stream(path)?.use { it.readBytes() } ?: vault.readBytes(path)
            val text = if (image) null else bytes.decodeToString()
            val uri =
                provider?.documentUri(path)
                    ?: run {
                        val directory = java.io.File(context.cacheDir, "shared").apply { mkdirs() }
                        val file = java.io.File(directory, path).apply { parentFile?.mkdirs() }
                        file.writeBytes(bytes)
                        androidx.core.content.FileProvider.getUriForFile(
                            context,
                            "${context.packageName}.files",
                            file,
                        )
                    }
            Intent(Intent.ACTION_SEND).apply {
                type =
                    if (image)
                        android.webkit.MimeTypeMap.getSingleton()
                            .getMimeTypeFromExtension(filename.substringAfterLast('.').lowercase())
                            ?: "image/*"
                    else "text/plain"
                putExtra(Intent.EXTRA_SUBJECT, filename)
                if (text != null) putExtra(Intent.EXTRA_TEXT, text)
                putExtra(Intent.EXTRA_STREAM, uri)
                clipData = android.content.ClipData.newRawUri(filename, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
        }

    fun coverPreview(path: String, width: Int) = covers.preview(path, width)

    suspend fun cover(path: String, width: Int) =
        withContext(Dispatchers.IO) {
            val remote = path.startsWith("https://") || path.startsWith("http://")
            val version =
                if (remote) (System.currentTimeMillis() / 86_400_000L).toString()
                else
                    provider?.attributes(path)?.let { "${it.size}/${it.modifiedNs}" }
                        ?: BuildConfig.VERSION_NAME
            covers.load(path, "$key\u0000$path\u0000$version", width) {
                if (remote) {
                    val request = java.net.URL(path).openConnection() as java.net.HttpURLConnection
                    try {
                        request.connectTimeout = 5_000
                        request.readTimeout = 10_000
                        request.inputStream.use { input ->
                            val buffer = ByteArray(16 * 1024)
                            val output = java.io.ByteArrayOutputStream()
                            while (true) {
                                val count = input.read(buffer)
                                if (count < 0) break
                                if (output.size() + count > 16 * 1024 * 1024) return@load null
                                output.write(buffer, 0, count)
                            }
                            output.toByteArray()
                        }
                    } finally {
                        request.disconnect()
                    }
                } else vault.readBytes(path)
            }
        }

    suspend fun render(text: String) = withContext(Dispatchers.IO) { vault.renderMarkdown(text) }

    suspend fun save(path: String, expected: String, text: String) =
        withContext(Dispatchers.IO) { vault.write(path, expected, text) }

    suspend fun awaitIndex() = withContext(Dispatchers.IO) { vault.awaitIndex() }

    suspend fun resolveImage(note: String, target: String) =
        withContext(Dispatchers.IO) { vault.resolveImage(note, target) }

    suspend fun search(query: String) = withContext(Dispatchers.IO) { vault.search(query) }

    suspend fun resolve(target: String) = withContext(Dispatchers.IO) { vault.resolve(target) }

    suspend fun href(current: String, target: String) =
        withContext(Dispatchers.IO) { vault.resolveHref(current, target) }

    suspend fun suggest(prefix: String, path: String) =
        withContext(Dispatchers.IO) { vault.suggestWikiLinks(prefix, path) }

    suspend fun events(listener: ChangeListener) =
        withContext(Dispatchers.IO) { vault.events(listener) }

    /** Lets go of this handle; the core's session keeps the vault. */
    fun close() = handle.close()
}

// Keep absent destinations next to their former neighbours while respecting the engine's sort
// order.
internal fun retainEmptyColumns(
    fresh: List<BaseGroup>,
    previous: List<BaseGroup>,
): List<BaseGroup> {
    val live = fresh.mapTo(mutableSetOf()) { it.valueJson }
    if (previous.all { it.valueJson in live }) return fresh
    val before = mutableMapOf<String?, MutableList<BaseGroup>>()
    var next: String? = null
    for (group in previous.asReversed()) {
        if (group.valueJson in live) next = group.valueJson
        else
            before
                .getOrPut(next) { mutableListOf() }
                .add(group.copy(count = 0uL, rows = emptyList(), aggregates = emptyList()))
    }
    val tail = before[null].orEmpty().asReversed()
    val lastSurvivor = previous.lastOrNull { it.valueJson in live }?.valueJson
    return buildList {
        if (lastSurvivor == null) addAll(tail)
        for (group in fresh) {
            before[group.valueJson]?.let { addAll(it.asReversed()) }
            add(group)
            if (group.valueJson == lastSurvivor) addAll(tail)
        }
    }
}
