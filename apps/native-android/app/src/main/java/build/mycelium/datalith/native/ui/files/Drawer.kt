package build.mycelium.datalith.native.ui.files

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.native.app.Words
import build.mycelium.datalith.native.theme.colors
@Composable
fun ReadOnlyChip() {
    Text(
        Words.shell.readOnly,
        Modifier.background(colors.hairline, RoundedCornerShape(8.dp))
            .padding(horizontal = 8.dp, vertical = 2.dp),
        color = colors.muted,
        fontSize = 12.sp,
    )
}
