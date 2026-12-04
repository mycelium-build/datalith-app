package build.mycelium.datalith.native.ui.note

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.input.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.parity.TapAnchor
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.ReadOnlyChip
import build.mycelium.datalith.native.ui.syntaxHighlight
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.launch


@Composable
fun DocumentCaption(path: String, readOnly: Boolean, singleLine: Boolean = false) {
    Row(
        Modifier.fillMaxWidth().padding(8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            path.replace("/", " › "),
            modifier = Modifier.weight(1f, fill = false),
            maxLines = if (singleLine) 1 else Int.MAX_VALUE,
            overflow = if (singleLine) TextOverflow.MiddleEllipsis else TextOverflow.Clip,
            fontSize = 13.sp,
            color = colors.muted,
        )
        if (readOnly) ReadOnlyChip()
    }
}

@Composable
fun Title(text: String, verticalPadding: Dp = 12.dp) {
    Text(
        text,
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = verticalPadding),
        color = colors.fg,
        fontFamily = fonts.headings,
        fontSize = 20.sp,
        lineHeight = 28.sp,
        maxLines = 1,
        overflow = TextOverflow.MiddleEllipsis,
    )
}

