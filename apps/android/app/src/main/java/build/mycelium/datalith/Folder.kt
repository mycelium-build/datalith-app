package build.mycelium.datalith

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import build.mycelium.datalith.core.*
import java.io.IOException
import java.io.File
import java.text.Normalizer
import org.json.JSONObject

/** Keep provider document IDs opaque. Relative paths are only for display and link resolution. */
class Folder(context: Context, val tree: Uri, private val checkpoint: (String) -> Unit = {}) : DocumentProvider {
    // Calls overlap, and a vault can reopen while an earlier instance still writes. One mutation
    // runs at a time. Slow reads and listings stay outside the lock, so that they never delay a save.
    private companion object {
        val lock = Any()
        var mutations = 0
    }

    private inline fun <T> mutating(action: () -> T) = synchronized(lock) {
        mutations++
        recover()
        action()
    }

    private val resolver = context.contentResolver
    private val journal = FileJournal(File(context.noBackupFilesDir, "provider-journal"), tree)
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    private val children = mutableMapOf<String, Uri>()
    private val root = document(rootId)
    val name = resolver.query(root, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException(text(TextKey.UNAVAILABLE))

    val writable = resolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }

    init { synchronized(lock) { tryRecover() } }

    override fun list(): List<DocumentInfo> {
        repeat(2) {
            val before = synchronized(lock) {
                tryRecover()
                mutations
            }
            val listing = runCatching { walk() }
            // A listing that crossed a mutation can hold its temporary names.
            synchronized(lock) { if (mutations == before) return publish(listing.getOrThrow()) }
        }
        return synchronized(lock) {
            tryRecover()
            publish(walk())
        }
    }

    private fun publish(listing: Pair<List<DocumentInfo>, Map<String, Uri>>): List<DocumentInfo> {
        children.clear()
        children.putAll(listing.second)
        return listing.first
    }

    private fun walk(): Pair<List<DocumentInfo>, Map<String, Uri>> {
        val entries = mutableListOf<DocumentInfo>()
        val files = mutableMapOf<String, Uri>()
        val visited = mutableSetOf<String>()
        fun visit(id: String, prefix: String, creatable: Boolean) {
            if (!visited.add(id)) throw VaultException.Unavailable()
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
            val columns = arrayOf(
                Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS,
            )
            val pending = mutableListOf<() -> Unit>()
            resolver.query(uri, columns, null, null, null)?.use {
                while (it.moveToNext()) {
                    val child = it.getString(0)
                    val name = it.getString(1)
                    val directory = it.getString(2) == Document.MIME_TYPE_DIR
                    val path = prefix + if (name.isNullOrEmpty() || '/' in name) ".unlisted" else name
                    val flags = it.getInt(3)
                    entries.add(described(path, directory, flags, creatable))
                    if (name.isNullOrEmpty() || '/' in name) continue
                    if (files.put(path, document(child)) != null) throw VaultException.Conflict()
                    if (name.startsWith('.') || '\\' in name) continue
                    if (directory) {
                        pending.add { visit(child, "$path/", flags and Document.FLAG_DIR_SUPPORTS_CREATE != 0) }
                    }
                }
                if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING)) throw VaultException.Unavailable()
            } ?: throw IOException(text(TextKey.UNAVAILABLE))
            pending.forEach { it() }
        }
        visit(rootId, "", true)
        return entries to files
    }

    private fun parent(path: String) = path.substringBeforeLast('/', "").let {
        if (it.isEmpty()) root else children.getValue(it)
    }

    // A provider can reassign an ID. Check just this directory before mutating
    // a cached handle. A null cursor or an ambiguous name must never mean "free".
    private fun siblings(directory: Uri): List<Pair<String?, Uri>> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(directory))
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME)
        val rows = resolver.query(uri, columns, null, null, null) ?: throw VaultException.Unavailable()
        return rows.use {
            val found = mutableListOf<Pair<String?, Uri>>()
            while (it.moveToNext()) found.add(it.getString(1) to document(it.getString(0)))
            if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING)) throw VaultException.Unavailable()
            found
        }
    }

    private fun child(directory: Uri, name: String): Uri? {
        val matches = siblings(directory).filter { it.first == name }
        if (matches.size > 1) throw VaultException.Conflict()
        return matches.firstOrNull()?.second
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

    private fun digest(uri: Uri) = resolver.openInputStream(uri)?.use { digest(it) }
        ?: throw VaultException.Unavailable()

    fun uri(path: String) = synchronized(lock) { children.getValue(path) }

    // A save replaces the file, never its bytes: a read gets one text or the other. Between the
    // two there is no file, so a failure is only certain once no mutation is running.
    override fun read(path: String) = try {
        bytes(uri(path))
    } catch (_: Exception) {
        synchronized(lock) { bytes(uri(path)) }
    }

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
                checkpoint("created")
                resolver.openOutputStream(uri, "wt")?.use { it.write(data) } ?: throw VaultException.Unavailable()
                if (!bytes(uri).contentEquals(data)) throw VaultException.Unavailable()
            }
            return uri
        } catch (failure: Throwable) {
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

    // Reading must stay possible when a repair is not. Mutations wait for it.
    private fun tryRecover() { runCatching { recover() } }

    private fun recover() {
        val op = journal.pending()
        if (op != null) {
            if (!writable) throw VaultException.ReadOnly()
            mutations++
            replay(op)
        }
        journal.finish()
    }

    /**
     * Ends an interrupted save or delete with the note under its own name, complete.
     * Every step can be interrupted in turn: it starts again from what the folder holds.
     */
    private fun replay(op: JSONObject) {
        val path = op.getString("path")
        val name = path.substringAfterLast('/')
        val technical = listOf(op.getString("backup"), op.getString("draft"))
        val directory = home(path.substringBeforeLast('/', ""), technical) ?: return
        // Creation commits only at rename. A kill before publication leaves the source
        // (or the private editor draft) intact. Never retry under a newly occupied name.
        if (op.has("new") && !op.has("old")) {
            child(directory, technical[1])?.let(::remove)
            return
        }
        var note = child(directory, name)
        var (backup, draft) = technical.map { child(directory, it) }
        if (note == null && backup != null) {
            note = restored(backup, directory, name)
            backup = null
        }
        if (note == null && !op.has("new") && !op.has("old")) {
            note = stage(directory, name, true, byteArrayOf())
        } else if (note == null) {
            // The draft of a delete is written here, from the private copy.
            val saving = op.has("new")
            if (draft != null && digest(draft) != op.getString(if (saving) "new" else "old")) {
                remove(draft)
                draft = null
            }
            if (draft == null && !saving) draft = stage(directory, technical[1], false, journal.deletedBytes())
            checkpoint("replay-drafted")
            if (draft != null) note = restored(draft, directory, name)
            draft = null
        }
        checkpoint("replay-restored")
        if (note != null) children[path] = note
        // Another app can have written here meanwhile. Its text stays, and ours goes beside it.
        val current = note?.let { runCatching { digest(it) }.getOrNull() }
        val foreign = note != null && op.has("old") &&
            (current == null || current != op.getString("old") && current != op.optString("new"))
        val unsaved = foreign && draft != null && digest(draft) == op.optString("new")
        if (backup != null) {
            val spent = if (op.has("old")) digest(backup) == op.getString("old") && (unsaved || !foreign)
                else siblings(backup).isEmpty()
            if (spent) remove(backup) else renamed(backup, freeName(directory, name))
        }
        when {
            unsaved -> renamed(draft!!, freeName(directory, name))
            draft != null -> remove(draft)
        }
        checkpoint("cleaned")
    }

    /** The folder of an interrupted operation, also when it was moved since. */
    private fun home(parent: String, technical: List<String>): Uri? {
        val expected = parent.split('/').filter { it.isNotEmpty() }
            .fold(root as Uri?) { directory, part -> directory?.let { child(it, part) } }
        if (expected != null && siblings(expected).any { it.first in technical }) return expected
        val files = walk().second
        val found = files.keys.firstOrNull { it.substringAfterLast('/') in technical } ?: return expected
        return found.substringBeforeLast('/', "").let { if (it.isEmpty()) root else files.getValue(it) }
    }

    private fun restored(uri: Uri, directory: Uri, name: String) = try {
        renamed(uri, name)
    } catch (_: VaultException.Conflict) {
        renamed(uri, freeName(directory, name))
    }

    /** The core's rule for a taken name. Shared storage ignores case and Unicode composition. */
    private fun freeName(directory: Uri, name: String): String {
        fun key(name: String) = Normalizer.normalize(name, Normalizer.Form.NFC).lowercase()
        val taken = siblings(directory).mapNotNull { it.first?.let(::key) }
        val dot = name.lastIndexOf('.').takeIf { it >= 0 } ?: name.length
        return generateSequence(1) { it + 1 }.map { "${name.take(dot)} $it${name.drop(dot)}" }
            .first { key(it) !in taken }
    }

    override fun write(path: String, expected: ByteArray, data: ByteArray) = mutating {
        val original = checked(path)
        val op = journal.begin(path, expected, data)
        var staged: Uri? = null
        try {
            checkpoint("prepared")
            staged = stage(parent(path), op.getString("draft"), false, data)
            checkpoint("staged")
            if (!bytes(original).contentEquals(expected)) throw VaultException.Conflict()
            val backup = renamed(original, op.getString("backup"))
            checkpoint("backed-up")
            if (!bytes(backup).contentEquals(expected) || lookup(path) != null) throw VaultException.Conflict()
            children[path] = renamed(staged, path.substringAfterLast('/'))
        } catch (failure: Throwable) {
            // The caller still has this text. Only a kill leaves the draft to the journal.
            staged?.let { runCatching { remove(it) } }
            runCatching { recover() }.onFailure(failure::addSuppressed)
            throw failure
        }
        checkpoint("installed")
        // The new text is in place. A backup that cannot be removed now stays in the journal for later.
        tryRecover()
    }

    override fun create(path: String, folder: Boolean, data: ByteArray) = mutating {
        if (lookup(path) != null) throw VaultException.Conflict()
        val directory = parent(path)
        val name = path.substringAfterLast('/')
        if (folder || data.isEmpty()) {
            children[path] = stage(directory, name, folder, data)
            return@mutating
        }
        val op = journal.begin(path, null, data)
        try {
            val temporary = stage(directory, op.getString("draft"), false, data)
            checkpoint("copy-staged")
            if (lookup(path) != null) throw VaultException.Conflict()
            children[path] = renamed(temporary, name)
            checkpoint("copy-installed")
        } finally {
            tryRecover()
        }
    }

    private fun move(uri: Uri, from: Uri, to: Uri) =
        DocumentsContract.moveDocument(resolver, uri, from, to) ?: throw VaultException.Unavailable()

    override fun rename(from: String, to: String) = mutating {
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
        checkpoint("renamed")
        children.relocate(from, to, moved) { lookup(it) ?: throw VaultException.Unavailable() }
    }

    override fun delete(path: String, expected: ByteArray?) = mutating {
        val uri = checked(path)
        val op = journal.begin(path, expected, null)
        try {
            checkpoint("prepared")
            val staged = renamed(uri, op.getString("backup"))
            checkpoint("moved")
            val unchanged = if (expected != null) bytes(staged).contentEquals(expected) else siblings(staged).isEmpty()
            if (!unchanged) throw VaultException.Conflict()
            remove(staged)
            checkpoint("removed")
            journal.finish()
        } catch (failure: Throwable) {
            runCatching { recover() }.onFailure(failure::addSuppressed)
            throw failure
        }
        children.remove(path)
        Unit
    }
}

/** Restoring creates a file beside its final name, then renames it. Say so when the provider supports neither. */
internal fun described(path: String, directory: Boolean, flags: Int, creatable: Boolean) = DocumentInfo(
    path, directory,
    available = flags and Document.FLAG_PARTIAL == 0,
    canRecreate = if (creatable && flags and Document.FLAG_SUPPORTS_RENAME != 0) null else false,
)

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
