package build.mycelium.datalith.native.data

import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import java.io.File

/**
 * Prove membership using the provider's document IDs; display names alone cannot prove ancestry.
 */
fun resolveView(context: Context, target: Uri, recent: Recent): String? {
    val tree = Uri.parse(recent.uri)
    if (tree.scheme != "content") return null
    val root = DocumentsContract.getTreeDocumentId(tree)
    val resolver = context.contentResolver
    if (target.scheme == "file") {
        if (tree.authority != "com.android.externalstorage.documents") return null
        val volumeId = root.substringBefore(':')
        val volumes = context.getSystemService(StorageManager::class.java)
        val volumeRoot =
            when {
                volumeId.equals("primary", true) -> Environment.getExternalStorageDirectory()
                Build.VERSION.SDK_INT >= 30 ->
                    volumes.storageVolumes.find { it.uuid.equals(volumeId, true) }?.directory
                else ->
                    context
                        .getExternalFilesDirs(null)
                        .filterNotNull()
                        .firstOrNull { volumes.getStorageVolume(it)?.uuid.equals(volumeId, true) }
                        ?.let { appFiles ->
                            // The volume's root: the folder above its top `Android` folder.
                            generateSequence(appFiles) { it.parentFile }
                                .lastOrNull { it.name.equals("android", ignoreCase = true) }
                                ?.parentFile
                        }
            } ?: return null
        val directory = File(volumeRoot, root.substringAfter(':')).canonicalFile.toPath()
        val file = File(target.path ?: return null).canonicalFile.toPath()
        return if (file.startsWith(directory)) directory.relativize(file).toString() else null
    }
    if (
        target.scheme != "content" ||
            target.authority != tree.authority ||
            !DocumentsContract.isDocumentUri(context, target)
    )
        return null
    val id = DocumentsContract.getDocumentId(target)
    val child = DocumentsContract.buildDocumentUriUsingTree(tree, id)
    val ids =
        try {
            DocumentsContract.findDocumentPath(resolver, child)?.path
        } catch (_: UnsupportedOperationException) {
            null
        }
    if (ids == null) return SafProvider(resolver, tree).relativeDocument(id)
    val index = ids.indexOf(root)
    if (index < 0 || ids.lastOrNull() != id || id == root) return null
    return ids.drop(index + 1)
        .map { part ->
            val uri = DocumentsContract.buildDocumentUriUsingTree(tree, part)
            val name =
                resolver
                    .query(
                        uri,
                        arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                        null,
                        null,
                        null,
                    )
                    ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: return null
            if (name.isBlank() || name == "." || name == ".." || '/' in name || '\\' in name)
                return null
            name
        }
        .joinToString("/")
}
