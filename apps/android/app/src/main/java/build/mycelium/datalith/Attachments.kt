package build.mycelium.datalith

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.*
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import build.mycelium.datalith.core.sharedAttachmentMarkdown
import java.io.ByteArrayOutputStream
import java.io.File
import kotlinx.coroutines.*

@Composable
fun RowScope.Attachments(field: SourceField, draft: Draft) {
    val context = LocalContext.current
    val commands = LocalFiles.current
    val folder = commands.folder
    val scope = rememberCoroutineScope()
    var menu by remember { mutableStateOf(false) }
    var pending by rememberSaveable { mutableStateOf<String?>(null) }
    fun load(uri: Uri, temporary: File? = null) {
        scope.launch {
            try {
                val bitmap = withContext(Dispatchers.IO) {
                    val source = ImageDecoder.createSource(context.contentResolver, uri)
                    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                        val edge = maxOf(info.size.width, info.size.height)
                        decoder.setTargetSampleSize(((edge + 2499) / 2500).coerceAtLeast(1))
                    }
                }
                val path = folder.storeImage(draft.page.entry.parent, bitmap)
                if (folder.ui.editing.draft === draft) {
                    field.insert(sharedAttachmentMarkdown(path.substringAfterLast('/')))
                    field.keyboard(true)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) { commands.notifyUser("Couldn’t attach the image.") }
            finally { temporary?.delete() }
        }
    }

    val photo = rememberLauncherForActivityResult(PickVisualMedia()) { uri -> uri?.let { load(it) } }
    val camera = rememberLauncherForActivityResult(TakePicture()) { success ->
        pending?.let { file ->
            val image = File(file)
            if (success) load(Uri.fromFile(image), image) else image.delete()
        }
        pending = null
    }
    fun capture() {
        try {
            val directory = File(context.cacheDir, "capture").apply { mkdirs() }
            val image = File.createTempFile("photo", ".jpg", directory)
            pending = image.path
            camera.launch(FileProvider.getUriForFile(context, context.packageName + ".capture", image))
        } catch (_: Exception) {
            pending?.let { File(it).delete() }
            pending = null
            commands.notifyUser("No camera available.")
        }
    }
    Key("paperclip", "Attach") { menu = true }
    AppMenu(menu, { menu = false }) {
        MenuRow("Camera", "image") { menu = false; capture() }
        MenuRow("Photo", "layout-grid") {
            menu = false
            photo.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly))
        }
    }
}

private suspend fun Folder.storeImage(parent: String, image: Bitmap): String {
    val path = withContext(Dispatchers.IO) {
        val name = "Photo ${System.currentTimeMillis()}.jpg"
        val target = if (parent.isEmpty()) name else "$parent/$name"
        val bytes = ByteArrayOutputStream()
        check(image.compress(Bitmap.CompressFormat.JPEG, 92, bytes))
        vault.saveCopyBytes(target, bytes.toByteArray())
    }
    refresh()
    return path
}
