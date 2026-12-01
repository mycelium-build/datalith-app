package build.mycelium.datalith.native.ui.settings

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.data.DisplayMode
import build.mycelium.datalith.native.shell.Glyph
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.Workspace
import uniffi.datalith_android_ffi.*

@Composable
internal fun Gallery(vm: Workspace) {
    val a = LocalAppearance.current
    val chooser =
        rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            if (uri != null) vm.importTheme(uri)
        }
    var removing by rememberSaveable { mutableStateOf<String?>(null) }
    val dark = a.isDark()
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val columns = if (maxWidth < 600.dp) 2 else (maxWidth / 220.dp).toInt().coerceIn(3, 4)
        LazyVerticalGrid(
            GridCells.Fixed(columns),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 20.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            item(span = { GridItemSpan(maxLineSpan) }) {
                Segments(
                    DisplayMode.entries.map { it.name },
                    a.mode.ordinal,
                    listOf(R.drawable.contrast, R.drawable.sun, R.drawable.moon),
                ) {
                    vm.changeSettings { mode(DisplayMode.entries[it]) }
                }
            }
            if (a.mode == DisplayMode.System)
                item(span = { GridItemSpan(maxLineSpan) }) {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        for (night in listOf(false, true)) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                Glyph(
                                    if (night) R.drawable.moon else R.drawable.sun,
                                    if (night) "Dark" else "Light",
                                )
                                Text(
                                    a.slot(night).name,
                                    color = colors.muted,
                                    fontSize = 13.sp,
                                    lineHeight = 18.sp,
                                )
                            }
                        }
                    }
                }
            item(span = { GridItemSpan(maxLineSpan) }) {
                Group("Custom") {
                    SettingRow("Import theme…", icon = R.drawable.download) {
                        chooser.launch(arrayOf("application/json", "text/json"))
                    }
                }
            }
            fun LazyGridScope.cards(families: List<ThemeFamily>, custom: Boolean) {
                val offered =
                    families.mapNotNull { family ->
                        val variants =
                            family.variants.filter {
                                a.mode == DisplayMode.System || it.dark == dark
                            }
                        if (variants.isEmpty()) null else family to variants
                    }
                items(offered, key = { it.first.name }) { (family, variants) ->
                    ThemeCard(
                        family,
                        variants,
                        a,
                        dark,
                        if (custom) {
                            { removing = family.name }
                        } else null,
                    ) { v ->
                        vm.changeSettings { apply(v) }
                    }
                }
            }
            cards(a.custom, true)
            item(span = { GridItemSpan(maxLineSpan) }) { SectionTitle("Built-in") }
            cards(a.builtIn, false)
        }
    }
    a.custom
        .firstOrNull { it.name == removing }
        ?.let { family ->
            PickerSheet(family.name, { removing = null }) {
                Text(
                    "Remove",
                    Modifier.fillMaxWidth()
                        .clickable {
                            vm.changeSettings { remove(family) }
                            removing = null
                        }
                        .heightIn(min = 52.dp)
                        .padding(12.dp),
                    color = colors.danger,
                )
            }
        }
}

@Composable
private fun ThemeCard(
    family: ThemeFamily,
    variants: List<ThemeVariant>,
    a: Appearance,
    dark: Boolean,
    remove: (() -> Unit)?,
    apply: (ThemeVariant) -> Unit,
) {
    val active = variants.filter { it == a.slot(it.dark) }
    var chosen by rememberSaveable(family.name, a.mode) { mutableStateOf<String?>(null) }
    val shown =
        active.find { it.name == chosen }
            ?: active.find { it.dark == dark }
            ?: variants.find { it.dark == dark }
            ?: variants.first()
    val shape = RoundedCornerShape(10.dp)
    val action = { apply(shown) }
    val click =
        if (remove == null)
            Modifier.clickable(onClickLabel = "Apply ${shown.name}", onClick = action)
        else
            Modifier.combinedClickable(
                onClickLabel = "Apply ${shown.name}",
                onLongClickLabel = "Remove theme",
                onLongClick = remove,
                onClick = action,
            )
    Column(
        Modifier.fillMaxWidth()
            .clip(shape)
            .border(
                if (active.isEmpty()) 1.dp else 2.dp,
                if (active.isEmpty()) colors.hairline else colors.accent,
                shape,
            )
            .then(click)
            .padding(8.dp)
    ) {
        Miniature(shown, a.fonts(shown))
        Text(
            family.name,
            Modifier.padding(top = 6.dp),
            color = colors.fg,
            fontSize = 15.sp,
            lineHeight = 20.sp,
        )
        if (active.isNotEmpty())
            Text(
                active.joinToString("  ") { if (it.dark) "✓ Dark" else "✓ Light" },
                Modifier.background(colors.accent, RoundedCornerShape(6.dp))
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                color = colors.token("primary.foreground"),
                fontSize = 12.sp,
                lineHeight = 16.sp,
            )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            for (v in variants) {
                val checked = v in active
                val label =
                    v.name.removePrefix("${family.name} ").let {
                        if (it == family.name) (if (v.dark) "Dark" else "Light") else it
                    }
                Box(
                    Modifier.selectable(checked, role = Role.RadioButton) {
                            chosen = v.name
                            apply(v)
                        }
                        .heightIn(min = 48.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        (if (checked) "✓ " else "") + label,
                        Modifier.background(
                                if (checked) colors.accent.copy(alpha = .15f) else colors.drawer,
                                RoundedCornerShape(8.dp),
                            )
                            .padding(horizontal = 6.dp, vertical = 3.dp),
                        color = if (checked) colors.accent else colors.fg,
                        fontSize = 12.sp,
                        lineHeight = 16.sp,
                    )
                }
            }
        }
    }
}

// A scaled illustration. Interactive labels and selection state live outside the canvas.
@Composable
private fun Miniature(variant: ThemeVariant, f: DocumentFonts) {
    val p = remember(variant) { Palette(variant) }
    val measurer = rememberTextMeasurer(cacheSize = 5)
    val shape = RoundedCornerShape(6.dp)
    Spacer(
        Modifier.fillMaxWidth()
            .aspectRatio(238f / 104f)
            .clip(shape)
            .border(1.dp, p.token("border"), shape)
            .drawWithCache {
                fun label(
                    text: String,
                    px: Float,
                    color: Color,
                    family: FontFamily,
                    link: Boolean = false,
                ) =
                    measurer.measure(
                        text,
                        TextStyle(
                            color = color,
                            fontSize = px.toSp(),
                            fontFamily = family,
                            textDecoration = if (link) TextDecoration.Underline else null,
                        ),
                        softWrap = false,
                    )
                val heading = label("Field notes", 14f, p.fg, f.headings)
                val reading =
                    label("Follow the thread…", 11f, p.token("muted.foreground"), f.reading)
                val code = label("build()", 11f, p.fg, f.code)
                val open = label("Open", 11f, p.token("primary.foreground"), f.chrome)
                val atlas = label("Atlas", 11f, p.token("link"), f.chrome, true)
                onDrawBehind {
                    scale(size.width / 238f, size.height / 104f, pivot = Offset.Zero) {
                        fun rect(color: Color, x: Float, y: Float, w: Float, h: Float) =
                            drawRect(color, Offset(x, y), Size(w, h))
                        fun bar(color: Color, x: Float, y: Float, w: Float, h: Float) =
                            drawRoundRect(color, Offset(x, y), Size(w, h), CornerRadius(2f))
                        rect(p.bg, 0f, 0f, 238f, 104f)
                        rect(p.token("title_bar.background"), 0f, 0f, 238f, 8f)
                        rect(p.token("title_bar.border"), 0f, 8f, 238f, 1f)
                        rect(p.drawer, 0f, 9f, 57f, 95f)
                        val border = p.token("sidebar.border")
                        rect(border, 57f, 9f, 1f, 95f)
                        bar(p.token("sidebar.accent.background"), 5f, 15f, 47f, 6f)
                        bar(border, 5f, 26f, 32f, 4f)
                        bar(border, 5f, 34f, 24f, 4f)
                        drawText(heading, topLeft = Offset(65f, 13f))
                        drawText(reading, topLeft = Offset(65f, 36f))
                        bar(p.token("muted.background"), 65f, 53f, code.size.width + 8f, 18f)
                        drawText(code, topLeft = Offset(69f, 54f))
                        val buttonWidth = open.size.width + 12f
                        bar(p.accent, 65f, 77f, buttonWidth, 19f)
                        drawText(open, topLeft = Offset(71f, 79f))
                        val linkX = 71f + buttonWidth
                        drawText(atlas, topLeft = Offset(linkX, 79f))
                        val dots = linkX + atlas.size.width + 6f
                        listOf(p.success, p.warning, p.danger).forEachIndexed { index, c ->
                            drawCircle(c, 2.5f, Offset(dots + index * 8f, 86f))
                        }
                    }
                }
            }
    )
}
