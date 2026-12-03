package build.mycelium.datalith.native.parity

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.disabled
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.ReaderProperty
import build.mycelium.datalith.core.ReaderValue
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.shell.pixelIconSide
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts

// The registry of ReaderValue (architecture §12.7): how each kind of property value is drawn in
// the properties card of a note in reading. A new kind fails this build until it is drawn here.

/**
 * The front matter as the desktop shows it: a tinted band, bold keys in a left column and muted
 * values beside them, one per line; the key goes above its values when the column is too narrow
 * (large text). One tap on a link value follows it; two taps edit at the property's line.
 */
@Composable
internal fun PropertiesCard(context: ReaderContext) {
    val reader = context.reader
    Column(
        Modifier.fillMaxWidth()
            .background(colors.fg.copy(alpha = .05f), RoundedCornerShape(8.dp))
            .padding(10.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        reader.propertiesError?.let {
            Text(it, color = colors.muted, fontSize = 13.sp, fontFamily = fonts.code)
        }
        // The front matter as written, when it cannot be read: code, as the old app drew it.
        reader.propertiesSource?.let { source ->
            Box(
                Modifier.fillMaxWidth()
                    .background(colors.fg.copy(alpha = .05f), RoundedCornerShape(6.dp))
                    .horizontalScroll(rememberScrollState())
                    .padding(8.dp)
                    .testTag("reader.properties.source")
            ) {
                Text(source, color = colors.fg, fontSize = 13.sp, lineHeight = 19.sp, fontFamily = fonts.code)
            }
        }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val stacked = LocalDensity.current.fontScale >= 1.5f || maxWidth < 280.dp
            val keyWidth = (maxWidth - 8.dp) * .38f
            Column(verticalArrangement = Arrangement.spacedBy(if (stacked) 8.dp else 4.dp)) {
                reader.properties.forEachIndexed { index, property ->
                    if (stacked)
                        Column {
                            Key(index, property, context, Modifier)
                            Values(index, property, context)
                        }
                    else
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Key(index, property, context, Modifier.width(keyWidth))
                            Values(index, property, context)
                        }
                }
            }
        }
    }
}

private val style = TextStyle(fontSize = 14.sp, lineHeight = 21.sp)

@Composable
private fun Key(index: Int, property: ReaderProperty, context: ReaderContext, modifier: Modifier) {
    Text(
        property.key,
        modifier.readerTaps(context.editable) { _, count ->
            context.dispatch(Action.PropertyTapped(index.toUInt(), null, count.toUInt()))
        },
        style = style.copy(color = colors.fg, fontWeight = FontWeight.Bold),
    )
}

@Composable
private fun Values(index: Int, property: ReaderProperty, context: ReaderContext) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        property.values.forEachIndexed { at, value ->
            val tap =
                Modifier.readerTaps(context.editable) { _, count ->
                    context.dispatch(
                        Action.PropertyTapped(index.toUInt(), at.toUInt(), count.toUInt())
                    )
                }
            when (value) {
                is ReaderValue.Text -> Text(value.text, tap, style = style.copy(color = colors.muted))
                is ReaderValue.Boolean -> Flag(value.checked, tap)
                is ReaderValue.Link ->
                    Text(
                        value.label,
                        tap.semantics {
                            customActions =
                                listOf(
                                    CustomAccessibilityAction(value.label) {
                                        context.dispatch(
                                            Action.PropertyTapped(index.toUInt(), at.toUInt(), 1u)
                                        )
                                        true
                                    }
                                )
                        },
                        style =
                            style.copy(
                                color = colors.accent,
                                textDecoration = TextDecoration.Underline,
                            ),
                    )
            }
        }
    }
}

/** A boolean value: a checkbox that cannot be changed in reading, as on the desktop. */
@Composable
private fun Flag(checked: Boolean, modifier: Modifier) {
    val shape = RoundedCornerShape(4.dp)
    Box(
        modifier
            .semantics {
                toggleableState = ToggleableState(checked)
                disabled()
            }
            .padding(vertical = 2.dp)
            .size(pixelIconSide() + 4.dp)
            .border(1.dp, colors.muted, shape)
            .background(if (checked) colors.muted else Color.Transparent, shape),
        contentAlignment = Alignment.Center,
    ) {
        if (checked) Glyph(IconId.CHECK.drawable, tint = colors.bg)
    }
}
