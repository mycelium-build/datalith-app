package build.mycelium.datalith.native.app

import build.mycelium.datalith.core.BarsView
import build.mycelium.datalith.core.DocumentView
import build.mycelium.datalith.core.Effect
import build.mycelium.datalith.core.KeyboardBarView
import build.mycelium.datalith.core.LifecycleView
import build.mycelium.datalith.core.SearchView
import build.mycelium.datalith.core.SettingsView
import build.mycelium.datalith.core.ShellSink
import build.mycelium.datalith.core.ShellView
import build.mycelium.datalith.core.SidebarView
import build.mycelium.datalith.core.ThemeView
import build.mycelium.datalith.core.Update
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.receiveAsFlow

/**
 * The core's state as Compose reads it (architecture §5): one StateFlow per slice, set from the
 * core thread, and the effects queued for the activity to perform on Main.
 *
 * Seeded with `App.snapshot()` before `AppStarted`, so every slice has a value from the first
 * frame; an Activity that is recreated reads the same flows and carries on.
 */
class CoreStore(initial: Update) : ShellSink {
    private val shellFlow = MutableStateFlow(checkNotNull(initial.shell))
    private val sidebarFlow = MutableStateFlow(checkNotNull(initial.sidebar))
    private val documentFlow = MutableStateFlow(checkNotNull(initial.document))
    private val barsFlow = MutableStateFlow(checkNotNull(initial.bars))
    private val keyboardFlow = MutableStateFlow(checkNotNull(initial.keyboard))
    private val searchFlow = MutableStateFlow(checkNotNull(initial.search))
    private val settingsFlow = MutableStateFlow(checkNotNull(initial.settings))
    private val themeFlow = MutableStateFlow(checkNotNull(initial.theme))
    private val lifecycleFlow = MutableStateFlow(checkNotNull(initial.lifecycle))
    private val queue = Channel<List<Effect>>(Channel.UNLIMITED)

    val shell: StateFlow<ShellView> = shellFlow
    val sidebar: StateFlow<SidebarView> = sidebarFlow
    val document: StateFlow<DocumentView> = documentFlow
    val bars: StateFlow<BarsView> = barsFlow
    val keyboard: StateFlow<KeyboardBarView> = keyboardFlow
    val search: StateFlow<SearchView> = searchFlow
    val settings: StateFlow<SettingsView> = settingsFlow
    val theme: StateFlow<ThemeView> = themeFlow
    val lifecycle: StateFlow<LifecycleView> = lifecycleFlow

    /** Effects in the order the core emitted them, for the one activity collecting them. */
    val effects = queue.receiveAsFlow()

    /** Called with each shell slice delivered, on the core thread. */
    @Volatile var onShell: (ShellView) -> Unit = {}

    override fun update(update: Update) {
        update.shell?.let {
            shellFlow.value = it
            onShell(it)
        }
        update.sidebar?.let { sidebarFlow.value = it }
        update.document?.let { documentFlow.value = it }
        update.bars?.let { barsFlow.value = it }
        update.keyboard?.let { keyboardFlow.value = it }
        update.search?.let { searchFlow.value = it }
        update.settings?.let { settingsFlow.value = it }
        update.theme?.let { themeFlow.value = it }
        update.lifecycle?.let { lifecycleFlow.value = it }
    }

    override fun effects(effects: List<Effect>) {
        queue.trySend(effects)
    }
}
