package build.mycelium.datalith.native

import android.graphics.Rect
import android.net.Uri
import android.provider.DocumentsContract
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.*
import androidx.datastore.preferences.core.emptyPreferences
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import androidx.window.layout.FoldingFeature
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.workspace.*
import java.util.UUID
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Assume.assumeNotNull
import org.junit.Rule
import org.junit.Test
import uniffi.datalith_android_ffi.*

@OptIn(ExperimentalTestApi::class)
class ToolbarTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>()
    private val sidebar = listOf("New note", "New folder", "Rename", "Settings")
    private val vm by lazy {
        ui.runOnUiThread { ViewModelProvider(ui.activity)[Workspace::class.java] }
    }

    private fun icon(label: String) = ui.onNodeWithContentDescription(label)

    private fun screen(content: @Composable () -> Unit) {
        val appearance = runBlocking { vm.appearance.filterNotNull().first() }
        ui.setContent { DatalithTheme(appearance) { content() } }
    }

    @Test
    fun contentBarHasExactActionsInDisplayOrder() {
        val note = Document("Note.md", "", emptyList())
        val todo = note.copy(todo = TodoPage(emptyList(), emptyList(), emptyList(), 0))
        val cases =
            mutableListOf<Pair<Document?, List<String>>>(
                null to emptyList(),
                note to listOf("Edit", "Share"),
                note.copy(path = "Image.png") to listOf("Share"),
                todo to listOf("Filter", "Sort"),
            )
        for (layout in BaseLayout.entries) {
            val actions =
                when (layout) {
                    BaseLayout.GRAPH -> listOf("Fit", "Find")
                    BaseLayout.KANBAN -> listOf("New card", "Edit definition")
                    else -> listOf("Edit definition")
                }
            cases +=
                note.copy(base = BaseDocument(selected = BaseViewInfo("View", layout))) to actions
        }
        var doc by mutableStateOf<Document?>(null)
        var wide by mutableStateOf(false)
        val history =
            LinkHistory(listOf(HistoryEntry("Previous.md")), listOf(HistoryEntry("Next.md")))
        screen {
            BottomBar(
                WorkspaceState(document = doc, history = history),
                vm,
                wide,
                {},
                {},
                false,
                {},
            ) {}
        }
        for (docked in listOf(false, true)) {
            for ((document, actions) in cases) {
                ui.runOnIdle {
                    doc = document
                    wide = docked
                }
                val labels =
                    listOf("Back", "Forward") +
                        (if (docked) listOf("Toggle sidebar") else emptyList()) +
                        actions
                ui.onAllNodes(hasClickAction()).assertCountEquals(labels.size)
                val positions =
                    labels.map {
                        icon(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot.left
                    }
                assertEquals(positions.sorted(), positions)
                if (document == null) {
                    icon("Back").assertIsNotEnabled()
                    icon("Forward").assertIsNotEnabled()
                }
            }
        }
    }

    @Test
    fun sidebarTargetsFitAcrossWindowSizesThemesAndFontScales() {
        val appearance = runBlocking { vm.appearance.filterNotNull().first() }
        val systemAppearance = Appearance(appearance.builtIn, emptyList(), emptyPreferences())
        var width by mutableIntStateOf(393)
        var book by mutableStateOf(false)
        var hinge = Rect()
        var dark by mutableStateOf(false)
        var scale by mutableFloatStateOf(1f)
        var writable by mutableStateOf(true)
        var current by mutableStateOf<Document?>(Document("Note.md", "", emptyList()))
        ui.setContent {
            DeviceConfigurationOverride(
                DeviceConfigurationOverride.ForcedSize(DpSize(width.dp, 852.dp)) then
                    DeviceConfigurationOverride.DarkMode(dark) then
                    DeviceConfigurationOverride.FontScale(scale)
            ) {
                val wide = width >= 600
                val fold =
                    if (book) {
                        val bounds =
                            with(LocalDensity.current) {
                                Rect(408.dp.roundToPx(), 0, 432.dp.roundToPx(), 852.dp.roundToPx())
                            }
                        SideEffect { hinge = bounds }
                        object : FoldingFeature {
                            override val bounds = bounds
                            override val state = FoldingFeature.State.HALF_OPENED
                            override val isSeparating = true
                            override val orientation = FoldingFeature.Orientation.VERTICAL
                            override val occlusionType = FoldingFeature.OcclusionType.FULL
                        }
                    } else null
                CompositionLocalProvider(
                    LocalWindowLayout provides
                        WindowLayout(
                            when (width) {
                                393 -> WindowWidthSizeClass.Compact
                                600 -> WindowWidthSizeClass.Medium
                                else -> WindowWidthSizeClass.Expanded
                            },
                            fold,
                        )
                ) {
                    DatalithTheme(systemAppearance) {
                        Shell(
                            WorkspaceState(
                                vault = Recent("test", "Toolbar vault"),
                                drawer = !wide,
                                document = current,
                                rows =
                                    listOf(
                                        TreeRow(Entry("Note.md", "Note.md", EntryKind.NOTE, 0), 0)
                                    ),
                                readOnly = !writable,
                            ),
                            vm,
                        ) {}
                    }
                }
            }
        }
        for (w in listOf(393, 600, 840)) for (night in listOf(false, true)) for (font in
            listOf(1f, 2f)) {
            ui.runOnIdle {
                width = w
                dark = night
                scale = font
            }
            if (
                w == 600 &&
                    ui.onAllNodesWithContentDescription("Settings").fetchSemanticsNodes().isEmpty()
            ) {
                icon("Toggle sidebar").performClick()
            }
            val buttons =
                sidebar.map { label ->
                    icon(label)
                        .assertIsDisplayed()
                        .assertIsEnabled()
                        .assertWidthIsEqualTo(48.dp)
                        .assertHeightIsEqualTo(48.dp)
                        .fetchSemanticsNode()
                        .boundsInRoot
                }
            assertTrue(
                buttons.zipWithNext().all { (left, right) ->
                    left.right <= right.left && left.top == right.top
                }
            )
            assertTrue(
                buttons.first().top > ui.onRoot().fetchSemanticsNode().boundsInRoot.height * .8f
            )
            if (w == 393) icon("Back").assertDoesNotExist()
            else
                assertTrue(
                    icon("Back").fetchSemanticsNode().boundsInRoot.left >= buttons.last().right
                )
        }
        ui.runOnIdle { book = true }
        assertTrue(icon("Settings").fetchSemanticsNode().boundsInWindow.right <= hinge.left)
        assertTrue(icon("Back").fetchSemanticsNode().boundsInWindow.left >= hinge.right)
        ui.runOnIdle { current = null }
        icon("Rename").assertIsNotEnabled()
        icon("New note").assertIsEnabled()
        ui.runOnIdle { writable = false }
        sidebar.dropLast(1).forEach { icon(it).assertIsNotEnabled() }
        icon("Settings").assertIsEnabled()
    }

    @Test
    fun docsDrawerGesturesBackAndHistory() {
        workspace()
        ui.runOnIdle { vm.documentation() }
        await { it.readOnly && it.document?.path == "Welcome.md" }
        ui.runOnIdle { vm.follow("Basics") }
        await { it.document?.path == "Basics.md" }
        openDrawer()
        sidebar.dropLast(1).forEach { icon(it).assertIsDisplayed().assertIsNotEnabled() }
        icon("Settings").assertIsEnabled().performClick()
        await { it.settings }
        back()
        icon("Back").assertIsEnabled()
        openDrawer()
        ui.onNodeWithTag("workspace").performTouchInput { swipeLeft() }
        await { !it.drawer }
        openDrawer()
        back()
        await { !it.drawer && it.document?.path == "Basics.md" }
        ui.onNodeWithTag("workspace").performTouchInput {
            swipe(Offset(centerX, height * .16f), Offset(centerX, height * .65f), 400)
        }
        await { it.search }
        back()
        await { !it.search && it.document?.path == "Basics.md" }
        icon("Back").performClick()
        await { it.document?.path == "Welcome.md" }
        icon("Forward").performClick()
        await { it.document?.path == "Basics.md" }
    }

    // Pass a writable SAF test-vault grant to exercise the real provider and link index.
    @Test
    fun createAndRenameCurrentFileThroughSidebar() {
        val grant = InstrumentationRegistry.getArguments().getString("writableTestVault")
        assumeNotNull(grant)
        val context = ui.activity
        requireNotNull(grant)
        val folder = "Sidebar-" + UUID.randomUUID()
        val provider = SafProvider(context.contentResolver, Uri.parse(grant))
        val created = "$folder-note"
        val renamed = "$created-renamed"
        val source = "$folder/Source.md"
        provider.mkdir(folder)
        try {
            provider.save(source, null, "[[$created]]".encodeToByteArray())
            workspace()
            ui.runOnIdle {
                vm.openVault(grant)
                vm.open(source)
            }
            await { it.document?.path == source && !it.indexing }
            openDrawer()
            icon("New note").performTouchInput { longClick() }
            ui.onNodeWithText("New todo").assertIsDisplayed()
            ui.onNodeWithText("New base").assertIsDisplayed().performClick()
            await {
                it.sheet == Sheet.Name && it.fileAction == FileAction.Base && it.target == source
            }
            back()
            await { it.drawer && it.sheet == null }
            icon("New folder").performClick()
            ui.onNode(hasSetTextAction()).performTextReplacement("Subfolder")
            ui.onNode(hasSetTextAction()).performImeAction()
            await {
                it.sheet == null && it.rows.any { row -> row.entry.path == "$folder/Subfolder" }
            }
            icon("New note").performClick()
            ui.onNode(hasSetTextAction()).performTextReplacement(created)
            ui.onNode(hasSetTextAction()).performImeAction()
            await {
                it.sheet == null && it.document?.path == "$folder/$created.md" && it.editor != null
            }
            icon("Markdown editor").assertIsDisplayed()
            icon("Done").performClick()
            await { it.editor == null }
            openDrawer()
            icon("Rename").performClick()
            ui.onNode(hasSetTextAction())
                .assertTextEquals("$created.md")
                .performTextReplacement("$renamed.md")
            ui.onNode(hasSetTextAction()).performImeAction()
            await { it.sheet == null && it.document?.path == "$folder/$renamed.md" }
            assertEquals("[[$renamed]]", provider.read(source).decodeToString())
            ui.onNodeWithText("$renamed.md").performSemanticsAction(SemanticsActions.OnLongClick)
            for (label in
                listOf("Rename", "Move to…", "Duplicate", "Copy vault-relative path", "Delete")) {
                ui.onNodeWithText(label).assertExists()
            }
        } finally {
            val folderUri = provider.documentUri(folder)
            DocumentsContract.deleteDocument(context.contentResolver, folderUri)
            provider.close()
            runBlocking {
                Prefs(context).rewrite(grant) { path ->
                    path.takeUnless { it == folder || it.startsWith("$folder/") }
                }
            }
        }
    }

    private fun workspace() = screen {
        val state by vm.state.collectAsState()
        Box(Modifier.fillMaxSize().testTag("workspace")) { Shell(state, vm) {} }
    }

    private fun await(condition: (WorkspaceState) -> Boolean) {
        ui.waitUntil(15000) { condition(vm.state.value) }
        ui.waitForIdle()
    }

    private fun back() = ui.runOnIdle { vm.back { fail("Unexpected background") } }

    private fun openDrawer() {
        ui.onNodeWithTag("workspace").performTouchInput {
            swipe(Offset(width * .18f, centerY), Offset(width * .88f, centerY), 400)
        }
        await { it.drawer }
    }
}
