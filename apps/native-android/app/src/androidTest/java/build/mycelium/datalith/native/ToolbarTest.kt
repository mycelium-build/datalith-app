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
import build.mycelium.datalith.core.CommandId
import build.mycelium.datalith.core.ScreenId
import build.mycelium.datalith.native.data.*
import build.mycelium.datalith.native.parity.ScreenContent
import build.mycelium.datalith.native.parity.ScreenHost
import build.mycelium.datalith.native.parity.SurfaceHost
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

    /**
     * The content bar is the core's surface (S2A): its items in catalog order, greyed and never
     * hidden, then the old todo and Base screens' tools (until S5 and S6).
     */
    @Test
    fun contentBarHasExactActionsInDisplayOrder() {
        var doc by mutableStateOf<Document?>(null)
        screen {
            val bars by Core.app.store.bars.collectAsState(context = Dispatchers.Main)
            Box(Modifier.fillMaxSize()) {
                SurfaceHost(bars.bar, {}) {
                    LegacyContentTools(WorkspaceState(document = doc), vm, {}, {}, false, {})
                }
            }
        }
        fun shows(labels: List<String>) {
            ui.waitUntil(10000) {
                ui.onAllNodes(hasClickAction()).fetchSemanticsNodes().size == labels.size
            }
            val positions =
                labels.map { icon(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot.left }
            assertEquals(positions.sorted(), positions)
        }
        fun core(step: String, labels: List<String>) {
            Core.show(step)
            ui.waitUntil(10000) {
                Core.app.store.bars.value.bar.items.map { it.label } == labels
            }
            shows(labels)
            // A fresh trail: ← → are greyed, never hidden.
            icon("Back").assertIsNotEnabled()
            icon("Forward").assertIsNotEnabled()
        }
        core("content.empty", listOf("Back", "Forward"))
        core("note.reading", listOf("Back", "Forward", "Edit", "Share"))
        // Enabled once the note is read.
        ui.waitUntil(10000) { Core.offers(CommandId.NOTE_EDIT) }
        icon("Edit").assertIsEnabled()
        core("note.reading.read_only", listOf("Back", "Forward", "Share"))
        core("image", listOf("Back", "Forward", "Share"))
        core("note.reading.wide", listOf("Back", "Forward", "Sidebar", "Edit", "Share"))
        core("content.empty", listOf("Back", "Forward"))

        val note = Document("Note.md", "", emptyList())
        val todo = note.copy(todo = TodoPage(emptyList(), emptyList(), emptyList(), 0))
        val cases = mutableListOf<Pair<Document?, List<String>>>(todo to listOf("Filter", "Sort"))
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
        for ((document, actions) in cases) {
            ui.runOnIdle { doc = document }
            shows(listOf("Back", "Forward") + actions)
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
            shell.vaultSession != null && !sidebar.loading && Core.document.path == "Welcome.md"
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
        Core.await { shell, sidebar -> Core.document.path == null && !sidebar.loading }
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
