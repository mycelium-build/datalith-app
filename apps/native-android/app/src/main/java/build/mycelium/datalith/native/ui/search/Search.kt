package build.mycelium.datalith.native.ui.search

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.isTodoPath
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.ui.files.entryIcon
import build.mycelium.datalith.native.workspace.*
import java.util.Locale
import uniffi.datalith_android_ffi.EntryKind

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
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.chrome, fontSize = 16.sp),
            decorationBox = { field ->
                Box {
                    if (s.query.isEmpty()) Text("Search", fontSize = 16.sp, color = colors.muted)
                    field()
                }
            },
        )
        if (s.query.isNotEmpty()) Tool(R.drawable.close, "Clear", followsText = true) { vm.query("") }
    }
    HorizontalDivider(thickness = .5.dp, color = colors.hairline)
    LaunchedEffect(active) {
        if (active) {
            focus.requestFocus()
            ime?.show()
        }
    }
}

@Composable
fun Results(s: WorkspaceState, vm: Workspace, list: LazyListState) {
    val scheme = colors
    val best = s.hits.maxOfOrNull { it.score } ?: 0f
    fun icon(path: String) =
        entryIcon(
            when (path.substringAfterLast('.').lowercase()) {
                "md" -> EntryKind.NOTE
                "todotxt",
                "txt" -> if (isTodoPath(path)) EntryKind.TODO else EntryKind.OTHER
                "base" -> EntryKind.BASE
                else -> EntryKind.OTHER
            }
        )
    if (s.indexing || s.indexFailed) {
        Row(
            Modifier.fillMaxWidth().padding(16.dp).semantics { liveRegion = LiveRegionMode.Polite },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (s.indexing)
                CircularProgressIndicator(
                    Modifier.size(16.dp),
                    color = scheme.muted,
                    strokeWidth = 2.dp,
                )
            Text(
                if (s.indexing) "Indexing your vault…" else "Couldn’t index your vault",
                color = scheme.muted,
            )
        }
        return
    }
    if (s.query.isBlank() && s.recentFiles.isNotEmpty()) {
        LazyColumn(state = list) {
            item {
                Text(
                    "Recent",
                    Modifier.padding(16.dp),
                    fontFamily = pixel,
                    color = scheme.muted,
                    fontSize = 12.sp,
                )
            }
            items(s.recentFiles, key = { it }) { path ->
                Row(
                    Modifier.fillMaxWidth()
                        .clickable { vm.open(path) }
                        .heightIn(min = 48.dp)
                        .padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Glyph(icon(path))
                    Text(path.substringAfterLast('/'), color = scheme.fg, fontSize = 16.sp)
                }
            }
        }
        return
    }
    val counts = remember(s.hits) { s.hits.groupingBy { it.name.lowercase() }.eachCount() }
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
        LazyColumn(state = list) {
            items(s.hits, key = { it.path }) { hit ->
                Column(
                    Modifier.fillMaxWidth()
                        .clickable { vm.open(hit.path) }
                        .padding(horizontal = 16.dp, vertical = 12.dp)
                ) {
                    val ratio = if (best > 0) hit.score / best else 0f
                    val tint =
                        when {
                            ratio >= .66f -> scheme.success
                            ratio >= .33f -> scheme.warning
                            else -> scheme.info
                        }
                    val large = LocalDensity.current.fontScale >= 1.5f
                    val badge =
                        @Composable {
                            Text(
                                String.format(Locale.ROOT, "%.2f", hit.score),
                                Modifier.background(
                                        tint.copy(alpha = .18f),
                                        RoundedCornerShape(8.dp),
                                    )
                                    .padding(horizontal = 6.dp, vertical = 2.dp),
                                color = tint,
                                fontSize = 13.sp,
                                fontFamily = fonts.code,
                            )
                        }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Glyph(icon(hit.path))
                        Text(
                            buildAnnotatedString {
                                append(hit.name)
                                if ((counts[hit.name.lowercase()] ?: 0) > 1)
                                    withStyle(SpanStyle(color = scheme.muted, fontSize = 13.sp)) {
                                        append("  " + hit.path.substringBeforeLast('/', "/"))
                                    }
                            },
                            Modifier.weight(1f),
                            color = scheme.fg,
                            fontSize = 16.sp,
                        )
                        if (!large) badge()
                    }
                    if (large) badge()
                    Text(
                        buildAnnotatedString {
                            append(hit.excerpt)
                            hit.highlights.forEach {
                                addStyle(
                                    SpanStyle(
                                        color = scheme.fg,
                                        background = scheme.warning.copy(alpha = .30f),
                                    ),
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
