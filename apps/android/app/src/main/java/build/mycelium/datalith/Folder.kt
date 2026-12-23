package build.mycelium.datalith

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import build.mycelium.datalith.core.*
import java.io.IOException
import java.util.UUID

/** Keep provider document IDs opaque. Relative paths are only for display and link resolution. */
class Folder(private val resolver: ContentResolver, val tree: Uri) : DocumentProvider {
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    private val children = mutableMapOf<String, Uri>()
    private val root = document(rootId)
    val name = resolver.query(root, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException(text(TextKey.UNAVAILABLE))

    val writable = resolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }

    @Synchronized override fun list(): List<DocumentInfo> {
        val entries = mutableListOf<DocumentInfo>()
        val files = mutableMapOf<String, Uri>()
        val visited = mutableSetOf<String>()
        fun visit(id: String, prefix: String) {
            if (!visited.add(id)) throw VaultException.Unavailable()
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
            val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE)
            val pending = mutableListOf<Pair<String, String>>()
            resolver.query(uri, columns, null, null, null)?.use {
                while (it.moveToNext()) {
                    val child = it.getString(0)
                    val name = it.getString(1)
                    if (name.startsWith('.')) continue
                    if ('/' in name) throw VaultException.Unavailable()
                    val path = prefix + name
                    if (files.put(path, document(child)) != null) throw VaultException.Conflict()
                    val directory = it.getString(2) == Document.MIME_TYPE_DIR
                    entries.add(DocumentInfo(path, directory))
                    if (directory) {
                        pending.add(child to "$path/")
                    }
                }
            } ?: throw IOException(text(TextKey.UNAVAILABLE))
            pending.forEach { (child, path) -> visit(child, path) }
        }
        visit(rootId, "")
        children.clear()
        children.putAll(files)
        return entries
    }

    private fun parent(path: String) = path.substringBeforeLast('/', "").let {
        if (it.isEmpty()) root else children.getValue(it)
    }

    private fun nameOf(uri: Uri) = resolver.query(uri, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw VaultException.Unavailable()

    private fun bytes(uri: Uri) = resolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw VaultException.Unavailable()

    @Synchronized fun uri(path: String) = children.getValue(path)

    @Synchronized override fun read(path: String) = bytes(children.getValue(path))

    private fun remove(uri: Uri) {
        if (!DocumentsContract.deleteDocument(resolver, uri)) throw VaultException.Unavailable()
    }

    private fun stage(directory: Uri, name: String, folder: Boolean, data: ByteArray): Uri {
        val mime = if (folder) Document.MIME_TYPE_DIR else "application/octet-stream"
        val uri = DocumentsContract.createDocument(resolver, directory, mime, name)
            ?: throw VaultException.Unavailable()
        try {
            if (nameOf(uri) != name) throw VaultException.Conflict()
            if (!folder) {
                resolver.openOutputStream(uri, "wt")?.use { it.write(data) } ?: throw VaultException.Unavailable()
                if (!bytes(uri).contentEquals(data)) throw VaultException.Unavailable()
            }
            return uri
        } catch (failure: Exception) {
            runCatching { remove(uri) }
            throw failure
        }
    }

    private fun renamed(uri: Uri, name: String): Uri =
        DocumentsContract.renameDocument(resolver, uri, name) ?: throw VaultException.Unavailable()

    // SAF has no conditional replace. Never truncate the original. Keep it until the
    // replacement is verified and put it back on failure without replacing a newcomer.
    @Synchronized override fun write(path: String, expected: ByteArray, data: ByteArray) {
        val original = children.getValue(path)
        list()
        if (children[path] != original) throw VaultException.Conflict()
        val name = path.substringAfterLast('/')
        val staged = stage(parent(path), "Datalith-draft-" + UUID.randomUUID(), false, data)
        var backup: Uri? = null
        var installed: Uri? = null
        try {
            if (!bytes(original).contentEquals(expected)) throw VaultException.Conflict()
            backup = renamed(original, "Datalith-backup-" + UUID.randomUUID())
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            list()
            if (path in children) throw VaultException.Conflict()
            installed = renamed(staged, name)
            if (nameOf(installed) != name || !bytes(installed).contentEquals(data)) throw VaultException.Conflict()
            children[path] = installed
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            remove(backup)
        } catch (failure: Exception) {
            if (installed == null) runCatching { remove(staged) }
            if (backup != null) {
                list()
                if (path !in children) children[path] = renamed(backup, name)
            }
            throw failure
        }
    }

    @Synchronized override fun create(path: String, folder: Boolean, data: ByteArray) {
        list()
        if (path in children) throw VaultException.Conflict()
        children[path] = stage(parent(path), path.substringAfterLast('/'), folder, data)
    }

    @Synchronized override fun rename(from: String, to: String) {
        list()
        if (to in children) throw VaultException.Conflict()
        val src = children.getValue(from)
        val name = to.substringAfterLast('/')
        val moved = if (parent(from) == parent(to)) renamed(src, name) else {
            if (from.substringAfterLast('/') != name) throw VaultException.Unavailable()
            DocumentsContract.moveDocument(resolver, src, parent(from), parent(to)) ?: throw VaultException.Unavailable()
        }
        list()
        if (nameOf(moved) != name) throw VaultException.Conflict()
    }

    @Synchronized override fun delete(path: String, expected: ByteArray?) {
        val uri = children.getValue(path)
        list()
        if (children[path] != uri) throw VaultException.Conflict()
        val name = path.substringAfterLast('/')
        val staged = renamed(uri, "Datalith-delete-" + UUID.randomUUID())
        try {
            if (expected != null) {
                if (!bytes(staged).contentEquals(expected)) throw VaultException.Conflict()
            } else {
                val contents = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(staged))
                resolver.query(contents, arrayOf(Document.COLUMN_DOCUMENT_ID), null, null, null)?.use {
                    if (it.moveToFirst()) throw VaultException.Conflict()
                } ?: throw VaultException.Unavailable()
            }
            remove(staged)
            children.remove(path)
        } catch (failure: Exception) {
            list()
            if (path !in children) children[path] = renamed(staged, name)
            throw failure
        }
    }
}
