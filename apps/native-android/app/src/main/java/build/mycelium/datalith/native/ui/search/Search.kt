package build.mycelium.datalith.native.ui.search

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.*
import java.util.Locale

@Composable
fun SearchField(s: WorkspaceState, vm: Workspace, active: Boolean) {
    val focus = remember { FocusRequester() }
    val ime = LocalSoftwareKeyboardController.current
    Row(
        Modifier.fillMaxWidth()
            .background(colors.bg)
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(R.drawable.search)
        BasicTextField(
            value = s.query,
            onValueChange = vm::query,
            modifier =
                Modifier.weight(1f).focusRequester(focus).semantics {
                    contentDescription = "Search"
                },
            singleLine = true,
            enabled = active,
            cursorBrush = SolidColor(colors.accent),
            textStyle = TextStyle(color = colors.fg, fontSize = 16.sp),
            decorationBox = { field ->
                Box {
                    if (s.query.isEmpty()) Text("Search", fontSize = 16.sp, color = colors.muted)
                    field()
                }
            },
        )
        if (s.query.isNotEmpty()) Tool(R.drawable.close, "Clear") { vm.query("") }
    }
    LaunchedEffect(active) {
        if (active) {
            focus.requestFocus()
            ime?.show()
        }
    }
}

@Composable
fun Results(s: WorkspaceState, vm: Workspace) {
    val scheme = colors
    val best = s.hits.maxOfOrNull { it.score } ?: 0f
    if (s.hits.isEmpty()) {
        Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
            val hint =
                when {
                    s.query.isBlank() -> "Start typing to search your vault"
                    s.query.trim().toByteArray().size < 3 -> "Keep typing to search"
                    s.searching -> ""
                    else -> "No files match your query"
                }
            Text(hint, fontFamily = pixel, color = scheme.muted, fontSize = 13.sp)
        }
    } else
        LazyColumn(contentPadding = PaddingValues(bottom = 64.dp)) {
            items(s.hits, key = { it.path }) { hit ->
                Column(
                    Modifier.fillMaxWidth()
                        .clickable { vm.open(hit.path) }
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(hit.name, Modifier.weight(1f), color = scheme.fg, fontSize = 16.sp)
                        val ratio = if (best > 0) hit.score / best else 0f
                        val tint =
                            when {
                                ratio >= .66f -> scheme.success
                                ratio >= .33f -> scheme.warning
                                else -> scheme.info
                            }
                        Text(
                            String.format(Locale.ROOT, "%.2f", hit.score),
                            Modifier.background(tint.copy(alpha = .12f), RoundedCornerShape(8.dp))
                                .padding(horizontal = 6.dp, vertical = 2.dp),
                            color = tint,
                            fontSize = 13.sp,
                            fontFamily = FontFamily.Monospace,
                        )
                    }
                    val folder = hit.path.substringBeforeLast('/', "")
                    if (folder.isNotEmpty()) Text(folder, fontSize = 13.sp, color = scheme.muted)
                    Text(
                        buildAnnotatedString {
                            append(hit.excerpt)
                            hit.highlights.forEach {
                                addStyle(
                                    SpanStyle(color = scheme.accent, fontWeight = FontWeight.Bold),
                                    it.start,
                                    it.end,
                                )
                            }
                        },
                        color = scheme.muted,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
}
