package build.mycelium.datalith.native

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.viewModels
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.lifecycle.*
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import build.mycelium.datalith.core.clipView
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.FolderChoices
import java.time.LocalDateTime
import kotlinx.coroutines.*
import uniffi.datalith_android_ffi.FfiException
import uniffi.datalith_android_ffi.Metadata
import uniffi.datalith_android_ffi.clipDocument
import uniffi.datalith_android_ffi.saveClip

/** The clip writer of the old namespace over the app's SAF provider, until clips move (S9). */
private class ClipProvider(private val saf: SafProvider) :
    uniffi.datalith_android_ffi.DocumentProvider {
    private fun <T> call(run: () -> T): T =
        try {
            run()
        } catch (e: Exception) {
            throw FfiException.Failure(e.toString())
        }

    override fun list(directory: String) = call { saf.list(directory) }

    override fun isDirectory(path: String) = call { saf.isDirectory(path) }

    override fun read(path: String) = call { saf.read(path) }

    override fun attributes(path: String) =
        call { saf.attributes(path).let { Metadata(it.size, it.modifiedNs) } }

    override fun save(path: String, expected: ByteArray?, content: ByteArray) = call {
        saf.save(path, expected, content)
    }

    override fun mkdir(path: String) = call { saf.mkdir(path) }

    override fun rename(from: String, to: String) = call { saf.rename(from, to) }
}

class ClipModel(app: Application) : AndroidViewModel(app) {
    val theme = (app as build.mycelium.datalith.native.app.DatalithApp).store.theme
    private val prefs = Prefs(app)
    /** The last failure, shown in the sheet. */
    var failure by mutableStateOf<String?>(null)
        private set

    var vaults by mutableStateOf<List<Recent>?>(null)
        private set

    var vault by mutableStateOf<Recent?>(null)
        private set

    var folder by mutableStateOf("")
    var saving by mutableStateOf(false)
        private set

    var saved by mutableStateOf<Pair<Recent, String>?>(null)
        private set

    init {
        viewModelScope.launch {
            try {
                // The writable folders this app holds a grant to, most recent first.
                val choices =
                    withContext(Dispatchers.IO) {
                        app.contentResolver.persistedUriPermissions
                            .filter { it.isReadPermission && it.isWritePermission }
                            .sortedByDescending { it.persistedTime }
                            .mapNotNull { grant ->
                                runCatching {
                                        Recent(
                                            grant.uri.toString(),
                                            SafProvider(app.contentResolver, grant.uri).vaultName(),
                                        )
                                    }
                                    .getOrNull()
                            }
                    }
                val last = prefs.clipDestination()
                val current = (app as DatalithApp).platform.live?.grant
                vault =
                    choices.find { it.uri == last?.first }
                        ?: choices.find { it.uri == current }
                        ?: choices.firstOrNull()
                folder = last?.second?.takeIf { last.first == vault?.uri }.orEmpty()
                vaults = choices
            } catch (e: Exception) {
                vaults = emptyList()
                error(e)
            }
        }
    }

    private fun provider(v: Recent) =
        SafProvider(getApplication<Application>().contentResolver, Uri.parse(v.uri))

    suspend fun folders(v: Recent) =
        withContext(Dispatchers.IO) {
            val saf = provider(v)
            buildList {
                fun children(parent: String) {
                    add(parent)
                    for (name in saf.list(parent).sorted()) {
                        if (name.startsWith('.')) continue
                        val path = if (parent.isEmpty()) name else "$parent/$name"
                        if (saf.isDirectory(path)) children(path)
                    }
                }
                children("")
            }
        }

    fun select(v: Recent, path: String) {
        vault = v
        folder = path
    }

    fun error(e: Exception) {
        failure = e.localizedMessage ?: "Couldn't save the clip"
    }

    fun save(title: String, clip: Clip) {
        val destination = vault ?: return
        if (saving || saved != null || title.isBlank()) return
        val path = folder
        saving = true
        viewModelScope.launch {
            try {
                val result =
                    withContext(Dispatchers.IO) {
                        saveClip(
                            ClipProvider(provider(destination)),
                            path,
                            title,
                            clipDocument(clip.source, clip.created, clip.body),
                        )
                    }
                saved = destination to result
                prefs.rememberClip(destination.uri, path)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error(e)
            } finally {
                saving = false
            }
        }
    }
}

class ClipActivity : ComponentActivity() {
    private val vm: ClipModel by viewModels()

    @OptIn(ExperimentalMaterial3Api::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.action != Intent.ACTION_SEND || intent.type != "text/plain") {
            finish()
            return
        }
        enableEdgeToEdge()
        val clip =
            makeClip(
                intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty(),
                intent.getStringExtra(Intent.EXTRA_SUBJECT),
                LocalDateTime.now(),
            )
        // The core's words for this surface: it draws its own controls (parity-allow.toml).
        val words = clipView(resources.configuration.locales[0].toLanguageTag())
        setContent {
            val theme by vm.theme.collectAsStateWithLifecycle(context = kotlinx.coroutines.Dispatchers.Main)
            val settings = theme
            build.mycelium.datalith.native.shell.AdaptiveWindow(this@ClipActivity) {
                DatalithTheme(settings) {
                    val saved = vm.saved
                    if (saved != null) {
                        SideEffect {
                            window.setGravity(android.view.Gravity.BOTTOM)
                            window.setLayout(
                                android.view.ViewGroup.LayoutParams.MATCH_PARENT,
                                android.view.ViewGroup.LayoutParams.WRAP_CONTENT,
                            )
                            window.addFlags(
                                android.view.WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
                            )
                        }
                        val (vault, path) = saved
                        // A confirmation like a toast: 8 s with its action, then the clip closes.
                        LaunchedEffect(saved) {
                            delay(8000)
                            finish()
                        }
                        Row(
                            Modifier.fillMaxWidth()
                                .navigationBarsPadding()
                                .padding(horizontal = 16.dp, vertical = 8.dp)
                                .background(colors.bg)
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .semantics { liveRegion = LiveRegionMode.Polite },
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Saved to ${vault.name}", Modifier.weight(1f), color = colors.fg)
                            TextButton(
                                onClick = {
                                    val uri =
                                        Uri.Builder()
                                            .scheme("datalith")
                                            .authority("open")
                                            .appendQueryParameter("vault", vault.name)
                                            .appendQueryParameter("path", path)
                                            .build()
                                    startActivity(
                                        Intent(
                                                Intent.ACTION_VIEW,
                                                uri,
                                                this@ClipActivity,
                                                MainActivity::class.java,
                                            )
                                            .addFlags(
                                                Intent.FLAG_ACTIVITY_NEW_TASK or
                                                    Intent.FLAG_ACTIVITY_CLEAR_TOP
                                            )
                                    )
                                    finish()
                                }
                            ) {
                                Text("Open")
                            }
                        }
                    } else {
                        var picking by rememberSaveable { mutableStateOf(false) }
                        var title by
                            rememberSaveable(stateSaver = TextFieldValue.Saver) {
                                mutableStateOf(
                                    TextFieldValue(clip.title, TextRange(0, clip.title.length))
                                )
                            }
                        build.mycelium.datalith.native.shell.AdaptiveSheet(
                            onDismissRequest = { if (!vm.saving) finish() },
                            sheetState =
                                rememberModalBottomSheetState(
                                    skipPartiallyExpanded = true,
                                    confirmValueChange = { !vm.saving || it != SheetValue.Hidden },
                                ),
                        ) {
                            Column(
                                Modifier.fillMaxWidth()
                                    .verticalScroll(rememberScrollState())
                                    .imePadding()
                                    .padding(16.dp),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                if (picking) {
                                    ClipDestination(vm, { picking = false })
                                    BackHandler { picking = false }
                                } else {
                                    Text("New note", fontFamily = pixel, fontSize = 20.sp)
                                    when {
                                        vm.vaults == null -> LinearProgressIndicator()
                                        vm.vault == null -> {
                                            Text("Open Datalith once to choose a vault")
                                            TextButton(
                                                onClick = {
                                                    startActivity(
                                                        Intent(
                                                                this@ClipActivity,
                                                                MainActivity::class.java,
                                                            )
                                                            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                                                    )
                                                    finish()
                                                }
                                            ) {
                                                Text("Open Datalith")
                                            }
                                        }
                                        else -> {
                                            OutlinedTextField(
                                                title,
                                                { title = it },
                                                Modifier.fillMaxWidth(),
                                                singleLine = true,
                                                label = { Text("Title") },
                                                enabled = !vm.saving,
                                                keyboardOptions =
                                                    KeyboardOptions(imeAction = ImeAction.Done),
                                                keyboardActions =
                                                    KeyboardActions(
                                                        onDone = { vm.save(title.text, clip) }
                                                    ),
                                            )
                                            Text(
                                                clip.body,
                                                maxLines = 4,
                                                overflow = TextOverflow.Ellipsis,
                                                color = colors.muted,
                                            )
                                            TextButton(
                                                onClick = { picking = true },
                                                enabled = !vm.saving,
                                            ) {
                                                Text(
                                                    "Save to ${vm.vault?.name} › ${vm.folder.ifEmpty { "Root" }}"
                                                )
                                            }
                                            // Back, a swipe or the scrim cancel too (spec §5.10).
                                            Row(Modifier.align(Alignment.End)) {
                                                TextButton(onClick = { finish() }, enabled = !vm.saving) { // parity-allow: clipper-cancel
                                                    Text(words.cancel)
                                                }
                                                TextButton(
                                                    onClick = { vm.save(title.text, clip) },
                                                    enabled = !vm.saving && title.text.isNotBlank(),
                                                ) {
                                                    Text("Save")
                                                }
                                            }
                                        }
                                    }
                                }
                                vm.failure?.let {
                                    Text(
                                        it,
                                        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                                        color = colors.danger,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ClipDestination(vm: ClipModel, done: () -> Unit) {
    val initial = vm.vault ?: return
    var selected by remember { mutableStateOf(initial) }
    var expanded by remember { mutableStateOf(false) }
    var folders by remember(selected) { mutableStateOf(emptyList<String>()) }
    LaunchedEffect(selected) {
        try {
            folders = vm.folders(selected)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            vm.error(e)
        }
    }
    Box {
        TextButton(onClick = { expanded = true }) { Text("${selected.name} ⌄") }
        DropdownMenu(expanded, { expanded = false }) {
            vm.vaults.orEmpty().forEach { v ->
                DropdownMenuItem(
                    text = { Text(v.name) },
                    onClick = {
                        selected = v
                        expanded = false
                    },
                )
            }
        }
    }
    var creating by rememberSaveable(selected.uri) { mutableStateOf(false) }
    var folderPath by rememberSaveable(selected.uri) { mutableStateOf("") }
    if (creating) {
        OutlinedTextField(
            folderPath,
            { folderPath = it },
            Modifier.fillMaxWidth(),
            label = { Text("Folder path in ${selected.name}") },
            singleLine = true,
        )
        val valid =
            folderPath.split('/').all { it.isNotBlank() && !it.startsWith('.') && '\\' !in it }
        TextButton(
            onClick = {
                vm.select(selected, folderPath.trim())
                done()
            },
            enabled = valid,
        ) {
            Text("Use folder")
        }
    } else {
        TextButton(onClick = { creating = true }) { Text("New folder…") }
    }
    FolderChoices(selected.name, folders) {
        vm.select(selected, it)
        done()
    }
}
