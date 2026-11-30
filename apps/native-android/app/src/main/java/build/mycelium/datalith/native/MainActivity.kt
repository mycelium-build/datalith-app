package build.mycelium.datalith.native

import android.content.Intent
import android.os.Bundle
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import build.mycelium.datalith.native.shell.Shell
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.workspace.Workspace

class MainActivity : ComponentActivity() {
    private val vm: Workspace by viewModels()
    private val picker =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            if (uri != null)
                try {
                    try {
                        contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION or
                                Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
                        )
                    } catch (_: SecurityException) {
                        contentResolver.takePersistableUriPermission(
                            uri,
                            Intent.FLAG_GRANT_READ_URI_PERMISSION,
                        )
                    }
                    vm.openVault(uri.toString())
                } catch (e: SecurityException) {
                    vm.showError(e)
                }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            val state by vm.state.collectAsStateWithLifecycle()
            BackHandler { vm.back { moveTaskToBack(true) } }
            if (state.search && android.os.Build.VERSION.SDK_INT >= 33) {
                DisposableEffect(Unit) {
                    val callback = android.window.OnBackInvokedCallback { vm.search(false) }
                    onBackInvokedDispatcher.registerOnBackInvokedCallback(
                        android.window.OnBackInvokedDispatcher.PRIORITY_OVERLAY,
                        callback,
                    )
                    onDispose { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(callback) }
                }
            }
            DatalithTheme { Shell(state, vm) { picker.launch(null) } }
        }
    }

    override fun onPause() {
        vm.pause()
        super.onPause()
    }
}
