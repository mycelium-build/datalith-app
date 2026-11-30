package build.mycelium.datalith.native.data

import android.content.ContentResolver
import android.database.ContentObserver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.FileNotFoundException
import java.io.IOException
import uniffi.datalith_android_ffi.DocumentProvider
import uniffi.datalith_android_ffi.Metadata

/**
 * Resolve portable vault paths using provider-assigned IDs, including providers with opaque IDs.
 */
class SafProvider(private val resolver: ContentResolver, private val tree: Uri) : DocumentProvider {
    private data class Item(
        val id: String,
        val name: String,
        val folder: Boolean,
        val metadata: Metadata,
    )

    private val cache = mutableMapOf<String, Item>()
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private val columns =
        arrayOf(
            Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE,
            Document.COLUMN_SIZE,
            Document.COLUMN_LAST_MODIFIED,
        )

    private fun uri(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)

    @Volatile private var onChanged: (() -> Unit)? = null
    private val observed = mutableSetOf<Uri>()
    private val observer =
        object : ContentObserver(null) {
            override fun onChange(selfChange: Boolean) {
                onChanged?.invoke()
            }
        }

    @Synchronized
    fun listen(listener: () -> Unit) {
        onChanged = listener
    }

    @Synchronized
    fun close() {
        onChanged = null
        resolver.unregisterContentObserver(observer)
        observed.clear()
    }

    private fun query(uri: Uri): List<Item> =
        resolver.query(uri, columns, null, null, null)?.use { cursor ->
            cursor.notificationUri?.let { notification ->
                synchronized(this) {
                    if (onChanged != null && observed.add(notification))
                        resolver.registerContentObserver(notification, true, observer)
                }
            }
            buildList {
                while (cursor.moveToNext()) {
                    add(
                        Item(
                            cursor.getString(0),
                            cursor.getString(1),
                            cursor.getString(2) == Document.MIME_TYPE_DIR,
                            Metadata(cursor.getLong(3), cursor.getLong(4) * 1_000_000L),
                        )
                    )
                }
            }
        } ?: throw IOException("Folder access unavailable")

    fun vaultName(): String = query(uri(rootId)).single().name

    private fun child(parent: String, name: String) =
        if (parent.isEmpty()) name else "$parent/$name"

    private fun parent(path: String) = path.substringBeforeLast('/', "")

    private fun id(path: String): String = if (path.isEmpty()) rootId else item(path).id

    private fun item(path: String): Item {
        cache[path]?.let {
            return it
        }
        list(parent(path))
        return cache[path] ?: throw FileNotFoundException(path)
    }

    @Synchronized
    override fun list(directory: String): List<String> {
        val children = query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, id(directory)))
        cache.keys.removeAll { parent(it) == directory }
        for (entry in children) cache[child(directory, entry.name)] = entry
        return children.map { it.name }
    }

    @Synchronized override fun isDirectory(path: String) = path.isEmpty() || item(path).folder

    @Synchronized override fun attributes(path: String) = item(path).metadata

    @Synchronized fun documentUri(path: String): Uri = uri(id(path))

    /** Providers may use opaque IDs and omit the optional findDocumentPath operation. */
    fun relativeDocument(targetId: String): String? {
        val pending = ArrayDeque<Pair<String, String>>()
        val seen = mutableSetOf<String>()
        pending.add("" to rootId)
        while (pending.isNotEmpty()) {
            val (path, directory) = pending.removeFirst()
            if (!seen.add(directory)) continue
            for (entry in
                query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, directory))) {
                if (
                    entry.name in listOf(".", "..") ||
                        entry.name.contains('/') ||
                        entry.name.contains('\\')
                )
                    continue
                val relative = child(path, entry.name)
                if (entry.id == targetId) return relative
                if (entry.folder) pending.add(relative to entry.id)
            }
        }
        return null
    }

    fun stream(path: String) =
        resolver.openInputStream(documentUri(path)) ?: throw IOException("Cannot read document")

    private fun bytes(uri: Uri) =
        resolver.openInputStream(uri)?.use { it.readBytes() }
            ?: throw IOException("Cannot read document")

    @Synchronized override fun read(path: String) = bytes(uri(id(path)))

    private fun create(path: String, mime: String): Uri {
        val directory = parent(path)
        val name = path.substringAfterLast('/')
        if (name in list(directory)) throw IOException("$name already exists")
        val created =
            DocumentsContract.createDocument(resolver, uri(id(directory)), mime, name)
                ?: throw IOException("Cannot create $name")
        try {
            val entry = query(created).single()
            if (entry.name != name) throw IOException("The provider could not create $name")
            cache[path] = entry
        } catch (e: Exception) {
            discardCreated(created, path, e)
            throw e
        }
        return created
    }

    private fun discardCreated(document: Uri, path: String, failure: Exception) {
        cache.remove(path)
        try {
            if (!DocumentsContract.deleteDocument(resolver, document))
                failure.addSuppressed(IOException("Could not remove incomplete document"))
        } catch (cleanup: Exception) {
            failure.addSuppressed(cleanup)
        }
    }

    @Synchronized
    override fun save(path: String, expected: ByteArray?, content: ByteArray) {
        val document =
            if (expected == null)
                create(
                    path,
                    if (path.endsWith(".md", true)) "text/markdown" else "application/octet-stream",
                )
            else
                uri(id(path)).also {
                    if (!bytes(it).contentEquals(expected))
                        throw IOException("This file changed since it was opened")
                }
        try {
            resolver.openOutputStream(document, "wt")?.use { it.write(content) }
                ?: throw IOException("Cannot write $path")
            cache[path] = query(document).single()
        } catch (e: Exception) {
            if (expected == null) discardCreated(document, path, e)
            throw e
        }
    }

    @Synchronized
    override fun mkdir(path: String) {
        create(path, Document.MIME_TYPE_DIR)
    }

    @Synchronized
    override fun rename(from: String, to: String) {
        val destination = parent(to)
        val name = to.substringAfterLast('/')
        if (name in list(destination)) throw IOException("$name already exists")
        val source = uri(id(from))
        if (destination == parent(from)) {
            DocumentsContract.renameDocument(resolver, source, name)
                ?: throw IOException("Cannot rename $from")
        } else {
            require(from.substringAfterLast('/') == name) { "Move and rename separately" }
            DocumentsContract.moveDocument(
                resolver,
                source,
                uri(id(parent(from))),
                uri(id(destination)),
            ) ?: throw IOException("Cannot move $from")
        }
        cache.clear()
    }
}
