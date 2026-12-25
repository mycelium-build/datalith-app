package build.mycelium.datalith

import android.content.Intent
import android.net.Uri
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.*
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.test.*
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableSharedFlow
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

@RunWith(Parameterized::class)
class FinishingTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = compose.activity
    private val root = "Finishing-" + UUID.randomUUID()
    private lateinit var vault: Vault
    private lateinit var folder: Folder
    private val links = MutableSharedFlow<String>(extraBufferCapacity = 1)
    private fun await(condition: () -> Boolean) = compose.waitUntil(20_000, condition = condition)
    private fun main(action: () -> Unit) = compose.runOnIdle(action)
    private fun click(key: TextKey) = compose.onNode(hasText(text(key)) and hasClickAction()).performClick()
    private fun select(name: String) {
        main { vault.select(vault.entries.single { it.path == "$root/$name" }) }
        await { !vault.busy && vault.current?.path == "$root/$name" }
    }
    private fun run(files: Map<String, String> = emptyMap(), step: (String) -> Unit = {}, test: () -> Unit) {
        start(context.filesDir.path)
        val prefs = context.getSharedPreferences("vaults", android.content.Context.MODE_PRIVATE)
        val share = context.getSharedPreferences("share", android.content.Context.MODE_PRIVATE)
        val previous = listOf("last", "file:$tree", "file:documentation", "trees").associateWith { prefs.getString(it, null) }
        val destination = listOf("folder", "tree").associateWith { share.getString(it, null) }
        folder = Folder(context, tree)
        val scope = MainScope()
        vault = Vault(context, scope, step)
        folder.create(root, true, byteArrayOf())
        try {
            files.forEach { (name, body) -> folder.create("$root/$name", false, body.toByteArray()) }
            main { vault.open(tree) }
            await { !vault.busy && vault.indexState != IndexState.LOADING }
            assertEquals(tree, vault.activeTree)
            test()
        } finally {
            main { vault.close(); scope.cancel() }
            prefs.edit().apply { previous.forEach { (key, value) -> putString(key, value) } }.apply()
            share.edit().apply { destination.forEach { (key, value) -> putString(key, value) } }.apply()
            for (creation in listOf(false, true)) {
                val journal = DraftFile(context, tree, creation)
                if (journal.read()?.path?.startsWith("$root/") == true) journal.clear()
            }
            folder.list().filter { it.path.startsWith("$root/") }.forEach { folder.delete(it.path, folder.read(it.path)) }
            folder.delete(root, null)
        }
    }

    @Test fun lastItemClearsTheToolbarAtDoubleTextSize() = run(buildMap {
        put("Note.md", (1..45).joinToString("\n\n") { "Paragraph $it" })
        put("Tasks.todotxt", (1..45).joinToString("\n") { "Task $it" })
        for (i in 1..16) put("Item$i.md", "---\ncolumn: Blue\n---\nBody")
        val filter = "filters: 'file.inFolder(\"$root\") && column != null'\n"
        put("Grid.base", filter + "views: [{type: table, name: Grid, order: [file.name]}]")
        put("Board.base", filter + "views: [{type: kanban, name: Board, order: [file.name], groupBy: {property: column}}]")
    }) {
        val fonts = Fonts(context)
        main { androidx.core.view.WindowCompat.setDecorFitsSystemWindows(context.window, false) }
        val density = androidx.compose.ui.unit.Density(context.resources.displayMetrics.density, 2f)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts, androidx.compose.ui.platform.LocalDensity provides density) {
                MaterialExpressiveTheme { Document(vault) }
            }
        }
        for (name in listOf("Note.md", "Tasks.todotxt", "Grid.base", "Board.base")) {
            select(name)
            fun state() = when (name) {
                "Grid.base" -> vault.page.base("Grid").list
                "Board.base" -> vault.page.base("Board").columns.values.firstOrNull()
                else -> vault.page.list
            }
            await { (state()?.layoutInfo?.totalItemsCount ?: 0) >= 16 }
            val list = requireNotNull(state())
            val last = list.layoutInfo.totalItemsCount - 1
            main { kotlinx.coroutines.runBlocking { list.scrollToItem(last) } }
            compose.waitForIdle()
            val scroller = compose.onAllNodes(hasScrollToIndexAction()).fetchSemanticsNodes()
                .single { it.config.contains(androidx.compose.ui.semantics.SemanticsProperties.VerticalScrollAxisRange) }
            val bar = compose.onNodeWithContentDescription(text(TextKey.SEARCH)).assertIsDisplayed().fetchSemanticsNode()
            val item = list.layoutInfo.visibleItemsInfo.last()
            assertEquals(last, item.index)
            assertFalse(list.canScrollForward)
            val end = scroller.boundsInRoot.top + list.layoutInfo.beforeContentPadding + item.offset + item.size
            assertTrue("$name ends at $end, toolbar control at ${bar.boundsInRoot.top}", end + with(density) { Tokens.space4.toPx() } <= bar.boundsInRoot.top)
        }
    }

    @Test fun removingCodeFencesKeepsLanguageAndCaret() {
        val edit = requireNotNull(applyNoteAction("```rust\nlet x\n```", 8u, 8u, NoteAction.CODE_BLOCK))
        assertEquals("rust\nlet x", edit.source)
        assertEquals(5u, edit.start)
        assertEquals(edit.start, edit.end)
    }

    @Test fun returnEndsNumberedListsAcrossGapsWithoutErasingIsolatedYears() {
        for (gap in listOf("\n", "   continuation\n", "   - child\n", "   1. nested\n\n")) {
            val before = "1. first\n$gap"
            val empty = "${before}2. "
            val end = requireNotNull(continueList(empty, empty.length.toUInt()))
            assertEquals(before, end.source)
            val item = "${empty}second"
            val cursor = empty.length.toUInt()
            assertTrue(NoteAction.NUMBER in activeNoteActions(item, cursor, cursor))
            assertEquals("${before}second", requireNotNull(applyNoteAction(item, cursor, cursor, NoteAction.NUMBER)).source)
        }
        for (source in listOf("1984. Un livre\n   1. nested", "1984. Un livre\ntext\n2. next")) {
            assertEquals("# $source", requireNotNull(applyNoteAction(source, 1u, 1u, NoteAction.CYCLE_HEADING)).source)
        }
    }

    @Test fun syntaxStylesSkipLineEndingsAndKeepVisibleMarkers() {
        start(context.filesDir.path)
        val source = "alpha\n\nbeta\r\n\r\n**bold**\n"
        val model = documentationCatalog().use { it.reader("Note.md", source) }
        val fonts = Fonts(context)
        val field = androidx.compose.foundation.text.input.TextFieldState(source)
        var rendered: androidx.compose.ui.text.AnnotatedString? = null
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                androidx.compose.foundation.text.BasicTextField(field,
                    outputTransformation = styledSource(source, model, false),
                    onTextLayout = { rendered = it()?.layoutInput?.text })
            }
        }
        await { rendered != null }
        val text = requireNotNull(rendered)
        assertEquals(source, text.text)
        val spans = text.spanStyles.map { source.substring(it.start, it.end) }
        assertTrue(spans.toString(), spans.none { it.trim('\r', '\n').isEmpty() })
        assertTrue(spans.toString(), "bold" in spans)
        assertEquals(2, spans.count { it.trimEnd('\r', '\n') == "**" })
    }

    @Test fun headingPreservesAnIsolatedNumber() {
        val source = "1984. Un livre"
        val edit = requireNotNull(applyNoteAction(source, 6u, 6u, NoteAction.CYCLE_HEADING))
        assertEquals("# $source", edit.source)
        assertEquals(8u, edit.start)
        assertNull(continueList("1984. ", 6u))
    }

    @Test fun exportsBothDraftsAndTheQuarantinedBytesIndependently() = run {
        val drafts = listOf(Draft("$root/A.md", "old", "first é", Input.NOTE),
            Draft("$root/B.md", "", "second 🌿", Input.NOTE))
        val damaged = java.io.File(context.filesDir, "mobile-recovery/drafts/" + digest(tree.toString().toByteArray()) + ".creating")
        main { vault.home() }
        await { !vault.busy && vault.activeTree == null }
        val bytes = byteArrayOf(0, -1, 123, 32)
        check(damaged.createNewFile())
        damaged.writeBytes(bytes)
        main { vault.open(tree) }
        await { !vault.busy && vault.recoveryCopies.any { it.originalPath.startsWith(damaged.name + ".") } }
        val copy = vault.recoveryCopies.single { it.originalPath.startsWith(damaged.name + ".") }
        val backup = java.io.File(copy.backupPath)
        try {
            drafts.forEachIndexed { index, draft -> DraftFile(context, tree, index == 1).write(draft) }
            main { vault.error = null; vault.remove(vault.recents.first()) }
            await { !vault.busy && vault.removing != null }
            for (i in 0..2) {
                val path = "$root/Export$i.txt"
                folder.create(path, false, byteArrayOf())
                val target = folder.uri(path)
                main { vault.export(target, copy.takeIf { i == 2 }, drafts.getOrNull(i)) }
                await { !vault.busy }
                assertNull(vault.error)
                assertArrayEquals(drafts.getOrNull(i)?.value?.toByteArray() ?: bytes, folder.read(path))
            }
            drafts.forEachIndexed { i, draft -> assertEquals(draft, DraftFile(context, tree, i == 1).read()) }
            assertArrayEquals(bytes, backup.readBytes())
        } finally { if (backup.readBytes().contentEquals(bytes)) backup.delete() }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun keyboardStaysInTheBodyAcrossThreeNameCollisions() {
        var count = 0
        val name = text(TextKey.NEW_NOTE)
        fun path(n: Int) = "$root/$name" + (if (n == 1) "" else " $n") + ".md"
        val blocked = List(3) { java.util.concurrent.CountDownLatch(1) }
        val release = List(3) { java.util.concurrent.CountDownLatch(1) }
        run(step = {
            if (it == "before-create" && count < 3) {
                val index = count++
                folder.create(path(count), false, "outside $count".toByteArray())
                blocked[index].countDown()
                check(release[index].await(10, java.util.concurrent.TimeUnit.SECONDS))
            }
        }) {
            val fonts = Fonts(context)
            lateinit var connection: InputConnection
            compose.setContent {
                InterceptPlatformTextInput({ request, _ ->
                    connection = request.createInputConnection(EditorInfo())
                    awaitCancellation()
                }) {
                    CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
                }
            }
            main { vault.create(TextKey.NEW_NOTE, name, root) }
            await { !vault.busy && vault.naming }
            compose.onNodeWithContentDescription(text(TextKey.TITLE)).assertIsFocused()
            try {
                main { connection.commitText("\n", 1) }
                for ((i, part) in listOf("red", " apple", " tree").withIndex()) {
                    assertTrue(blocked[i].await(10, java.util.concurrent.TimeUnit.SECONDS))
                    main { assertFalse(vault.naming); assertTrue(connection.commitText(part, 1)) }
                    release[i].countDown()
                }
                await { !vault.creating }
                compose.onNode(hasSetTextAction()).assertIsFocused().assertTextEquals("red apple tree")
                main { vault.finishEditing() }
                await { !vault.busy && !vault.editing }
                folder.list()
                for (i in 1..3) assertArrayEquals("outside $i".toByteArray(), folder.read(path(i)))
                assertArrayEquals("red apple tree".toByteArray(), folder.read(path(4)))
            } finally { release.forEach { it.countDown() } }
        }
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun undoThroughCompositionAndBoldAfterLengthChangingCorrection() = run(mapOf("History.md" to "A paragraph")) {
        val fonts = Fonts(context)
        lateinit var input: InputConnection
        lateinit var connect: () -> InputConnection
        compose.setContent {
            InterceptPlatformTextInput({ request, _ ->
                connect = { request.createInputConnection(EditorInfo()) }
                input = connect()
                awaitCancellation()
            }) {
                CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
            }
        }
        select("History.md")
        main { vault.beginEditing(0) }
        await { vault.editor != null && !vault.busy }
        compose.onNode(hasSetTextAction()).assertIsFocused()
        fun expect(value: String) {
            compose.onNode(hasSetTextAction()).assertTextEquals(value)
            assertEquals(value, vault.draft?.value)
        }
        fun tap(key: TextKey) = compose.onNodeWithContentDescription(text(key)).performClick()
        main {
            input.setSelection(0, 11)
            input.commitText("", 1)
        }
        expect("")
        main { input.setComposingText("cest", 1) }
        expect("cest")
        main { assertNotNull(vault.editor?.field?.composition) }
        tap(TextKey.UNDO)
        expect("")
        tap(TextKey.UNDO)
        expect("A paragraph")
        tap(TextKey.REDO)
        expect("")
        main {
            input = connect()
            input.setComposingText("cest", 1)
            input.beginBatchEdit()
            input.commitText("c'est", 1)
        }
        tap(TextKey.BOLD)
        await { vault.editor?.field?.text.toString().contains("**") }
        expect("c'est****")
        assertEquals(TextRange(7), vault.editor?.field?.selection)
        tap(TextKey.UNDO)
        expect("c'est")
        tap(TextKey.UNDO)
        expect("cest")
        tap(TextKey.UNDO)
        expect("")
        tap(TextKey.UNDO)
        expect("A paragraph")
        tap(TextKey.SAVE)
        await { !vault.busy && !vault.editing }
        assertArrayEquals("A paragraph".toByteArray(), folder.read("$root/History.md"))
    }

    @Test fun nonUtf8TextIsLinkedAndPreservedByteForByte() = run {
        val bytes = byteArrayOf(99, 97, 102, 0xe9.toByte())
        val path = "$root/Latin.txt"
        folder.create(path, false, bytes)
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_STREAM, folder.uri(path))
        val incoming = SharedContent.read(context, send)
        try {
            ShareJournal(context).save(Share(incoming, tree, root, "Coffee"))
            val files = folder.list().filter { it.path.startsWith("$root/") }
            assertEquals(3, files.size)
            val attached = files.single { it.path.endsWith(".txt") && it.path != path }
            assertArrayEquals(bytes, folder.read(attached.path))
            assertTrue(String(folder.read("$root/Coffee.md")).contains(sharedAttachmentMarkdown(attached.path.substringAfterLast('/'))))
        } finally { incoming.release() }
    }

    @Test fun repeatedFileContentsAreImportedOnlyOnce() = run {
        for (extension in listOf("txt", "md", "markdown", "todotxt")) {
            val source = "Read café\r\nCheck the map 🗺"
            val path = "$root/Original.$extension"
            folder.create(path, false, source.toByteArray())
            val intent = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, folder.uri(path))
                .putExtra(Intent.EXTRA_TEXT, source)
            val incoming = SharedContent.read(context, intent)
            try {
                assertNull(incoming.caption)
                assertTrue(incoming.plain)
                val title = "Copied-$extension"
                val before = folder.list().size
                ShareJournal(context).save(Share(incoming, tree, root, title))
                val after = folder.list()
                assertEquals(before + 1, after.size)
                val copy = after.single { it.path.startsWith("$root/$title.") }
                assertEquals(if (extension == "todotxt") "todotxt" else "md", copy.path.substringAfterLast('.'))
                assertEquals(1, String(folder.read(copy.path)).split(source).size - 1)
            } finally { incoming.release() }
        }
    }

    @Test fun distinctDocumentCaptionExplainsTheRefusal() = run(mapOf("Text.md" to "body")) {
        val send = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "body ")
            .putExtra(Intent.EXTRA_STREAM, folder.uri("$root/Text.md"))
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { ShareSheet(send) {} } }
        }
        await { compose.onAllNodesWithText(text(TextKey.UNSUPPORTED)).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(hasText(text(TextKey.SAVE)) and hasClickAction()).assertIsNotEnabled()
        assertArrayEquals("body".toByteArray(), folder.read("$root/Text.md"))
    }

    @Test fun failedStagingLeavesNoPrivateCopyOnCancel() = run {
        val id = UUID.randomUUID().toString()
        val dir = java.io.File(context.noBackupFilesDir, "incoming/$id")
        val missing = java.io.File(context.cacheDir, "received-$id.part")
        val incoming = SharedContent("Photo.jpg", "Photo", missing, false)
        val journal = ShareJournal(context, id)
        try {
            assertThrows(IOException::class.java) { journal.save(Share(incoming, tree, root, "Photo")) }
            assertFalse(journal.pending)
            assertFalse(dir.exists())
        } finally { dir.deleteRecursively() }
    }

    @Test fun staleWindowCannotPublishTheSameConfirmedShareTwice() = run {
        val id = UUID.randomUUID().toString()
        val first = ShareJournal(context, id)
        val request = Share(SharedContent("One copy", "Once", null, true), tree, root, "Once")
        try {
            assertThrows(IOException::class.java) {
                first.save(request) { if (it == "share-confirmed") throw IOException() }
            }
            val second = ShareJournal(context, id)
            val stale = second.read()
            first.save(first.read())
            second.save(stale)
            assertFalse(second.pending)
            assertEquals(listOf("$root/Once.md"), folder.list().map { it.path }.filter { it.startsWith("$root/") })
            assertTrue(String(folder.read("$root/Once.md")).endsWith("One copy"))
        } finally { first.clear() }
    }

    @Test fun laterReachesTheNextFailedShareWithoutDeletingTheFirst() = failedShare { first ->
        val second = ShareJournal(context, UUID.randomUUID().toString())
        try {
            val request = Share(SharedContent("Second body", "Second", null, true), tree, root, "Second")
            assertThrows(IOException::class.java) {
                second.save(request) { if (it == "share-confirmed") throw IOException() }
            }
            compose.setContent { DatalithApp(context.lifecycle) }
            await { compose.onAllNodesWithText("Old content").fetchSemanticsNodes().isNotEmpty() }
            click(TextKey.LATER)
            await { compose.onAllNodesWithText("Second body").fetchSemanticsNodes().isNotEmpty() }
            await { compose.onAllNodes(hasText(text(TextKey.SAVE)) and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
            click(TextKey.SAVE)
            await { !second.pending }
            folder.list()
            assertTrue(String(folder.read("$root/Second.md")).endsWith("Second body"))
            assertEquals("Old content", first.read().content.preview)
        } finally { second.clear() }
    }

    @Test fun changingToAWritableDestinationClearsThePreviousWarning() = run {
        val prefs = context.getSharedPreferences("vaults", android.content.Context.MODE_PRIVATE)
        val invalid = "content://com.android.externalstorage.documents/tree/primary%3AMissing-$root"
        val recent = vault.recents.first { it.tree == tree }
        val choices = org.json.JSONArray().put(org.json.JSONArray().put(invalid).put("Missing"))
            .put(org.json.JSONArray().put(tree.toString()).put(recent.name))
        prefs.edit().putString("trees", choices.toString()).apply()
        context.getSharedPreferences("share", android.content.Context.MODE_PRIVATE).edit().putString("tree", invalid).apply()
        val fonts = Fonts(context)
        var closed by mutableStateOf(false)
        val send = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "Directions")
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { if (!closed) ShareSheet(send) { closed = true } } }
        }
        val warning = text(TextKey.SHARE_NEEDS_VAULT)
        await { compose.onAllNodesWithText(warning).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(hasText(text(TextKey.SAVE)) and hasClickAction()).assertIsNotEnabled()
        click(TextKey.VAULT)
        compose.onNodeWithText(recent.name).performClick()
        await { compose.onAllNodes(hasText(text(TextKey.SAVE)) and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(warning).assertDoesNotExist()
        click(TextKey.FOLDER)
        compose.onNodeWithText(root).performClick()
        compose.onNodeWithText(warning).assertDoesNotExist()
        click(TextKey.SAVE)
        await { closed }
        folder.list()
        assertTrue(String(folder.read("$root/Directions.md")).endsWith("Directions"))
    }

    @OptIn(androidx.compose.ui.ExperimentalComposeUiApi::class)
    @Test fun writingCommandsSettleCompositionAndRejectLateCommits() = run(
        listOf("Heading", "Bold", "Task", "Panel", "History", "Kanji").associate { "$it.md" to "" }
    ) {
        val fonts = Fonts(context)
        lateinit var connect: () -> InputConnection
        lateinit var input: InputConnection
        compose.setContent {
            InterceptPlatformTextInput({ request, _ ->
                connect = { request.createInputConnection(EditorInfo()) }
                input = connect()
                awaitCancellation()
            }) {
                CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
            }
        }
        fun tap(key: TextKey) = compose.onNodeWithContentDescription(text(key)).performClick()
        fun expect(value: String) {
            await { vault.editor?.field?.text.toString() == value && vault.draft?.value == value }
            compose.onNode(hasSetTextAction()).assertIsFocused().assertTextEquals(value)
        }
        fun command(key: TextKey, word: String, result: String) {
            val retired = input
            main { assertNotNull(vault.editor?.field?.composition) }
            tap(key)
            expect(result)
            main {
                assertNull(vault.editor?.field?.composition)
                input = connect()
                retired.commitText(word, 1)
            }
            expect(result)
        }
        for ((name, key, result) in listOf(
            Triple("Heading", TextKey.HEADING, "# lake"),
            Triple("Bold", TextKey.BOLD, "lake****"),
            Triple("Task", TextKey.ADD_TASK, "- [ ] lake"),
            Triple("Panel", TextKey.FORMAT, "lake"),
            Triple("History", TextKey.HEADING, "# lake"),
            Triple("Kanji", TextKey.HEADING, "# 湖")
        )) {
            select("$name.md")
            main { vault.beginEditing(0) }
            await { vault.editor != null && !vault.busy }
            compose.onNode(hasSetTextAction()).assertIsFocused()
            val word = if (name == "Kanji") "湖" else "lake"
            main { assertTrue(input.setComposingText(word, 1)) }
            expect(word)
            command(key, word, result)
            var formatted = result
            if (name == "Panel") {
                tap(TextKey.QUOTE)
                formatted = "> lake"
                expect(formatted)
                tap(TextKey.SHOW_KEYBOARD)
            }
            if (name == "History") {
                main { assertTrue(input.setComposingRegion(2, 6)) }
                command(TextKey.UNDO, word, word)
                main { assertTrue(input.setComposingRegion(0, 4)) }
                command(TextKey.REDO, word, result)
            }
            val caret = if (name == "Bold") 6 else formatted.length
            main {
                assertEquals(TextRange(caret), vault.editor?.field?.selection)
                assertTrue(input.commitText("s", 1))
            }
            val saved = formatted.substring(0, caret) + "s" + formatted.substring(caret)
            expect(saved)
            tap(TextKey.SAVE)
            await { !vault.busy && !vault.editing }
            folder.list()
            assertArrayEquals(saved.toByteArray(), folder.read("$root/$name.md"))
        }
    }

    @Test fun previewImageDoesNotReplaceTheSharedUrl() = run(mapOf("Preview.png" to "preview")) {
        val link = "https://example.org/hike"
        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, link)
        send.clipData = android.content.ClipData.newRawUri("preview", folder.uri("$root/Preview.png"))
        val content = SharedContent.read(context, send)
        try {
            assertEquals(link, content.preview)
            assertNull(content.file)
            ShareJournal(context).save(Share(content, tree, root, "Trip"))
            assertEquals(2, folder.list().count { it.path.startsWith("$root/") })
            assertTrue(String(folder.read("$root/Trip.md")).endsWith(link))
        } finally { content.release() }
    }

    @Test fun realAttachmentKeepsCaptionAcrossInterruption() = run(mapOf("Bridge.png" to "image")) {
        val caption = "A wooden bridge by the lake"
        val send = Intent(Intent.ACTION_SEND).setType("image/png")
            .putExtra(Intent.EXTRA_TEXT, caption).putExtra(Intent.EXTRA_STREAM, folder.uri("$root/Bridge.png"))
        val content = SharedContent.read(context, send)
        val journal = ShareJournal(context)
        try {
            assertThrows(IOException::class.java) {
                journal.save(Share(content, tree, root, "Walk")) { if (it == "share-attached") throw IOException() }
            }
            journal.save(journal.read())
            val files = folder.list().filter { it.path.startsWith("$root/") }
            assertEquals(3, files.size)
            val note = String(folder.read("$root/Walk.md"))
            assertEquals(1, note.split(caption).size - 1)
            assertTrue(note.contains(sharedAttachmentMarkdown("Bridge 1.png")))
            assertEquals("image", String(folder.read("$root/Bridge 1.png")))
        } finally {
            content.release()
            if (journal.pending && journal.read().folder == root) journal.clear()
        }
    }

    @Test fun repeatedAttachmentLabelsDoNotBecomeCaptions() = run(mapOf("River.png" to "image")) {
        for (extra in listOf("River.png", "Day trip")) {
            val send = Intent(Intent.ACTION_SEND).setType("image/png")
                .putExtra(Intent.EXTRA_SUBJECT, "Day trip").putExtra(Intent.EXTRA_TEXT, extra)
                .putExtra(Intent.EXTRA_STREAM, folder.uri("$root/River.png"))
            val content = SharedContent.read(context, send)
            try {
                assertNull(content.caption)
                assertEquals("Day trip", content.suggestion)
                assertEquals("River.png", content.preview)
            } finally { content.release() }
        }
    }

    @Test fun documentAndCaptionAreRefusedInsteadOfLosingEither() = run {
        for (name in listOf("Trip.md", "Path.markdown", "Gear.todotxt")) {
            folder.create("$root/$name", false, "original".toByteArray())
            val send = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "Keep this too")
                .putExtra(Intent.EXTRA_STREAM, folder.uri("$root/$name"))
            assertThrows(IllegalArgumentException::class.java) { SharedContent.read(context, send).release() }
            assertEquals("original", String(folder.read("$root/$name")))
        }
    }

    private fun failedShare(test: (ShareJournal) -> Unit) = run {
        val journal = ShareJournal(context)
        val lost = "$root/Removed"
        assertFalse(journal.pending)
        folder.create(lost, true, byteArrayOf())
        try {
            val share = Share(SharedContent("Old content", "Old", null, true), tree, lost, "Old")
            assertThrows(IOException::class.java) {
                journal.save(share) { if (it == "share-confirmed") throw IOException("offline") }
            }
            folder.delete(lost, null)
            test(journal)
        } finally {
            if (journal.pending && journal.read().folder == lost) journal.clear()
        }
    }

    @Test fun failedShareCanBePostponedWithoutDiscarding() = failedShare { journal ->
        val fonts = Fonts(context)
        var closed by mutableStateOf(false)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { if (!closed) ShareSheet(null) { closed = true } }
            }
        }
        await { compose.onAllNodesWithText("Old content").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Later").performClick()
        await { closed }
        assertEquals("Old content", journal.read().content.preview)
        main { closed = false }
        await { compose.onAllNodesWithText("Old content").fetchSemanticsNodes().isNotEmpty() }
        InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
        await { closed }
        assertEquals("Old content", journal.read().content.preview)
    }

    @Test fun newShareOpensAndSavesWhileAnotherIsPending() = failedShare { journal ->
        val fonts = Fonts(context)
        val send = Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, "New content").putExtra(Intent.EXTRA_SUBJECT, "Mountain")
        var closed by mutableStateOf(false)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { if (!closed) ShareSheet(send) { closed = true } }
            }
        }
        await { compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().any {
            it.config[androidx.compose.ui.semantics.SemanticsProperties.EditableText].text.isNotEmpty()
        } }
        compose.onNodeWithText("New content").assertExists()
        compose.onNodeWithText("Old content").assertDoesNotExist()
        val title = "Other-" + UUID.randomUUID()
        compose.onNode(hasSetTextAction()).performTextReplacement(title)
        val save = hasText(text(TextKey.SAVE)) and hasClickAction() and isEnabled()
        await { compose.onAllNodes(save).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(save).performClick()
        await { closed }
        val path = folder.list().single { it.path.substringAfterLast('/') == "$title.md" }.path
        val bytes = folder.read(path)
        assertTrue(String(bytes).endsWith("New content"))
        folder.delete(path, bytes)
        assertEquals("Old content", journal.read().content.preview)
    }

    @Test fun resumedCreationPublishesOnDoneAfterCrossVaultLink() = run(mapOf("Other.md" to "Other")) {
        val request = LinkRequest(vault.recents.first(), "$root/Other.md")
        val pending = Draft("$root/New.md", "", "Work", Input.NOTE)
        DraftFile(context, tree, true).write(pending)
        main { vault.documentation() }
        await { !vault.busy && vault.readOnly }
        main { vault.openLink(request) }
        await { !vault.busy && vault.editingCreation }
        assertFalse(folder.list().any { it.path == pending.path })
        main { vault.error = null; vault.changeInput("Work continued"); vault.finishEditing() }
        await { !vault.busy && !vault.creating }
        folder.list()
        assertEquals("Work continued", String(folder.read(pending.path)))
        assertFalse(DraftFile.pending(context, tree))
        main { vault.create(TextKey.NEW_NOTE, "Another", root) }
        await { vault.naming }
    }

    @Test fun occupiedDefaultTitleNeverRedirectsBodyTyping() {
        var once = true
        val name = text(TextKey.NEW_NOTE)
        run(step = {
            if (it == "before-create" && once) {
                once = false
                folder.create("$root/$name.md", false, "outside".toByteArray())
            }
        }) {
            main { vault.create(TextKey.NEW_NOTE, name, root) }
            await { !vault.busy && vault.naming }
            val editor = vault.editor
            main { vault.enterTitle(); vault.changeInput("red") }
            await { !vault.creating || vault.naming || vault.error != null }
            assertFalse(vault.naming)
            assertSame(editor, vault.editor)
            assertNotNull(editor?.titleWarning?.value)
            main { vault.changeInput("red apple"); vault.finishEditing() }
            await { !vault.busy && !vault.creating }
            folder.list()
            assertEquals("outside", String(folder.read("$root/$name.md")))
            assertEquals("red apple", String(folder.read("$root/$name 2.md")))
        }
    }

    @Test fun renameWaitsForPublicationAndLeavesOneNote() {
        val release = java.util.concurrent.CountDownLatch(1)
        val started = java.util.concurrent.CountDownLatch(1)
        run(step = {
            if (it == "before-create") {
                started.countDown()
                check(release.await(15, java.util.concurrent.TimeUnit.SECONDS))
            }
        }) {
            try {
                main { vault.create(TextKey.NEW_NOTE, "Old", root) }
                await { !vault.busy && vault.naming }
                main { vault.enterTitle(); vault.changeInput("Exact body"); vault.finishEditing() }
                assertTrue(started.await(5, java.util.concurrent.TimeUnit.SECONDS))
                await { !vault.busy && !vault.editing }
                main { vault.relocate(requireNotNull(vault.current), "Renamed") }
                compose.waitForIdle()
            } finally { release.countDown() }
            await { !vault.busy && !vault.creating }
            assertNull(vault.error)
            assertEquals(listOf("$root/Renamed.md"), folder.list().map { it.path }.filter { it.startsWith("$root/") })
            assertEquals("Exact body", String(folder.read("$root/Renamed.md")))
        }
    }

    @Test fun bothDraftsAreOfferedBeforeRemoval() = run {
        val recent = vault.recents.first()
        val normal = Draft("$root/First.md", "", "First text", Input.NOTE)
        val creation = Draft("$root/Second.md", "", "Second text", Input.NOTE)
        DraftFile(context, tree).write(normal)
        DraftFile(context, tree, true).write(creation)
        main { vault.remove(recent) }
        await { !vault.busy && vault.removing == recent }
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Recovery(vault) } }
        }
        await { compose.onAllNodesWithText(normal.path).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(creation.path).assertExists()
        compose.onAllNodesWithText(text(TextKey.EXPORT_DRAFT)).assertCountEquals(2)
        assertEquals(normal, DraftFile(context, tree).read())
        assertEquals(creation, DraftFile(context, tree, true).read())
    }

    @Test fun damagedCreationIsKeptForExportAndVaultOpens() = run {
        main { vault.home() }
        await { !vault.busy && vault.activeTree == null }
        val rootDir = java.io.File(context.filesDir, "mobile-recovery")
        val broken = java.io.File(rootDir, "drafts/" + digest(tree.toString().toByteArray()) + ".creating")
        val bytes = "{broken-$root".toByteArray()
        val conflicts = java.io.File(rootDir, "conflicts")
        check(broken.createNewFile())
        broken.writeBytes(bytes)
        try {
            main { vault.open(tree) }
            await { !vault.busy }
            assertEquals(tree, vault.activeTree)
            assertEquals(text(TextKey.DAMAGED_DRAFT), vault.error)
            await { vault.recoveryCopies.any { it.originalPath.startsWith(broken.name + ".") } }
            val copy = vault.recoveryCopies.single { it.originalPath.startsWith(broken.name + ".") }
            assertArrayEquals(bytes, java.io.File(copy.backupPath).readBytes())
            assertFalse(broken.exists())
        } finally {
            (listOf(broken) + conflicts.listFiles().orEmpty().filter { it.name.startsWith(broken.name + ".") }).forEach {
                if (it.exists() && it.readBytes().contentEquals(bytes)) it.delete()
            }
        }
    }

    @Test fun unchangedTaskReloadsWhileRealEditsStayProtected() = run(mapOf("List.todotxt" to "Call tel:0612")) {
        select("List.todotxt")
        main { vault.beginTask(0u) }
        assertEquals("Call tel:0612", vault.taskText)
        main { vault.pause() }
        val path = "$root/List.todotxt"
        folder.write(path, "Call tel:0612".toByteArray(), "Outside".toByteArray())
        main { vault.resume() }
        await { !vault.busy }
        assertFalse(vault.conflict)
        assertFalse(vault.composing)
        assertEquals("Outside", vault.source)
        main { vault.beginTask(0u); vault.changeInput("Mine") }
        folder.write(path, "Outside".toByteArray(), "Changed again".toByteArray())
        main { vault.resume() }
        await { !vault.busy }
        assertTrue(vault.conflict)
        assertEquals("Mine", vault.taskText)
    }

    @Test fun cleanupRetriesAfterTransientFailure() = run(mapOf("List.todotxt" to "Old")) {
        var fail = true
        val provider = Folder(context, tree) {
            if (it == "replay-restored" && fail) {
                fail = false
                throw IOException(it)
            }
        }
        provider.list()
        provider.write("$root/List.todotxt", "Old".toByteArray(), "New".toByteArray())
        assertFalse(fail)
        val uri = android.provider.DocumentsContract.buildChildDocumentsUriUsingTree(tree,
            android.provider.DocumentsContract.getDocumentId(folder.uri(root)))
        val names = mutableListOf<String>()
        context.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)!!.use {
            while (it.moveToNext()) names.add(it.getString(0))
        }
        assertEquals(listOf("List.todotxt"), names)
        assertEquals("New", String(provider.read("$root/List.todotxt")))
    }

    @Test fun failureImmediatelyAfterCreationKeepsTextAndReportsStorage() {
        var fail = true
        run(step = {
            if (it == "note-created" && fail) {
                fail = false
                throw IOException(it)
            }
        }) {
            main { vault.create(TextKey.NEW_NOTE, "Morning", root) }
            await { !vault.busy && vault.naming }
            main { vault.enterTitle(); vault.changeInput("first line") }
            await { vault.conflict || vault.editor?.titleWarning?.value != null }
            assertFalse(vault.conflict)
            assertTrue(vault.editor?.titleWarning?.value.orEmpty().contains(text(TextKey.SAVE_FAILED)))
            main { vault.changeInput("first line continued"); vault.finishEditing() }
            await { !vault.busy && (!vault.creating || vault.creationError != null || vault.conflict) }
            assertNull(vault.creationError)
            folder.list()
            assertEquals("first line continued", String(folder.read("$root/Morning.md")))
        }
    }

    @Test fun emptyPersonalDocumentAndReadOnlyGuide() = run {
        main { vault.showFiles = false; vault.current = null }
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) { MaterialExpressiveTheme { Document(vault) } }
        }
        compose.onNodeWithText(text(TextKey.START_WRITING)).assertIsDisplayed()
        main { vault.documentation() }
        await { !vault.busy && vault.current?.path == "Welcome.md" }
        val welcome = vault.source
        val paths = Regex("\\[\\[([^]|]+)").findAll(welcome).map { it.groupValues[1] }.toList()
        assertTrue(paths.size >= 9)
        for (target in paths) {
            main { vault.follow(target) }
            await { !vault.busy }
            assertNull(target, vault.error)
            assertNotEquals("Welcome.md", vault.current?.path)
            assertTrue(vault.readOnly)
            main { vault.beginEditing(0) }
            assertFalse(vault.composing)
            main { vault.previous() }
            await { !vault.busy && vault.current?.path == "Welcome.md" }
        }
    }

    @Test fun linksAreReadOnlyNavigationAndPreserveEditing() = run(mapOf("One & two.md" to "First", "Next.md" to "Next")) {
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { androidx.compose.foundation.layout.Box { LinkRequests(vault, links) } }
            }
        }
        select("One & two.md")
        val url = requireNotNull(vault.link(requireNotNull(vault.current)))
        fun receive(url: String) = main { assertTrue(links.tryEmit(url)) }
        receive("datalith://launch")
        receive("datalith://open?vault=unknown&path=Next.md")
        await { vault.error == text(TextKey.UNKNOWN_VAULT) }
        main { vault.error = null }
        receive(url.substringBefore("&path=") + "&path=..%2FOutside.md")
        await { vault.error == text(TextKey.INVALID_DATALITH_LINK) }
        main { vault.error = null }
        select("Next.md")
        main { vault.beginEditing(0) }
        await { vault.editor != null && !vault.busy }
        main { vault.changeInput("In progress"); vault.expanded.clear() }
        receive(url)
        click(TextKey.CANCEL)
        assertTrue(vault.editing)
        receive(url)
        click(TextKey.OPEN_LINK)
        await { !vault.busy && vault.current?.title == "One & two" }
        assertTrue(root in vault.expanded)
        assertFalse(vault.editing)
        assertEquals("In progress", String(folder.read("$root/Next.md")))
        main { vault.expanded.clear(); vault.searching = true; vault.openResult(vault.entries.first { it.path == "$root/Next.md" }, null, true) }
        await { !vault.busy }
        assertTrue(root in vault.expanded)
    }

    @Test fun taskDraftWinsOverLinkShareAndPlus() = run(mapOf("List.todotxt" to "Earlier")) {
        select("List.todotxt")
        val pending = Draft("$root/List.todotxt", "Earlier", "Unpublished task", Input.ADD)
        val file = DraftFile(context, tree)
        file.write(pending)
        val request = LinkRequest(vault.recents.first(), pending.path)
        main { vault.beginTask() }
        assertEquals(text(TextKey.FINISH_EDITING_FIRST), vault.error)
        assertEquals(pending, file.read())
        main { vault.error = null; vault.openLink(request) }
        await { !vault.busy }
        assertEquals(pending, vault.draft)
        main { vault.beginTask() }
        assertEquals(pending, vault.draft)
        val journal = ShareJournal(context)
        val share = Share(SharedContent("A text", "List", null, true), tree, root, "List")
        assertThrows(UnfinishedDraft::class.java) { journal.save(share) }
        assertFalse(journal.pending)
        assertEquals(pending, file.read())
        assertEquals("Earlier", String(folder.read(pending.path)))
        assertFalse(folder.list().any { it.path == "$root/List.md" })
    }

    @Test fun crossVaultLinkRestoresNoteBeforeNavigationAndShare() = run(mapOf("Old.md" to "Original", "Other.md" to "Other")) {
        val request = LinkRequest(vault.recents.first(), "$root/Other.md")
        main { vault.documentation() }
        await { !vault.busy && vault.readOnly }
        val pending = Draft("$root/Old.md", "Original", "Keep this text", Input.NOTE)
        val file = DraftFile(context, tree)
        file.write(pending)
        main { vault.openLink(request) }
        await { !vault.busy }
        assertEquals(pending.path, vault.current?.path)
        assertEquals(pending.value, vault.editor?.field?.text.toString())
        assertEquals(pending, file.read())
        assertEquals("Original", String(folder.read(pending.path)))
        assertThrows(UnfinishedDraft::class.java) { context.shareFolder(tree) }
    }

    @Test fun pendingCreationIsNotPublishedOrReplacedByALink() = run(mapOf("Other.md" to "Other")) {
        val pending = Draft("$root/New.md", "", "Work in progress", Input.NOTE)
        val file = DraftFile(context, tree, true)
        file.write(pending)
        main { vault.create(TextKey.NEW_NOTE, "Morning", root) }
        await { !vault.busy }
        assertEquals(pending, file.read())
        main { vault.error = null; vault.openLink(LinkRequest(vault.recents.first(), "$root/Other.md")) }
        await { !vault.busy }
        assertEquals(pending, vault.draft)
        assertEquals(pending, file.read())
        assertFalse(folder.list().any { it.path == pending.path })
        assertThrows(UnfinishedDraft::class.java) { context.shareFolder(tree) }
    }

    @Test fun recentLimitAndConfirmedCloseKeepUnpublishedWork() = run {
        val active = vault.recents.single { it.tree == tree }
        val others = (1..11).map { Recent("content://example.org/tree/$it".toUri(), "Folder $it") }
        val fonts = Fonts(context)
        main { vault.recents = listOf(active) + others }
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { androidx.compose.foundation.layout.Column { VaultChoices(vault, {}, true) } }
            }
        }
        compose.onNodeWithText("Folder 9").assertExists()
        compose.onNodeWithText("Folder 10").assertDoesNotExist()
        val close = compose.onNodeWithContentDescription(text(TextKey.CLOSE_AND_REMOVE))
        close.performClick()
        click(TextKey.CANCEL)
        assertEquals(tree, vault.activeTree)
        val pending = Draft("$root/Unpublished.md", "", "still here", Input.NOTE)
        DraftFile(context, tree, true).write(pending)
        close.performClick()
        click(TextKey.CLOSE_AND_REMOVE)
        await { !vault.busy && vault.removing == active }
        assertNull(vault.activeTree)
        assertEquals(pending, DraftFile(context, tree, true).read())
        assertTrue(active in vault.recents)
    }

    @Test fun shareSheetWaitsForSaveAndUsesLastDestination() = run {
        val body = "Bring a spare bicycle light"
        val intent = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, body)
            .setPackage(context.packageName)
        assertEquals(ShareActivity::class.java.name, intent.resolveActivity(context.packageManager)?.className)
        val journal = ShareJournal(context)
        journal.save(Share(SharedContent(body, "Reminder", null, true), tree, root, "Reminder"))
        val fonts = Fonts(context)
        var closed by mutableStateOf(false)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { if (!closed) ShareSheet(intent) { closed = true } }
            }
        }
        val save = hasText(text(TextKey.SAVE)) and hasClickAction() and isEnabled()
        await { compose.onAllNodes(save).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText(root).assertExists()
        compose.onNode(hasSetTextAction()).performTextReplacement("Bike")
        assertFalse(folder.list().any { it.path == "$root/Bike.md" })
        compose.onNode(save).performClick()
        await { closed }
        folder.list()
        assertTrue(String(folder.read("$root/Bike.md")).endsWith(body))
        assertFalse(journal.pending)
    }

    @Test fun exclusiveStreamUsesActualNameAndReusesVerifiedAttachmentAfterFailure() = run {
        val journal = ShareJournal(context)
        val bytes = "first photo".toByteArray()
        val file = SharedContent.receive(context, null) { bytes.inputStream() }
        val content = SharedContent("Photo 12:30.png", "Camera", file, false)
        val request = Share(content, tree, root, "Camera")
        val original = "someone else".toByteArray()
        val name = safeSharedFilename(content.preview)
        var first = true
        try {
            assertThrows(IOException::class.java) {
                journal.save(request) { step ->
                    if (step == "share-proposed" && first) {
                        first = false
                        folder.create("$root/$name", false, original)
                    }
                    if (step == "share-attached") throw IOException("offline")
                }
            }
            assertFalse(first)
            assertTrue(journal.pending)
            content.release()
            journal.save(journal.read())
            val files = folder.list().map { it.path }.filter { it.startsWith("$root/") }
            assertEquals(3, files.size)
            val attached = files.single { it.endsWith(".png") && it != "$root/$name" }
            assertArrayEquals(original, folder.read("$root/$name"))
            assertArrayEquals(bytes, folder.read(attached))
            assertTrue(String(folder.read("$root/Camera.md")).contains(sharedAttachmentMarkdown(attached.substringAfterLast('/'))))
        } finally {
            content.release()
            if (journal.pending && journal.read().folder == root) journal.clear()
        }
    }

    private class RepeatedText(private var remaining: Long) : java.io.InputStream() {
        var consumed = 0L
        override fun read(): Int {
            if (remaining == 0L) return -1
            remaining--
            consumed++
            return 'a'.code
        }
        override fun read(buffer: ByteArray, offset: Int, length: Int): Int {
            if (remaining == 0L) return -1
            val n = minOf(length.toLong(), remaining).toInt()
            buffer.fill('a'.code.toByte(), offset, offset + n)
            remaining -= n
            consumed += n
            return n
        }
    }

    @Test fun sizesAreCheckedBeforeAndDuringCopy() = run {
        val limit = sharedFileLimitBytes().toLong()
        val cache = context.cacheDir
        fun copies() = cache.list().orEmpty().filter { it.startsWith("received-") }.toSet()
        val before = copies()
        assertThrows(SharedFileTooLarge::class.java) {
            SharedContent.receive(context, limit + 1) { error("must not open") }
        }
        for (size in listOf(null, 12L)) {
            val stream = RepeatedText(limit + 90_000)
            assertThrows(SharedFileTooLarge::class.java) { SharedContent.receive(context, size) { stream } }
            assertEquals(limit + 1, stream.consumed)
        }
        assertThrows(IOException::class.java) { SharedContent.receive(context, 50L) { RepeatedText(10) } }
        assertEquals(before, copies())
        assertFalse(ShareJournal(context).pending)
        assertFalse(folder.list().any { it.path.startsWith("$root/") })
    }

    @Test fun largeBinaryPublishesExactlyOneAttachmentAndOneNote() = run {
        val n = sharedFileLimitBytes().toLong()
        val source = SharedContent.receive(context, n) { RepeatedText(n) }
        val expected = source.inputStream().use(::digest)
        val journal = ShareJournal(context)
        try {
            journal.save(Share(SharedContent("Large.pdf", "Archive", source, false), tree, root, "Archive"))
            assertFalse(source.exists())
            val names = folder.list().map { it.path }.filter { it.startsWith("$root/") }
            assertEquals(setOf("$root/Large.pdf", "$root/Archive.md"), names.toSet())
            assertEquals(expected, folder.checksum("$root/Large.pdf"))
            assertTrue(String(folder.read("$root/Archive.md")).contains(sharedAttachmentMarkdown("Large.pdf")))
        } finally {
            source.delete()
            if (journal.pending && journal.read().folder == root) journal.clear()
        }
    }

    @Test fun nearlyTwentyMegabytesOfTextGoThroughTheCore() = run {
        val n = sharedFileLimitBytes().toLong() - 1
        val source = SharedContent.receive(context, n) { RepeatedText(n) }
        val expected = source.inputStream().use(::digest)
        val journal = ShareJournal(context)
        try {
            journal.save(Share(SharedContent("Source.txt", "Long", source, true), tree, root, "Long"))
            val info = folder.list().single { it.path == "$root/Long.md" }
            val prefix = requireNotNull(info.sizeBytes).toLong() - n
            assertTrue(prefix > 0)
            context.contentResolver.openInputStream(folder.uri(info.path))!!.use { input ->
                assertEquals(prefix, input.skip(prefix))
                assertEquals(expected, digest(input))
            }
        } finally {
            source.delete()
            if (journal.pending && journal.read().folder == root) journal.clear()
        }
    }

    @Test fun incomingDocumentsKeepTheirOwnPropertiesAndTaskSyntax() = run {
        val link = "https://www.example.org/walk?a=1"
        val body = SharedContent.read(context, Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, link))
        assertEquals("example.org", body.suggestion)
        val journal = ShareJournal(context)
        val markdown = "---\r\ntitle: Unchanged\r\ntags: [walk, lake]\r\n---\r\nText  "
        for ((file, destination, source) in listOf(
            Triple("Trip.md", "Hike.md", markdown),
            Triple("Trail.markdown", "Route.md", markdown),
            Triple("List.todotxt", "Gear.todotxt", "(A) Map +walk\nx 2026-01-02 Shoes\n")
        )) {
            val bytes = source.toByteArray()
            folder.create("$root/$file", false, bytes)
            val send = Intent(Intent.ACTION_SEND).setType("application/octet-stream")
                .putExtra(Intent.EXTRA_STREAM, folder.uri("$root/$file"))
            val content = SharedContent.read(context, send)
            try {
                assertTrue(content.plain)
                journal.save(Share(content, tree, root, destination.substringBeforeLast('.')))
                folder.list()
                assertArrayEquals(bytes, folder.read("$root/$destination"))
                assertArrayEquals(bytes, folder.read("$root/$file"))
            } finally {
                content.release()
                if (journal.pending && journal.read().folder == root) journal.clear()
            }
        }
        assertEquals(6, folder.list().count { it.path.startsWith("$root/") })
    }

    @Test fun shareReceivesTextFilesAndLostStreamsWithoutOverwriting() = run(mapOf("Morning.md" to "Preserve", "Pic.png" to "Original")) {
        val journal = ShareJournal(context)
        assertFalse(journal.pending)
        val link = "https://example.org/a?q=1"
        val body = SharedContent.read(context, Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_TEXT, link))
        journal.save(Share(body, tree, root, "Morning"))
        assertEquals(tree, journal.lastTree)
        assertEquals(root, journal.lastFolder)
        val raw = "one\r\ntwo\n"
        folder.create("$root/Input.txt", false, raw.toByteArray())
        val content = SharedContent.read(context, Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, folder.uri("$root/Input.txt")))
        try { journal.save(Share(content, tree, root, "Text")) } finally { content.release() }
        val picture = SharedContent.receive(context, null) { byteArrayOf(1, 2, 3).inputStream() }
        try {
            journal.save(Share(SharedContent("Pic.png", "Pic", picture, false), tree, root, "Image"))
        } finally { picture.delete() }
        val files = folder.list().map { it.path }.filter { it.startsWith("$root/") }
        assertEquals("Preserve", String(folder.read("$root/Morning.md")))
        assertEquals("Original", String(folder.read("$root/Pic.png")))
        assertTrue(String(folder.read(files.single { it.startsWith("$root/Morning ") })).contains(link))
        assertTrue(String(folder.read("$root/Text.md")).endsWith(raw))
        assertTrue(String(folder.read("$root/Image.md")).contains("!["))
        assertArrayEquals(byteArrayOf(1,2,3), folder.read(files.single { it.startsWith("$root/Pic ") }))
        assertThrows(VaultException.ReadOnly::class.java) { context.shareFolder("documentation".toUri()) }
        assertThrows(VaultException.ReadOnly::class.java) { context.shareFolder("content://missing/tree/no".toUri()) }
        val missing = folder.uri("$root/Input.txt")
        folder.delete("$root/Input.txt", raw.toByteArray())
        assertThrows(Exception::class.java) { SharedContent.read(context, Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, missing)) }
    }

    @Test fun staleSaveReportsDiscardInTheOtherWindow() = run {
        val id = UUID.randomUUID().toString()
        val journal = ShareJournal(context, id)
        try {
            val request = Share(SharedContent("Content", "Once", null, true), tree, root, "Once")
            assertThrows(IOException::class.java) {
                journal.save(request) { if (it == "share-confirmed") throw IOException() }
            }
            val fonts = Fonts(context)
            var closed by mutableStateOf(false)
            compose.setContent {
                CompositionLocalProvider(LocalFonts provides fonts) {
                    MaterialExpressiveTheme { if (!closed) ShareSheet(null, id) { closed = true } }
                }
            }
            await { compose.onAllNodes(hasText(text(TextKey.SAVE)) and isEnabled()).fetchSemanticsNodes().isNotEmpty() }
            journal.clear()
            click(TextKey.SAVE)
            val warning = text(TextKey.SHARE_UNAVAILABLE)
            await { closed || compose.onAllNodesWithText(warning).fetchSemanticsNodes().isNotEmpty() }
            assertFalse(closed)
            compose.onNodeWithText(warning).assertIsDisplayed()
            compose.onNode(hasText(text(TextKey.SAVE)) and hasClickAction()).assertIsNotEnabled()
            assertFalse(folder.list().any { it.path.startsWith("$root/") })
        } finally { journal.clear() }
    }

    @Test fun nextStartReclaimsAbandonedCopiesButKeepsLiveOnes() = run {
        val id = UUID.randomUUID().toString()
        val dir = java.io.File(context.noBackupFilesDir, "incoming/$id")
        val cache = java.io.File(context.cacheDir, "received-$id.part")
        val live = SharedContent.receive(context, null) { "active".byteInputStream() }
        try {
            dir.mkdirs()
            java.io.File(dir, "stream").writeText("abandoned")
            java.io.File(dir, "writing").writeText("partial")
            cache.writeText("interrupted")
            compose.setContent { DatalithApp(context.lifecycle) }
            await { !dir.exists() && !cache.exists() }
            assertEquals("active", live.readText())
        } finally {
            dir.deleteRecursively()
            cache.delete()
            SharedContent("Live", "Live", live, false).release()
        }
    }
}

@RunWith(Parameterized::class)
class ShareInterruptionTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("shareTree")?.toUri())
    }

    @Test fun saveOrResume() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val args = InstrumentationRegistry.getArguments()
        val name = requireNotNull(args.getString("folder"))
        val stop = args.getString("killAt")
        start(context.filesDir.path)
        val journal = ShareJournal(context)
        val folder = Folder(context, tree)
        val bytes = "photo".toByteArray()
        if (stop != null) {
            assertFalse(journal.pending)
            folder.create(name, true, byteArrayOf())
            folder.create("$name/Morning.md", false, bytes)
            val origin = java.io.File(context.cacheDir, "received-$name.part")
            origin.writeBytes(bytes)
            val share = Share(SharedContent("Trail.png", "Morning", origin, false), tree, name, "Morning")
            var n = stop.substringAfter('#', "1").toInt()
            journal.save(share) {
                if (it == stop.substringBefore('#') && --n == 0) android.os.Process.killProcess(android.os.Process.myPid())
            }
            fail("missed $stop")
        } else {
            assertTrue(journal.pending)
            val origin = java.io.File(context.cacheDir, "received-$name.part")
            if (origin.exists()) {
                assertArrayEquals(bytes, origin.readBytes())
                assertTrue(origin.delete())
            }
            val share = journal.read()
            assertEquals(name, share.folder)
            journal.save(share)
            assertFalse(journal.pending)
            val paths = folder.list().filter { it.path.startsWith("$name/") }.map { it.path }
            assertEquals(setOf("$name/Morning.md", "$name/Morning 1.md", "$name/Trail.png"), paths.toSet())
            assertArrayEquals(bytes, folder.read("$name/Morning.md"))
            assertArrayEquals(bytes, folder.read("$name/Trail.png"))
            assertTrue(String(folder.read("$name/Morning 1.md")).contains("![Trail.png]"))
            for (path in paths) folder.delete(path, folder.read(path))
            folder.delete(name, null)
        }
    }
}

@RunWith(Parameterized::class)
class PostponedShareTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("postponeTree")?.toUri())
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()

    @Test fun postponeAndResumeAfterDeath() {
        val args = InstrumentationRegistry.getArguments()
        val context = compose.activity
        val name = requireNotNull(args.getString("folder"))
        start(context.filesDir.path)
        val journal = ShareJournal(context)
        val folder = Folder(context, tree)
        val caption = "The bridge at dawn"
        if (args.getString("killAt") != null) {
            assertFalse(journal.pending)
            folder.create(name, true, byteArrayOf())
            val source = SharedContent.receive(context, null) { "photo".byteInputStream() }
            val share = Share(SharedContent("Trail.png", "Morning", source, false, caption), tree, name, "Morning")
            var installed = 0
            assertThrows(VaultException.Unavailable::class.java) {
                journal.save(share) { if (it == "copy-installed" && ++installed == 2) throw IOException() }
            }
            assertEquals(2, installed)
            assertFalse(source.exists())
        }
        assertEquals(name, journal.read().folder)
        val fonts = Fonts(context)
        var closed by mutableStateOf(false)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { if (!closed) ShareSheet(null) { closed = true } }
            }
        }
        compose.waitUntil(20_000) { compose.onAllNodesWithText(caption).fetchSemanticsNodes().isNotEmpty() }
        if (args.getString("killAt") != null) {
            compose.onNodeWithText(text(TextKey.LATER)).performClick()
            compose.waitUntil(10_000) { closed }
            assertTrue(journal.pending)
            android.os.Process.killProcess(android.os.Process.myPid())
        }
        val save = hasText(text(TextKey.SAVE)) and isEnabled() and hasClickAction()
        compose.waitUntil(20_000) { compose.onAllNodes(save).fetchSemanticsNodes().isNotEmpty() }
        compose.onNode(save).performClick()
        compose.waitUntil(20_000) { closed }
        assertFalse(journal.pending)
        val paths = folder.list().map { it.path }.filter { it.startsWith("$name/") }
        assertEquals(setOf("$name/Morning.md", "$name/Trail.png"), paths.toSet())
        assertArrayEquals("photo".toByteArray(), folder.read("$name/Trail.png"))
        val note = String(folder.read("$name/Morning.md"))
        assertEquals(1, note.split(caption).size - 1)
        assertTrue(note.contains(sharedAttachmentMarkdown("Trail.png")))
        for (path in paths) folder.delete(path, folder.read(path))
        folder.delete(name, null)
    }
}
