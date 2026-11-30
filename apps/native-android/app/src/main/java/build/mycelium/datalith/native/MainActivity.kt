package build.mycelium.datalith.native

import android.os.Bundle
import android.os.StrictMode
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.native.shell.Shell
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.workspace.Workspace

class MainActivity : ComponentActivity() {
    private val vm: Workspace by viewModels()
    private val picker =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            if (uri != null) vm.openPickedVault(uri)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (BuildConfig.DEBUG)
            StrictMode.setThreadPolicy(
                StrictMode.ThreadPolicy.Builder().detectAll().penaltyLog().build()
            )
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
            val palettes by vm.palettes.collectAsStateWithLifecycle()
            palettes?.let { DatalithTheme(it) { Shell(state, vm) { picker.launch(null) } } }
        }
    }

    override fun onPause() {
        vm.pause()
        super.onPause()
    }
}
