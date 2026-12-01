package build.mycelium.datalith.native

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.*
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TextField
import androidx.compose.material3.windowsizeclass.WindowWidthSizeClass
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModelProvider
import build.mycelium.datalith.native.data.BaseDocument
import build.mycelium.datalith.native.data.Document
import build.mycelium.datalith.native.shell.AdaptiveSheet
import build.mycelium.datalith.native.shell.LocalWindowLayout
import build.mycelium.datalith.native.shell.WindowLayout
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.ui.base.*
import build.mycelium.datalith.native.ui.graph.GraphControls
import build.mycelium.datalith.native.ui.todo.TaskRow
import build.mycelium.datalith.native.workspace.*
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import uniffi.datalith_android_ffi.*

class InteractionTest {
    @get:Rule val ui = createAndroidComposeRule<ComponentActivity>()

    private fun screen(content: @Composable (Workspace) -> Unit) {
        lateinit var vm: Workspace
        ui.activityRule.scenario.onActivity { vm = ViewModelProvider(it)[Workspace::class.java] }
        val appearance = runBlocking { vm.appearance.filterNotNull().first() }
        ui.setContent { DatalithTheme(appearance) { content(vm) } }
    }

    @Test
    fun horizontalTableScrollKeepsGroupAndRowPositions() {
        val columns = listOf("Title", "Author", "Status", "Rating").map { BaseColumn(it, it) }
        val groups =
            listOf("backlog", "reading").map { group ->
                val cells =
                    listOf("Book in $group", "Author", group, "4").map {
                        BaseCell(CellType.TEXT, false, it, emptyList())
                    }
                BaseGroup(
                    group,
                    1uL,
                    group,
                    listOf(BaseAggregate("Rating", "Rating", "average", "4")),
                    listOf(ViewRow("$group.md", cells, null, false)),
                )
            }
        val page = BasePage(columns, groups, emptyList(), 44, "Status")
        val base =
            BaseDocument(
                selected = BaseViewInfo("Library", BaseLayout.TABLE),
                page = page,
                widthSamples = columns.map { it.label },
            )
        val state =
            WorkspaceState(document = Document("Library.base", "", emptyList(), base = base))
        screen { vm ->
            CompositionLocalProvider(
                LocalDensity provides Density(LocalDensity.current.density, 2f)
            ) {
                Box(Modifier.width(300.dp)) {
                    Base(
                        state,
                        vm,
                        {},
                        {},
                        {},
                        remember { KanbanInteraction() },
                        GraphControls(rememberSaveableStateHolder()),
                        false,
                        false,
                    )
                }
            }
        }
        val names = listOf("backlog (1)", "Book in backlog", "reading (1)", "Book in reading")
        fun positions() = names.map { ui.onNodeWithText(it).fetchSemanticsNode().boundsInRoot.top }
        val before = positions()
        val scroll = state.viewport.scroll
        val end = ui.runOnIdle { scroll.maxValue }
        assertTrue(end > 1)
        for (offset in listOf(end / 2, end, 0)) {
            runBlocking { scroll.scrollTo(offset) }
            ui.waitForIdle()
            assertEquals(offset, scroll.value)
            assertEquals(before, positions())
        }
    }

    @Test
    fun dragUsesCardFromSelectedPage() {
        fun column(group: String, title: String) =
            BaseGroup(
                group,
                1uL,
                group,
                emptyList(),
                listOf(ViewRow("$title.md", emptyList(), null, true)),
            )
        val groups = listOf(column("Backlog", "Slow Productivity"), column("Done", "Deep Work"))
        val page = BasePage(emptyList(), groups, emptyList(), 48, "status")
        val moves = mutableListOf<Pair<String, String>>()
        screen { vm ->
            Kanban(
                WorkspaceState(),
                vm,
                remember { KanbanInteraction() },
                page,
                false,
                { path, group -> moves += path to group.valueJson },
            ) {}
        }
        ui.onNodeWithText("Done · 1").performClick()
        ui.waitForIdle()
        val card = ui.onNodeWithText("Deep Work").fetchSemanticsNode().boundsInRoot.center
        val tab = ui.onNodeWithText("Backlog · 1").fetchSemanticsNode().boundsInRoot.center
        ui.onRoot().performTouchInput {
            down(card)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 100)
            moveTo(card)
            moveTo(tab, 32)
            up()
        }
        ui.runOnIdle { assertEquals(listOf("Deep Work.md" to "Backlog"), moves) }
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Test
    fun draftSurvivesMovingBetweenSheetAndDialog() {
        var width by mutableStateOf(WindowWidthSizeClass.Compact)
        screen {
            CompositionLocalProvider(LocalWindowLayout provides WindowLayout(width, null)) {
                AdaptiveSheet(onDismissRequest = {}) {
                    var title by rememberSaveable { mutableStateOf("") }
                    TextField(title, { title = it })
                }
            }
        }
        val field = ui.onNode(hasSetTextAction())
        field.performTextInput("M9 unsaved title")
        ui.runOnIdle { width = WindowWidthSizeClass.Expanded }
        field.assertTextEquals("M9 unsaved title")
        ui.runOnIdle { width = WindowWidthSizeClass.Compact }
        field.assertTextEquals("M9 unsaved title")
    }

    @Test
    fun accessibilityClickTogglesOnlyTheCheckboxAndPublishesItsState() {
        val source = "(B) 2026-10-15 Capture a release checklist +mobile @desk"
        var persisted = source
        var writes = 0
        var opened = 0
        val initial = parseTodo(source).single()
        screen {
            var task by remember { mutableStateOf(initial) }
            TaskRow(
                task,
                readOnly = false,
                collapsed = false,
                toggle = {
                    persisted = editTodo(persisted, 0, TodoEdit.Toggle).text
                    task = parseTodo(persisted).single()
                    writes++
                },
                open = { opened++ },
                collapse = {},
                tag = {},
            )
        }
        val box = ui.onNodeWithContentDescription(initial.description)
        box.assertIsToggleable().assertIsOff().performClick().assertIsOn()
        ui.runOnIdle {
            assertEquals(0, opened)
            assertEquals(1, writes)
            assertTrue(persisted.startsWith("x "))
        }
    }
}
