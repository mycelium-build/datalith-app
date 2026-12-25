package build.mycelium.datalith

import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.text.TextRange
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

class WritingTest {
    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun stylingKeepsOneKeyboardSession() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val initial = "# A"
        folder.create(path, false, initial.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(initial.length) }
            val fonts = Fonts(context)
            val connections = mutableListOf<InputConnection>()
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connections.add(request.createInputConnection(EditorInfo()))
                    awaitCancellation()
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) {
                        MaterialExpressiveTheme { Document(vault) }
                    }
                }
            }
            val field = compose.onNode(hasSetTextAction())
            field.assertIsFocused()
            val input = compose.runOnIdle { connections.last() }
            var expected = initial
            for (key in "ndroid") {
                compose.runOnIdle { assertTrue(input.commitText(key.toString(), 1)) }
                expected += key
                compose.waitUntil(5_000) {
                    val results = mutableListOf<TextLayoutResult>()
                    field.performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
                    val styled = results.single().layoutInput.text
                    styled.text == expected && styled.spanStyles.any { it.end == expected.length }
                }
                compose.runOnIdle {
                    assertEquals(1, connections.size)
                    assertEquals(TextRange(expected.length), vault.editor?.field?.selection)
                }
            }
            compose.onNodeWithContentDescription(text(TextKey.SAVE)).performClick()
            compose.waitUntil(15_000) { !vault.busy && !vault.editing }
            folder.list()
            assertEquals(expected, String(folder.read(path)))
        } finally {
            compose.runOnUiThread {
                if (vault.draft?.path == path) vault.endInput()
                vault.close()
                scope.cancel()
            }
            folder.list()
            folder.delete(path, folder.read(path))
        }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun resumeKeepsTheConnectionWhileTheWriterIsBusy() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val path = "$name.md"
        folder.create(path, false, byteArrayOf())
        val saving = java.util.concurrent.CountDownLatch(1)
        val finish = java.util.concurrent.CountDownLatch(1)
        val disconnected = java.util.concurrent.atomic.AtomicBoolean()
        val vault = Vault(context, scope) { step ->
            if (step == "prepared") {
                saving.countDown()
                check(finish.await(15, java.util.concurrent.TimeUnit.SECONDS))
            }
        }
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(15_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(0) }
            val fonts = Fonts(context)
            val connections = mutableListOf<InputConnection>()
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connections.add(request.createInputConnection(EditorInfo()))
                    try { awaitCancellation() } finally { disconnected.set(true) }
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) {
                        MaterialExpressiveTheme { Workspace(vault) {} }
                    }
                }
            }
            compose.onNode(hasSetTextAction()).assertIsFocused()
            val input = compose.runOnIdle { connections.single() }
            compose.runOnIdle { assertTrue(input.commitText("first", 1)); vault.background() }
            assertTrue(saving.await(15, java.util.concurrent.TimeUnit.SECONDS))
            compose.runOnIdle { vault.pause(); vault.resume() }
            compose.waitForIdle()
            compose.runOnIdle {
                assertTrue("expected a pending resume", vault.busy)
                assertTrue(vault.rereading)
                assertFalse("Resume disconnected the keyboard while the body save held the writer", disconnected.get())
                assertTrue(input.commitText(" while saving", 1))
                assertEquals("first while saving", DraftFile(context, tree).read()?.value)
            }
            finish.countDown()
            compose.waitUntil(15_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle {
                assertEquals(1, connections.size)
                assertTrue(input.commitText(" second", 1))
            }
            compose.runOnIdle { vault.finishEditing() }
            compose.waitUntil(15_000) { !vault.busy && !vault.editing }
            folder.list()
            assertEquals("first while saving second", String(folder.read(path)))
        } finally {
            finish.countDown()
            compose.waitUntil(15_000) { !vault.busy }
            compose.runOnUiThread {
                if (vault.draft?.path?.startsWith(name) == true) vault.endInput()
                vault.close()
                scope.cancel()
            }
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun composingAndResumingKeepEachKeyInTheJournalWithinOneSecond() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val journal = DraftFile(context, tree, creation = true)
        val release = java.util.concurrent.CountDownLatch(1)
        val vault = Vault(context, scope) { step ->
            if (step == "before-create") check(release.await(30, java.util.concurrent.TimeUnit.SECONDS))
        }
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy }
            compose.runOnIdle { vault.create(TextKey.NEW_NOTE, name, "") }
            compose.waitUntil(15_000) { vault.naming }
            val fonts = Fonts(context)
            val connections = mutableListOf<InputConnection>()
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connections.add(request.createInputConnection(EditorInfo()))
                    awaitCancellation()
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) {
                        MaterialExpressiveTheme { Workspace(vault) {} }
                    }
                }
            }
            compose.onNodeWithContentDescription(text(TextKey.TITLE)).assertIsFocused()
            val input = compose.runOnIdle { connections.single() }
            compose.runOnIdle {
                input.commitText("$name-new", 1)
                assertEquals("$name-new", journal.read()?.value)
                input.beginBatchEdit()
                input.commitText("\n", 1)
                input.setComposingText("r", 1)
                input.endBatchEdit()
                assertEquals("r", journal.read()?.value)
                input.setComposingText("re", 1)
                assertEquals("re", journal.read()?.value)
                input.commitText("red", 1)
                assertEquals("red", journal.read()?.value)
                vault.pause()
                vault.resume()
            }
            compose.onNode(hasSetTextAction()).assertIsFocused()
            val body = "red apple and green tree in the garden"
            for (i in 3 until body.length) {
                val start = android.os.SystemClock.elapsedRealtime()
                if (i % 5 == 0) context.runOnUiThread { Thread.sleep(180) }
                compose.runOnUiThread { assertTrue(input.commitText(body[i].toString(), 1)) }
                val disk = requireNotNull(journal.read())
                assertEquals("$name-new.md", disk.path)
                assertEquals(body.take(i + 1), disk.value)
                assertTrue("journal late at $i", android.os.SystemClock.elapsedRealtime() - start < 1000)
            }
            assertEquals(1, connections.size)
            release.countDown()
            compose.waitUntil(15_000) { !vault.creating }
            folder.list()
            assertEquals(body, String(folder.read("$name-new.md")))
            assertNull(journal.read())
        } finally {
            release.countDown()
            compose.runOnUiThread { vault.close(); scope.cancel() }
            if (journal.read()?.path?.startsWith(name) == true) journal.clear()
            folder.list().filter { it.path.startsWith(name) }.forEach { folder.delete(it.path, folder.read(it.path)) }
        }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun refusedReturnKeepsTheKeyboardAndBodyUnderTheFreeName() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val root = UUID.randomUUID().toString()
        val vault = Vault(context, scope)
        val journal = DraftFile(context, tree, creation = true)
        val base = text(TextKey.NEW_NOTE)
        folder.create(root, true, byteArrayOf())
        folder.create("$root/$base.md", false, "untouched".toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy }
            val fonts = Fonts(context)
            val connections = mutableListOf<InputConnection>()
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connections.add(request.createInputConnection(EditorInfo()))
                    awaitCancellation()
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Workspace(vault) {} } }
                }
            }
            for ((i, title) in listOf("green.", "Courses :", "Pourquoi ?", base).withIndex()) {
                compose.runOnIdle { vault.create(TextKey.NEW_NOTE, base, root) }
                compose.onNodeWithContentDescription(text(TextKey.TITLE)).assertIsFocused()
                val path = "$root/$base ${i + 2}.md"
                val input = compose.runOnIdle { connections.last() }
                compose.runOnIdle {
                    input.commitText(title, 1)
                    input.beginBatchEdit()
                    input.commitText("\n", 1)
                    input.setComposingText("r", 1)
                    input.endBatchEdit()
                    assertTrue(vault.editing)
                    input.commitText("red apple", 1)
                    assertEquals("red apple", journal.read()?.value)
                }
                compose.waitUntil(15_000) { !vault.creating }
                assertEquals(path, vault.current?.path)
                val message = invalidNameText(title) ?: text(TextKey.OCCUPIED_PATH) + "$root/$base.md"
                compose.onNodeWithText(message, substring = true).assertIsDisplayed()
                compose.onNode(hasSetTextAction()).assertIsFocused()
                assertSame(input, connections.last())
                assertNull(vault.error)
                compose.runOnIdle { input.commitText(" pie", 1); vault.finishEditing() }
                compose.waitUntil(15_000) { !vault.busy && !vault.editing }
                folder.list()
                assertEquals("red apple pie", String(folder.read(path)))
                assertEquals("untouched", String(folder.read("$root/$base.md")))
            }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            if (journal.read()?.path?.startsWith("$root/") == true) journal.clear()
            folder.list().filter { it.path.startsWith("$root/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
            folder.delete(root, null)
        }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun taskSheetJournalsEveryKeyWithinOneSecondDuringSave() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.todotxt"
        val release = java.util.concurrent.CountDownLatch(1)
        val started = java.util.concurrent.CountDownLatch(1)
        val vault = Vault(context, scope) { step ->
            if (step == "prepared") {
                started.countDown()
                check(release.await(30, java.util.concurrent.TimeUnit.SECONDS))
            }
        }
        val journal = DraftFile(context, tree)
        folder.create(path, false, "Task.".toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(15_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginTask(0u) }
            val fonts = Fonts(context)
            val connections = mutableListOf<InputConnection>()
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connections.add(request.createInputConnection(EditorInfo()))
                    awaitCancellation()
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
                }
            }
            compose.onNodeWithContentDescription(text(TextKey.DESCRIPTION)).performClick()
            val input = compose.runOnIdle { connections.last() }
            compose.runOnIdle { input.setSelection(4, 4) }
            val body = "Task red apple and green tree in the garden"
            for (i in 4 until body.length) {
                val start = android.os.SystemClock.elapsedRealtime()
                if (i % 5 == 0) context.runOnUiThread { Thread.sleep(180) }
                compose.runOnUiThread { assertTrue(input.commitText(body[i].toString(), 1)) }
                assertEquals(body.take(i + 1) + ".", journal.read()?.value)
                assertTrue("task journal late at $i", android.os.SystemClock.elapsedRealtime() - start < 1000)
                if (i == 6) {
                    compose.runOnIdle { vault.background() }
                    assertTrue(started.await(10, java.util.concurrent.TimeUnit.SECONDS))
                }
            }
            release.countDown()
            compose.runOnIdle { vault.finishEditing() }
            compose.waitUntil(15_000) { !vault.editing && !vault.busy }
            folder.list()
            assertEquals("$body.", String(folder.read(path)))
            assertNull(journal.read())
        } finally {
            release.countDown()
            compose.runOnUiThread { vault.close(); scope.cancel() }
            if (journal.read()?.path == path) journal.clear()
            folder.list()
            folder.delete(path, folder.read(path))
        }
    }

    @Test fun oneSwipeReachesTheLastKeyAt360dp() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val initial = "🌿 blue\n\n- first\n- parent\n  - child"
        folder.create(path, false, initial.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.entries.isNotEmpty() }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(0) }
            val fonts = Fonts(context)
            compose.setContent {
                val density = Density(context.resources.displayMetrics.widthPixels / 360f)
                CompositionLocalProvider(LocalFonts provides fonts, LocalDensity provides density) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            fun button(key: TextKey) = compose.onNodeWithContentDescription(text(key))
            val fixed = listOf(TextKey.UNDO, TextKey.REDO, TextKey.SAVE)
            val before = fixed.map { button(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot }
            button(TextKey.BOLD).assertIsDisplayed()
            button(TextKey.ITALIC).assertIsDisplayed()
            button(TextKey.LINK).assertIsDisplayed()
            button(TextKey.HEADING).assertIsDisplayed().performTouchInput {
                swipe(center, center - Offset(width * 2f, 0f), 250)
            }
            button(TextKey.ADD_TASK).assertIsDisplayed()
            val last = button(TextKey.FIND_IN_NOTE).assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            assertEquals(before.last().width, last.width, 1f)
            assertEquals(before, fixed.map { button(it).assertIsDisplayed().fetchSemanticsNode().boundsInRoot })
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
            folder.delete(path, initial.toByteArray())
        }
    }

    @Test fun formattingAndNestedLists() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val path = "${UUID.randomUUID()}.md"
        val initial = "🌿 blue\n\n- first\n- parent\n  - child"
        val link = "Starlight" + UUID.randomUUID().toString().take(8)
        folder.create("$link.md", false, byteArrayOf())
        folder.create(path, false, initial.toByteArray())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.entries.isNotEmpty() }
            compose.runOnIdle { vault.select(vault.entries.single { it.path == path }) }
            compose.waitUntil(10_000) { !vault.busy && vault.current?.path == path }
            compose.runOnIdle { vault.beginEditing(0) }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            fun command(key: TextKey) = compose.onNodeWithContentDescription(text(key))
            fun waitFor(key: TextKey, state: SemanticsMatcher) {
                val match = hasContentDescription(text(key)) and state
                compose.waitUntil(5_000) { compose.onAllNodes(match).fetchSemanticsNodes().isNotEmpty() }
            }
            fun expect(source: String) {
                compose.waitUntil(5_000) { vault.editor?.field?.text.toString() == source }
                assertEquals(source, vault.draft?.value)
            }
            val field = compose.onNode(hasSetTextAction())
            command(TextKey.UNDO).assertIsNotEnabled()
            field.performTextInputSelection(TextRange(3, 7))
            command(TextKey.BOLD).performClick()
            expect(initial.replace("blue", "**blue**"))
            waitFor(TextKey.BOLD, isSelected())
            command(TextKey.UNDO).performClick()
            expect(initial)
            command(TextKey.REDO).performClick()
            expect(initial.replace("blue", "**blue**"))
            command(TextKey.UNDO).performClick()
            field.performTextInputSelection(TextRange(3, 7))
            command(TextKey.ITALIC).performClick()
            expect(initial.replace("blue", "*blue*"))
            waitFor(TextKey.ITALIC, isSelected())
            command(TextKey.UNDO).performClick()
            expect(initial)
            field.performTextInputSelection(TextRange(0))
            compose.waitUntil(20_000) { vault.indexState == IndexState.READY }
            command(TextKey.LINK).performClick()
            expect("[[]]$initial")
            field.performTextInput("Starlight")
            compose.waitUntil(10_000) { compose.onAllNodesWithText(link).fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithText(link).performClick()
            expect("[[$link]]$initial")
            command(TextKey.UNDO).performClick()
            expect("[[Starlight]]$initial")
            command(TextKey.UNDO).performClick()
            expect("[[]]$initial")
            command(TextKey.UNDO).performClick()
            expect(initial)
            field.performTextInputSelection(TextRange(initial.indexOf("parent")))
            waitFor(TextKey.INDENT, isEnabled())
            command(TextKey.OUTDENT).assertIsNotEnabled()
            command(TextKey.INDENT).performClick()
            expect(initial.replace("- parent\n  - child", "  - parent\n    - child"))
            command(TextKey.UNDO).performClick()
            expect(initial)
            field.performTextInputSelection(TextRange(initial.length))
            field.performTextInput("\n")
            expect("$initial\n  - ")
            field.performTextInput("\n")
            // continueList removes the marker but preserves leading whitespace.
            expect("$initial\n  ")
            command(TextKey.SAVE).performClick()
            compose.waitUntil(15_000) { !vault.busy && !vault.editing }
            folder.list()
            assertEquals("$initial\n  ", String(folder.read(path)))
            compose.runOnIdle { vault.home() }
            compose.waitUntil(5_000) { vault.name.isEmpty() }
            folder.delete(path, "$initial\n  ".toByteArray())
            folder.delete("$link.md", byteArrayOf())
        } finally {
            compose.runOnUiThread { vault.close(); scope.cancel() }
        }
    }

    @Test fun folderAndRenameAcceptKeyboardPadding() {
        val action = androidx.compose.runtime.mutableStateOf(TextKey.NEW_FOLDER)
        var submitted: String? = null
        compose.setContent {
            val kind = action.value
            androidx.compose.runtime.key(kind) {
                val rename = kind == TextKey.RENAME
                MaterialExpressiveTheme {
                    InputDialog(kind, if (rename) kind else TextKey.CREATE, {}, if (rename) "Old" else "") { submitted = it }
                }
            }
        }
        for (kind in listOf(TextKey.NEW_FOLDER, TextKey.RENAME)) {
            compose.runOnIdle { submitted = null; action.value = kind }
            compose.onNode(hasSetTextAction()).assertIsFocused()
            compose.runOnIdle {
                val view = android.view.inspector.WindowInspector.getGlobalWindowViews().single { it.hasWindowFocus() }.findFocus()
                val input = requireNotNull(view.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
                assertTrue(input.commitText(" Voyage ", 1))
            }
            val confirm = if (kind == TextKey.RENAME) kind else TextKey.CREATE
            compose.onNode(hasClickAction() and hasText(text(confirm))).assertIsEnabled().performClick()
            compose.runOnIdle { assertEquals("Voyage", submitted) }
        }
    }

    @Test fun keyboardSuggestionKeepsTheTitleOnDoneAndBack() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val root = UUID.randomUUID().toString()
        folder.create(root, true, byteArrayOf())
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            for ((title, back) in listOf("Voyage" to true, "Second voyage" to false, "" to true)) {
                val temporary = UUID.randomUUID().toString()
                compose.runOnIdle { vault.create(TextKey.NEW_NOTE, temporary, root) }
                compose.waitUntil(15_000) { !vault.busy && vault.naming && vault.indexState == IndexState.READY }
                compose.onNodeWithContentDescription(text(TextKey.TITLE)).assertIsFocused()
                compose.runOnIdle {
                    val view = requireNotNull(context.currentFocus)
                    val input = requireNotNull(view.onCreateInputConnection(android.view.inputmethod.EditorInfo()))
                    assertTrue(input.commitText("$title ", 1))
                }
                compose.waitUntil(5_000) { vault.draft?.value == "$title " }
                if (back) compose.runOnIdle { context.onBackPressedDispatcher.onBackPressed() }
                else compose.onNodeWithContentDescription(text(TextKey.DONE)).performClick()
                compose.waitUntil(15_000) { !vault.busy && !vault.creating }
                val path = "$root/${title.ifEmpty { temporary }}.md"
                assertEquals(path, vault.current?.path)
                assertTrue(vault.editing)
                assertNull(vault.error)
                assertTrue(folder.list().any { it.path == path })
            }
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
        } finally {
            compose.runOnUiThread { if (vault.draft?.path?.startsWith("$root/") == true) vault.endInput(); vault.close(); scope.cancel() }
            folder.list().filter { it.path.startsWith("$root/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
            folder.delete(root, null)
        }
    }

    @Test fun invalidTitleReportsCharacterAndBackKeepsTemporaryName() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val scope = MainScope()
        val vault = Vault(context, scope)
        val folder = Folder(context, tree)
        val name = UUID.randomUUID().toString()
        val path = "$name.md"
        try {
            compose.runOnIdle { vault.open(tree) }
            compose.waitUntil(20_000) { !vault.busy && vault.indexState == IndexState.READY }
            compose.runOnIdle { vault.create(TextKey.NEW_NOTE, name, "") }
            compose.waitUntil(10_000) { !vault.busy && vault.naming && vault.current?.path == path }
            val fonts = Fonts(context)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { Document(vault) }
                }
            }
            for (bad in listOf("Pourquoi ?", "Courses : lundi")) {
                compose.onNodeWithContentDescription(text(TextKey.TITLE)).performTextReplacement(bad)
                compose.onNodeWithContentDescription(text(TextKey.DONE)).performClick()
                compose.waitUntil(5_000) { !vault.busy }
                assertTrue(vault.naming)
                val offending = bad.first { it == '?' || it == ':' }
                assertTrue(vault.error.orEmpty(), offending in vault.error.orEmpty())
                assertEquals(path, vault.current?.path)
                compose.runOnIdle { vault.error = null }
            }
            compose.runOnIdle { context.onBackPressedDispatcher.onBackPressed() }
            compose.waitUntil(5_000) { !vault.naming && vault.editing }
            assertEquals(path, vault.current?.path)
            compose.onNode(hasSetTextAction()).performTextInput("body")
            compose.runOnIdle { vault.home() }
            compose.waitUntil(10_000) { !vault.busy && vault.name.isEmpty() }
            folder.list()
            assertEquals("body", String(folder.read(path)))
        } finally {
            compose.runOnUiThread { if (vault.draft?.path == path) vault.endInput(); vault.close(); scope.cancel() }
            if (folder.list().any { it.path == path }) folder.delete(path, folder.read(path))
        }
    }

    @Test fun cancelOpeningWhileAnotherSessionIsSaving() {
        val tree = InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri() ?: return
        val context = compose.activity
        start(context.filesDir.path)
        val entered = java.util.concurrent.CountDownLatch(1)
        val resume = java.util.concurrent.CountDownLatch(1)
        val folder = Folder(context, tree) {
            if (it == "prepared") {
                entered.countDown()
                check(resume.await(40, java.util.concurrent.TimeUnit.SECONDS))
            }
        }
        val path = UUID.randomUUID().toString() + ".md"
        folder.create(path, false, byteArrayOf())
        val prefs = context.getSharedPreferences("vaults", android.content.Context.MODE_PRIVATE)
        val before = prefs.getString("last", null)
        val worker = java.util.concurrent.Executors.newSingleThreadExecutor()
        val writing = worker.submit { folder.write(path, byteArrayOf(), "saved".toByteArray()) }
        try {
            assertTrue(entered.await(5, java.util.concurrent.TimeUnit.SECONDS))
            prefs.edit().putString("last", tree.toString()).apply()
            compose.setContent { DatalithApp(context.lifecycle) }
            val loading = text(TextKey.LOADING)
            compose.waitUntil(10_000) { compose.onAllNodesWithText(loading).fetchSemanticsNodes().isNotEmpty() }
            compose.onNodeWithText(text(TextKey.CANCEL)).assertIsDisplayed().performClick()
            compose.waitUntil(5_000) { compose.onAllNodesWithText(loading).fetchSemanticsNodes().isEmpty() }
            assertNull(prefs.getString("last", null))
            assertFalse(writing.isDone)
            resume.countDown()
            writing.get(10, java.util.concurrent.TimeUnit.SECONDS)
            assertEquals("saved", String(folder.read(path)))
            compose.waitForIdle()
            assertNull(prefs.getString("last", null))
        } finally {
            resume.countDown()
            worker.shutdown()
            worker.awaitTermination(10, java.util.concurrent.TimeUnit.SECONDS)
            prefs.edit().putString("last", before).apply()
            folder.delete(path, folder.read(path))
        }
    }
}
