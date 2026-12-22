package build.mycelium.datalith

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import build.mycelium.datalith.core.*
import java.io.IOException

/** Keep provider document IDs opaque. Relative paths are only for display and link resolution. */
class Folder(private val resolver: ContentResolver, val tree: Uri) {
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    private val children = mutableMapOf<String, Uri>()
    private val root = document(rootId)
    val name = resolver.query(root, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException(text(TextKey.UNAVAILABLE))

    fun scan(): List<Entry> {
        val folders = mutableListOf<String>()
        val files = mutableMapOf<String, Uri>()
        val visited = mutableSetOf<String>()
        fun visit(id: String, prefix: String) {
            if (!visited.add(id)) return
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
            val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
            val pending = mutableListOf<Pair<String, String>>()
            resolver.query(uri, columns, null, null, null)?.use {
                while (it.moveToNext()) {
                    val child = it.getString(0)
                    val name = it.getString(1)
                    if (name.startsWith('.') || '/' in name) continue
                    val path = prefix + name
                    if (it.getString(2) == Document.MIME_TYPE_DIR) {
                        folders.add(path)
                        pending.add(child to "$path/")
                    } else files[path] = document(child)
                }
            } ?: throw IOException(text(TextKey.UNAVAILABLE))
            pending.forEach { (child, path) -> visit(child, path) }
        }
        visit(rootId, "")
        children.clear()
        children.putAll(files)
        return fileTree(files.keys.toList(), folders)
    }

    fun read(path: String): String = resolver.openInputStream(children.getValue(path))
        ?.use { it.readBytes().decodeToString(throwOnInvalidSequence = true) }
        ?: throw IOException(text(TextKey.UNAVAILABLE))

    fun write(path: String, expected: String, data: String) {
        if (read(path) != expected) throw IOException(text(TextKey.CONFLICT))
        resolver.openOutputStream(children.getValue(path), "wt")?.use { it.write(data.toByteArray()) }
            ?: throw IOException(text(TextKey.UNAVAILABLE))
    }

    fun create(kind: TextKey, name: String): String? {
        val mime = if (kind == TextKey.NEW_FOLDER) Document.MIME_TYPE_DIR else "application/octet-stream"
        val uri = DocumentsContract.createDocument(resolver, root, mime, name)
            ?: throw IOException(text(TextKey.UNAVAILABLE))
        if (kind == TextKey.NEW_BASE) {
            resolver.openOutputStream(uri)?.bufferedWriter()?.use {
                it.write("views:\n  - type: table\n    name: Table\n")
            } ?: throw IOException(text(TextKey.UNAVAILABLE))
        }
        return DocumentsContract.getDocumentId(uri)
    }

    fun pathOf(id: String?) = children.entries.firstOrNull { DocumentsContract.getDocumentId(it.value) == id }?.key
}
