package build.mycelium.datalith.native.data

import android.content.Context
import android.net.Uri
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*

data class TreeRow(val entry: Entry, val depth: Int)

data class Document(val path: String, val source: String, val blocks: List<Block>)

class VaultRepository
private constructor(
    val recent: Recent,
    private val provider: SafProvider,
    private val vault: Vault,
) {
    companion object {
        suspend fun open(context: Context, grant: String) =
            withContext(Dispatchers.IO) {
                val provider = SafProvider(context.contentResolver, Uri.parse(grant))
                VaultRepository(
                    Recent(grant, provider.vaultName()),
                    provider,
                    Vault.open(grant, provider, context.cacheDir.path),
                )
            }
    }

    suspend fun tree(expanded: Set<String>) =
        withContext(Dispatchers.IO) {
            buildList {
                fun children(folder: String, depth: Int) {
                    for (entry in vault.tree(folder)) {
                        add(TreeRow(entry, depth))
                        if (entry.kind == EntryKind.FOLDER && entry.path in expanded)
                            children(entry.path, depth + 1)
                    }
                }
                children("", 0)
            }
        }

    suspend fun document(path: String) =
        withContext(Dispatchers.IO) {
            val text = vault.read(path)
            Document(
                path,
                text,
                if (path.endsWith(".md", true)) vault.renderMarkdown(text) else emptyList(),
            )
        }

    suspend fun render(text: String) = withContext(Dispatchers.IO) { vault.renderMarkdown(text) }

    suspend fun save(path: String, expected: String, text: String) =
        withContext(Dispatchers.IO) { vault.write(path, expected, text) }

    suspend fun search(query: String) = withContext(Dispatchers.IO) { vault.search(query) }

    suspend fun resolve(target: String) = withContext(Dispatchers.IO) { vault.resolve(target) }

    suspend fun suggest(prefix: String, path: String) =
        withContext(Dispatchers.IO) { vault.suggestWikiLinks(prefix, path) }

    suspend fun events(listener: ChangeListener) =
        withContext(Dispatchers.IO) { vault.events(listener) }

    fun onProviderChange(listener: () -> Unit) = provider.listen(listener)

    suspend fun refresh() = withContext(Dispatchers.IO) { vault.refresh() }

    suspend fun close() =
        withContext(Dispatchers.IO) {
            provider.close()
            vault.close()
        }
}
