package build.mycelium.datalith.native.ui.base

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.*
import androidx.compose.ui.unit.*
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.ui.note.Title
import build.mycelium.datalith.native.workspace.Workspace

@Composable
internal fun DefinitionEditor(path: String, value: TextFieldValue, vm: Workspace) {
    val scheme = colors
    val focus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val tint =
        remember(scheme) {
            VisualTransformation { original ->
                val marked = AnnotatedString.Builder(original)
                var offset = 0
                for (line in original.text.lineSequence()) {
                    var quote: Char? = null
                    var escaped = false
                    var colon = -1
                    var comment = line.length
                    for ((i, c) in line.withIndex()) {
                        when {
                            escaped -> escaped = false
                            quote == '"' && c == '\\' -> escaped = true
                            quote != null -> if (quote == c) quote = null
                            c == '"' || c == '\'' -> quote = c
                            c == ':' && colon < 0 -> colon = i
                            c == '#' && (i == 0 || line[i - 1].isWhitespace()) -> {
                                comment = i
                                break
                            }
                        }
                    }
                    marked.addStyle(
                        SpanStyle(color = scheme.success),
                        offset + colon + 1,
                        offset + comment,
                    )
                    if (comment < line.length)
                        marked.addStyle(
                            SpanStyle(color = scheme.muted),
                            offset + comment,
                            offset + line.length,
                        )
                    offset += line.length + 1
                }
                TransformedText(marked.toAnnotatedString(), OffsetMapping.Identity)
            }
        }
    Column(Modifier.fillMaxSize()) {
        Title(path.substringAfterLast('/'))
        Box(Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState())) {
            BasicTextField(
                value,
                vm::change,
                Modifier.fillMaxWidth().padding(16.dp).focusRequester(focus).semantics {
                    contentDescription = "YAML definition"
                },
                textStyle =
                    TextStyle(
                        fontFamily = FontFamily.Monospace,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                        color = scheme.fg,
                    ),
                visualTransformation = tint,
                cursorBrush = SolidColor(scheme.accent),
            )
        }
    }
    LaunchedEffect(Unit) {
        focus.requestFocus()
        keyboard?.show()
    }
}
