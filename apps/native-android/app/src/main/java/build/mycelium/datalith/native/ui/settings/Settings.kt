package build.mycelium.datalith.native.ui.settings

import android.content.ClipData
import android.content.ClipboardManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.*
import build.mycelium.datalith.android.BuildConfig
import build.mycelium.datalith.android.R
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.*
import build.mycelium.datalith.native.workspace.Workspace

private enum class Page(val title: String) {
    Root("Settings"),
    Theme("Theme"),
    Fonts("Fonts"),
    Licenses("Licenses"),
    Notice(""),
    License("Datalith license"),
}

@Composable
fun Settings(vm: Workspace) {
    var page by rememberSaveable { mutableStateOf(Page.Root) }
    var notice by rememberSaveable { mutableStateOf("") }
    val pages = rememberSaveableStateHolder()
    fun back() {
        pages.removeState(page.name)
        when (page) {
            Page.Root -> vm.closeSettings()
            Page.Notice -> page = Page.Licenses
            else -> page = Page.Root
        }
    }
    BackHandler(onBack = ::back)
    val context = LocalContext.current
    val notices by
        produceState<List<Notice>?>(null, page == Page.Notice || page == Page.Licenses) {
            if (value == null && (page == Page.Notice || page == Page.Licenses))
                value = loadNotices(context.assets)
        }
    Column(Modifier.fillMaxSize().navigationBarsPadding()) {
        Row(
            Modifier.fillMaxWidth().padding(end = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Tool(R.drawable.chevron_left, "Back", click = ::back)
            Text(
                if (page == Page.Notice) notice else page.title,
                Modifier.padding(vertical = 8.dp).semantics { heading() },
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 20.sp,
                lineHeight = 28.sp,
            )
        }
        pages.SaveableStateProvider(page.name) {
            when (page) {
                Page.Root -> Root(vm) { page = it }
                Page.Theme -> Gallery(vm)
                Page.Fonts -> FontsPage(vm)
                Page.Licenses ->
                    NoticesList(notices) {
                        notice = it
                        page = Page.Notice
                    }
                Page.Notice -> notices?.find { it.name == notice }?.let { NoticeDetail(it) }
                Page.License -> NoticeDetail(Notice("Datalith license", file = "LICENSE"))
            }
        }
    }
}

@Composable
private fun Root(vm: Workspace, page: (Page) -> Unit) {
    val a = LocalAppearance.current
    val variant = a.slot(a.isDark())
    val family = a.families.first { variant in it.variants }
    var picker by rememberSaveable { mutableStateOf(false) }
    val clipboard = LocalContext.current.getSystemService(ClipboardManager::class.java)
    fun copyVersion() =
        clipboard.setPrimaryClip(ClipData.newPlainText("Version", BuildConfig.VERSION_NAME))
    // "Open notes in" with the core's words, first under General as on iOS (§11 decision 16);
    // Settings itself moves into the core in S8.
    val openMode = openModeSetting
    fun optionLabel(editing: Boolean) =
        openMode.options.first { it.key == if (editing) "editing" else "reading" }.label
    SettingsScroll {
        Group(openMode.group) {
            SettingRow(openMode.label, optionLabel(a.editing)) { picker = true }
        }
        Group("Appearance") {
            SettingRow("Theme", "${family.name} · ${a.mode}", chevron = true) { page(Page.Theme) }
            DividerLine()
            SettingRow("Fonts", chevron = true) { page(Page.Fonts) }
        }
        Group("About") {
            SettingRow(
                "Version",
                BuildConfig.VERSION_NAME,
                modifier =
                    Modifier.pointerInput(Unit) {
                            detectTapGestures(onLongPress = { copyVersion() })
                        }
                        .semantics {
                            onLongClick("Copy version") {
                                copyVersion()
                                true
                            }
                        },
            )
            DividerLine()
            SettingRow("Licenses", chevron = true) { page(Page.Licenses) }
            DividerLine()
            SettingRow("Datalith license", chevron = true) { page(Page.License) }
        }
    }
    if (picker)
        PickerSheet(openMode.label, { picker = false }) {
            for (option in openMode.options) Choice(
                option.label,
                a.editing == (option.key == "editing"),
            ) {
                val edit = option.key == "editing"
                vm.changeSettings { editing(edit) }
                picker = false
            }
        }
}

/** "Open notes in" as the core's catalog names it. */
private val openModeSetting by lazy {
    build.mycelium.datalith.core.catalog(java.util.Locale.getDefault().toLanguageTag()).settings.first {
        it.id == build.mycelium.datalith.core.SettingId.GENERAL_OPEN_MODE
    }
}

@Composable
internal fun SettingsScroll(content: @Composable ColumnScope.() -> Unit) {
    Column(
        Modifier.fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(start = 16.dp, end = 16.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
        content = content,
    )
}

@Composable
internal fun SectionTitle(name: String) {
    Text(
        name,
        Modifier.padding(start = 4.dp, top = 8.dp, bottom = 4.dp).semantics { heading() },
        color = colors.muted,
        fontSize = 14.sp,
    )
}

@Composable
internal fun Group(name: String? = null, content: @Composable ColumnScope.() -> Unit) {
    Column {
        if (name != null) SectionTitle(name)
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(colors.drawer),
            content = content,
        )
    }
}

@Composable
internal fun DividerLine() =
    HorizontalDivider(
        Modifier.padding(start = 16.dp),
        thickness = Dp.Hairline,
        color = colors.hairline,
    )

@Composable
internal fun SettingRow(
    label: String,
    value: String? = null,
    chevron: Boolean = false,
    modifier: Modifier = Modifier,
    valueFont: FontFamily = fonts.chrome,
    icon: Int? = null,
    click: (() -> Unit)? = null,
) {
    Row(
        modifier
            .fillMaxWidth()
            .then(if (click != null) Modifier.clickable(onClick = click) else Modifier)
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (icon != null) Glyph(icon)
        BoxWithConstraints(Modifier.weight(1f)) {
            val labelStyle =
                LocalTextStyle.current.copy(
                    fontFamily = fonts.chrome,
                    fontSize = 16.sp,
                    color = colors.fg,
                )
            val valueStyle = labelStyle.copy(fontFamily = valueFont, color = colors.muted)
            val measure = rememberTextMeasurer()
            val stack =
                value != null &&
                    (LocalDensity.current.fontScale >= 1.8f ||
                        measure.measure(label, labelStyle, softWrap = false).size.width +
                            measure.measure(value, valueStyle, softWrap = false).size.width +
                            with(LocalDensity.current) { 16.dp.toPx() } > constraints.maxWidth)
            if (stack)
                Column {
                    Text(label, style = labelStyle)
                    Text(value.orEmpty(), style = valueStyle)
                }
            else
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(label, style = labelStyle)
                    if (value != null) Text(value, style = valueStyle)
                }
        }
        if (chevron) Glyph(R.drawable.chevron_right)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PickerSheet(
    title: String,
    dismiss: () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    build.mycelium.datalith.native.shell.AdaptiveSheet(
        onDismissRequest = dismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(
            Modifier.fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
        ) {
            Text(
                title,
                Modifier.padding(vertical = 8.dp).semantics { heading() },
                fontFamily = pixel,
                color = colors.fg,
                fontSize = 18.sp,
            )
            content()
        }
    }
}

@Composable
internal fun Choice(
    text: String,
    selected: Boolean,
    font: FontFamily = fonts.chrome,
    click: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .selectable(selected, role = Role.RadioButton, onClick = click)
            .heightIn(min = 52.dp)
            .padding(horizontal = 8.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, Modifier.weight(1f), fontFamily = font, color = colors.fg)
        if (selected) Glyph(R.drawable.check, tint = colors.accent)
    }
}

@Composable
internal fun Segments(
    labels: List<String>,
    selected: Int,
    icons: List<Int> = emptyList(),
    select: (Int) -> Unit,
) {
    Row(
        Modifier.fillMaxWidth()
            .selectableGroup()
            .clip(RoundedCornerShape(10.dp))
            .background(colors.drawer)
            .padding(3.dp)
    ) {
        labels.forEachIndexed { index, label ->
            val active = index == selected
            val tint = if (active) colors.token("primary.foreground") else colors.fg
            FlowRow(
                Modifier.weight(1f)
                    .clip(RoundedCornerShape(8.dp))
                    .background(if (active) colors.accent else Color.Transparent)
                    .selectable(active, role = Role.RadioButton) { select(index) }
                    .heightIn(min = 40.dp)
                    .padding(4.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp, Alignment.CenterHorizontally),
                verticalArrangement = Arrangement.Center,
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                icons.getOrNull(index)?.let { Glyph(it, tint = tint) }
                Text(
                    label,
                    color = tint,
                    fontSize = 14.sp,
                    lineHeight = 18.sp,
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
            }
        }
    }
}
