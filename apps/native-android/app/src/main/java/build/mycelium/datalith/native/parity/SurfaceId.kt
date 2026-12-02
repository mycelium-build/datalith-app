package build.mycelium.datalith.native.parity

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.SurfaceId
import build.mycelium.datalith.core.SurfaceView

// The registry of SurfaceId (architecture §12.7): where and how each surface is presented on
// Android. The core decides what a surface holds; this host only lays it out. A new surface fails
// this build until it is presented here.

@Composable
fun SurfaceHost(surface: SurfaceView, dispatch: (Action) -> Unit) {
    when (surface.surface) {
        SurfaceId.SIDEBAR_TOOLBAR ->
            // A row of bar glyphs under the tree, groups kept together in catalog order.
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for (item in surface.items) ItemView(item, surface.kind, dispatch)
            }
    }
}
