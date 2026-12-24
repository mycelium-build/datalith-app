package build.mycelium.datalith

import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.unit.Density
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test

class BasesTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    private fun await(condition: () -> Boolean) = compose.waitUntil(20_000, condition = condition)
    private fun button(key: TextKey) = compose.onNodeWithContentDescription(text(key))
    private fun visible(value: String) {
        await { compose.onAllNodesWithText(value).fetchSemanticsNodes().isNotEmpty() }
    }

    private fun show(vault: Vault, path: String, expanded: Boolean = false) {
        await { !vault.busy && vault.entries.any { it.path == path } }
        compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
        await { !vault.busy && vault.current?.path == path }
        val fonts = Fonts(compose.activity)
        compose.setContent {
            val density = if (expanded) Density(1f, 2f) else LocalDensity.current
            CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides density) {
                MaterialExpressiveTheme { Workspace(vault) {} }
            }
        }
    }

    private fun session(block: (Vault) -> Unit) {
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        try {
            block(vault)
            compose.runOnIdle { vault.home() }
            await { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }

    @Test fun graphFirstUsesWikiAndAllowsSwitchingToNotes() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "Overview.base")
        val selected = hasText("Wiki") and hasContentDescription(text(TextKey.VIEWS)) and isEnabled()
        await { compose.onAllNodes(selected).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(selected).performClick()
        visible("Notes")
        compose.onNode(hasText("Wiki") and hasAnyAncestor(isPopup())).assertIsEnabled()
        compose.onNodeWithText(text(TextKey.GRAPH_NOT_AVAILABLE)).assertDoesNotExist()
        compose.onNode(hasText("Notes") and hasClickAction() and !hasContentDescription(text(TextKey.VIEWS))).assertIsEnabled().performClick()
        visible("category")
    }

    @Test fun graphAloneRendersWithoutAnError() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        await { !vault.busy && vault.indexState == IndexState.READY }
        val file = vault.entries.single { it.path == "Overview.base" }
        val fonts = Fonts(compose.activity)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { BasePage(vault, file, "views:\n  - type: graph\n    name: Wiki") }
            }
        }
        await { compose.onAllNodesWithTag("base-graph").fetchSemanticsNodes().isNotEmpty() }
        button(TextKey.FIT_GRAPH).assertIsDisplayed()
        compose.onNodeWithText(text(TextKey.GRAPH_NOT_AVAILABLE)).assertDoesNotExist()
        compose.onNodeWithText("Graph view").assertDoesNotExist()
        button(TextKey.VIEWS).performClick()
        compose.onNode(hasText("Wiki") and hasAnyAncestor(isPopup())).assertIsEnabled().assertIsDisplayed()
    }

    @Test fun documentationViewsAndHorizontalScroll() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "examples/bases/Library.base")
        visible("Library by status")
        visible("Author")
        button(TextKey.EDIT).assertDoesNotExist()
        button(TextKey.RENAME).assertDoesNotExist()
        val table = compose.onNode(hasScrollAction() and !hasScrollToIndexAction() and hasAnyDescendant(hasText("Author")))
        table.performTouchInput { swipeLeft() }
        table.performTouchInput { swipeRight() }
        assertFalse(vault.showFiles)
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Recently touched").performClick()
        visible("Thinking in Systems")
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Cross references").performClick()
        visible("Book")
        compose.onNode(hasScrollToIndexAction()).performTouchInput {
            swipe(Offset(width * .2f, height * .5f), Offset(width * .8f, height * .5f), 250)
        }
        await { vault.showFiles }
    }

    @Test fun scrollLargeTable() {
        val tree = InstrumentationRegistry.getArguments().getString("measure")?.toUri() ?: return
        session { vault ->
            compose.runOnIdle { vault.open(tree) }
            show(vault, "Pages/Records.base")
            visible("Record 0000")
            val list = compose.onNode(hasScrollToIndexAction())
            for (index in listOf(31, 32, 127, 128, 999, 1999, 0)) {
                list.performScrollToIndex(index + 1)
                val label = "Record " + index.toString().padStart(4, '0')
                compose.onNodeWithText(label).assertIsDisplayed()
            }
            list.performTouchInput { swipeUp() }
            compose.waitForIdle()
            assertFalse(vault.showFiles)
        }
    }

    @Test fun wideDocumentationAtMaximumText() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "Overview.base", expanded = true)
        visible("Wiki")
        compose.onNodeWithText(text(TextKey.FILES)).assertIsDisplayed()
        button(TextKey.VIEWS).performClick()
        compose.onNode(hasText("Notes") and hasClickAction() and !hasContentDescription(text(TextKey.VIEWS))).performClick()
        visible("category")
        button(TextKey.EDIT).assertDoesNotExist()
    }

    @Test fun cellValidationSaveUndoAndConflict() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val path = "$id.md"
        val base = "$id.base"
        val note = "---\nrating: 4321\n---\nOriginal"
        val definition = """
            filters: 'rating != null'
            views:
              - type: table
                name: Ratings
                order: [file.name, rating]
        """.trimIndent()
        folder.create(path, false, note.toByteArray())
        folder.create(base, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base)
                fun edit() {
                    visible("4321")
                    compose.onNodeWithText("4321").performClick()
                    await { vault.cell != null }
                }
                edit()
                val field = compose.onNode(hasSetTextAction())
                field.performTextReplacement("4x")
                button(TextKey.SAVE).assertIsNotEnabled()
                val saved = requireNotNull(DraftFile(compose.activity, tree).read())
                assertEquals(path, saved.path)
                assertEquals("4x", saved.value)
                assertEquals(note, String(folder.read(path)))
                field.performTextReplacement("5678")
                button(TextKey.SAVE).performClick()
                visible("5678")
                folder.list()
                assertEquals(note.replace("4321", "5678"), String(folder.read(path)))
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                visible("4321")
                folder.list()
                assertEquals(note, String(folder.read(path)))
                edit()
                field.performTextReplacement("6789")
                val external = note + " elsewhere"
                folder.write(path, note.toByteArray(), external.toByteArray())
                button(TextKey.SAVE).performClick()
                await { vault.conflict && !vault.busy }
                assertEquals(external, String(folder.read(path)))
                assertEquals(note.replace("4321", "6789"), vault.draft?.document())
                compose.runOnIdle { vault.resolveConflict(true) }
                await { !vault.busy && !vault.composing }
                val copy = requireNotNull(vault.current).path
                assertNotEquals(path, copy)
                folder.list()
                val bytes = folder.read(copy)
                assertEquals(note.replace("4321", "6789"), String(bytes))
                assertEquals(external, String(folder.read(path)))
                folder.delete(copy, bytes)
            }
        } finally {
            folder.list()
            folder.delete(path, folder.read(path))
            folder.delete(base, definition.toByteArray())
        }
    }

    @Test fun unchangedCellPreservesThePreviousUndo() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val path = "$id.md"
        val base = "$id.base"
        val field = "stage" + id.take(8)
        val note = "---\n$field: \"Open\"\n---\nOriginal"
        val definition = """
            filters: '$field != null'
            views:
              - type: table
                name: Stages
                order: [file.name, $field]
        """.trimIndent()
        folder.create(path, false, note.toByteArray())
        folder.create(base, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base)
                fun submit(old: String, input: String) {
                    visible(old)
                    compose.onNodeWithText(old).performClick()
                    await { vault.cell != null }
                    compose.onNode(hasSetTextAction()).performTextReplacement(input)
                    button(TextKey.SAVE).performClick()
                    await { !vault.busy && !vault.composing }
                    assertNull(DraftFile(compose.activity, tree).read())
                }
                submit("Open", "Open ")
                assertNull(vault.lastEdit)
                assertEquals(note, String(folder.read(path)))
                submit("Open", "Closed")
                val undo = requireNotNull(vault.lastEdit)
                submit("Closed", "Closed ")
                assertSame(undo, vault.lastEdit)
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                await { !vault.busy && vault.lastEdit == null }
                folder.list()
                assertEquals(note, String(folder.read(path)))
            }
        } finally {
            folder.list()
            folder.delete(path, folder.read(path))
            folder.delete(base, definition.toByteArray())
        }
    }

    @Test fun unfinishedCellIsNotANoteConflict() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val path = "${UUID.randomUUID()}.md"
        val note = "---\nstatus: old\n---\nOriginal"
        val file = DraftFile(compose.activity, tree)
        assertNull(file.read())
        folder.create(path, false, note.toByteArray())
        try {
            val draft = Draft(path, note, "in progress", Input.CELL, property = "status")
            file.write(draft)
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                await { !vault.busy && vault.draft == draft }
                compose.setContent { MaterialExpressiveTheme { Recovery(vault) } }
                assertFalse(vault.conflict)
                compose.onNodeWithText(draft.document(), substring = true).assertExists()
                compose.onNodeWithText(text(TextKey.KEEP_COPY)).assertDoesNotExist()
                compose.onNodeWithText(text(TextKey.RELOAD)).assertDoesNotExist()
                compose.onNodeWithText(text(TextKey.EXPORT_DRAFT)).assertExists()
                compose.onNodeWithText(text(TextKey.DISCARD)).assertExists()
                compose.runOnIdle { vault.resolveConflict(true) }
                await { !vault.busy }
                assertEquals(draft, file.read())
                compose.runOnIdle { vault.discardConflict() }
                await { !vault.busy && !vault.composing }
                assertNull(file.read())
                assertEquals(note, String(folder.read(path)))
            }
        } finally {
            if (file.read()?.path == path) file.clear()
            folder.delete(path, note.toByteArray())
        }
    }

    @Test fun multilinePropertyIsNotAConflict() = unsafeProperty("|\n  Before\n  more")

    @Test fun anchoredPropertyIsNotAConflict() = unsafeProperty("&anchor Before")

    private fun unsafeProperty(value: String) {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val path = "$id.md"
        val key = "status" + id.take(8)
        val note = "---\n$key: $value\n---\nOriginal"
        val definition = "filters: '$key != null'\nviews: [{type: table, name: Books, order: [file.name, $key]}]"
        folder.create(path, false, note.toByteArray())
        folder.create("$id.base", false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, "$id.base")
                val before = hasText("Before", substring = true)
                await { compose.onAllNodes(before).fetchSemanticsNodes().isNotEmpty() }
                compose.onNode(before).performClick()
                await { vault.cell != null && !vault.busy }
                compose.onNode(hasSetTextAction()).performTextReplacement("After")
                button(TextKey.SAVE).performClick()
                await { !vault.busy }
                assertFalse(vault.conflict)
                assertTrue(vault.saveError)
                assertEquals("After", vault.draft?.value)
                assertEquals(note, String(folder.read(path)))
                compose.runOnIdle { vault.discardConflict() }
                await { !vault.busy && !vault.composing }
            }
        } finally {
            val file = DraftFile(compose.activity, tree)
            if (file.read()?.path == path) file.clear()
            folder.delete(path, note.toByteArray())
            folder.delete("$id.base", definition.toByteArray())
        }
    }

    @Test fun undoDefinitionRestoresTheStartOfEditingAcrossAutosaves() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val path = "${UUID.randomUUID()}.base"
        val original = "views: [{type: table, name: Original, order: [file.name]}]\n"
        folder.create(path, false, original.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, path)
                button(TextKey.EDIT).performClick()
                await { vault.editing && !vault.busy }
                val field = compose.onNode(hasSetTextAction())
                for (value in listOf(original.replace("Original", "First"), "views: [", original.replace("Original", "Final"))) {
                    field.performTextReplacement(value)
                    await { vault.source == value }
                    folder.list()
                    assertEquals(value, String(folder.read(path)))
                }
                button(TextKey.SAVE).performClick()
                await { !vault.busy && !vault.editing }
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                await { !vault.busy && vault.lastEdit == null }
                folder.list()
                assertEquals(original, String(folder.read(path)))
                assertEquals(original, vault.source)
            }
        } finally {
            folder.list()
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun folderBoardReportsAnOccupiedNameWithoutChangingEitherNote() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val root = UUID.randomUUID().toString()
        val base = "$root/Books.base"
        val original = "$root/A/Book.md"
        val occupied = "$root/B/Book.md"
        val definition = """
            filters: 'file.inFolder("$root") && visible == true'
            views:
              - type: kanban
                name: Shelves
                order: [file.name]
                groupBy:
                  property: file.folder
        """.trimIndent()
        val note = "---\nvisible: true\n---\nSource"
        for (dir in listOf(root, "$root/A", "$root/B")) folder.create(dir, true, byteArrayOf())
        folder.create(original, false, note.toByteArray())
        folder.create(occupied, false, "Destination".toByteArray())
        folder.create("$root/B/Other.md", false, note.toByteArray())
        folder.create(base, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base)
                visible("Book")
                compose.onNodeWithText("Book").performSemanticsAction(SemanticsActions.OnLongClick)
                visible(text(TextKey.MOVE_TO))
                compose.onNode(hasText("$root/B") and hasAnyAncestor(isPopup())).performClick()
                await { !vault.busy && vault.error != null }
                assertEquals(text(TextKey.OCCUPIED_PATH) + occupied, vault.error)
                assertNull(vault.lastEdit)
                folder.list()
                assertEquals(note, String(folder.read(original)))
                assertEquals("Destination", String(folder.read(occupied)))
            }
        } finally {
            folder.list().filter { it.path.startsWith("$root/") }.sortedByDescending { it.path.length }.forEach {
                folder.delete(it.path, if (it.folder) null else folder.read(it.path))
            }
            folder.delete(root, null)
        }
    }

    @Test fun invalidDefinitionCanBeSavedReopenedAndUndone() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val path = "${UUID.randomUUID()}.base"
        val definition = "views:\n  - type: table\n    name: My table\n    order: [file.name]\n"
        val invalid = "# draft 🌿\nviews: [\n"
        val repaired = definition.replace("My table", "Repaired")
        folder.create(path, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, path)
                visible("My table")
                fun change(value: String) {
                    button(TextKey.EDIT).performClick()
                    await { vault.editing && !vault.busy }
                    compose.onNode(hasSetTextAction()).performTextReplacement(value)
                    await { vault.draft?.value == value }
                }
                fun save(value: String) {
                    button(TextKey.SAVE).performClick()
                    await { !vault.busy && !vault.editing && vault.source == value }
                    folder.list()
                    assertEquals(value, String(folder.read(path)))
                }
                change(invalid)
                val diagnostic = requireNotNull(validateBase(invalid))
                val issue = diagnostic.description()
                val position = positionText(diagnostic.line.toULong(), diagnostic.column.toULong())
                assertEquals(1, issue.split(position, ignoreCase = true).size - 1)
                visible(issue)
                save(invalid)
                visible(issue)
                compose.runOnIdle { vault.select(vault.entries.first { it.icon == "note" }) }
                await { !vault.busy && vault.current?.icon == "note" }
                compose.runOnIdle { vault.previous() }
                await { !vault.busy && vault.current?.path == path }
                visible(issue)
                change(repaired)
                button(TextKey.VIEWS).performClick()
                visible("Repaired")
                save(repaired)
                visible("Repaired")
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                await { !vault.busy && vault.source == invalid }
                visible(issue)
                folder.list()
                assertEquals(invalid, String(folder.read(path)))
            }
        } finally {
            folder.list()
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun wideCoversAndReadOnlyBoard() = session { vault ->
        compose.runOnIdle { vault.documentation() }
        show(vault, "examples/bases/Library.base", expanded = true)
        visible("Library by status")
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Covers").performClick()
        val image = compose.onNodeWithContentDescription("Slow Productivity")
        await { compose.onAllNodesWithContentDescription("Slow Productivity").fetchSemanticsNodes().isNotEmpty() }
        image.performClick()
        button(TextKey.CLOSE).performClick()
        button(TextKey.VIEWS).performClick()
        compose.onNodeWithText("Reading board").performClick()
        fun card(title: String) = hasText(title) and SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)
        await { compose.onAllNodes(card("Slow Productivity")).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(card("Atomic Habits")).assertIsDisplayed()
        button(TextKey.NEW_CARD).assertDoesNotExist()
        compose.onNode(card("Slow Productivity")).performSemanticsAction(SemanticsActions.OnLongClick)
        visible(text(TextKey.MOVE_TO))
    }

    @Test fun boardAtMaximumTextKeepsFullTitleAndOnlyColumnActions() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val key = "phase" + id.take(8)
        val base = "Project plans for the next expedition $id.base"
        val first = "$id.md"
        val note = "---\n$key: Planned\n---\n"
        val definition = """
            filters: '$key != null'
            views:
              - type: kanban
                name: Project board
                order: [file.name]
                groupBy:
                  property: $key
        """.trimIndent()
        folder.create(first, false, note.toByteArray())
        folder.create(base, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base, expanded = true)
                visible(text(TextKey.NEW_CARD))
                val title = compose.onNode(hasText(base) and hasClickAction() and !hasAnyAncestor(hasScrollToIndexAction())).assertIsDisplayed()
                val selector = button(TextKey.VIEWS).assertIsDisplayed()
                assertTrue(selector.fetchSemanticsNode().boundsInRoot.top >= title.fetchSemanticsNode().boundsInRoot.bottom)
                button(TextKey.NEW_CARD).assertDoesNotExist()
                compose.onNodeWithContentDescription(text(TextKey.NEW_CARD) + ", Planned")
                    .assertHasClickAction().assertIsEnabled().assertIsDisplayed()
            }
        } finally {
            folder.delete(first, note.toByteArray())
            folder.delete(base, definition.toByteArray())
        }
    }

    @Test fun moveUndoAndCreateInBoard() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val key = "phase" + id.take(8)
        val base = "$id.base"
        val first = "$id-a.md"
        val second = "$id-b.md"
        val note = "---\n$key: Alpha\n---\nOriginal 🌿"
        val definition = """
            filters: '$key != null'
            views:
              - type: kanban
                name: Project
                order: [file.name]
                groupBy:
                  property: $key
                  direction: ASC
              - type: kanban
                name: By folder
                order: [file.name]
                groupBy:
                  property: file.folder
        """.trimIndent()
        folder.create(first, false, note.toByteArray())
        folder.create(second, false, note.replace("Alpha", "Beta").toByteArray())
        folder.create(base, false, definition.toByteArray())
        var created: String? = null
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base)
                val title = first.removeSuffix(".md")
                fun menu() {
                    visible(title)
                    compose.onNodeWithText(title).performSemanticsAction(SemanticsActions.OnLongClick)
                    visible(text(TextKey.MOVE_TO))
                }
                menu()
                compose.onNode(hasText("Beta") and hasAnyAncestor(isPopup())).performClick()
                await { !vault.busy && vault.lastEdit != null }
                folder.list()
                assertEquals(note.replace("Alpha", "\"Beta\""), String(folder.read(first)))
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                await { !vault.busy && vault.lastEdit == null }
                folder.list()
                assertEquals(note, String(folder.read(first)))
                visible("Alpha")
                val before = vault.entries.map { it.path }.toSet()
                compose.onNodeWithContentDescription(text(TextKey.NEW_CARD) + ", Alpha").performClick()
                await { !vault.busy && vault.entries.any { it.path !in before } }
                val path = vault.entries.single { it.path !in before }.path
                created = path
                folder.list()
                assertEquals("---\n\"$key\": \"Alpha\"\n---\n", String(folder.read(path)))
                assertEquals(base, vault.current?.path)
                button(TextKey.VIEWS).performClick()
                compose.onNodeWithText("By folder").performClick()
                menu()
                assertNull(vault.lastEdit)
                assertEquals(note, String(folder.read(first)))
            }
        } finally {
            folder.list()
            for (file in listOfNotNull(first, second, base, created)) folder.delete(file, folder.read(file))
        }
    }

    @Test fun dragOnNameScrollsTheRestThenOpensTheDrawerAtTheLeftEdge() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val id = UUID.randomUUID().toString()
        val note = "---\nrating: 98765\n---\n"
        val definition = """
            filters: 'rating == 98765'
            views:
              - type: table
                name: Pinned
                order: [rating, file.name, file.ctime, file.mtime, file.size, file.ext]
        """.trimIndent()
        folder.create("$id.md", false, note.toByteArray())
        folder.create("$id.base", false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, "$id.base")
                visible("98765")
                val name = compose.onNodeWithText(id)
                val before = name.fetchSemanticsNode().positionInRoot
                name.performTouchInput { swipeLeft() }
                compose.waitForIdle()
                name.assertIsDisplayed()
                assertEquals(before, name.fetchSemanticsNode().positionInRoot)
                compose.onNodeWithText("98765").assertIsNotDisplayed()
                name.performTouchInput { swipeRight() }
                compose.waitForIdle()
                assertFalse(vault.showFiles)
                compose.onNodeWithText("98765").assertIsDisplayed()
                assertEquals(0, vault.page.base("Pinned").horizontal.value)
                val center = name.fetchSemanticsNode().boundsInRoot.center
                compose.onRoot().performTouchInput { swipe(center, Offset(width * .82f, center.y), 250) }
                await { vault.showFiles }
                compose.onNodeWithText(text(TextKey.FILES)).assertIsDisplayed()
            }
        } finally {
            folder.list()
            folder.delete("$id.md", note.toByteArray())
            folder.delete("$id.base", definition.toByteArray())
        }
    }

    @Test fun folderBoardMovesFileAndBacklinksAndUndoesBoth() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val folder = Folder(compose.activity, tree)
        val root = UUID.randomUUID().toString()
        val base = "$root/Books.base"
        val title = "Book-" + root.take(8)
        val old = "$root/Alpha/$title"
        val next = "$root/Beta/$title"
        val definition = """
            filters: 'file.inFolder("$root/Alpha") || file.inFolder("$root/Beta")'
            views:
              - type: kanban
                name: Shelves
                order: [file.name]
                groupBy:
                  property: file.folder
                  direction: ASC
        """.trimIndent()
        for (dir in listOf(root, "$root/Alpha", "$root/Beta")) folder.create(dir, true, byteArrayOf())
        folder.create("$old.md", false, "source [[$old]]".toByteArray())
        folder.create("$root/Beta/Links.md", false, "[[$old]]".toByteArray())
        folder.create(base, false, definition.toByteArray())
        try {
            session { vault ->
                compose.runOnIdle { vault.open(tree) }
                show(vault, base)
                visible(title)
                compose.onNodeWithText(title).performSemanticsAction(SemanticsActions.OnLongClick)
                visible(text(TextKey.MOVE_TO))
                compose.onNode(hasText("$root/Beta") and hasAnyAncestor(isPopup())).performClick()
                await { !vault.busy && vault.lastEdit != null }
                fun verify(current: String, absent: String) {
                    assertFalse(vault.entries.any { it.path == "$absent.md" })
                    assertTrue(vault.entries.any { it.path == "$current.md" })
                    assertFalse(folder.list().any { it.path == "$absent.md" })
                    assertEquals("source [[$current]]", String(folder.read("$current.md")))
                    assertEquals("[[$current]]", String(folder.read("$root/Beta/Links.md")))
                }
                verify(next, old)
                compose.onNodeWithText(text(TextKey.UNDO)).performClick()
                await { !vault.busy && vault.lastEdit == null }
                verify(old, next)
            }
        } finally {
            folder.list().filter { it.path.startsWith("$root/") }.sortedByDescending { it.path.length }.forEach {
                folder.delete(it.path, if (it.folder) null else folder.read(it.path))
            }
            folder.delete(root, null)
        }
    }
}
