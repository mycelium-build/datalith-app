package build.mycelium.datalith

import android.content.Context
import android.content.ContentProviderClient
import android.os.ParcelFileDescriptor
import android.system.Os
import android.system.OsConstants
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import build.mycelium.datalith.core.*
import java.io.IOException
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.text.Normalizer
import org.json.JSONObject

/** Keep provider document IDs opaque. Relative paths are only for display and link resolution. */
class Folder(context: Context, val tree: Uri, private val checkpoint: (String) -> Unit = {}) : DocumentProvider {
    private val lock = treeLock(tree)

    @Volatile internal var confirming = false
    @Volatile private var deferredRecovery = false

    private inline fun <T> mutating(action: () -> T) = synchronized(lock) {
        if (confirming) {
            // A catalog can try to repair an interrupted relocation before its scan.
            // Restart through ordinary recovery instead of publishing a preview over it.
            deferredRecovery = true
            throw VaultException.Unavailable()
        }
        lock.mutations++
        recover()
        action()
    }

    private val resolver = context.contentResolver
    private val journal = FileJournal(File(context.noBackupFilesDir, "provider-journal"), tree)
    private val rootId = DocumentsContract.getTreeDocumentId(tree)
    private fun document(id: String) = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    @Volatile var partial: Set<String> = emptySet()
        private set
    private val children = mutableMapOf<String, Uri>()
    private val root = document(rootId)
    val name = resolver.query(root, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    } ?: throw IOException(text(TextKey.UNAVAILABLE))

    val writable = resolver.persistedUriPermissions.any { it.uri == tree && it.isWritePermission }

    init { synchronized(lock) { tryRecover() } }

    override fun list(): List<DocumentInfo> {
        checkpoint("listing")
        // An overlapping save invalidates the snapshot. Even on retries never
        // hold the writer lock for a tree walk, which can take seconds on SAF.
        while (true) {
            val before = synchronized(lock) {
                tryRecover()
                lock.mutations
            }
            val listing = runCatching { walk() }
            // A listing that crossed a mutation can hold its temporary names.
            synchronized(lock) { if (lock.mutations == before) return publish(listing.getOrThrow()) }
        }
    }

    private val duplicates = androidx.compose.runtime.mutableStateOf(emptySet<String>())
    fun ambiguous(path: String) = path in duplicates.value

    private fun publish(listing: DocumentListing): List<DocumentInfo> {
        val entries = listing.entries.values.toList()
        partial = entries.filterNot { it.available }.mapTo(mutableSetOf()) { it.path }
        duplicates.value = listing.duplicates
        children.clear()
        children.putAll(listing.files)
        return entries
    }

    private fun walk(): DocumentListing {
        val listing = DocumentListing()
        val visited = mutableSetOf<String>()
        fun visit(id: String, prefix: String, creatable: Boolean) {
            if (!visited.add(id)) throw VaultException.Unavailable()
            val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id)
            val columns = arrayOf(
                Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS,
                Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED,
            )
            val pending = mutableListOf<() -> Unit>()
            resolver.query(uri, columns, null, null, null)?.use {
                while (it.moveToNext()) {
                    val child = it.getString(0)
                    val name = it.getString(1)
                    val directory = it.getString(2) == Document.MIME_TYPE_DIR
                    val path = prefix + if (name.isNullOrEmpty() || '/' in name) ".unlisted" else name
                    val flags = it.getInt(3)
                    val size = if (it.isNull(4)) null else it.getLong(4).takeIf { n -> n >= 0 }?.toULong()
                    val time = if (it.isNull(5)) null else it.getLong(5).takeIf { n -> n in 1..Long.MAX_VALUE / 1_000_000 }
                    // SAF timestamps are hints, never proof that two documents contain the same bytes.
                    val entry = described(path, directory, flags, creatable).copy(
                        sizeBytes = size, modifiedNs = time?.times(1_000_000),
                        weakMetadata = !directory && size != null && time != null)
                    if (name.isNullOrEmpty() || '/' in name) {
                        listing.add(entry, null)
                        continue
                    }
                    listing.add(entry, document(child))
                    if (name.startsWith('.') || '\\' in name) continue
                    if (directory) {
                        pending.add {
                            if (path in listing.files) visit(child, "$path/", flags and Document.FLAG_DIR_SUPPORTS_CREATE != 0)
                        }
                    }
                }
                if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING) || it.extras.containsKey(DocumentsContract.EXTRA_ERROR)) throw VaultException.Unavailable()
            } ?: throw IOException(text(TextKey.UNAVAILABLE))
            pending.forEach { it() }
        }
        visit(rootId, "", true)
        return listing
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
            if (it.extras.getBoolean(DocumentsContract.EXTRA_LOADING) || it.extras.containsKey(DocumentsContract.EXTRA_ERROR)) throw VaultException.Unavailable()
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
    internal val local = tree.authority == "com.android.externalstorage.documents"

    internal fun preservesName(path: String) = !local || !hasRefusedNameCharacter(path.substringAfterLast('/'))

    // ExternalStorageProvider can reuse a document ID after a replacement. Match the
    // opened file as well as its exact contents, including on the post-listing read.
    private fun stamp(fd: ParcelFileDescriptor): String {
        val stat = Os.fstat(fd.fileDescriptor)
        check(OsConstants.S_ISREG(stat.st_mode) && stat.st_ino != 0L)
        return "${stat.st_dev}:${stat.st_ino}:${stat.st_ctim.tv_sec}:${stat.st_ctim.tv_nsec}"
    }

    internal fun identity(path: String, source: String): String? {
        if (!local || !writable || !preservesName(path)) return null
        return runCatching {
            val file = uri(path)
            val stamp = requireNotNull(resolver.openFileDescriptor(file, "r")).use { stamp(it) }
            JSONObject().put("path", path).put("id", DocumentsContract.getDocumentId(file))
                .put("stamp", stamp).put("hash", digest(source.toByteArray())).toString()
        }.getOrNull()
    }

    internal fun reopen(path: String, saved: String, listed: Boolean): String? = runCatching {
        check(local && writable && preservesName(path) && !deferredRecovery && journal.pending() == null)
        checkpoint("direct-read")
        val record = JSONObject(saved)
        check(record.getString("path") == path)
        val file = document(record.getString("id"))
        if (listed) {
            check(uri(path) == file && nameOf(file) == path.substringAfterLast('/'))
        } else {
            val ids = requireNotNull(DocumentsContract.findDocumentPath(resolver, file)).path
            check(ids.first() == rootId && ids.last() == record.getString("id"))
            check(ids.drop(1).map { nameOf(document(it)) } == path.split('/'))
        }
        val fd = requireNotNull(resolver.openFileDescriptor(file, "r"))
        ParcelFileDescriptor.AutoCloseInputStream(fd).use {
            val expected = record.getString("stamp")
            check(stamp(fd) == expected)
            val data = it.readBytes()
            check(stamp(fd) == expected && digest(data) == record.getString("hash"))
            data.decodeToString(throwOnInvalidSequence = true)
        }
    }.getOrNull()

    private fun saveTarget(path: String): Uri {
        if (!preservesName(path)) throw VaultException.ReadOnly()
        if (!local) return checked(path)
        val original = uri(path)
        val ids = DocumentsContract.findDocumentPath(resolver, original)?.path ?: return checked(path)
        if (ids.lastOrNull() != DocumentsContract.getDocumentId(original) ||
            ids.dropLast(1).lastOrNull() != DocumentsContract.getDocumentId(parent(path)) ||
            nameOf(original) != path.substringAfterLast('/')) throw VaultException.Conflict()
        return original
    }

    private fun checked(path: String): Uri {
        val previous = children.getValue(path)
        requireComplete(path)
        if (lookup(path) != previous) throw VaultException.Conflict()
        return previous
    }

    private fun nameOf(uri: Uri): String {
        val columns = arrayOf(Document.COLUMN_DISPLAY_NAME, Document.COLUMN_FLAGS)
        return resolver.query(uri, columns, null, null, null)?.use {
            if (!it.moveToFirst() || it.extras.getBoolean(DocumentsContract.EXTRA_LOADING) || it.extras.containsKey(DocumentsContract.EXTRA_ERROR) ||
                it.getInt(1) and Document.FLAG_PARTIAL != 0) throw VaultException.Unavailable()
            it.getString(0)
        } ?: throw VaultException.Unavailable()
    }

    fun requireComplete(path: String) {
        if (nameOf(uri(path)) != path.substringAfterLast('/')) throw VaultException.Conflict()
    }

    private fun bytes(uri: Uri) = resolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw VaultException.Unavailable()

    private fun digest(uri: Uri) = resolver.openInputStream(uri)?.use { digest(it) }
        ?: throw VaultException.Unavailable()

    fun uri(path: String) = synchronized(lock) {
        if (path in partial) throw VaultException.Unavailable()
        children.getValue(path)
    }

    // Each concurrent read owns a client until its stream is closed. Borrowers
    // still in flight at cancellation release their clients on return.
    private var pool: ArrayDeque<ContentProviderClient>? = null

    internal suspend fun <T> scanning(block: suspend () -> T): T {
        val idle = ArrayDeque<ContentProviderClient>()
        if (local) synchronized(this) { pool = idle }
        try {
            return block()
        } finally {
            synchronized(this) { if (pool === idle) pool = null }
            idle.forEach { it.close() }
        }
    }

    private fun readDocument(uri: Uri): ByteArray {
        val idle = synchronized(this) { pool } ?: return bytes(uri)
        val client = synchronized(this) { if (pool === idle) idle.removeFirstOrNull() else null }
            ?: resolver.acquireUnstableContentProviderClient(uri) ?: return bytes(uri)
        var reusable = false
        try {
            val fd = client.openFile(uri, "r") ?: throw VaultException.Unavailable()
            val data = ParcelFileDescriptor.AutoCloseInputStream(fd).use { it.readBytes() }
            reusable = true
            return data
        } finally {
            if (!reusable || !synchronized(this) { pool === idle && idle.add(client) }) client.close()
        }
    }

    // A save replaces the file, never its bytes: a read gets one text or the other. Between the
    // two there is no file, so a failure is only certain once no mutation is running.
    override fun read(path: String) = try {
        readDocument(uri(path))
    } catch (_: Exception) {
        bytes(uri(path))
    }

    private fun remove(uri: Uri) {
        if (!DocumentsContract.deleteDocument(resolver, uri)) throw VaultException.Unavailable()
    }

    private fun stage(directory: Uri, name: String, folder: Boolean, data: ByteArray): Uri =
        stage(directory, name, folder) { uri ->
            resolver.openOutputStream(uri, "wt")?.use { it.write(data) } ?: throw VaultException.Unavailable()
            if (!bytes(uri).contentEquals(data)) throw VaultException.Unavailable()
        }

    private fun stage(directory: Uri, name: String, folder: Boolean, write: (Uri) -> Unit): Uri {
        val mime = if (folder) Document.MIME_TYPE_DIR else "application/octet-stream"
        val uri = DocumentsContract.createDocument(resolver, directory, mime, name)
            ?: throw VaultException.Unavailable()
        try {
            if (nameOf(uri) != name) throw VaultException.Conflict()
            if (!folder) {
                checkpoint("created")
                write(uri)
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
    private fun tryRecover() { if (!confirming) runCatching { recover() } }

    private fun recover() {
        val op = journal.pending()
        if (op != null) {
            if (!writable) throw VaultException.ReadOnly()
            lock.mutations++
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
        val (directory, listing) = home(path.substringBeforeLast('/', ""), technical) ?: return
        // Creation commits only at rename. A kill before publication leaves the source
        // (or the private editor draft) intact. Never retry under a newly occupied name.
        if (op.has("new") && !op.has("old")) {
            child(listing, technical[1])?.let(::remove)
            return
        }
        var note = child(listing, name)
        var (backup, draft) = technical.map { child(listing, it) }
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
        if (note != null) {
            val actual = path.dropLast(name.length) + nameOf(note)
            if (actual != path) children.remove(path)
            children[actual] = note
        }
        // Another app can have written here meanwhile. Its text stays, and ours goes beside it.
        val current = note?.let { runCatching { digest(it) }.getOrNull() }
        val foreign = note != null && op.has("old") &&
            (current == null || current != op.getString("old") && current != op.optString("new"))
        val unsaved = foreign && draft != null && digest(draft) == op.optString("new")
        if (backup != null) {
            val spent = if (op.has("old")) digest(backup) == op.getString("old") && (unsaved || !foreign)
                else siblings(backup).isEmpty()
            if (spent) remove(backup) else restored(backup, directory, freeName(directory, name))
        }
        when {
            unsaved -> restored(draft!!, directory, freeName(directory, name))
            draft != null -> remove(draft)
        }
        checkpoint("cleaned")
    }

    /** The folder of an interrupted operation, also when it was moved since. */
    private fun home(parent: String, technical: List<String>): Pair<Uri, List<Pair<String?, Uri>>>? {
        val expected = parent.split('/').filter { it.isNotEmpty() }
            .fold(root as Uri?) { directory, part -> directory?.let { child(it, part) } }
        if (expected != null) {
            val listing = siblings(expected)
            if (listing.any { it.first in technical }) return expected to listing
        }
        val files = walk().files
        val found = files.keys.firstOrNull { it.substringAfterLast('/') in technical }
        val directory = found?.substringBeforeLast('/', "")?.let { if (it.isEmpty()) root else files.getValue(it) }
            ?: expected ?: return null
        return directory to siblings(directory)
    }

    private fun restored(uri: Uri, directory: Uri, name: String): Uri {
        // A legacy journal may request a name the provider always sanitizes. Only recovery
        // accepts its actual name. A normal save must still publish at exactly the requested path.
        val requested = if (child(directory, name) == null) name else freeName(directory, name)
        val previous = nameOf(uri)
        val moved = DocumentsContract.renameDocument(resolver, uri, requested) ?: throw VaultException.Unavailable()
        val actual = nameOf(moved)
        if (actual == previous || child(directory, actual) != moved) throw VaultException.Conflict()
        return moved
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
        val original = saveTarget(path)
        val backup: Uri
        val installed: Uri
        val op = journal.begin(path, expected, data)
        var staged: Uri? = null
        try {
            checkpoint("prepared")
            staged = stage(parent(path), op.getString("draft"), false, data)
            checkpoint("staged")
            if (!bytes(original).contentEquals(expected)) throw VaultException.Conflict()
            backup = renamed(original, op.getString("backup"))
            checkpoint("backed-up")
            if (!bytes(backup).contentEquals(expected)) throw VaultException.Conflict()
            // ExternalStorageProvider resolves collisions with buildUniqueFile. renamed()
            // rejects and rolls back an adjusted name. Other providers need a fresh listing.
            if ((!local || original == backup) && lookup(path) != null) throw VaultException.Conflict()
            installed = renamed(staged, path.substringAfterLast('/'))
            if (local && installed != original) throw VaultException.Conflict()
            children[path] = installed
        } catch (failure: Throwable) {
            // The caller still has this text. Only a kill leaves the draft to the journal.
            staged?.let { runCatching { remove(it) } }
            runCatching { recover() }.onFailure(failure::addSuppressed)
            throw failure
        }
        checkpoint("installed")
        // We still hold both exact handles. Fall back to the full repair if either changed.
        runCatching {
            checkpoint("replay-restored")
            if (!bytes(installed).contentEquals(data) || !bytes(backup).contentEquals(expected) ||
                nameOf(backup) != op.getString("backup")) {
                recover()
            } else {
                remove(backup)
                checkpoint("cleaned")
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

    internal fun checksum(path: String) = digest(uri(path))

    internal fun createStream(path: String, source: File, hash: String, published: (String) -> Unit): String = mutating {
        if (lookup(path) != null) throw VaultException.Conflict()
        val directory = parent(path)
        val op = journal.beginStream(path, hash)
        try {
            val temporary = stage(directory, op.getString("draft"), false) { uri ->
                resolver.openOutputStream(uri, "wt")?.use { output ->
                    source.inputStream().use { it.copyTo(output) }
                } ?: throw VaultException.Unavailable()
                if (digest(uri) != hash) throw VaultException.Unavailable()
            }
            checkpoint("copy-staged")
            if (lookup(path) != null) throw VaultException.Conflict()
            val name = path.substringAfterLast('/')
            val moved = DocumentsContract.renameDocument(resolver, temporary, name) ?: throw VaultException.Unavailable()
            val actual = nameOf(moved)
            if (actual == op.getString("draft") || '/' in actual || child(directory, actual) != moved ||
                digest(moved) != hash) throw VaultException.Unavailable()
            val result = path.dropLast(name.length) + actual
            children[result] = moved
            published(result)
            checkpoint("copy-installed")
            result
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
        if (!preservesName(path)) throw VaultException.CannotRestore()
        val uri = checked(path)
        val op = journal.begin(path, expected, null)
        try {
            checkpoint("prepared")
            val staged = renamed(uri, op.getString("backup"))
            checkpoint("moved")
            if (nameOf(staged) != op.getString("backup")) throw VaultException.Conflict()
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

internal class TreeLock { var mutations = 0 }

private val treeLocks = ConcurrentHashMap<String, TreeLock>()

internal fun treeLock(tree: Uri): TreeLock {
    val key = tree.authority.orEmpty() + "/" + DocumentsContract.getTreeDocumentId(tree)
    return treeLocks.computeIfAbsent(digest(key.toByteArray())) { TreeLock() }
}

internal class DocumentListing {
    val entries = linkedMapOf<String, DocumentInfo>()
    val files = mutableMapOf<String, Uri>()
    val duplicates = mutableSetOf<String>()

    fun add(entry: DocumentInfo, uri: Uri?) {
        val path = entry.path
        if (path in entries) {
            files.remove(path)
            duplicates.add(path)
            entries[path] = entry.copy(available = false, canRecreate = false)
        } else {
            if (uri != null) files[path] = uri
            entries[path] = entry
        }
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
