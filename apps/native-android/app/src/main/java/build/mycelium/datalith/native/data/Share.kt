package build.mycelium.datalith.native.data

import android.content.ClipData
import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import build.mycelium.datalith.core.SharePayload
import java.io.File

/**
 * The share intent of a file of the vault (capability `ShareOut`): the core's payload, as a copy
 * in the app's cache that [FileProvider] serves; a note also as its text. Off the main thread.
 */
fun shareIntent(context: Context, payload: SharePayload): Intent {
    val directory = File(context.cacheDir, "shared").apply { mkdirs() }
    val copy = File(directory, payload.name)
    copy.writeBytes(payload.bytes)
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", copy)
    return Intent(Intent.ACTION_SEND).apply {
        type = payload.mime
        putExtra(Intent.EXTRA_SUBJECT, payload.name)
        payload.text?.let { putExtra(Intent.EXTRA_TEXT, it) }
        putExtra(Intent.EXTRA_STREAM, uri)
        clipData = ClipData.newRawUri(payload.name, uri)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
}
