package build.mycelium.datalith.native.shell

import androidx.compose.foundation.layout.*
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.sp

/** Align the visual center of a 16sp task label to its checkbox, even when the label wraps. */
@Composable
fun RowScope.taskLabelAlignment(): Modifier {
    val baselineToCenter = with(LocalDensity.current) { 5.5.sp.roundToPx() }
    return Modifier.alignBy { it[FirstBaseline] - baselineToCenter }
}

