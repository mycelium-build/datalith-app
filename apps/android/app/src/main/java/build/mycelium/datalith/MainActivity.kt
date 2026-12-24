package build.mycelium.datalith

import android.os.Bundle
import android.content.Intent
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import build.mycelium.datalith.core.start

class MainActivity : ComponentActivity() {
    internal val shortcuts = Shortcuts()

    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean =
        shortcuts.dispatch(event) || super.dispatchKeyEvent(event)

    override fun onProvideKeyboardShortcuts(
        data: MutableList<android.view.KeyboardShortcutGroup>, menu: android.view.Menu?, deviceId: Int,
    ) {
        super.onProvideKeyboardShortcuts(data, menu, deviceId)
        data.add(shortcuts.help())
    }

    private val links = Channel<String>(Channel.CONFLATED)

    private fun receive(intent: Intent) {
        if (intent.action == Intent.ACTION_VIEW && intent.data?.scheme == "datalith") {
            links.trySend(intent.dataString.orEmpty())
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        receive(intent)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        start(filesDir.path)
        enableEdgeToEdge()
        if (savedInstanceState == null) receive(intent)
        val requests = links.receiveAsFlow()
        setContent { DatalithApp(lifecycle, requests) }
    }
}
