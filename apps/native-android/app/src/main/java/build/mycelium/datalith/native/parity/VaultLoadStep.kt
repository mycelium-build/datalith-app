package build.mycelium.datalith.native.parity

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.VaultLoadStep
import build.mycelium.datalith.core.VaultLoading
import build.mycelium.datalith.native.theme.colors

// The registry of VaultLoadStep (architecture §12.7): the status line of a vault being opened.
// The core writes the line and its counts ("Downloading from iCloud Drive… 3/40", then "Indexing
// your vault… 12/40") and drops it once the vault is ready; this file draws it with a bar.

/** The line's test tag, per step: the device walk tells the steps apart. */
val VaultLoadStep.key: String
    get() = when (this) {
        VaultLoadStep.DOWNLOADING -> "vault.downloading"
        VaultLoadStep.INDEXING -> "vault.indexing"
    }

/** One line of text over a thin bar, at the bottom of the window. */
@Composable
fun VaultLoadingLine(loading: VaultLoading, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(10.dp)
    Column(
        modifier
            .padding(horizontal = 16.dp)
            .widthIn(max = 480.dp)
            .fillMaxWidth()
            .testTag(loading.step.key)
            .clearAndSetSemantics { contentDescription = loading.text }
            .background(lerp(colors.bg, colors.fg, .03f), shape)
            .border(1.dp, colors.hairline, shape)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(loading.text, fontSize = 15.sp, color = colors.muted)
        val total = loading.total.toFloat()
        LinearProgressIndicator(
            progress = { if (total > 0f) loading.done.toFloat() / total else 0f },
            modifier = Modifier.fillMaxWidth(),
            color = colors.accent,
            trackColor = colors.hairline,
        )
    }
}
