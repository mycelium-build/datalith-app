package build.mycelium.datalith.native.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import build.mycelium.datalith.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*

data class TreeRow(val entry: Entry, val depth: Int)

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

class VaultRepository
private constructor(
    val recent: Recent,
    val readOnly: Boolean,
    private val provider: SafProvider?,
    private val handle: Vault,
    private val covers: CoverCache,
) {
    private val vault: Vault
        get() {
            check(!BuildConfig.DEBUG || Looper.myLooper() != Looper.getMainLooper()) {
                "Vault FFI called on the main thread"
            }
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

        val documentation = Recent("datalith:documentation", "Datalith Documentation")

        suspend fun open(context: Context, grant: String) =
            withContext(Dispatchers.IO) {
                val covers = CoverCache(java.io.File(context.cacheDir, "cover-thumbnails"))
                if (grant == documentation.uri)
                    return@withContext VaultRepository(
                        documentation,
                        true,
                        null,
                        Vault.documentation(context.cacheDir.path),
                        covers,
                    )
                val uri = Uri.parse(grant)
                val permission =
                    context.contentResolver.persistedUriPermissions.firstOrNull {
                        it.uri == uri && it.isReadPermission
                    } ?: throw SecurityException("Folder access was revoked")
                val provider = SafProvider(context.contentResolver, uri)
                VaultRepository(
                    Recent(grant, provider.vaultName()),
                    !permission.isWritePermission,
                    provider,
                    Vault.open(grant, provider, context.cacheDir.path),
                    covers,
                )
            }
    }

    suspend fun tree(expanded: Set<String>, root: String = "") =
        withContext(Dispatchers.IO) {
            buildList {
                fun children(folder: String, depth: Int) {
                    for (entry in vault.tree(folder)) {
                        add(TreeRow(entry, depth))
                        if (entry.kind == EntryKind.FOLDER && entry.path in expanded)
                            children(entry.path, depth + 1)
                    }
                }
                children(root, 0)
            }
        }

    /** Check every ancestor against a fresh listing, including when a whole folder disappeared. */
    suspend fun missingFiles(paths: List<String>): Set<String> =
        withContext(Dispatchers.IO) {
            val listings = mutableMapOf<String, Map<String, Entry>>()
            paths.filterTo(mutableSetOf()) { path ->
                var parent = ""
                val parts = path.split('/')
                parts.withIndex().any { (index, name) ->
                    val entries =
                        listings.getOrPut(parent) { vault.tree(parent).associateBy { it.name } }
                    val entry = entries[name]
                    parent = entry?.path.orEmpty()
                    entry == null || (entry.kind == EntryKind.FOLDER) != (index < parts.lastIndex)
                }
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
                            val label = "${summary.label} · ${summary.operation}"
                            if (index >= 0 && label.length > longest[index].length)
                                longest[index] = label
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

    suspend fun create(path: String, folder: Boolean) =
        withContext(Dispatchers.IO) {
            if (folder) vault.createFolder(path) else vault.createNote(path)
        }

    suspend fun rename(from: String, to: String) =
        withContext(Dispatchers.IO) { vault.rename(from, to) }

    suspend fun duplicate(path: String) = withContext(Dispatchers.IO) { vault.duplicate(path) }

    suspend fun delete(path: String) = withContext(Dispatchers.IO) { vault.delete(path) }

    suspend fun restore(item: DeletedItem) = withContext(Dispatchers.IO) { vault.restore(item) }

    suspend fun folders() =
        withContext(Dispatchers.IO) {
            buildList {
                fun children(parent: String) {
                    for (e in vault.tree(parent)) if (e.kind == EntryKind.FOLDER) {
                        add(e.path)
                        children(e.path)
                    }
                }
                add("")
                children("")
            }
        }

    suspend fun media(path: String) =
        withContext(Dispatchers.IO) {
            MediaSource { provider?.stream(path) ?: vault.readBytes(path).inputStream() }
        }

    suspend fun share(context: Context, doc: Document): Intent =
        withContext(Dispatchers.IO) {
            val filename = doc.path.substringAfterLast('/')
            val image = isImagePath(doc.path)
            val uri =
                provider?.documentUri(doc.path)
                    ?: run {
                        val directory = java.io.File(context.cacheDir, "shared").apply { mkdirs() }
                        val file = java.io.File(directory, doc.path).apply { parentFile?.mkdirs() }
                        file.writeBytes(
                            if (image) vault.readBytes(doc.path) else doc.source.toByteArray()
                        )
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
                if (!image) putExtra(Intent.EXTRA_TEXT, doc.source)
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
            covers.load(path, "${recent.uri}\u0000$path\u0000$version", width) {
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

    suspend fun onProviderChange(listener: () -> Unit) =
        withContext(Dispatchers.IO) { provider?.listen(listener) }

    suspend fun refresh() = withContext(Dispatchers.IO) { vault.refresh() }

    suspend fun close() =
        withContext(Dispatchers.IO) {
            provider?.close()
            vault.close()
        }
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
