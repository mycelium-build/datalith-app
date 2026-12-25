package build.mycelium.datalith

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.core.content.IntentCompat
import androidx.core.content.edit
import androidx.core.net.toUri
import build.mycelium.datalith.core.*
import java.io.File
import java.io.IOException
import java.io.InputStream
import org.json.JSONArray
import org.json.JSONObject

internal fun Context.recentVaults(): List<Recent> {
    val list = JSONArray(getSharedPreferences("vaults", Context.MODE_PRIVATE).getString("trees", "[]"))
    return List(list.length()) { i ->
        val row = list.getJSONArray(i)
        Recent(row.getString(0).toUri(), row.getString(1))
    }
}

internal class UnfinishedDraft : IOException()
internal class ShareUnavailable : IOException()

// Both activities run in one process. A receiver can still be copying when another window opens.
private val receiving = "received-${java.util.UUID.randomUUID()}-"

internal fun Context.shareFolder(tree: Uri, step: (String) -> Unit = {}): Folder {
    if (tree.scheme != "content" || recentVaults().none { it.tree == tree } ||
        contentResolver.persistedUriPermissions.none { it.uri == tree && it.isReadPermission && it.isWritePermission }) {
        throw VaultException.ReadOnly()
    }
    DraftFile.migrate(this)
    if (DraftFile.pending(this, tree)) throw UnfinishedDraft()
    return Folder(this, tree, step)
}

internal class SharedFileTooLarge : IOException()

internal data class SharedContent(val preview: String, val suggestion: String, val file: File?, val plain: Boolean, val caption: String? = null) {
    fun release() {
        if (file?.name?.startsWith("received-") == true) file.delete()
    }

    companion object {
        fun read(context: Context, intent: Intent): SharedContent {
            require(intent.action == Intent.ACTION_SEND)
            val suggested = intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty()
            val clip = intent.clipData
            require(clip == null || clip.itemCount == 1)
            val body = (intent.getCharSequenceExtra(Intent.EXTRA_TEXT) ?: clip?.getItemAt(0)?.text)?.toString()
                ?.takeUnless { it.isBlank() }
            require(body == null || '\u0000' !in body)
            val stream = if (intent.hasExtra(Intent.EXTRA_STREAM)) {
                requireNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
            } else if (body == null) clip?.getItemAt(0)?.uri else null
            if (stream == null) {
                requireNotNull(body)
                return SharedContent(body, sharedNoteTitle(suggested, body), null, true)
            }
            require(stream.scheme == "content")
            val resolver = context.contentResolver
            val mime = resolver.getType(stream) ?: intent.type.orEmpty()
            val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
            val metadata = resolver.query(stream, columns, null, null, null)?.use {
                if (!it.moveToFirst()) return@use null
                val size = it.getColumnIndex(OpenableColumns.SIZE)
                val display = it.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val name = if (display >= 0) it.getString(display) else null
                name to if (size >= 0 && !it.isNull(size)) it.getLong(size) else null
            }
            val name = safeSharedFilename(metadata?.first ?: (text(TextKey.SHARED_NOTE) +
                (android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)?.let { ".$it" } ?: "")))
            val extension = name.substringAfterLast('.').lowercase()
            val document = extension in setOf("md", "markdown", "todotxt")
            val title = sharedNoteTitle(suggested, name.substringBeforeLast('.'))
            val textFile = document || mime.startsWith("text/") || extension == "txt"
            val copy = receive(context, metadata?.second) { resolver.openInputStream(stream) ?: throw IOException() }
            try {
                val caption = body?.takeUnless {
                    it.trim() in setOf(title, name, metadata?.first) || textFile && copy.matchesText(it)
                }
                require(!document || caption == null)
                return SharedContent(name, title, copy, textFile && caption == null, caption)
            } catch (failure: Throwable) {
                copy.delete()
                throw failure
            }
        }

        private fun File.matchesText(body: String): Boolean {
            val bytes = body.toByteArray()
            return length() == bytes.size.toLong() && inputStream().use(::digest) == digest(bytes)
        }

        internal fun receive(context: Context, size: Long?, open: () -> InputStream): File {
            val limit = sharedFileLimitBytes().toLong()
            if (size != null && size > limit) throw SharedFileTooLarge()
            val file = File.createTempFile(receiving, ".part", context.cacheDir)
            try {
                open().use { input ->
                    file.outputStream().use { output ->
                        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                        var remaining = limit
                        while (true) {
                            val n = input.read(buffer, 0, minOf(buffer.size.toLong(), remaining + 1).toInt())
                            if (n < 0) break
                            if (n == 0) throw IOException()
                            if (n > remaining) throw SharedFileTooLarge()
                            output.write(buffer, 0, n)
                            remaining -= n
                        }
                        if (size != null && size > limit - remaining) throw IOException()
                    }
                }
                return file
            } catch (failure: Throwable) {
                file.delete()
                throw failure
            }
        }
    }
}

internal data class Share(val content: SharedContent, val tree: Uri, val folder: String, val title: String)

// Save the confirmed input before the first provider call. The source grant can
// disappear on process death. A retry only reuses this share's exact, verified bytes.
internal class ShareJournal(private val context: Context, id: String? = null) {
    private val root = File(context.noBackupFilesDir, "incoming")
    companion object {
        fun cleanInterrupted(context: Context) {
            context.cacheDir.listFiles().orEmpty().filter {
                it.name.startsWith("received-") && it.name.endsWith(".part") && !it.name.startsWith(receiving)
            }.forEach { it.delete() }
            // Use the journal's existing in-process exclusion. A stream without a
            // pending record can belong to a save between its two atomic renames.
            synchronized(ShareJournal::class.java) {
                val root = File(context.noBackupFilesDir, "incoming")
                for (dir in listOf(root) + root.listFiles().orEmpty().filter { it.isDirectory }) {
                    if (File(dir, "pending").exists()) continue
                    File(dir, "writing").delete()
                    File(dir, "stream").delete()
                    File(dir, "paths").delete()
                    if (dir != root) dir.delete()
                }
            }
        }

        fun pendingIds(context: Context): List<String> {
            val root = File(context.noBackupFilesDir, "incoming")
            val dirs = listOf(root) + root.listFiles().orEmpty().filter { it.isDirectory }
            return dirs.map { File(it, "pending") }.filter { it.isFile }.sortedBy { it.lastModified() }
                .map { if (it.parentFile == root) "" else requireNotNull(it.parentFile).name }
        }
    }

    private val dir = File(root, id ?: pendingIds(context).firstOrNull() ?: java.util.UUID.randomUUID().toString())
    private val record = File(dir, "pending")
    private val stream = File(dir, "stream")
    private val attempts = File(dir, "paths")
    private val prefs = context.getSharedPreferences("share", Context.MODE_PRIVATE)
    val lastTree get() = prefs.getString("tree", null)?.toUri()
    val lastFolder get() = prefs.getString("folder", "").orEmpty()
    val pending get() = record.isFile
    private var confirmed = pending

    private fun replace(file: File, data: ByteArray) {
        dir.mkdirs()
        val tmp = File(dir, "writing")
        tmp.outputStream().use { it.write(data); it.fd.sync() }
        if (!tmp.renameTo(file)) throw IOException(file.name)
    }

    fun read(): Share {
        val json = JSONObject(record.readText())
        val content = SharedContent(json.getString("preview"), json.getString("title"),
            if (json.getBoolean("file")) stream else null, json.getBoolean("plain"), json.optString("caption").takeIf { it.isNotEmpty() })
        return Share(content, json.getString("tree").toUri(), json.getString("folder"), json.getString("title"))
    }

    fun clear() = synchronized(ShareJournal::class.java) {
        check(!record.exists() || record.delete())
        File(dir, "writing").delete()
        stream.delete()
        attempts.delete()
        if (dir != root) dir.delete()
    }

    fun retry() = synchronized(ShareJournal::class.java) {
        if (!pending) throw ShareUnavailable()
        save(read())
    }

    fun save(share: Share, step: (String) -> Unit = {}) = synchronized(ShareJournal::class.java) {
        // Another window may already have published or discarded this journal.
        if (confirmed && !pending) return@synchronized
        val (content, tree, folder, title) = share
        val target = context.shareFolder(tree, step)
        if (!pending) {
            clear()
            try {
                content.file?.let { source ->
                    if (source.length() > sharedFileLimitBytes().toLong()) throw SharedFileTooLarge()
                    dir.mkdirs()
                    val tmp = File(dir, "writing")
                    tmp.outputStream().use { output ->
                        source.inputStream().use { it.copyTo(output) }
                        output.fd.sync()
                    }
                    if (!tmp.renameTo(stream)) throw IOException()
                }
                val json = JSONObject().put("preview", content.preview).put("plain", content.plain)
                    .put("file", content.file != null).put("tree", tree.toString()).put("folder", folder).put("title", title)
                content.caption?.let { json.put("caption", it) }
                replace(record, json.toString().toByteArray())
            } finally {
                if (!pending) clear()
            }
            confirmed = true
            content.release()
        } else {
            val previous = read()
            require(previous.tree == tree && previous.folder == folder && previous.title == title &&
                previous.content.caption == content.caption &&
                previous.content.preview == content.preview && previous.content.plain == content.plain &&
                previous.content.file?.inputStream()?.use(::digest) == content.file?.inputStream()?.use(::digest))
        }
        step("share-confirmed")
        val paths = if (attempts.isFile) JSONObject(attempts.readText()) else JSONObject()
        fun remember(index: Int, path: String, hash: String) {
            paths.put(index.toString(), path).put("hash$index", hash)
            replace(attempts, paths.toString().toByteArray())
        }
        fun previous(index: Int, files: List<DocumentInfo>): String? {
            val path = paths.optString(index.toString())
            return path.takeIf { files.any { it.path == path && !it.folder } &&
                target.checksum(path) == paths.optString("hash$index") }
        }
        val attachment = if (content.file != null && !content.plain) {
            val hash = stream.inputStream().use(::digest)
            val previous = previous(0, target.list())
            if (previous != null && hash == paths.getString("hash0")) previous
            else MobileVault(target, false).use { session ->
                var retries = 0
                var published: String? = null
                while (published == null) {
                    val path = session.availableSharedPath(folder, content.preview)
                    remember(0, path, hash)
                    step("share-proposed")
                    try {
                        published = target.createStream(path, stream, hash) { actual -> remember(0, actual, hash) }
                    } catch (collision: VaultException.Conflict) {
                        if (++retries >= 3) throw collision
                    }
                }
                published
            }
        } else null
        if (attachment != null) step("share-attached")
        val provider = object : DocumentProvider by target {
            private var index = if (attachment == null) 0 else 1
            private var reused: String? = null
            override fun list(): List<DocumentInfo> {
                val files = target.list()
                reused = previous(index, files)
                return files.filterNot { it.path == reused }
            }
            override fun create(path: String, folder: Boolean, data: ByteArray) {
                check(!folder)
                if (path == reused) {
                    check(target.checksum(path) == digest(data))
                } else {
                    remember(index, path, digest(data))
                    target.create(path, false, data)
                }
                index++
            }
        }
        MobileVault(provider, false).use { session ->
            when {
                attachment != null -> {
                    val link = sharedAttachmentMarkdown(attachment.substringAfterLast('/'))
                    session.saveSharedNote(folder, title, listOfNotNull(content.caption, link).joinToString("\n\n"))
                }
                content.file != null -> session.saveSharedFile(folder, title, content.preview, stream.readBytes(), true)
                else -> session.saveSharedNote(folder, title, content.preview)
            }
        }
        prefs.edit(commit = true) { putString("tree", tree.toString()); putString("folder", folder) }
        clear()
        confirmed = false
    }
}
