package build.mycelium.datalith

import android.content.Context
import android.database.ContentObserver
import android.database.Cursor
import android.os.SystemClock
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import build.mycelium.datalith.core.*
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import java.io.IOException
import java.io.File
import java.text.Normalizer
import org.json.JSONObject

/** The mutation lock covers the gap between backing up the old name and publishing its replacement. */
class SafProvider(context: Context, val tree: Uri, private val cancelled: () -> Boolean = { false }) : DocumentProvider {
    internal class TreeLock { val listing = Any() }

    private companion object {
        val locks = java.util.concurrent.ConcurrentHashMap<Uri, TreeLock>()
    }

    internal val lock = locks.computeIfAbsent(tree) { TreeLock() }

    // A long listing must not starve reads from the active index scan.
    // Writers exclude both listings and reads, always in that order.
    private inline fun <T> exclusive(action: () -> T) = synchronized(lock.listing) {
        synchronized(lock, action)
    }

    private inline fun <T> mutating(action: () -> T) = exclusive {
        if (!writable) throw VaultException.ReadOnly()
        recover()
        action()
    }

    val state = context.vaultState(tree)
    private val resolver = context.contentResolver
    private val journal = FileJournal(File(context.noBackupFilesDir, "provider-journal"), tree)
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    private val children = mutableMapOf<String, Uri>()
    private val root = document(rootId)
    val name = query(root, arrayOf(Document.COLUMN_DISPLAY_NAME)).use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException(text(TextKey.UNAVAILABLE))

    val writable = resolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }

    init { exclusive { tryRecover() } }

    @Volatile var omitted: Set<String> = emptySet()
        private set

    @Volatile internal var preview = emptyList<DocumentInfo>()
        private set
    private var initial = true

    override fun list(): List<DocumentInfo> = synchronized(lock.listing) {
        synchronized(lock) { tryRecover() }
        val files = linkedMapOf<String, Uri>()
        val listing = mutableListOf<DocumentInfo>()
        val pending = ArrayDeque<Pair<String, String>>()
        val visited = mutableSetOf(rootId)
        var publishedAt = 0L
        pending.add(rootId to "")
        while (pending.isNotEmpty()) {
            val (id, prefix) = pending.removeFirst()
            for ((child, info) in children(id, prefix)) {
                if (!info.available || !visited.add(child)) {
                    listing.add(info.copy(available = false))
                    continue
                }
                files[info.path] = document(child)
                listing.add(info)
                if (info.folder && !info.path.removePrefix(prefix).startsWith('.')) pending.add(child to info.path + "/")
            }
            if (initial && pending.isNotEmpty() && SystemClock.elapsedRealtime() - publishedAt >= 120) {
                synchronized(lock) { children.putAll(files) }
                preview = listing.toList()
                publishedAt = SystemClock.elapsedRealtime()
            }
        }
        synchronized(lock) {
            children.clear()
            children.putAll(files)
        }
        initial = false
        preview = emptyList()
        omitted = listing.filterNot { it.available }.mapTo(mutableSetOf()) { it.path }
        listing
    }

    override fun listChildren(parent: String): List<DocumentInfo> = exclusive {
        tryRecover()
        val id = if (parent.isEmpty()) rootId else DocumentsContract.getDocumentId(checked(parent))
        val seen = mutableSetOf(rootId, id)
        val prefix = if (parent.isEmpty()) "" else "$parent/"
        val fresh = mutableMapOf<String, Uri>()
        val listing = children(id, prefix).map { (child, info) ->
            if (!info.available || !seen.add(child)) return@map info.copy(available = false)
            fresh[info.path] = document(child)
            info
        }
        children.replaceChildren(prefix, fresh)
        listing
    }

    private fun query(uri: Uri, projection: Array<String>): Cursor {
        val deadline = SystemClock.elapsedRealtime() + 30_000L
        while (!cancelled() && SystemClock.elapsedRealtime() < deadline) {
            val cursor = resolver.query(uri, projection, null, null, null) ?: throw VaultException.Unavailable()
            var complete = false
            try {
                val extras = cursor.extras
                if (extras.containsKey(DocumentsContract.EXTRA_ERROR)) throw VaultException.Unavailable()
                if (!extras.getBoolean(DocumentsContract.EXTRA_LOADING)) {
                    complete = true
                    return cursor
                }
                waitForListing(cursor, deadline)
            } finally {
                if (!complete) cursor.close()
            }
        }
        throw VaultException.Unavailable()
    }

    // Some providers cancel the refresh as soon as the loading cursor closes.
    private fun waitForListing(cursor: Cursor, deadline: Long) {
        val changed = CountDownLatch(1)
        val observer = object : ContentObserver(null) {
            override fun onChange(selfChange: Boolean) = changed.countDown()
        }
        cursor.registerContentObserver(observer)
        try {
            val retryAt = minOf(deadline, SystemClock.elapsedRealtime() + 2_000L)
            while (!cancelled() && SystemClock.elapsedRealtime() < retryAt) {
                if (changed.await(100, TimeUnit.MILLISECONDS)) break
            }
        } finally {
            cursor.unregisterContentObserver(observer)
        }
    }

    private val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
        Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED)
    private fun children(id: String, prefix: String): Collection<Pair<String, DocumentInfo>> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
        val found = linkedMapOf<String, Pair<String, DocumentInfo>>()
        query(uri, columns).use { rows ->
            while (rows.moveToNext()) {
                val name = rows.getString(1)
                val path = if (name.isNullOrEmpty() || '/' in name || '\\' in name || name == "." || name == "..") {
                    prefix + ".unlisted"
                } else prefix + name
                val child = rows.getString(0).orEmpty()
                val available = child.isNotBlank() && path != prefix + ".unlisted" && path !in found &&
                    rows.getInt(3) and Document.FLAG_PARTIAL == 0
                found[path] = child to rows.documentInfo(path, available)
            }
        }
        return found.values
    }

    private fun Cursor.documentInfo(path: String, available: Boolean): DocumentInfo {
        val size = if (isNull(4)) null else getLong(4).takeIf { it >= 0 }?.toULong()
        val modified = if (isNull(5)) null else TimeUnit.MILLISECONDS.toNanos(getLong(5))
        return DocumentInfo(path, getString(2) == Document.MIME_TYPE_DIR, sizeBytes = size,
            modifiedNs = modified, available = available, weakMetadata = size != null && modified != null && modified > 0)
    }

    private fun parent(path: String) = path.substringBeforeLast('/', "").let {
        if (it.isEmpty()) root else uri(it)
    }

    // A provider can reassign an ID. Check just this directory before mutating
    // a cached handle. A null cursor or an ambiguous name must never mean "free".
    private fun siblings(directory: Uri): List<Pair<String?, Uri>> {
        val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(directory))
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME)
        val rows = query(uri, columns)
        return rows.use {
            val found = mutableListOf<Pair<String?, Uri>>()
            while (it.moveToNext()) found.add(it.getString(1) to document(it.getString(0)))
            found
        }
    }

    private fun child(directory: Uri, name: String): Uri? = child(siblings(directory), name)

    private fun child(listing: List<Pair<String?, Uri>>, name: String): Uri? {
        val matches = listing.filter { it.first == name }
        if (matches.size > 1) throw VaultException.Conflict()
        return matches.firstOrNull()?.second
    }

    private fun lookup(path: String) = child(parent(path), path.substringAfterLast('/'))

    // Android's external storage provider gives a pathname a stable handle, including
    // across replacement. Never parse document IDs or infer that for cloud providers.
    private val local = tree.authority == "com.android.externalstorage.documents"

    private fun preservesName(path: String) = !local || !hasRefusedNameCharacter(path.substringAfterLast('/'))
    private fun checked(path: String): Uri {
        val previous = uri(path)
        if (nameOf(previous) != path.substringAfterLast('/')) throw VaultException.Conflict()
        if (lookup(path) != previous) throw VaultException.Conflict()
        return previous
    }

    private fun nameOf(uri: Uri): String {
        val columns = arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_FLAGS)
        return query(uri, columns).use {
            if (!it.moveToFirst() || it.getInt(1) and Document.FLAG_PARTIAL != 0) throw VaultException.Unavailable()
            it.getString(0)
        }
    }

    private fun bytes(uri: Uri) = resolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw VaultException.Unavailable()

    private fun digest(uri: Uri) = resolver.openInputStream(uri)?.use { digest(it) }
        ?: throw VaultException.Unavailable()

    internal fun shareInboxes() = inboxFolders(SafInbox(rootId, { children(it, "") }, { bytes(document(it)) }))

    internal fun quickInbox(preferred: String?) = mutating {
        // The normal vault listing skips hidden descendants. Keep their exact SAF handles
        // for the journaled create/write, which rechecks the name and original bytes.
        val source = SafInbox(rootId, { children(it, "") }, { bytes(document(it)) }) { path, id ->
            children[path] = document(id)
        }
        source.quickInbox(preferred, ::create, ::write)
    }

    fun hasChildren(path: String) = synchronized(lock) { siblings(uri(path)).isNotEmpty() }

    internal fun listed(path: String) = synchronized(lock) { path in children }
    fun uri(path: String) = synchronized(lock) { children[path] ?: throw VaultException.Unavailable() }
    override fun read(path: String) = synchronized(lock) { bytes(uri(path)) }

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
                overwrite(uri, data)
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
        val op = journal.pending() ?: return
        if (!writable) throw VaultException.ReadOnly()
        val path = op.getString("path")
        val name = path.substringAfterLast('/')
        val directory = path.substringBeforeLast('/', "").split('/').filter { it.isNotEmpty() }
            .fold(root) { folder, part -> child(folder, part) ?: throw VaultException.Unavailable() }
        if (op.has("upload")) {
            recoverUpload(op, directory, name)
            journal.finish()
            return
        }
        val listing = siblings(directory)
        val draft = child(listing, op.getString("draft"))
        val backup = child(listing, op.getString("backup"))
        val original = child(listing, name)
        if (original == null) {
            restoreOriginal(directory, name, op, backup)
        } else if (backup != null) {
            val saved = op.has("new") && digest(original) == op.getString("new")
            if (saved && digest(backup) == op.optString("old")) remove(backup)
            else renamed(backup, freeName(directory, name))
        }
        if (draft != null) remove(draft)
        child(directory, name)?.let { children[path] = it }
        journal.finish()
    }

    private fun restoreOriginal(directory: Uri, name: String, op: JSONObject, backup: Uri?) {
        when {
            backup != null -> renamed(backup, name)
            op.has("new") && op.has("old") -> throw VaultException.Unavailable()
            op.has("new") -> return
            op.has("old") -> stage(directory, name, false, journal.deletedBytes())
            else -> stage(directory, name, true, byteArrayOf())
        }
    }

    /** The core's rule for a taken name. Shared storage ignores case and Unicode composition. */
    private fun freeName(directory: Uri, name: String): String {
        fun key(name: String) = Normalizer.normalize(name, Normalizer.Form.NFC).lowercase()
        val taken = siblings(directory).mapNotNull { it.first?.let(::key) }
        val dot = name.lastIndexOf('.').takeIf { it >= 0 } ?: name.length
        return generateSequence(1) { it + 1 }.map { "${name.take(dot)} $it${name.drop(dot)}" }
            .first { key(it) !in taken }
    }

    private fun overwrite(uri: Uri, data: ByteArray) {
        resolver.openOutputStream(uri, "wt")?.use { it.write(data) } ?: throw VaultException.Unavailable()
        if (!bytes(uri).contentEquals(data)) throw VaultException.Unavailable()
    }

    private fun upload(path: String, uri: Uri, expected: ByteArray, data: ByteArray) {
        if (!bytes(uri).contentEquals(expected)) throw VaultException.Conflict()
        journal.beginUpload(path, uri, expected, data)
        if (!bytes(uri).contentEquals(expected)) {
            journal.finish()
            throw VaultException.Conflict()
        }
        overwrite(uri, data)
        journal.finish()
    }

    private fun recoverUpload(op: JSONObject, directory: Uri, name: String) {
        val path = op.getString("path")
        val data = journal.uploadBytes(op)
        val current = child(directory, name)
        if (current == null) {
            children[path] = stage(directory, name, false, data)
            return
        }
        if (nameOf(current) != name) throw VaultException.Conflict()
        children[path] = current
        if (!resumeUpload(op, current, data)) {
            stage(directory, freeName(directory, name), false, data)
        }
    }

    private fun resumeUpload(op: JSONObject, current: Uri, data: ByteArray): Boolean {
        val actual = bytes(current)
        if (actual.contentEquals(data)) return true
        if (current.toString() != op.getString("upload")) return false
        val partial = actual.size < data.size && actual.indices.all { actual[it] == data[it] }
        if (!partial && digest(actual) != op.optString("old")) return false
        overwrite(current, data)
        return true
    }

    // The editor still holds the latest draft. Leave conflict resolution to it instead
    // of creating a recovery copy of an earlier keystroke.
    internal fun retryUpload(path: String, previous: String, attempted: String) = exclusive {
        val op = journal.pending() ?: return@exclusive
        if (!op.has("upload") || op.getString("path") != path) return@exclusive
        val data = attempted.toByteArray()
        if (op.optString("old") != digest(previous.toByteArray()) || op.getString("new") != digest(data)) {
            throw VaultException.Conflict()
        }
        val restored = resumeUpload(op, checked(path), data)
        journal.finish()
        if (!restored) throw VaultException.Conflict()
    }

    override fun write(path: String, expected: ByteArray, data: ByteArray) = mutating {
        if (!preservesName(path)) throw VaultException.ReadOnly()
        val original = checked(path)
        if (!local) return@mutating upload(path, original, expected, data)
        val backup: Uri
        val installed: Uri
        val op = journal.begin(path, expected, data)
        var staged: Uri? = null
        try {
            staged = stage(parent(path), op.getString("draft"), false, data)
            if (!bytes(original).contentEquals(expected)) throw VaultException.Conflict()
            backup = renamed(original, op.getString("backup"))
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            // ExternalStorageProvider resolves collisions with buildUniqueFile. renamed()
            // rejects and rolls back an adjusted name.
            if (original == backup && lookup(path) != null) throw VaultException.Conflict()
            installed = renamed(staged, path.substringAfterLast('/'))
            if (installed != original) throw VaultException.Conflict()
            children[path] = installed
        } catch (failure: Throwable) {
            // The caller still has this text. Only a kill leaves the draft to the journal.
            staged?.let { runCatching { remove(it) } }
            runCatching { recover() }.onFailure(failure::addSuppressed)
            throw failure
        }
        // We still hold both exact handles. Fall back to the full repair if either changed.
        runCatching {
            if (!bytes(installed).contentEquals(data) || !bytes(backup).contentEquals(expected) ||
                nameOf(backup) != op.getString("backup")) {
                recover()
            } else {
                remove(backup)
                journal.finish()
            }
        }.onFailure { tryRecover() }
        Unit
    }

    override fun create(path: String, folder: Boolean, data: ByteArray) = mutating {
        if (lookup(path) != null) throw VaultException.Conflict()
        val directory = parent(path)
        val name = path.substringAfterLast('/')
        if (folder || data.isEmpty()) {
            children[path] = stage(directory, name, folder, data)
            return@mutating
        }
        if (!local) {
            journal.beginUpload(path, null, null, data)
            var created: Uri? = null
            try {
                created = DocumentsContract.createDocument(resolver, directory, "application/octet-stream", name)
                    ?: throw VaultException.Unavailable()
                if (nameOf(created) != name) throw VaultException.Conflict()
                journal.bindUpload(created)
            } catch (failure: Throwable) {
                journal.finish()
                created?.let { uri ->
                    runCatching { if (bytes(uri).isEmpty()) remove(uri) }.onFailure(failure::addSuppressed)
                }
                throw failure
            }
            overwrite(created, data)
            children[path] = created
            journal.finish()
            return@mutating
        }
        val op = journal.begin(path, null, data)
        try {
            val temporary = stage(directory, op.getString("draft"), false, data)
            if (lookup(path) != null) throw VaultException.Conflict()
            children[path] = renamed(temporary, name)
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
        children.relocate(from, to, moved) { lookup(it) ?: throw VaultException.Unavailable() }
    }

    override fun delete(path: String, expected: ByteArray?) = mutating {
        if (!preservesName(path)) throw VaultException.CannotRestore()
        val uri = checked(path)
        val op = journal.begin(path, expected, null)
        try {
            val staged = if (local) renamed(uri, op.getString("backup")) else uri
            val unchanged = if (expected != null) bytes(staged).contentEquals(expected) else siblings(staged).isEmpty()
            if (!unchanged) throw VaultException.Conflict()
            remove(staged)
            journal.finish()
        } catch (failure: Throwable) {
            runCatching { recover() }.onFailure(failure::addSuppressed)
            throw failure
        }
        children.remove(path)
        Unit
    }
}
