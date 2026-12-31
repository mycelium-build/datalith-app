@file:OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
package build.mycelium.datalith

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.*
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.core.content.IntentCompat
import kotlinx.coroutines.*
import java.io.ByteArrayOutputStream
import java.io.InputStream

class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        build.mycelium.datalith.core.start(filesDir.path)
        enableEdgeToEdge()
        setContent { DatalithTheme { ShareSheet(intent) { finish() } } }
    }
}

fun InputStream.bounded(limit: Int): ByteArray {
    val result = ByteArrayOutputStream()
    val buffer = ByteArray(16384)
    while (true) {
        val n = read(buffer)
        if (n < 0) break
        require(result.size() + n <= limit)
        result.write(buffer, 0, n)
    }
    return result.toByteArray()
}

private data class SharedContent(
    val title: String, val body: String, val filename: String? = null,
    val data: ByteArray? = null, val text: Boolean = false,
    val clip: WebClip? = null, val linkOnly: Boolean = false,
) {
    fun save(vault: MobileVault, parent: String, name: String) {
        if (clip != null) {
            vault.saveWebClip(parent, name, clip.properties, clip.content)
            return
        }
        if (data == null || filename == null) {
            vault.saveSharedNote(parent, name, body)
            return
        }
        vault.saveSharedFile(parent, name, filename, data, text, body)
    }
}

private fun receive(context: Context, intent: Intent): SharedContent {
    require(intent.action == Intent.ACTION_SEND)
    val clip = intent.clipData
    require(clip == null || clip.itemCount == 1)
    val suggested = intent.getStringExtra(Intent.EXTRA_SUBJECT).orEmpty()
    val extra = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)
    val body = (extra ?: clip?.getItemAt(0)?.text)?.toString().orEmpty()
    require('\u0000' !in body)
    val stream = IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java)
    // Browsers can put a preview icon in ClipData beside the shared URL.
    val uri = stream ?: if (extra == null) clip?.getItemAt(0)?.uri else null
    if (uri == null) {
        require(body.isNotBlank())
        return SharedContent(sharedNoteTitle(suggested, body), body)
    }
    require(uri.scheme == "content")
    val resolver = context.contentResolver
    val type = resolver.getType(uri) ?: intent.type.orEmpty()
    val mime = if (type == "application/txt" || intent.type == "application/txt") "text/plain" else type
    val display = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    }
    val suffix = MimeTypeMap.getSingleton().getExtensionFromMimeType(mime)?.let { ".$it" }.orEmpty()
    val name = safeSharedFilename(display ?: "Shared$suffix")
    val bytes = requireNotNull(resolver.openInputStream(uri)).use { it.bounded(sharedFileLimitBytes().toInt()) }
    val plain = mime.startsWith("text/") || name.endsWith(".txt", true)
    val caption = body.takeUnless { it == name || it == suggested || plain && bytes.contentEquals(it.toByteArray()) }.orEmpty()
    return SharedContent(sharedNoteTitle(suggested, name.substringBeforeLast('.')), caption, name, bytes,
        plain && caption.isEmpty())
}

private suspend fun SharedContent.capture(context: Context): SharedContent {
    if (filename != null) return this
    val address = webAddress(body) ?: return this
    val page = captureWebPage(context, address) ?: return copy(linkOnly = true)
    return copy(title = sharedNoteTitle(page.title.ifBlank { title }, body), clip = page)
}

@Composable
private fun ShareSheet(intent: Intent, close: () -> Unit) {
    val context = LocalContext.current
    var content by remember { mutableStateOf<SharedContent?>(null) }
    var error by remember { mutableStateOf(false) }
    LaunchedEffect(intent) {
        try {
            val received = withContext(Dispatchers.IO) { receive(context, intent) }
            content = received.capture(context)
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (_: Exception) {
            error = true
        }
    }
    var saving by remember { mutableStateOf(false) }
    var saved by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(saved) {
        if (saved) {
            delay(1300)
            close()
        }
    }
    var edited by rememberSaveable { mutableStateOf(false) }
    var confirm by rememberSaveable { mutableStateOf(false) }
    val dismiss = {
        if (!saving) {
            if (edited) confirm = true else close()
        }
    }
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded),
        confirmValueChange = { next ->
            if (next == SheetValue.Hidden && edited && !saving) confirm = true
            next != SheetValue.Hidden || (!edited && !saving)
        })
    ModalBottomSheet(dismiss, sheetState = sheet, containerColor = colors.surface) {
        Column(Modifier.fillMaxSize().imePadding().padding(horizontal = Tokens.marginAndroid).centeredWidth()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(dismiss, enabled = !saving) { PixelIcon("close", "Cancel") }
                Text("New note", style = styles.uiSection)
            }
            if (error) Text("Couldn’t read the shared item. Files can be up to 20 MB.", color = colors.danger.readableOn(colors.surface))
            else if (content == null) LinearProgressIndicator()
            if (saved) {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text("Saved", style = styles.uiSection, color = colors.success)
                }
            } else content?.let { item ->
                ShareForm(item, saving, { saving = it }, { edited = it }) { edited = false; saved = true }
            }
        }
    }
    if (confirm) AlertDialog(
        onDismissRequest = { confirm = false }, title = { Text("Discard this note?") },
        confirmButton = { TextButton(close) { Text("Discard", color = colors.danger.readableOn(colors.surfaceControl)) } },
        dismissButton = { TextButton({ confirm = false }) { Text("Keep Editing") } },
    )
}

@Composable
private fun ColumnScope.ShareForm(item: SharedContent, saving: Boolean, busy: (Boolean) -> Unit, changed: (Boolean) -> Unit, close: () -> Unit) {
    val context = LocalContext.current
    val recent = remember { RecentFolders(context) }
    val scope = rememberCoroutineScope()
    var title by rememberSaveable { mutableStateOf(item.title) }
    val titleIssue = invalidNameText(title)
    val previous = remember { recent.lastShare }
    // Opening another destination reorders recents, but must not redirect the shortcut.
    var inboxTree by rememberSaveable {
        val known = recent.all.map(Recent::uri)
        mutableStateOf(previous?.first?.takeIf { it in known } ?: recent.last?.takeIf { it in known } ?: known.firstOrNull())
    }
    val inboxVault = recent.all.firstOrNull { it.uri == inboxTree }
    var tree by rememberSaveable { mutableStateOf(inboxTree) }
    var choice by rememberSaveable(tree) { mutableStateOf<String?>(null) }
    var folders by remember(tree) { mutableStateOf(emptyList<String>()) }
    var inbox by remember(tree) { mutableStateOf(emptyList<String>()) }
    val destinations = remember(folders, inbox) { ShareFolders(folders, inbox) }
    val parent = destinations.selected(choice, previous?.takeIf { it.first == tree }?.second)
    var problem by remember { mutableStateOf<String?>(null) }
    val choose = rememberLauncherForActivityResult(OpenDocumentTree()) { result ->
        if (result != null) {
            runCatching { recent.grant(result); tree = result }
                .onFailure { problem = "This folder is unavailable." }
        }
    }
    LaunchedEffect(tree) {
        problem = null
        val selected = tree ?: return@LaunchedEffect
        try {
            val provider = withContext(Dispatchers.IO) { SafProvider(context, selected) }
            check(provider.writable)
            launch {
                inbox = withContext(Dispatchers.IO) {
                    try {
                        provider.shareInboxes()
                    } catch (_: InboxException) {
                        emptyList()
                    }
                }
            }
            folders = withContext(Dispatchers.IO) {
                MobileVault(provider, true).use { listOf("") + it.entries().filter(Entry::folder).map(Entry::path) }
            }
            recent.remember(selected, provider.name)
            if (inboxTree == null) inboxTree = selected
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (_: Exception) {
            problem = "Choose a writable folder."
        }
    }
    Column(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Title", style = styles.ui)
        TextField(title, { title = it; changed(it != item.title) }, Modifier.fillMaxWidth(), singleLine = true,
            shape = MaterialTheme.shapes.medium, colors = findColors())
        if (titleIssue != null) Text(titleIssue, color = colors.danger.readableOn(colors.surface), style = styles.caption)
        SharedPreview(item)
        HorizontalDivider()
        ShareDestination(recent.all, tree, { tree = it }, { choose.launch(null) })
        HorizontalDivider()
        if (folders.isNotEmpty()) key(tree) {
            FolderChoice(destinations.choices, parent) { choice = it }
        }
        HorizontalDivider()
        RejectFeedback(problem)
        problem?.let { Text(it, color = colors.danger.readableOn(colors.surface)) }
    }
    fun save(selected: Uri, toInbox: Boolean) {
        val name = title.trim()
        val preferred = previous?.takeIf { it.first == selected }?.second
        problem = null
        busy(true)
        scope.launch {
            try {
                withContext(Dispatchers.IO + NonCancellable) {
                    val provider = SafProvider(context, selected)
                    check(provider.writable)
                    val destination = if (toInbox) provider.quickInbox(preferred) else parent
                    MobileVault(provider, false).use { item.save(it, destination, name) }
                    recent.lastShare = selected to destination
                }
                close()
            } catch (_: Exception) {
                problem = if (toInbox) "Couldn’t save to Inbox. Check the vault and its .datalith/folders.toml rules."
                    else "Couldn’t save this item. Check the folder and title."
            } finally {
                busy(false)
            }
        }
    }
    Row(Modifier.fillMaxWidth().padding(bottom = Tokens.marginAndroid),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib8), verticalAlignment = Alignment.CenterVertically) {
        val ready = !saving && titleIssue == null
        val action = Modifier.weight(1f).heightIn(min = Tokens.barAndroid)
        if (inboxVault != null) {
            FilledTonalButton({ save(inboxVault.uri, toInbox = true) }, action, enabled = ready) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        PixelIcon("inbox")
                        Spacer(Modifier.width(Tokens.fib8))
                        Text("Inbox")
                    }
                    if (inboxVault.uri != tree) Text(inboxVault.name, style = styles.caption,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }
        Button({ tree?.let { save(it, toInbox = false) } }, action, enabled = ready && folders.isNotEmpty()) {
            PixelIcon("check")
            Spacer(Modifier.width(Tokens.fib8))
            Text(when {
                saving -> "Saving…"
                item.linkOnly -> "Save Link"
                else -> "Save"
            })
        }
    }
}

@Composable
private fun SharedPreview(item: SharedContent) {
    val image by produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, item) {
        val bytes = item.data ?: return@produceState
        value = withContext(Dispatchers.IO) {
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            options.inSampleSize = (maxOf(options.outWidth, options.outHeight) / 800).coerceAtLeast(1)
            options.inJustDecodeBounds = false
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)?.asImageBitmap()
        }
    }
    image?.let { Image(it, item.filename, Modifier.fillMaxWidth().heightIn(max = 240.dp)) }
    item.filename?.let { Text(it, color = colors.textMuted) }
    if (item.linkOnly) Text("Couldn’t read this page. You can save the link instead.",
        color = colors.danger.readableOn(colors.surface))
    if (item.body.isNotBlank()) Row(Modifier.padding(vertical = Tokens.fib8),
        horizontalArrangement = Arrangement.spacedBy(Tokens.fib13), verticalAlignment = Alignment.CenterVertically) {
        if (item.body.startsWith("https://") || item.body.startsWith("http://")) PixelIcon("link", tint = colors.textMuted)
        Text(item.body, maxLines = 12, color = colors.textMuted)
    }
}

@Composable
private fun ShareDestination(all: List<Recent>, tree: Uri?, select: (Uri) -> Unit, choose: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box {
        Row(Modifier.fillMaxWidth().clickable { menu = true }.heightIn(min = Tokens.rowAndroid),
            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.fib8)) {
            Text("Vault", Modifier.weight(1f))
            Text(all.find { it.uri == tree }?.name ?: "Choose a vault", Modifier.widthIn(max = 190.dp),
                color = colors.textMuted, style = styles.uiSecondary, maxLines = 1)
            PixelIcon("chevron-down", small = true)
        }
        AppMenu(menu, { menu = false }) {
            all.forEach { recent ->
                MenuRow(recent.name + " · " + recent.location, "folder") { menu = false; select(recent.uri) }
            }
            MenuRow("Open a folder", "folder-plus") { menu = false; choose() }
        }
    }
}

@Composable
private fun FolderChoice(children: List<String>, parent: String, choose: (String) -> Unit) {
    var picking by remember { mutableStateOf(false) }
    androidx.activity.compose.BackHandler(picking) { picking = false }
    if (!picking) OptionRow("Folder", parent.ifEmpty { "Root" }, inset = false) { picking = true }
    else {
        MenuPage("Folder") { picking = false }
        children.forEach { folder ->
            Option(folder.ifEmpty { "Root" }, parent == folder) { choose(folder); picking = false }
            if (folder.isEmpty()) HorizontalDivider()
        }
    }
}
