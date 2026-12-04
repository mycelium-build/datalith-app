package build.mycelium.datalith.native.app

import android.app.Application
import android.content.res.Configuration
import android.os.Looper
import android.util.Log
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.App
import build.mycelium.datalith.core.AppConfig
import build.mycelium.datalith.core.CoreException
import build.mycelium.datalith.core.LayoutClass
import build.mycelium.datalith.core.PlatformKind
import build.mycelium.datalith.core.migratePrefs
import build.mycelium.datalith.native.data.Prefs
import build.mycelium.datalith.native.parity.EditorLink
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * The process's one core (architecture §5): the `App` lives here, not in a ViewModel, so an
 * Activity that is recreated reads the same [CoreStore] and carries on.
 */
class DatalithApp : Application() {
    lateinit var core: App
        private set

    lateinit var store: CoreStore
        private set

    lateinit var platform: AndroidPlatform
        private set

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onCreate() {
        super.onCreate()
        val dataDir = File(filesDir, "core")
        platform = AndroidPlatform(this) { dispatch(Action.ProviderChanged) }
        val night =
            resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK ==
                Configuration.UI_MODE_NIGHT_YES
        val config =
            AppConfig(
                dataDir.path,
                cacheDir.path,
                PlatformKind.ANDROID,
                LayoutClass.COMPACT,
                night,
                resources.configuration.locales[0].toLanguageTag(),
            )
        val sink = Sink()
        core = App(config, platform, sink)
        store = CoreStore(core.snapshot())
        sink.store = store
        scope.launch {
            // Once: the core's prefs.json takes over from the DataStore of earlier builds, which
            // stays as it was (architecture §9.3).
            try {
                migratePrefs(dataDir.path, Prefs(this@DatalithApp).legacyPrefs())
            } catch (e: Exception) {
                Log.w("Datalith", "prefs migration", e)
            }
            dispatch(Action.AppStarted)
        }
    }

    /**
     * The note editor's widget while it is on screen (set and read on Main): what it shows reaches
     * its session before any action, see [dispatch].
     */
    var editor: EditorLink? = null

    /**
     * Sends [action] to the core.
     *
     * From Main, the editor's widget reports what it shows first: its own report comes a frame
     * after a change, and an action in between (Read, Ctrl+E, Back, another note, a vault switch,
     * Share, a pause) would save, leave or replace the session without the last input.
     */
    fun dispatch(action: Action) {
        if (Looper.myLooper() == Looper.getMainLooper()) editor?.report()
        try {
            core.dispatch(action)
        } catch (e: CoreException) {
            Log.e("Datalith", "core stopped", e)
        }
    }

    /** Forwards to the store once it exists: nothing comes before `AppStarted`. */
    private class Sink : build.mycelium.datalith.core.ShellSink {
        @Volatile var store: CoreStore? = null

        override fun update(update: build.mycelium.datalith.core.Update) {
            store?.update(update)
        }

        override fun effects(effects: List<build.mycelium.datalith.core.Effect>) {
            store?.effects(effects)
        }
    }
}
