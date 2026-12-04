package build.mycelium.datalith.native.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Looper
import build.mycelium.datalith.android.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.datalith_android_ffi.*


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
    /** A file's bytes, through the core's data plane. */
    private val bytes: (String) -> ByteArray?,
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
                } else bytes(path)
            }
        }

    /** Lets go of this handle; the core's session keeps the vault. */
    fun close() = handle.close()
}

