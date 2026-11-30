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
                if (grant == documentation.uri)
                    return@withContext VaultRepository(
                        documentation,
                        true,
                        null,
                        Vault.documentation(context.cacheDir.path),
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
        previous: BaseDocument? = null,
    ) =
        withContext(Dispatchers.IO) {
            val text = vault.read(path)
            Document(
                path,
                text,
                if (path.endsWith(".md", true)) vault.renderMarkdown(text) else emptyList(),
                if (isTodoPath(path)) queryTodo(text, query) else null,
                if (path.endsWith(".base", true)) loadBase(path, view, viewIndex, previous)
                else null,
            )
        }

    // Keep the live force layout when history returns to the same evaluated graph.
    private val graphs = android.util.LruCache<Pair<String, String>, GraphSession>(4)

    private fun loadGraph(path: String, view: String): GraphSession {
        val fresh = vault.graph(path, view)
        val key = path to view
        val previous = graphs.get(key)
        if (previous != null && previous.model == fresh.model) {
            fresh.layout.close()
            return previous
        }
        return GraphSession(fresh).also { graphs.put(key, it) }
    }

    private fun loadBase(
        path: String,
        name: String?,
        index: Int,
        previous: BaseDocument?,
    ): BaseDocument {
        val views =
            try {
                vault.openBase(path)
            } catch (e: FfiException.Failure) {
                return BaseDocument(error = e.reason)
            }
        val selected =
            views.firstOrNull { it.name == name } ?: views.getOrNull(index) ?: views.firstOrNull()
        val base = BaseDocument(views, selected)
        if (selected == null) return base
        return try {
            if (selected.layout == BaseLayout.GRAPH)
                return base.copy(graph = loadGraph(path, selected.name))
            val page = vault.queryView(path, selected.name)
            val samples =
                if (selected.layout == BaseLayout.TABLE) {
                    val longest = page.columns.map { it.label }.toMutableList()
                    for (group in page.groups) for (row in group.rows) {
                        row.cells.forEachIndexed { index, cell ->
                            if (cell.text.length > longest[index].length) longest[index] = cell.text
                        }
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

    suspend fun image(path: String) =
        withContext(Dispatchers.IO) {
            val bytes = vault.readBytes(path)
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        }

    suspend fun cover(path: String) =
        withContext(Dispatchers.IO) {
            val bytes =
                if (path.startsWith("https://") || path.startsWith("http://")) {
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
                                if (output.size() + count > 16 * 1024 * 1024)
                                    return@withContext null
                                output.write(buffer, 0, count)
                            }
                            output.toByteArray()
                        }
                    } finally {
                        request.disconnect()
                    }
                } else vault.readBytes(path)
            val options =
                android.graphics.BitmapFactory.Options().apply { inJustDecodeBounds = true }
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            options.inJustDecodeBounds = false
            while (
                maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) >
                    1024
            ) {
                options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
            }
            android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        }

    suspend fun render(text: String) = withContext(Dispatchers.IO) { vault.renderMarkdown(text) }

    suspend fun save(path: String, expected: String, text: String) =
        withContext(Dispatchers.IO) { vault.write(path, expected, text) }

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
