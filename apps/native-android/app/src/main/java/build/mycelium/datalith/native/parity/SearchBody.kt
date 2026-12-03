package build.mycelium.datalith.native.parity

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import build.mycelium.datalith.core.Action
import build.mycelium.datalith.core.IconId
import build.mycelium.datalith.core.RecentRow
import build.mycelium.datalith.core.ScoreTier
import build.mycelium.datalith.core.SearchBody
import build.mycelium.datalith.core.SearchHit
import build.mycelium.datalith.core.SearchView
import build.mycelium.datalith.core.drawable
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.colors
import build.mycelium.datalith.native.theme.fonts
import build.mycelium.datalith.native.theme.pixel

// The registry of SearchBody (architecture §12.7): how the search panel shows what the core says
// it holds. The field's text stays here and goes to the core as typed; hints, rows, scores and
// their tiers are the core's.

/**
 * The search panel: the field with the core's bar beside it (Cancel), then the body. [active]
 * false is the preview a pull draws before search opens: the field takes no input.
 */
@Composable
fun SearchPanel(
    view: SearchView,
    active: Boolean,
    dispatch: (Action) -> Unit,
    list: LazyListState,
    fieldBounds: (Rect) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier) {
        Column(Modifier.onGloballyPositioned { fieldBounds(it.boundsInRoot()) }) {
            SearchField(view, active, dispatch)
        }
        if (active) SearchBodyView(view.body, dispatch, list)
    }
}

@Composable
private fun SearchField(view: SearchView, active: Boolean, dispatch: (Action) -> Unit) {
    val focus = remember { FocusRequester() }
    val ime = LocalSoftwareKeyboardController.current
    var text by remember { mutableStateOf(view.query) }
    Row(
        Modifier.fillMaxWidth()
            .background(colors.bg)
            .heightIn(min = 48.dp)
            .padding(start = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Glyph(IconId.SEARCH.drawable)
        BasicTextField(
            value = text,
            onValueChange = {
                text = it
                dispatch(Action.SearchQueryChanged(it))
            },
            modifier =
                Modifier.weight(1f).focusRequester(focus).testTag("search.field").semantics {
                    contentDescription = view.label
                },
            singleLine = true,
            enabled = active,
            cursorBrush = SolidColor(colors.accent),
            textStyle = TextStyle(color = colors.fg, fontFamily = fonts.chrome, fontSize = 16.sp),
            decorationBox = { field ->
                Box {
                    if (text.isEmpty()) Text(view.placeholder, fontSize = 16.sp, color = colors.muted)
                    field()
                }
            },
        )
        if (active) SurfaceHost(view.bar, dispatch, hold = null)
    }
    HorizontalDivider(thickness = .5.dp, color = colors.hairline)
    LaunchedEffect(active) {
        if (active) {
            focus.requestFocus()
            ime?.show()
        }
    }
}

/** What the core says the panel holds, under the field. */
@Composable
fun SearchBodyView(body: SearchBody, dispatch: (Action) -> Unit, list: LazyListState) {
    when (body) {
        is SearchBody.Hint -> Hint(body.text)
        is SearchBody.Searching -> Hint(body.text)
        is SearchBody.Indexing ->
            Row(
                Modifier.fillMaxWidth().padding(16.dp).semantics { liveRegion = LiveRegionMode.Polite },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                CircularProgressIndicator(Modifier.size(16.dp), color = colors.muted, strokeWidth = 2.dp)
                Text(body.text, color = colors.muted)
            }
        is SearchBody.Recents ->
            LazyColumn(state = list) {
                item {
                    Text(
                        body.title,
                        Modifier.padding(16.dp).semantics { heading() },
                        fontFamily = pixel,
                        color = colors.muted,
                        fontSize = 12.sp,
                    )
                }
                items(body.rows, key = { it.path }) { row -> Recent(row, dispatch) }
            }
        is SearchBody.Results ->
            LazyColumn(state = list) {
                items(body.hits, key = { it.path }) { hit -> Result(hit, dispatch) }
            }
    }
}

@Composable
private fun Hint(text: String) {
    Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
        Text(text, fontFamily = pixel, color = colors.muted, fontSize = 13.sp)
    }
}

@Composable
private fun Name(name: String, folder: String?, modifier: Modifier = Modifier) {
    Text(
        buildAnnotatedString {
            append(name)
            if (folder != null)
                withStyle(SpanStyle(color = colors.muted, fontSize = 13.sp)) { append("  $folder") }
        },
        modifier,
        color = colors.fg,
        fontSize = 16.sp,
    )
}

@Composable
private fun Recent(row: RecentRow, dispatch: (Action) -> Unit) {
    Row(
        Modifier.fillMaxWidth()
            .testTag("recent.${row.path}")
            .clickable { dispatch(Action.RecentOpened(row.path)) }
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Glyph(row.icon.drawable)
        Name(row.name, row.folder)
    }
}

/** A score's tint, by its tier: the desktop's success, warning and info. */
@Composable
private fun tint(tier: ScoreTier): Color =
    when (tier) {
        ScoreTier.HIGH -> colors.success
        ScoreTier.MEDIUM -> colors.warning
        ScoreTier.LOW -> colors.info
    }

@Composable
private fun Result(hit: SearchHit, dispatch: (Action) -> Unit) {
    val tint = tint(hit.tier)
    val large = LocalDensity.current.fontScale >= 1.5f
    val badge =
        @Composable {
            Text(
                hit.score,
                Modifier.background(tint.copy(alpha = .18f), RoundedCornerShape(8.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                color = tint,
                fontSize = 13.sp,
                fontFamily = fonts.code,
            )
        }
    Column(
        Modifier.fillMaxWidth()
            .testTag("result.${hit.path}")
            .clickable { dispatch(Action.SearchHitOpened(hit.path)) }
            .padding(horizontal = 16.dp, vertical = 12.dp)
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Glyph(hit.icon.drawable)
            Name(hit.name, hit.folder, Modifier.weight(1f))
            if (!large) badge()
        }
        if (large) badge()
        Text(
            buildAnnotatedString {
                append(hit.excerpt)
                for (range in hit.highlights) {
                    val start = range.start.toInt().coerceIn(0, hit.excerpt.length)
                    val end = range.end.toInt().coerceIn(start, hit.excerpt.length)
                    addStyle(
                        SpanStyle(color = colors.fg, background = colors.warning.copy(alpha = .30f)),
                        start,
                        end,
                    )
                }
            },
            color = colors.muted,
            fontSize = 14.sp,
            lineHeight = 20.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
