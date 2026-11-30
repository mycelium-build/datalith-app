package build.mycelium.datalith.native.data

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*

data class TreeRow(val entry: Entry, val depth: Int)

data class Document(
    val path: String,
    val source: String,
    val blocks: List<Block>,
    val todo: TodoPage? = null,
)

fun isTodoPath(path: String) =
    path.endsWith(".todotxt", true) || path.substringAfterLast('/').equals("todo.txt", true)

fun defaultTodoQuery() =
    TodoQuery("", TodoStatus.ALL, null, emptyList(), TodoSort.DATE, false, emptyList())

class VaultRepository
private constructor(
    val recent: Recent,
    val readOnly: Boolean,
    private val provider: SafProvider?,
    private val vault: Vault,
) {
    companion object {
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

    suspend fun document(path: String, query: TodoQuery = defaultTodoQuery()) =
        withContext(Dispatchers.IO) {
            val text = vault.read(path)
            Document(
                path,
                text,
                if (path.endsWith(".md", true)) vault.renderMarkdown(text) else emptyList(),
                if (isTodoPath(path)) queryTodo(text, query) else null,
            )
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

    fun onProviderChange(listener: () -> Unit) = provider?.listen(listener)

    suspend fun refresh() = withContext(Dispatchers.IO) { vault.refresh() }

    suspend fun close() =
        withContext(Dispatchers.IO) {
            provider?.close()
            vault.close()
        }
}
