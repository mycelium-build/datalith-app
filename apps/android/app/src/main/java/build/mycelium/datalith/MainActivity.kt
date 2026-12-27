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

    override fun onRestart() {
        super.onRestart()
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
    private val prefs = app.getSharedPreferences("folder", 0)
    private val resolver = app.contentResolver
    var folder by mutableStateOf<Folder?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var failure by mutableStateOf<String?>(null)
        private set

    init {
        prefs.getString("tree", null)?.let { open(Uri.parse(it)) }
    }

    fun open(uri: Uri) {
        loading = true
        failure = null
        viewModelScope.launch {
            try {
                val next = withContext(Dispatchers.IO) {
                    val read = Intent.FLAG_GRANT_READ_URI_PERMISSION
                    try {
                        resolver.takePersistableUriPermission(uri, read or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
                    } catch (_: SecurityException) {
                        resolver.takePersistableUriPermission(uri, read)
                    }
                    Folder(SafProvider(getApplication(), uri))
                }
                folder?.close()
                folder = next
                prefs.edit().putString("tree", uri.toString()).apply()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                failure = "This folder could not be opened."
            } finally {
                loading = false
            }
        }
    }

    fun refresh() {
        val current = folder ?: return
        viewModelScope.launch {
            try {
                current.refresh()
                current.catalog.refresh()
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
    val launcher = rememberLauncherForActivityResult(OpenDocumentTree()) { it?.let(picker::open) }
    val choose = { launcher.launch(null) }
    val folder = picker.folder
    if (folder != null && !picker.loading && picker.failure == null) {
        key(folder) { Library(folder, choose) }
    }
    if (picker.loading || folder == null || picker.failure != null) {
        Column(
            Modifier.fillMaxSize().safeDrawingPadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(Tokens.fib13, Alignment.CenterVertically),
        ) {
            if (picker.loading) {
                CircularProgressIndicator()
            } else {
                PixelIcon("folder", tint = colors.textMuted)
                Text(picker.failure ?: "No Folder Open", style = Styles.uiSection)
                Button(onClick = choose) { Text("Open Folder") }
            }
        }
    }
}
