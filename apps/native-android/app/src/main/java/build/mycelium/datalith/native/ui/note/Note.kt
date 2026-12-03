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
import uniffi.datalith_android_ffi.*


// TextLayoutResult uses UTF-16 offsets, as do the source ranges from the Markdown renderer.
@Composable
private fun ReadingText(
    text: AnnotatedString,
    modifier: Modifier = Modifier,
    style: TextStyle = LocalTextStyle.current,
    linkAt: (Int) -> Unit = {},
) {
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    val link by rememberUpdatedState(linkAt)
    Text(
        text,
        modifier.pointerInput(text) {
            detectTapGestures { point ->
                val result = layout ?: return@detectTapGestures
                val offset = result.getOffsetForPosition(point)
                listOf(offset, offset - 1)
                    .firstOrNull { it in text.indices && result.getBoundingBox(it).contains(point) }
                    ?.let(link)
            }
        },
        style = style,
        color = colors.fg,
        onTextLayout = { layout = it },
    )
}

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

@Composable
internal fun ReadOnlyBlock(block: Block) {
    val uri = LocalUriHandler.current
    if (block.kind == BlockKind.RULE) {
        HorizontalDivider(color = colors.hairline)
        return
    }
    val scheme = colors
    val codeFont = fonts.code
    val annotated =
        remember(block, scheme, codeFont) {
            buildAnnotatedString {
                for (span in block.spans) {
                    val linked = span.url != null
                    withStyle(
                        SpanStyle(
                            color = if (linked) scheme.accent else scheme.fg,
                            fontWeight = if (span.bold) FontWeight.Bold else null,
                            fontStyle = if (span.italic) FontStyle.Italic else null,
                            fontFamily = if (span.code) codeFont else null,
                            textDecoration = if (linked) TextDecoration.Underline else null,
                        )
                    ) {
                        append(span.text)
                    }
                }
            }
        }
    fun spanAt(offset: Int): Span? {
        var column = offset
        for (span in block.spans) {
            if (column < span.text.length) return span
            column -= span.text.length
        }
        return null
    }
    val size =
        when (block.kind) {
            BlockKind.HEADING -> if (block.level == 1) 28 else if (block.level == 2) 22 else 18
            BlockKind.CODE -> 14
            else -> 16
        }
    ReadingText(
        annotated,
        Modifier.fillMaxWidth()
            .padding(start = if (block.kind == BlockKind.LIST_ITEM) ((block.level - 1).coerceAtLeast(0) * 16).dp else 0.dp),
        style =
            LocalTextStyle.current.copy(
                fontFamily =
                    when (block.kind) {
                        BlockKind.HEADING -> fonts.headings
                        BlockKind.CODE -> fonts.code
                        else -> fonts.reading
                    },
                fontSize = size.sp,
                lineHeight = (size * 1.5).sp,
                fontWeight =
                    if (block.kind == BlockKind.HEADING) FontWeight.SemiBold else FontWeight.Normal,
            ),
        linkAt = { offset ->
            spanAt(offset)?.url?.let { target ->
                if (target.startsWith("https://") || target.startsWith("http://")) uri.openUri(target)
            }
        },
    )
}
