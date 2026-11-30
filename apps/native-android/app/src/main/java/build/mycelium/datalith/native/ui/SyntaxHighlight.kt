package build.mycelium.datalith.native.ui

import androidx.compose.runtime.*
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.input.OffsetMapping
import androidx.compose.ui.text.input.TransformedText
import androidx.compose.ui.text.input.VisualTransformation
import build.mycelium.datalith.native.theme.Palette
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** IME edits are displayed immediately while the matching syntax spans are prepared. */
@Composable
internal fun <T> syntaxHighlight(
    text: String,
    palette: Palette,
    documentKey: String,
    prepare: suspend () -> T,
    highlight: (AnnotatedString, T) -> AnnotatedString,
): VisualTransformation {
    val styled by
        produceState<AnnotatedString?>(null, text, palette, documentKey) {
            val data = prepare()
            value = withContext(Dispatchers.IO) { highlight(AnnotatedString(text), data) }
        }
    return remember(styled) {
        val ready = styled
        VisualTransformation { original ->
            TransformedText(
                ready?.takeIf { it.text == original.text } ?: original,
                OffsetMapping.Identity,
            )
        }
    }
}
