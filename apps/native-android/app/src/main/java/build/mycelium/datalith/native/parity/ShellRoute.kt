package build.mycelium.datalith.native.parity

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.core.ShellRoute

// The registry of ShellRoute (architecture §12.7): what fills the window for each route the core
// sets. A new route fails this build until it is drawn here.

/** The first run, or the open vault's screens ([vault]). */
@Composable
fun RouteHost(
    route: ShellRoute,
    dispatch: (Action) -> Unit,
    modifier: Modifier = Modifier,
    vault: @Composable () -> Unit,
) {
    when (route) {
        is ShellRoute.NoVault ->
            ScreenHost(ScreenId.NO_VAULT, ScreenContent.NoVault(route), dispatch, modifier)
        ShellRoute.Vault -> vault()
    }
}
