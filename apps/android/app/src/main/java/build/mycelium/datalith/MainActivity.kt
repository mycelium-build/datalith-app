package build.mycelium.datalith

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts.OpenDocumentTree
import androidx.activity.viewModels
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.*

class MainActivity : ComponentActivity() {
    private val folders by viewModels<FolderPicker>()

    override fun onResume() {
        super.onResume()
        folders.refresh()
    }

    override fun onStop() {
        folders.savePending()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        build.mycelium.datalith.core.start(filesDir.path)
        enableEdgeToEdge()
        setContent {
            DatalithTheme {
                Surface(Modifier.fillMaxSize()) { FolderScreen(folders) }
            }
        }
    }
}

class FolderPicker(app: Application) : AndroidViewModel(app) {
    val recents = RecentFolders(app)
    var folder by mutableStateOf<Folder?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var failure by mutableStateOf<String?>(null)
        private set
    var selected by mutableStateOf<Uri?>(null)
        private set
    var switcher by mutableStateOf(false)
    private var opening: Job? = null
    private var active: Uri? = null
    var removal by mutableStateOf<Uri?>(null)

    init {
        recents.last?.let { open(it) }
    }

    fun home() {
        opening?.cancel()
        loading = false
        failure = null
        switcher = false
        folder?.close()
        folder = null
        selected = null
        active = null
        recents.last = null
    }

    fun remove(uri: Uri) {
        if (selected == uri) {
            if (active == uri) home() else cancelOpening()
        }
        recents.forget(uri)
        removal = uri
    }

    fun cancelOpening() {
        if (folder == null) return home()
        opening?.cancel()
        loading = false
        failure = null
        selected = active
    }

    fun open(uri: Uri?, grant: Boolean = false) {
        switcher = false
        if (folder != null && selected == uri && failure == null) return
        selected = uri
        loading = true
        failure = null
        opening?.cancel()
        opening = viewModelScope.launch {
            var pending: Folder? = null
            try {
                withContext(Dispatchers.IO) {
                    if (grant && uri != null) recents.grant(uri)
                    val next = Folder(uri?.let { SafProvider(getApplication(), it) })
                    pending = next
                    if (next.documentation) {
                        val page = next.read(next.files.getValue("Welcome.md"))
                        next.ui.tabs.show(page, Visit.Open)
                    }
                }
                val next = checkNotNull(pending)
                if (uri != null) recents.remember(uri, next.name)
                folder?.close()
                folder = next
                active = uri
                pending = null
                recents.last = uri
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                failure = if (uri == null) "Documentation could not be opened." else "This folder could not be found."
            } finally {
                pending?.close()
                if (isActive) loading = false
            }
        }
    }

    fun refresh() {
        val current = folder ?: return
        if (current.documentation || loading) return
        viewModelScope.launch {
            try {
                current.refresh()
                withContext(Dispatchers.IO) { current.catalog.refresh() }
                if (folder === current) current.reloadDocuments()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                if (folder === current) failure = "The folder is no longer available."
            }
        }
    }

    fun savePending() {
        val current = folder ?: return
        val draft = current.ui.editing.draft ?: return
        if (!draft.finishing && draft.error == null) viewModelScope.launch { draft.flush(current) }
    }

    override fun onCleared() { folder?.close() }
}

@Composable
private fun FolderScreen(picker: FolderPicker) {
    val launcher = rememberLauncherForActivityResult(OpenDocumentTree()) { uri ->
        if (uri != null) {
            val replaced = if (picker.failure != null) picker.selected else null
            picker.open(uri, true)
            if (replaced != null && replaced != uri) picker.recents.forget(replaced)
        }
    }
    val choose = { picker.switcher = false; launcher.launch(null) }
    val folder = picker.folder
    when {
        picker.loading || picker.failure != null -> OpeningFolder(picker, choose)
        folder == null -> Home(picker, choose)
        else -> key(folder) { Library(folder) { picker.switcher = true } }
    }
    if (picker.switcher) VaultSwitcher(picker, choose)
}
