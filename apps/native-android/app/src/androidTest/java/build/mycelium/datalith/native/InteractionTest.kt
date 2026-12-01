package build.mycelium.datalith.native

import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import build.mycelium.datalith.native.theme.DatalithTheme
import build.mycelium.datalith.native.ui.base.*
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
