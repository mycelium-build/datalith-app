package build.mycelium.datalith.native.parity

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import build.mycelium.datalith.core.ReaderSpan
import build.mycelium.datalith.core.SpanRole
import build.mycelium.datalith.native.theme.Palette

// The registry of SpanRole (architecture §12.7): how each role of a span in reading looks, and
// whether a tap on it is one the core follows. A new role fails this build until it is drawn here.

/** The colour and decoration of [role], as on the desktop: links accent and underlined. */
private fun roleStyle(role: SpanRole, palette: Palette): Pair<Color, TextDecoration?> =
    when (role) {
        SpanRole.TEXT -> palette.fg to null
        SpanRole.LINK,
        SpanRole.WIKILINK -> palette.accent to TextDecoration.Underline
        // A wiki link to no file: muted, still underlined (a tap says it is not found).
        SpanRole.UNRESOLVED_WIKILINK -> palette.muted to TextDecoration.Underline
        // An image's alternative text, shown when the image cannot be.
        SpanRole.IMAGE -> palette.muted to null
        // A #tag: the accent, as the old reader drew it.
        SpanRole.TAG -> palette.accent to null
    }

/** Whether a tap on a span of [role] does something: TalkBack then offers it as an action. */
internal fun followable(role: SpanRole): Boolean =
    when (role) {
        SpanRole.TEXT,
        SpanRole.IMAGE,
        SpanRole.TAG -> false
        SpanRole.LINK,
        SpanRole.WIKILINK,
        SpanRole.UNRESOLVED_WIKILINK -> true
    }

/**
 * The style of [span]: its role's look with its emphasis, struck through when it is; code in the
 * code font, tinted.
 */
internal fun spanStyle(span: ReaderSpan, palette: Palette, code: FontFamily): SpanStyle {
    val (color, decoration) = roleStyle(span.role, palette)
    return SpanStyle(
        color = color,
        fontWeight = if (span.bold) FontWeight.Bold else null,
        fontStyle = if (span.italic) FontStyle.Italic else null,
        fontFamily = if (span.code) code else null,
        background = if (span.code) palette.fg.copy(alpha = .06f) else Color.Unspecified,
        textDecoration =
            if (span.strikethrough)
                TextDecoration.combine(listOfNotNull(decoration, TextDecoration.LineThrough))
            else decoration,
    )
}
