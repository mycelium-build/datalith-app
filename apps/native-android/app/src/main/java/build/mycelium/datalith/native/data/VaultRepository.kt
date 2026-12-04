package build.mycelium.datalith.native.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import build.mycelium.datalith.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*


/** Layout coordinates survive navigation with their native simulation. */
class GraphSession(private val page: GraphPage) {
    val model = page.model
    var positions = model.nodes.map { it.position }
        private set

    suspend fun advance(pinned: UInt?, target: GraphPoint?): GraphFrame {
        val frame = withContext(Dispatchers.IO) { page.layout.advance(pinned, target) }
        positions = frame.positions
        return frame
    }
}

fun isTodoPath(path: String) =
    path.endsWith(".todotxt", true) || path.substringAfterLast('/').equals("todo.txt", true)

/**
 * The screens not moved to the core yet, over the old namespace's `Vault` that wraps the core's
 * own catalog (the legacy bridge, architecture §9.1). The core opened the vault and owns it; this
 * only reads and writes documents. [key] names the vault in the old preferences: its grant, or
 * [DOCUMENTATION_KEY].
 */
class VaultRepository
internal constructor(
    val key: String,
    val name: String,
    val readOnly: Boolean,
    private val provider: SafProvider?,
    private val handle: Vault,
    private val covers: CoverCache,
) {
    private val vault: Vault
        get() {
            if (BuildConfig.DEBUG && Looper.myLooper() == Looper.getMainLooper())
                throw IllegalStateException("Vault FFI called on the main thread")
            return handle
        }

    companion object {
        suspend fun persistGrant(context: Context, uri: Uri) =
            withContext(Dispatchers.IO) {
                val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
                try {
                    context.contentResolver.takePersistableUriPermission(
                        uri,
                        read or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                    )
                } catch (_: SecurityException) {
                    context.contentResolver.takePersistableUriPermission(uri, read)
                }
            }

    }

    // Keep the live force layout when history returns to the same evaluated graph.
    private val graphs = android.util.LruCache<Pair<String, String>, GraphSession>(4)

    /** The graph of [path]'s view [view], with the live layout kept when nothing changed. */
    suspend fun graph(path: String, view: String): GraphSession = withContext(Dispatchers.IO) {
        val fresh = vault.graph(path, view)
        val key = path to view
        val previous = graphs.get(key)
        if (previous != null && previous.model == fresh.model) {
            fresh.layout.close()
            return@withContext previous
        }
        GraphSession(fresh).also { graphs.put(key, it) }
    }

    /** Drops the layouts of [path], renamed, moved or deleted. */
    fun forgetGraphs(path: String) {
        for (key in graphs.snapshot().keys) if (key.first == path) graphs.remove(key)
    }

    /** The text of [path], as the file holds it. */
    suspend fun text(path: String) = withContext(Dispatchers.IO) { vault.read(path) }

    suspend fun media(path: String) =
        withContext(Dispatchers.IO) {
            MediaSource { provider?.stream(path) ?: vault.readBytes(path).inputStream() }
        }

    /** A share of the file at [path]: a note also as its text. */
    suspend fun share(context: Context, path: String): Intent =
        withContext(Dispatchers.IO) {
            val filename = path.substringAfterLast('/')
            val image = isImagePath(path)
            val bytes = provider?.stream(path)?.use { it.readBytes() } ?: vault.readBytes(path)
            val text = if (image) null else bytes.decodeToString()
            val uri =
                provider?.documentUri(path)
                    ?: run {
                        val directory = java.io.File(context.cacheDir, "shared").apply { mkdirs() }
                        val file = java.io.File(directory, path).apply { parentFile?.mkdirs() }
                        file.writeBytes(bytes)
                        androidx.core.content.FileProvider.getUriForFile(
                            context,
                            "${context.packageName}.files",
                            file,
                        )
                    }
            Intent(Intent.ACTION_SEND).apply {
                type =
                    if (image)
                        android.webkit.MimeTypeMap.getSingleton()
                            .getMimeTypeFromExtension(filename.substringAfterLast('.').lowercase())
                            ?: "image/*"
                    else "text/plain"
                putExtra(Intent.EXTRA_SUBJECT, filename)
                if (text != null) putExtra(Intent.EXTRA_TEXT, text)
                putExtra(Intent.EXTRA_STREAM, uri)
                clipData = android.content.ClipData.newRawUri(filename, uri)
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            }
        }

    fun coverPreview(path: String, width: Int) = covers.preview(path, width)

    suspend fun cover(path: String, width: Int) =
        withContext(Dispatchers.IO) {
            val remote = path.startsWith("https://") || path.startsWith("http://")
            val version =
                if (remote) (System.currentTimeMillis() / 86_400_000L).toString()
                else
                    provider?.attributes(path)?.let { "${it.size}/${it.modifiedNs}" }
                        ?: BuildConfig.VERSION_NAME
            covers.load(path, "$key\u0000$path\u0000$version", width) {
                if (remote) {
                    val request = java.net.URL(path).openConnection() as java.net.HttpURLConnection
                    try {
                        request.connectTimeout = 5_000
                        request.readTimeout = 10_000
                        request.inputStream.use { input ->
                            val buffer = ByteArray(16 * 1024)
                            val output = java.io.ByteArrayOutputStream()
                            while (true) {
                                val count = input.read(buffer)
                                if (count < 0) break
                                if (output.size() + count > 16 * 1024 * 1024) return@load null
                                output.write(buffer, 0, count)
                            }
                            output.toByteArray()
                        }
                    } finally {
                        request.disconnect()
                    }
                } else vault.readBytes(path)
            }
        }

    suspend fun save(path: String, expected: String, text: String) =
        withContext(Dispatchers.IO) { vault.write(path, expected, text) }

    suspend fun resolveImage(note: String, target: String) =
        withContext(Dispatchers.IO) { vault.resolveImage(note, target) }

    suspend fun resolve(target: String) = withContext(Dispatchers.IO) { vault.resolve(target) }

    suspend fun href(current: String, target: String) =
        withContext(Dispatchers.IO) { vault.resolveHref(current, target) }

    suspend fun events(listener: ChangeListener) =
        withContext(Dispatchers.IO) { vault.events(listener) }

    /** Lets go of this handle; the core's session keeps the vault. */
    fun close() = handle.close()
}

