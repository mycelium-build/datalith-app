package build.mycelium.datalith

import android.net.Uri
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import java.util.UUID
import org.json.JSONObject

internal fun digest(data: InputStream): String {
    val sha = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
    while (true) {
        val count = data.read(buffer)
        if (count < 0) return sha.digest().toHexString()
        sha.update(buffer, 0, count)
    }
}

internal fun digest(data: ByteArray) = digest(data.inputStream())

/**
 * The save or delete in progress in one tree, written before the first rename.
 * It names the files involved. What the folder holds tells how far the operation went.
 */
internal class FileJournal(private val directory: File, tree: Uri) {
    private val key = digest(tree.toString().toByteArray())
    private val record = File(directory, "$key.json")
    private val removed = File(directory, "$key.bin")
    private val incoming = File(directory, "$key.incoming")
    private val partial = File(directory, "$key.new")

    /** Without [data], a delete. It keeps the bytes until [finish], for a kill after the removal. */
    fun begin(path: String, expected: ByteArray?, data: ByteArray?): JSONObject {
        val hash = data?.let(::digest)
        check(!record.exists())
        val id = UUID.randomUUID()
        val op = JSONObject().put("path", path).put("draft", "Datalith-draft-$id")
            .put("backup", if (hash == null) "Datalith-delete-$id" else "Datalith-backup-$id")
            .put("old", expected?.let(::digest)).put("new", hash)
        directory.mkdirs()
        if (hash == null && expected != null) replace(removed, expected)
        replace(record, op.toString().toByteArray())
        return op
    }

    fun beginUpload(path: String, uri: Uri?, expected: ByteArray?, data: ByteArray) {
        check(!record.exists())
        directory.mkdirs()
        if (expected != null) replace(removed, expected)
        replace(incoming, data)
        val op = JSONObject().put("path", path).put("upload", uri?.toString().orEmpty())
            .put("old", expected?.let(::digest)).put("new", digest(data))
        replace(record, op.toString().toByteArray())
    }

    fun bindUpload(uri: Uri) {
        val op = checkNotNull(pending()).put("upload", uri.toString())
        replace(record, op.toString().toByteArray())
    }

    fun uploadBytes(op: JSONObject): ByteArray = incoming.readBytes().also {
        if (digest(it) != op.getString("new")) throw IOException(incoming.name)
    }

    // The rename is atomic: a kill leaves the whole file or none.
    private fun replace(file: File, data: ByteArray) {
        partial.outputStream().use {
            it.write(data)
            it.fd.sync()
        }
        if (!partial.renameTo(file)) throw IOException(file.name)
    }

    fun pending() = if (record.exists()) JSONObject(record.readText()) else null

    fun deletedBytes() = removed.readBytes()

    /** The record goes first: without it the other files mean nothing. */
    fun finish() {
        if (!record.delete() && record.exists()) throw IOException(record.name)
        incoming.delete()
        removed.delete()
        partial.delete()
    }
}
