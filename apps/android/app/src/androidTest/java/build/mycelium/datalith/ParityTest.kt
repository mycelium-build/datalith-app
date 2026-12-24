package build.mycelium.datalith

import android.content.ClipboardManager
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.*
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class ParityTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = compose.activity
    private fun await(condition: () -> Boolean) = compose.waitUntil(15_000, condition = condition)
    private fun button(key: TextKey) = compose.onNodeWithContentDescription(text(key))
    private fun visible(value: String) = await { compose.onAllNodesWithText(value).fetchSemanticsNodes().isNotEmpty() }
    private var wide by mutableStateOf(false)
    private var large = false
    private val root = "Routes" + UUID.randomUUID().toString().take(7)
    private lateinit var vault: Vault
    private lateinit var folder: Folder
    private val connections = mutableListOf<InputConnection>()
    private fun select(file: String) {
        compose.runOnIdle { vault.select(vault.entries.single { it.path == "$root/$file" }) }
        await { !vault.busy && vault.current?.path == "$root/$file" }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    private fun run(files: Map<String, String>, intercept: Boolean = false, test: () -> Unit) {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        start(context.filesDir.path)
        val scope = MainScope()
        vault = Vault(context, scope)
        folder = Folder(context, tree)
        val fonts = Fonts(context)
        folder.create(root, true, byteArrayOf())
        try {
            files.forEach { (file, value) -> folder.create("$root/$file", false, value.toByteArray()) }
            compose.runOnIdle { vault.open(tree) }
            await { !vault.busy && vault.indexState == IndexState.READY }
            select(files.keys.first())
            compose.setContent {
                val density = when {
                    wide -> Density(1f)
                    large -> Density(LocalDensity.current.density, 2f)
                    else -> LocalDensity.current
                }
                CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides density) {
                    MaterialExpressiveTheme {
                        if (intercept) InterceptPlatformTextInput({ request, _ ->
                            connections.add(request.createInputConnection(EditorInfo()))
                            awaitCancellation()
                        }) { Workspace(vault) {} }
                        else Workspace(vault) {}
                    }
                }
            }
            test()
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith("$root/") }.sortedByDescending { it.path.length }.forEach {
                folder.delete(it.path, if (it.folder) null else folder.read(it.path))
            }
            folder.delete(root, null)
        }
    }

    @Test fun compactRowsAndCreateGestures() = run(mapOf("Atlas.md" to "River")) {
        visible("River")
        compose.runOnIdle { vault.showFiles = true }
        visible(text(TextKey.FILES))
        val row = compose.onNode(hasText("Atlas") and hasAnyAncestor(hasScrollToIndexAction()))
        row.assertHeightIsEqualTo(Tokens.rowAndroid)
        button(TextKey.CREATE).performTouchInput { longClick() }
        compose.onNodeWithText(text(TextKey.NEW_FOLDER)).assertIsDisplayed()
        compose.onNodeWithText(text(TextKey.NEW_TASKS)).assertIsDisplayed()
        compose.onNodeWithText(text(TextKey.NEW_BASE)).assertIsDisplayed()
        compose.onNodeWithText(text(TextKey.NEW_NOTE)).assertDoesNotExist()
        compose.onNodeWithText(text(TextKey.NEW_FOLDER)).performClick()
        compose.onNodeWithText(text(TextKey.CANCEL)).performClick()
        button(TextKey.CREATE).performClick()
        await { vault.naming && !vault.busy }
        val name = root + "Fresh"
        compose.onNode(hasSetTextAction()).performTextReplacement(name)
        button(TextKey.DONE).performClick()
        await { !vault.naming && !vault.creating }
        button(TextKey.SAVE).performClick()
        await { !vault.busy && !vault.editing }
        folder.list()
        folder.delete("$name.md", byteArrayOf())
    }

    @Test fun pinnedHeaderAndRestoredBase() {
        val definition = """
            filters: 'file.inFolder("$root")'
            views:
              - type: list
                name: Routes
                order: [file.name]
              - type: table
                name: Stops
                order: [file.name, file.ext, file.ctime, file.mtime]
        """.trimIndent()
        run(mapOf("Trip.base" to definition) + (100..131).associate { "River $it.md" to "Stop $it" }) {
            visible("Routes")
            button(TextKey.VIEWS).performClick()
            compose.onNodeWithText("Stops").performClick()
            visible("River 100")
            val list = compose.onNode(hasScrollToIndexAction())
            val place = vault.page.base("Stops")
            list.performScrollToIndex(16)
            compose.waitForIdle()
            val old = place.list.firstVisibleItemIndex
            assertTrue(old > 0)
            assertEquals(0, place.list.layoutInfo.visibleItemsInfo.first().index)
            val ext = compose.onAllNodesWithText("md")[0]
            ext.performTouchInput { click() }
            compose.runOnIdle { assertNull(vault.error); assertNull(vault.cell) }
            val name = compose.onAllNodesWithText("River ", substring = true)[1]
            name.performTouchInput { swipeLeft() }
            compose.waitForIdle()
            val left = place.horizontal.value
            assertTrue(left > 0)
            name.performClick()
            await { !vault.busy && vault.current?.icon == "note" }
            button(TextKey.BACK).performClick()
            visible("Stops")
            await { vault.page.base("Stops").list.layoutInfo.totalItemsCount > 0 }
            assertEquals("Stops", vault.page.baseView)
            assertEquals(old, vault.page.base("Stops").list.firstVisibleItemIndex)
            assertEquals(left, vault.page.base("Stops").horizontal.value)
        }
    }

    @Test fun shortTableHeadingFitsAtMaximumText() {
        large = true
        val definition = """
            filters: 'file.inFolder("$root")'
            views:
              - type: table
                name: Stops
                order: [file.name, stage, distance]
        """.trimIndent()
        run(mapOf("Trip.base" to definition, "Lake.md" to "---\nstage: Active\ndistance: 1 km\n---\n")) {
            visible("distance")
            val layouts = mutableListOf<TextLayoutResult>()
            compose.onNodeWithText("distance").performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(layouts) }
            assertEquals(1, layouts.single().lineCount)
        }
    }

    @Test fun boardDragAndUndo() {
        val definition = """
            filters: 'file.inFolder("$root")'
            views:
              - type: kanban
                name: Routes
                order: [file.name]
                groupBy:
                  property: stage
                  direction: ASC
        """.trimIndent()
        val start = "---\nstage: Alpha\n---\nOriginal 🌿"
        run(mapOf("Trip.base" to definition, "Atlas.md" to start, "Dinner.md" to start.replace("Alpha", "Beta"))) {
            visible("Atlas")
            val board = compose.onRoot()
            val bounds = board.fetchSemanticsNode().boundsInRoot
            val card = compose.onNodeWithText("Atlas").fetchSemanticsNode().boundsInRoot
            val beta = compose.onNodeWithText("Beta").fetchSemanticsNode().boundsInRoot
            assertTrue(beta.left / bounds.width in .78f.. .87f)
            assertTrue(buttonForNew("Alpha").fetchSemanticsNode().boundsInRoot.top > bounds.height * .6f)
            board.performTouchInput {
                down(card.center)
                advanceEventTime(750)
                moveBy(Offset(1f, 0f))
                moveTo(Offset(width * .96f, card.center.y), 320)
                repeat(30) { moveBy(Offset.Zero, 30) }
                up()
            }
            await { !vault.busy && vault.lastEdit != null }
            folder.list()
            assertEquals(start.replace("Alpha", "\"Beta\""), String(folder.read("$root/Atlas.md")))
            compose.onNodeWithText(text(TextKey.UNDO)).performClick()
            await { !vault.busy && vault.lastEdit == null }
            folder.list()
            assertEquals(start, String(folder.read("$root/Atlas.md")))
        }
    }

    private fun buttonForNew(group: String) = compose.onNodeWithContentDescription(text(TextKey.NEW_CARD) + ", " + group)

    @Test fun panPinchMoveAndOpen() {
        val definition = """
            filters:
              and:
                - 'file.inFolder("$root")'
                - 'stage == "Alpha"'
            views:
              - type: graph
                name: Wiki
                physics:
                  center:
                    strength: 0
                classes:
                  - name: Routes
                    filters: 'stage == "Alpha"'
                    node:
                      color: '#1e8dff'
                display:
                  orphan:
                    show: true
                    node:
                      color: '#1e8dff'
        """.trimIndent()
        run(mapOf("Trip.base" to definition, "Atlas.md" to "---\nstage: Alpha\n---\nRiver")) {
            visible("Wiki")
            val graph = compose.onNodeWithTag("base-graph")
            await { compose.onAllNodesWithTag("base-graph").fetchSemanticsNodes().isNotEmpty() }
            fun dot(): Pair<Offset, Int> {
                val image = graph.captureToImage().asAndroidBitmap().copy(android.graphics.Bitmap.Config.ARGB_8888, false)
                var count = 0
                var x = 0L
                var y = 0L
                for (j in 0 until image.height step 2) for (i in 0 until image.width step 2) {
                    val pixel = image.getPixel(i, j)
                    if (android.graphics.Color.blue(pixel) - android.graphics.Color.red(pixel) > 140) {
                        count++
                        x += i
                        y += j
                    }
                }
                check(count > 0)
                return Offset(x.toFloat() / count, y.toFloat() / count) to count
            }
            compose.waitForIdle()
            val first = dot()
            graph.performTouchInput {
                swipe(Offset(width * .3f, height * .2f), Offset(width * .45f, height * .2f), 400)
            }
            compose.waitForIdle()
            assertTrue(dot().first.x > first.first.x)
            button(TextKey.FIT_GRAPH).performClick()
            graph.performTouchInput {
                pinch(centerLeft + Offset(width * .2f, 0f), centerLeft + Offset(width * .38f, 0f),
                    centerRight - Offset(width * .2f, 0f), centerRight - Offset(width * .38f, 0f))
            }
            compose.waitForIdle()
            assertTrue(dot().second < first.second)
            button(TextKey.FIT_GRAPH).performClick()
            await { dot().second == first.second }
            val point = dot().first
            graph.performTouchInput { swipe(point, point + Offset(width * .15f, 0f), 400) }
            compose.waitForIdle()
            await { dot().first.x > point.x }
            val moved = dot().first
            graph.performTouchInput { longClick(moved) }
            assertEquals("$root/Trip.base", vault.current?.path)
            graph.performTouchInput { click(moved) }
            visible("River")
        }
    }

    @Test fun titleFindAndCopy() = run(mapOf("Atlas.md" to "M**áp** and map\n\nRiver")) {
        visible("River")
        compose.onNodeWithText("Atlas").performClick()
        compose.onNodeWithText(text(TextKey.COPY_PATH)).performClick()
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        assertEquals("$root/Atlas.md", clipboard.primaryClip?.getItemAt(0)?.text?.toString())
        compose.onNodeWithText("Atlas").performClick()
        compose.onNodeWithText(text(TextKey.FIND_IN_NOTE)).performClick()
        compose.onNode(hasSetTextAction()).performTextInput("map")
        visible("1/2")
        button(TextKey.FORWARD).performClick()
        visible("2/2")
        assertFalse(vault.editing)
        button(TextKey.CLOSE).performClick()
        assertFalse(vault.editing)
    }

    @Test fun namesBeforeContentAndPersistentHighlight() = run(mapOf("Atlas.md" to "River", "Fjord.md" to "A chestnut here.")) {
        compose.runOnIdle { wide = true }
        button(TextKey.SEARCH).performClick()
        val field = compose.onNode(hasSetTextAction())
        field.performTextInput("f")
        compose.waitUntil(10_000) { compose.onAllNodesWithText("Fjord").fetchSemanticsNodes().isNotEmpty() }
        field.performTextReplacement("ch")
        visible(text(TextKey.NO_RESULTS))
        field.performTextReplacement("chestnut")
        visible("Fjord")
        compose.onNodeWithText("Fjord").performClick()
        await { vault.current?.path == "$root/Fjord.md" && vault.passage != null }
        field.assertTextContains("chestnut")
        compose.mainClock.advanceTimeBy(3000)
        val word = compose.onNode(hasText("A chestnut here.") and !hasClickAction())
            .fetchSemanticsNode().config[SemanticsProperties.Text].single()
        assertTrue(word.spanStyles.any { it.start == 2 && it.end == 10 })
        compose.runOnIdle { wide = false }
        field.assertTextContains("chestnut")
        compose.runOnIdle { wide = true }
        field.assertTextContains("chestnut")
        compose.onNodeWithText(text(TextKey.CANCEL)).performClick()
        assertNull(vault.passage)
    }

    @Test fun visitsKeepSeparateReadingAndTaskPositions() = run(mapOf(
        "Atlas.md" to (0..100).joinToString("\n\n") { "Along the river $it" },
        "Plans.todotxt" to "(B) Parent\n\tChild\nOther",
    )) {
        visible("Along the river 0")
        compose.onNode(hasScrollToIndexAction()).performScrollToIndex(43)
        compose.runOnIdle { assertEquals(43, vault.page.list.firstVisibleItemIndex) }
        select("Plans.todotxt")
        visible("Parent")
        button(TextKey.COLLAPSE).performClick()
        button(TextKey.FILTER).performClick()
        compose.onNodeWithText(text(TextKey.INCOMPLETE)).performClick()
        select("Atlas.md")
        visible("Along the river 0")
        button(TextKey.BACK).performClick()
        visible("Parent")
        assertEquals(TextKey.INCOMPLETE, vault.page.tasks.filter)
        assertTrue(vault.page.tasks.collapsed.isNotEmpty())
        button(TextKey.BACK).performClick()
        visible("Along the river 42")
        compose.runOnIdle { wide = true }
        compose.waitForIdle()
        assertEquals(43, vault.page.list.firstVisibleItemIndex)
        compose.runOnIdle { wide = false }
        compose.waitForIdle()
        assertEquals(43, vault.page.list.firstVisibleItemIndex)
    }

    @Test fun wrappedParagraphRestoresTheSameLineAfterFolding() = run(mapOf(
        "Atlas.md" to (1..800).joinToString(" ") { "landmark$it" },
        "Stream.md" to "River",
    )) {
        val page = vault.page
        await { page.lines[1] != null }
        val offset = requireNotNull(page.lines[1]).getLineTop(40).toInt() + 30
        compose.runOnIdle { page.list.requestScrollToItem(1, offset) }
        await { (page.anchor?.start ?: 0) > 0 }
        val anchor = requireNotNull(page.anchor)
        select("Stream.md")
        visible("River")
        compose.runOnIdle { wide = true }
        button(TextKey.BACK).performClick()
        await { vault.page === page && page.anchor?.width != anchor.width && page.lines[1] != null }
        compose.runOnIdle {
            val text = requireNotNull(page.lines[1])
            val restored = requireNotNull(page.anchor)
            assertEquals(anchor.item, restored.item)
            assertEquals(text.getLineForOffset(anchor.start), text.getLineForOffset(restored.start))
            assertEquals(anchor.inset, restored.inset)
        }
    }

    @Test fun headingTaskAndPanelKeepOneConnection() = run(mapOf("Atlas.md" to "River"), intercept = true) {
        visible("River")
        button(TextKey.EDIT).performClick()
        await { connections.isNotEmpty() }
        val original = connections.single()
        for (prefix in listOf("# ", "## ", "### ", "", "- [ ] ", "")) {
            val task = prefix.startsWith("-") || vault.editor?.field?.text.toString().startsWith("-")
            val action = button(if (task) TextKey.ADD_TASK else TextKey.HEADING)
            action.performScrollTo().performClick()
            await { vault.editor?.field?.text.toString() == prefix + "River" }
        }
        button(TextKey.FORMAT).performClick()
        val h2 = compose.onNodeWithContentDescription(text(TextKey.HEADING) + " 2")
        h2.assertIsDisplayed().performClick()
        await { vault.editor?.field?.text.toString() == "## River" }
        compose.runOnIdle { context.onBackPressedDispatcher.onBackPressed() }
        button(TextKey.FORMAT).assertIsDisplayed()
        compose.runOnIdle {
            assertSame(original, connections.single())
            assertTrue(original.setComposingText("rapid", 1))
            assertTrue(original.commitText("rapidly ", 1))
        }
        button(TextKey.SAVE).performClick()
        await { !vault.busy && !vault.editing }
        folder.list()
        assertEquals("## rapidly River", String(folder.read("$root/Atlas.md")))
    }
}

/** Opt in with -e rings <tree URI> containing Ring500, Ring2000 and 1,500 other notes. */
@org.junit.runner.RunWith(org.junit.runners.Parameterized::class)
class ParityTimingTest(private val tree: android.net.Uri) {
    companion object {
        @JvmStatic @org.junit.runners.Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("rings")?.toUri())
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun graphAndSearch() {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val fonts = Fonts(context)
        fun elapsed(start: Long) = (System.nanoTime() - start) / 1_000_000.0
        fun log(value: String) = android.util.Log.i("ParityTiming", value)
        try {
            val opening = System.nanoTime()
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(180_000) { !vault.busy && vault.indexState == IndexState.READY }
            assertEquals(4000, vault.entries.count { it.icon == "note" })
            log("index 4000 notes ${elapsed(opening)} ms")
            val catalog = requireNotNull(vault.catalog)
            for (count in listOf(500, 2000)) {
                val definition = "filters: 'file.inFolder(\"Ring$count\")'\nviews: [{type: graph, name: Ring}]"
                val start = System.nanoTime()
                val request = catalog.graphView(definition, null)
                try {
                    compose.waitUntil(60_000) { request.state() != BaseState.LOADING }
                    val graph = requireNotNull(request.graph())
                    val model = graph.model()
                    assertEquals(count, model.nodes.size)
                    assertEquals(count, model.edges.size)
                    val loaded = elapsed(start)
                    val times = List(30) {
                        val frame = System.nanoTime()
                        val positions = graph.advance(4000u, null).positions
                        assertEquals(count * 8, positions.size)
                        elapsed(frame)
                    }.sorted()
                    log("graph $count load ${loaded} ms, 30 frames median ${times[15]} ms p95 ${times[28]} ms")
                } finally { request.cancel() }
            }
            val entry = vault.entries.first { it.icon == "note" }
            compose.runOnIdle { vault.select(entry) }
            compose.waitUntil(20_000) { !vault.busy && vault.current == entry }
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Workspace(vault) {} }
                }
            }
            compose.onNodeWithContentDescription(text(TextKey.SEARCH)).performClick()
            val field = compose.onNode(hasSetTextAction())
            for (term in listOf("e", "ex", "exa")) {
                val start = System.nanoTime()
                field.performTextReplacement(term)
                compose.waitUntil(20_000) { compose.onAllNodesWithText("Example 0001").fetchSemanticsNodes().isNotEmpty() }
                log("search $term first row ${elapsed(start)} ms")
            }
            val start = System.nanoTime()
            field.performTextReplacement("chestnut")
            compose.waitUntil(20_000) { vault.results?.isNotEmpty() == true }
            log("search content ${elapsed(start)} ms")
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { vault.name.isEmpty() }
        } finally { compose.runOnUiThread { vault.close(); scope.cancel() } }
    }
}
