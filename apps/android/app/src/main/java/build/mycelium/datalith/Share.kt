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

internal fun Context.shareFolder(tree: Uri, step: (String) -> Unit = {}): Folder {
    if (tree.scheme != "content" || recentVaults().none { it.tree == tree } ||
        contentResolver.persistedUriPermissions.none { it.uri == tree && it.isReadPermission && it.isWritePermission }) {
        throw VaultException.ReadOnly()
    }
    DraftFile.migrate(this)
    if (DraftFile.pending(this, tree)) throw UnfinishedDraft()
    return Folder(this, tree, step)
}

internal data class SharedContent(val preview: String, val suggestion: String, val data: ByteArray?, val plain: Boolean) {
    companion object {
        fun read(context: Context, intent: Intent): SharedContent {
            require(intent.action == Intent.ACTION_SEND)
            val suggested = intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty()
            val clip = intent.clipData
            require(clip == null || clip.itemCount == 1)
            val stream = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
                ?: clip?.getItemAt(0)?.uri
            if (stream == null) {
                require(!intent.hasExtra(Intent.EXTRA_STREAM))
                val body = (intent.getCharSequenceExtra(Intent.EXTRA_TEXT) ?: clip?.getItemAt(0)?.text)?.toString()
                require(!body.isNullOrBlank() && '\u0000' !in body)
                return SharedContent(body, sharedNoteTitle(suggested, body), null, true)
            }
            require(stream.scheme == "content")
            val resolver = context.contentResolver
            val mime = resolver.getType(stream) ?: intent.type.orEmpty()
            val name = resolver.query(stream, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            } ?: text(TextKey.SHARED_NOTE) + (android.webkit.MimeTypeMap.getSingleton()
                .getExtensionFromMimeType(mime)?.let { ".$it" } ?: "")
            require(invalidNameText(name) == null)
            val plain = mime.startsWith("text/") || name.substringAfterLast('.').lowercase() in setOf("txt", "md", "todotxt")
            // UniFFI needs a contiguous byte array in both runtimes. Reject oversize streams before allocating it.
            val limit = (Runtime.getRuntime().maxMemory() / 8).toInt()
            val data = requireNotNull(resolver.openInputStream(stream)).use { input ->
                val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                val output = java.io.ByteArrayOutputStream()
                while (true) {
                    val n = input.read(buffer)
                    if (n < 0) break
                    require(n <= limit - output.size())
                    output.write(buffer, 0, n)
                }
                output.toByteArray()
            }
            return SharedContent(name, sharedNoteTitle(suggested, name.substringBeforeLast('.')), data, plain)
        }
    }
}

internal data class Share(val content: SharedContent, val tree: Uri, val folder: String, val title: String)

// Save the confirmed input before the first provider call. The source grant can
// disappear on process death. A retry only reuses this share's exact, verified bytes.
internal class ShareJournal(private val context: Context) {
    private val dir = File(context.noBackupFilesDir, "incoming")
    private val record = File(dir, "pending")
    private val stream = File(dir, "stream")
    private val attempts = File(dir, "paths")
    private val prefs = context.getSharedPreferences("share", Context.MODE_PRIVATE)
    val lastTree get() = prefs.getString("tree", null)?.toUri()
    val lastFolder get() = prefs.getString("folder", "").orEmpty()
    val pending get() = record.isFile

    private fun replace(file: File, data: ByteArray) {
        dir.mkdirs()
        val tmp = File(dir, "writing")
        tmp.outputStream().use { it.write(data); it.fd.sync() }
        if (!tmp.renameTo(file)) throw IOException(file.name)
    }

    fun read(): Share {
        val json = JSONObject(record.readText())
        val content = SharedContent(json.getString("preview"), json.getString("title"),
            if (json.getBoolean("file")) stream.readBytes() else null, json.getBoolean("plain"))
        return Share(content, json.getString("tree").toUri(), json.getString("folder"), json.getString("title"))
    }

    fun clear() {
        check(!record.exists() || record.delete())
        stream.delete()
        attempts.delete()
    }

    fun save(share: Share, step: (String) -> Unit = {}) = synchronized(ShareJournal::class.java) {
        val (content, tree, folder, title) = share
        val target = context.shareFolder(tree, step)
        if (!pending) {
            clear()
            content.data?.let { replace(stream, it) }
            val json = JSONObject().put("preview", content.preview).put("plain", content.plain)
                .put("file", content.data != null).put("tree", tree.toString()).put("folder", folder).put("title", title)
            replace(record, json.toString().toByteArray())
        } else {
            val previous = read()
            require(previous.tree == tree && previous.folder == folder && previous.title == title &&
                previous.content.preview == content.preview && previous.content.data.contentEquals(content.data))
        }
        step("share-confirmed")
        val paths = if (attempts.isFile) JSONObject(attempts.readText()) else JSONObject()
        val provider = object : DocumentProvider by target {
            private var reused: String? = null
            override fun list(): List<DocumentInfo> {
                val files = target.list()
                // Only omit the previous attempt for this exact step from the core's free-name search.
                val previous = paths.optString(index.toString())
                reused = previous.takeIf { name -> files.any { it.path == name && !it.folder } &&
                    digest(target.read(name)) == paths.optString("hash$index") }
                return files.filterNot { it.path == reused }
            }
            private var index = 0
            override fun create(path: String, folder: Boolean, data: ByteArray) {
                check(!folder)
                if (path == reused) {
                    check(target.read(path).contentEquals(data))
                } else {
                    paths.put(index.toString(), path).put("hash$index", digest(data))
                    replace(attempts, paths.toString().toByteArray())
                    target.create(path, false, data)
                }
                index++
            }
        }
        MobileVault(provider, false).use { session ->
            if (content.data == null) session.saveSharedNote(folder, title, content.preview)
            else session.saveSharedFile(folder, title, content.preview, content.data, content.plain)
        }
        prefs.edit(commit = true) { putString("tree", tree.toString()); putString("folder", folder) }
        clear()
    }
}
