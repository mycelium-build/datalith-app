package build.mycelium.datalith.native.parity

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.SurfaceView

// The registry of ScreenId (architecture §12.7): how each screen arranges its content and the
// surfaces the core lists for it. A new screen fails this build until it is arranged here.

@Composable
fun ScreenHost(
    screen: ScreenId,
    surfaces: List<SurfaceView>,
    dispatch: (Action) -> Unit,
    content: @Composable () -> Unit,
) {
    when (screen) {
        ScreenId.SIDEBAR ->
            // The tree fills the drawer; its toolbar sits at the bottom, within thumb reach.
            Column(Modifier.fillMaxSize()) {
                Box(Modifier.weight(1f)) { content() }
                for (surface in surfaces) SurfaceHost(surface, dispatch)
            }
    }
}
