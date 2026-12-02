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
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.parity.ScreenContent
import build.mycelium.datalith.native.parity.ScreenHost
import build.mycelium.datalith.native.shell.*
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import uniffi.datalith_android_ffi.*

@OptIn(ExperimentalTestApi::class)
class ToolbarTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>()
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

    /**
     * The sidebar toolbar is the core's surface (S1A): its four bar items keep 48 dp targets in one
     * row near the bottom, at every width, theme and font scale, greyed and never hidden.
     */
    @Test
    fun sidebarTargetsFitAcrossWindowSizesThemesAndFontScales() {
        Core.show("sidebar")
        Core.await { shell, sidebar ->
            shell.vaultSession != null && !sidebar.loading && shell.currentFile == "Welcome.md"
        }
        val appearance = runBlocking { vm.appearance.filterNotNull().first() }
        val systemAppearance = Appearance(appearance.builtIn, emptyList(), emptyPreferences())
        var width by mutableIntStateOf(393)
        var dark by mutableStateOf(false)
        var scale by mutableFloatStateOf(1f)
        ui.setContent {
            val sidebar by Core.app.store.sidebar.collectAsState(context = Dispatchers.Main)
            DeviceConfigurationOverride(
                DeviceConfigurationOverride.ForcedSize(DpSize(width.dp, 852.dp)) then
                    DeviceConfigurationOverride.DarkMode(dark) then
                    DeviceConfigurationOverride.FontScale(scale)
            ) {
                DatalithTheme(systemAppearance) {
                    ScreenHost(
                        ScreenId.SIDEBAR,
                        ScreenContent.Sidebar(sidebar, false),
                        {},
                        Modifier.fillMaxSize(),
                    )
                }
            }
        }
        val keys = listOf("file.new_note", "file.new_folder", "file.rename", "settings.open")
        fun item(key: String) = ui.onNodeWithTag(key, useUnmergedTree = true)
        for (w in listOf(320, 393, 600)) for (night in listOf(false, true)) for (font in
            listOf(1f, 2f)) {
            ui.runOnIdle {
                width = w
                dark = night
                scale = font
            }
            val buttons =
                keys.map { key ->
                    item(key)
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
        }
        Core.show("sidebar.no_file")
        Core.await { shell, sidebar -> shell.currentFile == null && !sidebar.loading }
        ui.waitForIdle()
        item("file.rename").assertIsNotEnabled()
        item("file.new_note").assertIsEnabled()
        Core.show("sidebar.read_only")
        Core.await { _, sidebar -> sidebar.readOnly != null }
        ui.waitForIdle()
        keys.dropLast(1).forEach { item(it).assertIsNotEnabled() }
        item("settings.open").assertIsEnabled()
    }
}
