package build.mycelium.datalith.native.ui.files

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
@Composable
fun ReadOnlyChip() {
    Text(
        "Read only",
        Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = colors.muted,
        fontSize = 12.sp,
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun Action(
    label: String,
    icon: Int,
    tint: Color = colors.fg,
    hold: (() -> Unit)? = null,
    click: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .combinedClickable(onClick = click, onLongClick = hold)
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(icon, tint = tint)
        Text(label, color = tint, fontSize = 16.sp)
    }
}

@Composable
fun FolderChoices(vaultName: String, folders: List<String>, choose: (String) -> Unit) {
    for (folder in folders) Action(folder.ifEmpty { vaultName }, R.drawable.folder) {
        choose(folder)
    }
}
