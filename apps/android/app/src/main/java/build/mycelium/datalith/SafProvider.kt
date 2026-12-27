package build.mycelium.datalith

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import build.mycelium.datalith.core.*

/** Only the provider knows how a relative path maps to an Android document ID. */
class SafProvider(private val resolver: ContentResolver, private val tree: Uri) : DocumentProvider {
    private val root = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    private val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
    @Volatile private var documents = emptyMap<String, Uri>()

    val name = resolver.query(document(root), columns, null, null, null)?.use {
        if (it.moveToFirst()) it.getString(1) else null
    } ?: throw VaultException.Unavailable()

    override fun list(): List<DocumentInfo> {
        val entries = mutableListOf<DocumentInfo>()
        val files = mutableMapOf<String, Uri>()
        val pending = ArrayDeque<Pair<String, String>>()
        val seen = mutableSetOf<String>()
        pending.add(root to "")
        while (pending.isNotEmpty()) {
            val (id, prefix) = pending.removeFirst()
            if (!seen.add(id)) throw VaultException.Unavailable()
            children(id) { child, name, folder ->
                val path = prefix + name
                if (files.put(path, document(child)) != null) throw VaultException.Unavailable()
                entries.add(DocumentInfo(path, folder))
                if (folder && !name.startsWith('.')) pending.add(child to "$path/")
            }
        }
        documents = files
        return entries
    }

    private fun children(id: String, visit: (String, String, Boolean) -> Unit) {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
        val rows = resolver.query(uri, columns, null, null, null) ?: throw VaultException.Unavailable()
        rows.use {
            while (it.moveToNext()) {
                val name = it.getString(1)
                if (name.isNullOrEmpty() || '/' in name || '\\' in name) throw VaultException.Unavailable()
                visit(it.getString(0), name, it.getString(2) == Document.MIME_TYPE_DIR)
            }
            if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING) ||
                it.extras.containsKey(DocumentsContract.EXTRA_ERROR)) throw VaultException.Unavailable()
        }
    }

    override fun read(path: String): ByteArray {
        val uri = documents[path] ?: throw VaultException.Unavailable()
        return resolver.openInputStream(uri)?.use { it.readBytes() } ?: throw VaultException.Unavailable()
    }

    override fun write(path: String, expected: ByteArray, data: ByteArray) = throw VaultException.ReadOnly()
    override fun create(path: String, folder: Boolean, data: ByteArray) = throw VaultException.ReadOnly()
    override fun rename(from: String, to: String) = throw VaultException.ReadOnly()
    override fun delete(path: String, expected: ByteArray?) = throw VaultException.ReadOnly()
}
