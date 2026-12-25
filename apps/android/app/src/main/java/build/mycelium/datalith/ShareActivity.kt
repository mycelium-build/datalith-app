package build.mycelium.datalith

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import build.mycelium.datalith.core.*
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class ShareActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        start(filesDir.path)
        enableEdgeToEdge()
        setContent {
            LaunchedEffect(Unit) { withContext(Dispatchers.IO) { ShareJournal.cleanInterrupted(applicationContext) } }
            CompositionLocalProvider(LocalFonts provides remember { Fonts(this) }) {
                AppTheme(remember { Preferences() }) {
                    ShareSheet(intent) { finish() }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ShareSheet(intent: Intent?, pendingId: String? = null, close: () -> Unit) {
    val context = LocalContext.current
    val id = if (intent != null) rememberSaveable(intent) { java.util.UUID.randomUUID().toString() } else pendingId
    val journal = remember(id) { ShareJournal(context, id) }
    val scope = rememberCoroutineScope()
    val vaults = remember { context.recentVaults() }
    var content by remember { mutableStateOf<SharedContent?>(null) }
    DisposableEffect(Unit) { onDispose { content?.release() } }
    var title by remember { mutableStateOf("") }
    var tree by remember { mutableStateOf<Uri?>(null) }
    var folder by remember { mutableStateOf("") }
    var folders by remember { mutableStateOf(emptyList<String>()) }
    var error by remember { mutableStateOf<TextKey?>(null) }
    var pending by remember { mutableStateOf(journal.pending) }
    var loading by remember { mutableStateOf(true) }
    var saving by remember { mutableStateOf(false) }
    var choices by remember { mutableStateOf<TextKey?>(null) }
    val cancel = confirmDiscard({ pending }) {
        if (!pending) close() else {
            saving = true
            scope.launch {
                val cleared = withContext(Dispatchers.IO) { runCatching { journal.clear() }.isSuccess }
                if (cleared) close() else {
                    saving = false
                    error = TextKey.SAVE_FAILED
                }
            }
        }
    }
    LaunchedEffect(intent) {
        if (intent == null && !pending) {
            close()
            return@LaunchedEffect
        }
        var copy: SharedContent? = null
        try {
            val recovered = if (pending) withContext(Dispatchers.IO) { journal.read() } else null
            val incoming = recovered?.content ?: withContext(Dispatchers.IO) {
                SharedContent.read(context, requireNotNull(intent)).also { copy = it }
            }
            content = incoming
            copy = null
            title = recovered?.title ?: incoming.suggestion
            tree = recovered?.tree ?: vaults.firstOrNull { it.tree == journal.lastTree }?.tree ?: vaults.firstOrNull()?.tree
            folder = recovered?.folder ?: if (tree == journal.lastTree) journal.lastFolder else ""
            if (tree == null) error = TextKey.SHARE_NEEDS_VAULT
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: SharedFileTooLarge) {
            error = TextKey.SHARED_FILE_TOO_LARGE
        } catch (_: Exception) {
            error = TextKey.UNSUPPORTED
        } finally {
            copy?.release()
            loading = false
        }
    }
    LaunchedEffect(tree) {
        val selected = tree ?: return@LaunchedEffect
        loading = true
        folders = emptyList()
        error = null
        try {
            folders = withContext(Dispatchers.IO) {
                MobileVault(context.shareFolder(selected), true).use { session ->
                    listOf("") + session.entries().filter { it.folder }.map { it.path }
                }
            }
            error = null
            if (folder !in folders) {
                if (pending) error = TextKey.UNAVAILABLE else folder = ""
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: UnfinishedDraft) {
            error = TextKey.FINISH_EDITING_FIRST
        } catch (_: Exception) {
            error = TextKey.SHARE_NEEDS_VAULT
        } finally { if (tree == selected) loading = false }
    }
    fun save() {
        val request = Share(content ?: return, tree ?: return, folder, title)
        if (saving) return
        saving = true
        val resume = pending
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                runCatching { if (resume) journal.retry() else journal.save(request) }
            }
            if (result.isSuccess) close() else {
                saving = false
                pending = journal.pending
                error = when (result.exceptionOrNull()) {
                    is ShareUnavailable -> {
                        content = null
                        TextKey.SHARE_UNAVAILABLE
                    }
                    is VaultException.ReadOnly -> TextKey.SHARE_NEEDS_VAULT
                    is UnfinishedDraft -> TextKey.FINISH_EDITING_FIRST
                    is SharedFileTooLarge -> TextKey.SHARED_FILE_TOO_LARGE
                    else -> TextKey.SAVE_FAILED
                }
            }
        }
    }
    val canDismiss = rememberUpdatedState(!saving)
    val sheet = rememberBottomSheetState(initialValue = SheetValue.Hidden,
        enabledValues = setOf(SheetValue.Hidden, SheetValue.Expanded),
        confirmValueChange = { it != SheetValue.Hidden || canDismiss.value })
    ModalBottomSheet(onDismissRequest = { if (!saving) close() }, sheetState = sheet, containerColor = rgba(colors().surface)) {
        Column(Modifier.fillMaxWidth().imePadding().verticalScroll(rememberScrollState()).padding(Tokens.space4),
            verticalArrangement = Arrangement.spacedBy(Tokens.space2)) {
            Text(text(TextKey.NEW_NOTE), style = LocalFonts.current.body(21, bold = true))
            OutlinedTextField(title, { title = it }, Modifier.fillMaxWidth(), readOnly = saving || pending || content == null,
                label = { Text(text(TextKey.NOTE_TITLE)) }, singleLine = true, shape = RectangleShape)
            content?.let {
                it.caption?.let { caption -> Text(caption, maxLines = 3, overflow = TextOverflow.Ellipsis) }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.space2)) {
                    Pixel("link")
                    Text(it.preview, color = rgba(colors().textMuted), maxLines = 3, overflow = TextOverflow.Ellipsis)
                }
            }
            fun label(item: Recent): String = if (vaults.count { it.name == item.name } == 1) item.name
                else item.name + " · " + item.tree.authority + " / " + android.provider.DocumentsContract.getTreeDocumentId(item.tree)
            val chosen = vaults.firstOrNull { it.tree == tree }
            ListItem(onClick = { choices = TextKey.VAULT }, enabled = content != null && !pending && !saving && vaults.isNotEmpty(),
                leadingContent = { Pixel("folder") }, trailingContent = { Pixel("chevron-down") },
                supportingContent = { chosen?.let { Text(label(it)) } }) { Text(text(TextKey.VAULT)) }
            ListItem(onClick = { choices = TextKey.FOLDER }, enabled = content != null && !pending && !saving && folders.isNotEmpty(),
                leadingContent = { Pixel("folder") }, trailingContent = { Pixel("chevron-down") },
                supportingContent = { if (tree != null) Text(folder.ifEmpty { text(TextKey.VAULT_ROOT) }) }) {
                Text(text(TextKey.FOLDER))
            }
            choices?.let { key ->
                AlertDialog(onDismissRequest = { choices = null }, title = { Text(text(key)) },
                    text = {
                        LazyColumn {
                            if (key == TextKey.VAULT) items(vaults) { item ->
                                ListItem(onClick = {
                                    if (tree != item.tree) {
                                        folders = emptyList()
                                        tree = item.tree
                                        folder = if (tree == journal.lastTree) journal.lastFolder else ""
                                    }
                                    choices = null
                                }, trailingContent = { if (tree == item.tree) Pixel("check") }) { Text(label(item)) }
                            } else items(folders) { path ->
                                ListItem(onClick = { folder = path; choices = null },
                                    trailingContent = { if (folder == path) Pixel("check") }) {
                                    Text(path.ifEmpty { text(TextKey.VAULT_ROOT) })
                                }
                            }
                        }
                    }, confirmButton = { TextButton({ choices = null }) { Text(text(TextKey.CLOSE)) } })
            }
            val issue = remember(title) { invalidNameText(title) }
            if (loading || saving) LinearProgressIndicator(Modifier.fillMaxWidth())
            (error?.let(::text) ?: if (pending) text(TextKey.SAVE_FAILED) else issue?.takeIf { title.isNotEmpty() })?.let {
                Text(it, color = MaterialTheme.colorScheme.error)
            }
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                if (pending) TextButton(close, enabled = !saving) { Text(text(TextKey.LATER)) }
                TextButton(cancel, enabled = !saving, colors = neutralButtonColors()) { Text(text(TextKey.CANCEL)) }
                TextButton(::save, enabled = !loading && !saving && issue == null && content != null &&
                    chosen != null && folder in folders) { Text(text(TextKey.SAVE)) }
            }
        }
    }
}
