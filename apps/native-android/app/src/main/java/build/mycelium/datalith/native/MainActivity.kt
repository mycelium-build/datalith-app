package build.mycelium.datalith.native

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.StrictMode
import android.view.*
import androidx.activity.*
import androidx.activity.compose.*
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.graphics.luminance
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.native.app.DatalithApp
import build.mycelium.datalith.native.data.SafProvider
import build.mycelium.datalith.native.data.VaultRepository
import build.mycelium.datalith.native.parity.EffectPresenter
import build.mycelium.datalith.native.parity.perform
import build.mycelium.datalith.native.parity.view
import build.mycelium.datalith.native.shell.Shell
import build.mycelium.datalith.core.ShortcutId
import build.mycelium.datalith.native.shell.keyCodes
import build.mycelium.datalith.native.shell.matches
import build.mycelium.datalith.native.shell.metaState
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.Workspace
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity(), EffectPresenter {
    private val vm: Workspace by viewModels()
    private val app
        get() = application as DatalithApp

    private val picker =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            if (uri != null) lifecycleScope.launch { picked(uri) }
        }
    private val themePicker =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) lifecycleScope.launch { themePicked(uri) }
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
        val night =
            resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK ==
                android.content.res.Configuration.UI_MODE_NIGHT_YES
        app.dispatch(Action.SystemAppearanceChanged(night))
        // System Back goes to the core (capability SystemBack); the core answers LeaveApp when
        // there is nothing left to close (handbook "Android system Back order").
        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    app.dispatch(Action.SystemBack)
                }
            },
        )
        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                app.store.effects.collect { effects ->
                    for (effect in effects) perform(effect, this@MainActivity)
                }
            }
        }
        setContent {
            val state by vm.state.collectAsStateWithLifecycle()
            // The core sets its flows on its own thread: collect them on Main, whatever clock
            // drives the composition (a test's runs continuations where they resume).
            val shell by app.store.shell.collectAsStateWithLifecycle(context = Dispatchers.Main)
            val sidebar by app.store.sidebar.collectAsStateWithLifecycle(context = Dispatchers.Main)
            val document by app.store.document.collectAsStateWithLifecycle(context = Dispatchers.Main)
            val bars by app.store.bars.collectAsStateWithLifecycle(context = Dispatchers.Main)
            val keyboard by app.store.keyboard.collectAsStateWithLifecycle(context = Dispatchers.Main)
            val theme by app.store.theme.collectAsStateWithLifecycle(context = Dispatchers.Main)
            run {
                build.mycelium.datalith.native.shell.AdaptiveWindow(this@MainActivity) {
                    DatalithTheme(theme) {
                        val lightBackground = colors.bg.luminance() > .179f
                        SideEffect {
                            WindowCompat.getInsetsController(window, window.decorView).apply {
                                isAppearanceLightStatusBars = lightBackground
                                isAppearanceLightNavigationBars = lightBackground
                            }
                        }
                        Shell(state, vm, shell, sidebar, document, bars, keyboard, vm::dispatch)
                    }
                }
            }
        }
    }

    /** The theme file the picker gave, read and handed to the core (`Effect.PickThemeFile`). */
    private suspend fun themePicked(uri: Uri) {
        val bytes =
            withContext(Dispatchers.IO) {
                runCatching { contentResolver.openInputStream(uri)?.use { it.readBytes() } }
                    .getOrNull()
            } ?: ByteArray(0)
        app.dispatch(Action.ThemeFilePicked(uri.lastPathSegment.orEmpty(), bytes))
    }

    /** The folder picker's grant: kept across launches, then handed to the core. */
    private suspend fun picked(uri: Uri) {
        VaultRepository.persistGrant(this, uri)
        val name =
            withContext(Dispatchers.IO) {
                runCatching { SafProvider(contentResolver, uri).vaultName() }.getOrNull()
            } ?: uri.lastPathSegment.orEmpty().substringAfterLast(':').substringAfterLast('/')
        app.dispatch(Action.VaultPicked(uri.toString(), name))
    }

    override fun pickFolder() = picker.launch(null)

    override fun pickThemeFile() = themePicker.launch(arrayOf("application/json", "text/*"))

    override fun share(title: String, text: String, file: String?) {
        if (file != null) {
            lifecycleScope.launch { shareFile(file) }
            return
        }
        val send =
            Intent(Intent.ACTION_SEND).apply {
                type = "text/plain"
                putExtra(Intent.EXTRA_SUBJECT, title)
                putExtra(Intent.EXTRA_TEXT, text)
            }
        startActivity(Intent.createChooser(send, null))
    }

    /** The system share sheet with [file] of the open vault: the core's payload, as a copy. */
    private suspend fun shareFile(file: String) {
        val send =
            withContext(Dispatchers.IO) {
                app.core.sharePayload(file)?.let {
                    build.mycelium.datalith.native.data.shareIntent(this@MainActivity, it)
                }
            } ?: return
        startActivity(Intent.createChooser(send, null))
    }

    override fun focusEditor(keyboard: Boolean) {
        if (keyboard)
            WindowCompat.getInsetsController(window, window.decorView)
                .show(WindowInsetsCompat.Type.ime())
    }

    override fun pathChanged(from: String, to: String?) {
        vm.pathChanged(from, to)
    }

    override fun openInApp(url: String) {
        // A Custom Tab when the browser offers one, without a library: the session extra asks for it.
        val intent =
            Intent(Intent.ACTION_VIEW, Uri.parse(url)).apply {
                putExtras(
                    Bundle().apply { putBinder("android.support.customtabs.extra.SESSION", null) }
                )
            }
        view(intent)
    }

    /**
     * The window's shortcuts the core lists now (`ShellView.shortcuts`): the core does what they
     * say. The todo list's own fields have no hardware focus keys on Android: those go on.
     */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        val shortcut =
            app.store.shell.value.shortcuts.firstOrNull {
                it.matches(event) &&
                    it.id != ShortcutId.TODO_SEARCH &&
                    it.id != ShortcutId.TODO_ADD
            }
        if (shortcut != null) {
            if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0)
                app.dispatch(Action.Shortcut(shortcut.id))
            return true
        }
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
                app.store.shell.value.shortcuts.mapNotNull { shortcut ->
                    shortcut.keyCodes().firstOrNull()?.let {
                        KeyboardShortcutInfo(shortcut.label, it, shortcut.metaState())
                    }
                },
            )
        )
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        receive(intent)
    }

    /** A `datalith://` link goes to the core as it came; a file another app shows, to its vault. */
    internal fun receive(intent: Intent) {
        if (intent.action != Intent.ACTION_VIEW) return
        val uri = intent.data ?: return
        if (uri.scheme == "datalith") app.dispatch(Action.DeepLink(uri.toString()))
        else vm.viewUri(uri)
    }

    override fun onResume() {
        super.onResume()
        app.dispatch(Action.AppResumed)
    }

    override fun onPause() {
        app.dispatch(Action.AppPaused)
        super.onPause()
    }
}
