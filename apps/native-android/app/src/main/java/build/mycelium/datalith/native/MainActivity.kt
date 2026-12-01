package build.mycelium.datalith.native

import android.os.Bundle
import android.os.StrictMode
import android.view.*
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.luminance
import androidx.core.view.WindowCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.native.shell.Shell
import build.mycelium.datalith.native.shell.Shortcut
import build.mycelium.datalith.native.theme.*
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
        window.isNavigationBarContrastEnforced = false
        if (savedInstanceState == null) receive(intent)
        setContent {
            val state by vm.state.collectAsStateWithLifecycle()
            BackHandler(enabled = !state.settings) { vm.back { moveTaskToBack(true) } }
            val definitionOpen = state.editor != null && state.document?.base != null
            if (
                (state.search || definitionOpen) &&
                    !state.settings &&
                    state.sheet == null &&
                    android.os.Build.VERSION.SDK_INT >= 33
            ) {
                DisposableEffect(definitionOpen) {
                    val callback =
                        android.window.OnBackInvokedCallback {
                            if (definitionOpen) vm.done() else vm.search(false)
                        }
                    onBackInvokedDispatcher.registerOnBackInvokedCallback(
                        android.window.OnBackInvokedDispatcher.PRIORITY_OVERLAY,
                        callback,
                    )
                    onDispose { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(callback) }
                }
            }
            val appearance by vm.appearance.collectAsStateWithLifecycle()
            appearance?.let { settings ->
                build.mycelium.datalith.native.shell.AdaptiveWindow(this@MainActivity) {
                    DatalithTheme(settings) {
                        val lightBackground = colors.bg.luminance() > .179f
                        SideEffect {
                            WindowCompat.getInsetsController(window, window.decorView).apply {
                                isAppearanceLightStatusBars = lightBackground
                                isAppearanceLightNavigationBars = lightBackground
                            }
                        }
                        Shell(state, vm) { picker.launch(null) }
                    }
                }
            }
        }
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val shortcut =
            Shortcut.entries.firstOrNull {
                it.key == event.keyCode && event.hasModifiers(it.modifiers)
            }
        if (
            shortcut != null &&
                event.action == KeyEvent.ACTION_DOWN &&
                event.repeatCount == 0 &&
                shortcut.invoke(vm)
        )
            return true
        return super.dispatchKeyEvent(event)
    }

    override fun onProvideKeyboardShortcuts(
        groups: MutableList<KeyboardShortcutGroup>,
        menu: Menu?,
        deviceId: Int,
    ) {
        super.onProvideKeyboardShortcuts(groups, menu, deviceId)
        groups.add(
            KeyboardShortcutGroup(
                "Datalith",
                Shortcut.entries.map { KeyboardShortcutInfo(it.label, it.key, it.modifiers) },
            )
        )
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        receive(intent)
    }

    private fun receive(intent: android.content.Intent) {
        if (intent.action == android.content.Intent.ACTION_VIEW)
            intent.data?.let { uri -> vm.viewUri(uri) { picker.launch(null) } }
    }

    override fun onPause() {
        vm.pause()
        super.onPause()
    }
}
