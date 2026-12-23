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
                    val directory = it.getString(2) == Document.MIME_TYPE_DIR
                    val path = prefix + if (name.isNullOrEmpty() || '/' in name) ".unlisted" else name
                    entries.add(DocumentInfo(path, directory))
                    if (name.isNullOrEmpty() || '/' in name) continue
                    if (files.put(path, document(child)) != null) throw VaultException.Conflict()
                    if (name.startsWith('.') || '\\' in name) continue
                    if (directory) {
                        pending.add(child to "$path/")
                    }
                }
                if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING)) throw VaultException.Unavailable()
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

    // A provider can reassign an ID. Check just this directory before mutating
    // a cached handle. A null cursor or an ambiguous name must never mean "free".
    private fun child(directory: Uri, name: String): Uri? {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(directory))
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME)
        val rows = resolver.query(uri, columns, null, null, null) ?: throw VaultException.Unavailable()
        return rows.use {
            var match: Uri? = null
            while (it.moveToNext()) {
                if (it.getString(1) != name) continue
                if (match != null) throw VaultException.Conflict()
                match = document(it.getString(0))
            }
            if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING)) throw VaultException.Unavailable()
            match
        }
    }

    private fun lookup(path: String) = child(parent(path), path.substringAfterLast('/'))

    private fun checked(path: String): Uri {
        val previous = children.getValue(path)
        if (lookup(path) != previous) throw VaultException.Conflict()
        return previous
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

    /** A provider can adjust a name instead of refusing it. Put the old one back and fail. */
    private fun renamed(uri: Uri, name: String): Uri {
        val old = nameOf(uri)
        val moved = DocumentsContract.renameDocument(resolver, uri, name) ?: throw VaultException.Unavailable()
        try {
            if (nameOf(moved) != name) throw VaultException.Conflict()
            return moved
        } catch (failure: Throwable) {
            runCatching { DocumentsContract.renameDocument(resolver, moved, old) }.onFailure(failure::addSuppressed)
            throw failure
        }
    }

    // SAF has no conditional replace. Never truncate the original. Keep it until the
    // replacement is verified and put it back on failure without replacing a newcomer.
    @Synchronized override fun write(path: String, expected: ByteArray, data: ByteArray) {
        val original = checked(path)
        val name = path.substringAfterLast('/')
        val staged = stage(parent(path), "Datalith-draft-" + UUID.randomUUID(), false, data)
        var backup: Uri? = null
        var installed: Uri? = null
        try {
            if (!bytes(original).contentEquals(expected)) throw VaultException.Conflict()
            backup = renamed(original, "Datalith-backup-" + UUID.randomUUID())
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            if (lookup(path) != null) throw VaultException.Conflict()
            installed = renamed(staged, name)
            if (nameOf(installed) != name || !bytes(installed).contentEquals(data)) throw VaultException.Conflict()
            children[path] = installed
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            remove(backup)
        } catch (failure: Exception) {
            if (installed == null) runCatching { remove(staged) }
            if (backup != null) {
                if (lookup(path) == null) children[path] = renamed(backup, name)
            }
            throw failure
        }
    }

    @Synchronized override fun create(path: String, folder: Boolean, data: ByteArray) {
        if (lookup(path) != null) throw VaultException.Conflict()
        children[path] = stage(parent(path), path.substringAfterLast('/'), folder, data)
    }

    private fun move(uri: Uri, from: Uri, to: Uri) =
        DocumentsContract.moveDocument(resolver, uri, from, to) ?: throw VaultException.Unavailable()

    @Synchronized override fun rename(from: String, to: String) {
        if (lookup(to) != null) throw VaultException.Conflict()
        val src = checked(from)
        val name = to.substringAfterLast('/')
        val moved = if (parent(from) == parent(to)) renamed(src, name) else {
            if (from.substringAfterLast('/') != name) throw VaultException.Unavailable()
            val there = move(src, parent(from), parent(to))
            try {
                if (nameOf(there) != name) throw VaultException.Conflict()
            } catch (failure: Throwable) {
                runCatching { renamed(move(there, parent(to), parent(from)), name) }.onFailure(failure::addSuppressed)
                throw failure
            }
            there
        }
        children.relocate(from, to, moved) { lookup(it) ?: throw VaultException.Unavailable() }
    }

    @Synchronized override fun delete(path: String, expected: ByteArray?) {
        val uri = checked(path)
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
            if (lookup(path) == null) children[path] = renamed(staged, name)
            throw failure
        }
    }
}

// A directory move can invalidate every opaque handle below it.
internal fun <T> MutableMap<String, T>.relocate(from: String, to: String, moved: T, resolve: (String) -> T) {
    val descendants = keys.filter { it.startsWith("$from/") }.sortedBy { it.length }
    remove(from)
    put(to, moved)
    for (old in descendants) {
        val path = to + old.removePrefix(from)
        remove(old)
        put(path, resolve(path))
    }
}
