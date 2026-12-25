package build.mycelium.datalith

import android.net.Uri
import android.os.Process
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialExpressiveTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.io.IOException
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

@RunWith(Parameterized::class)
class LaunchTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }

    @get:Rule val compose = createAndroidComposeRule<ComponentActivity>()
    private val context get() = compose.activity
    private val scope = MainScope()
    private val arguments = InstrumentationRegistry.getArguments()
    private val root = (arguments.getString("launchFolder")?.let(UUID::fromString) ?: UUID.randomUUID()).toString()
    private val path = "$root/Last.md"
    private val body = (1..80).joinToString("\n\n") { "Line $it" } + "\n\n[[Other]]"
    private lateinit var folder: Folder
    private lateinit var vault: Vault
    private val listing = CountDownLatch(1)
    private val release = CountDownLatch(1)
    private fun main(action: () -> Unit) {
        var result: Result<Unit>? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync { result = runCatching(action) }
        requireNotNull(result).getOrThrow()
    }
    private fun await(condition: () -> Boolean) = compose.waitUntil(15_000, condition = condition)

    private fun launch(before: () -> Unit = {}, link: String? = null, incoming: Boolean = false,
        failRead: Boolean = false, save: Boolean = false, test: () -> Unit) {
        start(context.filesDir.path)
        val prefs = context.getSharedPreferences("vaults", 0)
        val saved = listOf("last", "file:$tree", "trees", "document:$tree").associateWith { prefs.getString(it, null) }
        val expanded = prefs.getStringSet("folders:$tree", null)
        folder = Folder(context, tree)
        val recovering = arguments.getString("launchPhase") == "recover"
        if (!recovering) folder.create(root, true, byteArrayOf())
        else {
            folder.list()
            check(String(folder.read(path)) == body && String(folder.read("$root/Other.md")) == "Other")
        }
        try {
            if (!recovering) {
                folder.create(path, false, (if (save) "first" else body).toByteArray())
                folder.create("$root/Other.md", false, "Other".toByteArray())
                val first = Vault(context, scope)
                try {
                    main { first.open(tree) }
                    await { !first.busy && first.indexState == IndexState.READY }
                    main { first.select(first.entries.single { it.path == path }) }
                    if (save) {
                        await { !first.busy && first.source == "first" }
                        main { first.beginEditing(0); first.changeInput(body); first.finishEditing() }
                    }
                    await { !first.busy && first.source == body }
                } finally { main { first.close() } }
                before()
            }
            vault = Vault(context, scope) { step ->
                if (failRead && step == "direct-read") throw IOException()
                if (step == "listing") {
                    listing.countDown()
                    check(release.await(30, TimeUnit.SECONDS))
                }
            }
            main { if (link == null) vault.resume(incoming) else vault.open(tree, link) }
            await { listing.count == 0L || !vault.busy }
            assertEquals("provider reached", 0L, listing.count)
            assertNull(vault.error)
            test()
        } finally {
            release.countDown()
            if (::vault.isInitialized) main { vault.close() }
            scope.cancel()
            for (creation in listOf(false, true)) {
                val draft = DraftFile(context, tree, creation)
                if (draft.read()?.path?.startsWith("$root/") == true) draft.clear()
            }
            folder.list().filter { it.path.startsWith("$root/") && !it.folder }
                .forEach { folder.delete(it.path, folder.read(it.path)) }
            if (folder.list().any { it.path == "$root/Sub" }) folder.delete("$root/Sub", null)
            folder.delete(root, null)
            prefs.edit().apply {
                saved.forEach { (key, value) -> putString(key, value) }
                putStringSet("folders:$tree", expanded)
            }.apply()
        }
    }

    private fun visible() {
        await { !vault.loadingFolder && vault.current?.path == path }
        assertEquals(body, vault.source)
        assertFalse(vault.editing)
        assertTrue(vault.entries.isEmpty())
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts) {
                MaterialExpressiveTheme { Workspace(vault) {} }
            }
        }
        await { compose.onAllNodesWithText("Line 1").fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithText("Line 1").assertIsDisplayed()
    }

    private fun finish() {
        release.countDown()
        await { !vault.busy && vault.indexState == IndexState.READY }
        assertNull(vault.error)
    }

    @Test fun scrollSurvivesListingAndLinkResolution() = launch {
        visible()
        val page = vault.page
        main { runBlocking { page.list.scrollToItem(35, 7) } }
        finish()
        compose.waitForIdle()
        assertSame(page, vault.page)
        assertEquals(35, page.list.firstVisibleItemIndex)
        assertEquals(7, page.list.firstVisibleItemScrollOffset)
        assertFalse(vault.hasHistory)
        assertTrue(vault.entries.any { it.path == "$root/Other.md" })
        val index = requireNotNull(vault.catalog)
        assertTrue(index.search("Other").any { it.item.path == "$root/Other.md" })
        assertTrue(index.reader(path, body).blocks.any { block ->
            (block.content as? BlockContent.Paragraph)?.spans?.any {
                it.link == Destination.Local("$root/Other.md")
            } == true
        })
        assertEquals(path, vault.current?.path)
        assertEquals(body, vault.source)
    }

    @Test fun saveUpdatesTheReplacedDocumentsIdentity() = launch(save = true) {
        visible()
        finish()
        assertEquals(body, String(folder.read(path)))
    }

    @Test fun tapWaitsForListing() = launch {
        visible()
        compose.onNodeWithText("Line 1").performTouchInput { click() }
        compose.mainClock.advanceTimeBy(600)
        compose.waitForIdle()
        assertFalse(vault.editing)
        assertFalse(DraftFile.pending(context, tree))
        assertEquals(body, String(folder.read(path)))
        finish()
        assertTrue(vault.editing)
        assertTrue(requireNotNull(vault.editor).field.selection.start in 0..6)
    }

    @Test fun changeDuringListingDropsQueuedEdit() = launch {
        visible()
        main { vault.beginEditing(4); vault.save("Must wait") }
        assertFalse(DraftFile.pending(context, tree))
        assertEquals(body, String(folder.read(path)))
        folder.write(path, body.toByteArray(), "Outside".toByteArray())
        finish()
        assertFalse(vault.editing)
        assertEquals("Outside", vault.source)
        assertEquals("Outside", String(folder.read(path)))
    }

    @Test fun replacementDuringListingCannotInheritTap() = launch {
        visible()
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
        folder.rename(path, "$root/Moved.md")
        folder.create(path, false, body.toByteArray())
        finish()
        assertFalse(vault.editing)
        assertFalse(DraftFile.pending(context, tree))
        assertEquals(body, String(folder.read(path)))
    }

    private fun fallback(change: () -> Unit, expected: String?) = launch(change) {
        assertNull(vault.current)
        finish()
        assertEquals(if (expected == null) null else path, vault.current?.path)
        assertEquals(expected.orEmpty(), vault.source)
    }

    @Test fun renamed() = fallback({ folder.rename(path, "$root/New.md") }, null)
    @Test fun moved() = fallback({
        folder.create("$root/Sub", true, byteArrayOf())
        folder.rename(path, "$root/Sub/Last.md")
    }, null)
    @Test fun deleted() = fallback({ folder.delete(path, body.toByteArray()) }, null)
    @Test fun replacedWithIdenticalBytes() = fallback({
        folder.rename(path, "$root/Old.md")
        folder.create(path, false, body.toByteArray())
    }, body)
    @Test fun editedOutside() = fallback({
        requireNotNull(context.contentResolver.openOutputStream(folder.uri(path), "wt")).use {
            it.write(body.replace("Line 2", "Line X").toByteArray())
        }
    }, body.replace("Line 2", "Line X"))

    @Test fun conflictWins() = launch({
        DraftFile(context, tree).write(Draft("$root/Other.md", "old", "mine", Input.NOTE))
    }) {
        assertNull(vault.current)
        finish()
        assertTrue(vault.conflict)
        assertEquals("mine", vault.draft?.value)
        assertEquals("Other", String(folder.read("$root/Other.md")))
    }

    @Test fun interruptedTitleWins() = launch({
        DraftFile(context, tree, true).write(Draft("$root/New.md", "", "Title", Input.NAME, body = "Body"))
    }) {
        assertNull(vault.current)
        finish()
        assertTrue(vault.naming)
        assertEquals("Body", vault.draft?.body)
    }

    @Test fun directReadFailureIsSilent() = launch(failRead = true) {
        assertNull(vault.current)
        finish()
        assertEquals(body, vault.source)
    }

    @Test fun launchLinkWaitsForOrdinaryRestore() = launch(incoming = true) {
        assertNull(vault.current)
        finish()
        main { vault.openLink(LinkRequest(vault.recents.single { it.tree == tree }, "$root/Other.md")) }
        await { !vault.busy }
        assertEquals("Other", vault.source)
        assertFalse(vault.editing)
    }

    @Test fun explicitLinkWins() = launch(link = "$root/Other.md") {
        assertNull(vault.current)
        finish()
        assertEquals("Other", vault.source)
    }

    @Test fun pendingShareKeepsOrdinaryLaunch() {
        val journal = ShareJournal(context)
        check(!journal.pending)
        try {
            launch({
                val share = Share(SharedContent("Content", "Shared", null, true), tree, root, "Shared")
                assertThrows(IOException::class.java) {
                    journal.save(share) { if (it == "share-confirmed") throw IOException() }
                }
            }) {
                assertNull(vault.current)
                finish()
                assertEquals(root, journal.read().folder)
            }
        } finally { if (journal.pending && journal.read().folder == root) journal.clear() }
    }

    @Test fun restartDuringListing() = launch {
        visible()
        if (arguments.getString("launchPhase") == "kill") {
            main { vault.beginEditing(4) }
            Process.killProcess(Process.myPid())
        }
        finish()
        assertEquals(body, String(folder.read(path)))
        assertFalse(vault.editing)
        assertFalse(DraftFile.pending(context, tree))
    }

    private fun autoEdit(test: () -> Unit) {
        start(context.filesDir.path)
        val preferences = Preferences()
        val previous = preferences.opening.mode
        try {
            launch(before = { preferences.opening(OpeningMode.EDITING) }) {
                assertEquals(OpeningMode.EDITING, vault.preferences.opening.mode)
                test()
            }
        } finally { preferences.opening(previous) }
    }

    private fun findInNote() {
        compose.onNodeWithText("Last").performClick()
        compose.onNodeWithText(text(TextKey.FIND_IN_NOTE)).performClick()
    }

    private fun typeAcrossListing() {
        val field = compose.onNode(hasSetTextAction() and isFocused())
        field.performTextInput("fo")
        finish()
        compose.waitForIdle()
        field.performTextInput("rest")
        field.assertTextContains("forest")
        assertFalse(vault.editing)
        assertFalse(DraftFile.pending(context, tree))
        assertEquals(body, String(folder.read(path)))
    }

    @Test fun paragraphThenFindKeepsTheKeyboard() = launch {
        visible()
        compose.onNodeWithText("Line 1").performTouchInput { click() }
        compose.mainClock.advanceTimeBy(600)
        findInNote()
        typeAcrossListing()
    }

    @Test fun editThenWideSearchKeepsTheKeyboard() = launch {
        val fonts = Fonts(context)
        compose.setContent {
            CompositionLocalProvider(LocalFonts provides fonts,
                androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(1f)) {
                MaterialExpressiveTheme { Workspace(vault) {} }
            }
        }
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
        compose.onNodeWithContentDescription(text(TextKey.SEARCH)).performClick()
        typeAcrossListing()
    }

    @Test fun findOverridesAutomaticEditing() = autoEdit {
        visible()
        findInNote()
        typeAcrossListing()
    }

    @Test fun closingTheMenuDoesNotRestoreAnEdit() = launch {
        visible()
        compose.onNodeWithText("Line 1").performTouchInput { click() }
        compose.onNodeWithText("Last").performClick()
        compose.mainClock.advanceTimeBy(600)
        compose.onNodeWithText(text(TextKey.COPY_PATH)).performClick()
        finish()
        assertFalse(vault.editing)
    }

    @Test fun backLeavesTheBlockedFolderBeforeListingReturns() = launch {
        visible()
        main { vault.beginEditing(4); context.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
        assertNull(vault.activeTree)
        assertFalse(vault.busy)
        assertNull(context.getSharedPreferences("vaults", 0).getString("last", null))
        release.countDown()
        main { vault.documentation() }
        await { !vault.busy }
        assertEquals(openDocumentation().vault, vault.name)
        assertFalse(vault.editing)
    }

    @Test fun blockedEditShowsProgressAndCanBeCancelled() = launch {
        visible()
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
        compose.onNodeWithText(text(TextKey.LOADING)).assertIsDisplayed()
        compose.onNodeWithText(text(TextKey.CANCEL)).performClick()
        assertFalse(vault.busy)
        assertNull(vault.activeTree)
        assertEquals(body, String(folder.read(path)))
    }

    private fun scrollBeforeEditing() {
        main { runBlocking { vault.page.list.scrollToItem(35, 7) } }
        compose.waitForIdle()
        val before = compose.onNodeWithText("Line 36").fetchSemanticsNode().positionInRoot.y
        finish()
        compose.waitForIdle()
        val offset = requireNotNull(vault.editor).field.selection.start
        assertTrue(body.substring(offset).take(7) in listOf("Line 35", "Line 36"))
        val field = compose.onNode(hasSetTextAction())
        val layouts = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        field.performSemanticsAction(androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult) { it(layouts) }
        val line = layouts.single().getCursorRect(body.indexOf("Line 36"))
        assertEquals(before, field.fetchSemanticsNode().positionInRoot.y + line.top, line.height)
    }

    @Test fun automaticEditingUsesTheVisibleParagraph() = autoEdit {
        visible()
        scrollBeforeEditing()
    }

    @Test fun scrollingAfterEditUsesTheNewPosition() = launch {
        visible()
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
        scrollBeforeEditing()
    }

    @Test fun menuOverridesAutomaticEditing() = autoEdit {
        visible()
        compose.onNodeWithText("Last").performClick()
        finish()
        compose.onNodeWithText(text(TextKey.FIND_IN_NOTE)).assertIsDisplayed()
        assertFalse(vault.editing)
    }

    @Test fun anotherTapAfterClosingFindRequestsWritingAgain() = launch {
        visible()
        main { vault.beginEditing(4) }
        findInNote()
        compose.onNodeWithContentDescription(text(TextKey.CLOSE)).performClick()
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
        finish()
        assertTrue(vault.editing)
    }

    @Test fun refreshPreservesThePageAndCancelsAutomaticEditing() = autoEdit {
        visible()
        main { runBlocking { vault.page.list.scrollToItem(35, 7) } }
        val changed = body + "\n\nOutside"
        folder.write(path, body.toByteArray(), changed.toByteArray())
        finish()
        compose.waitForIdle()
        assertFalse(vault.editing)
        assertEquals(changed, vault.source)
        assertEquals(35, vault.page.list.firstVisibleItemIndex)
        assertEquals(7, vault.page.list.firstVisibleItemScrollOffset)
    }

    @Test fun providerRejectsWritesEvenWithTheRightBytes() = launch {
        folder.confirming = true
        try {
            assertThrows(VaultException.Unavailable::class.java) {
                folder.write(path, body.toByteArray(), "Unsafe".toByteArray())
            }
            assertEquals(body, String(folder.read(path)))
        } finally { folder.confirming = false }
        finish()
    }

    @Test fun launchIntentOverridesAutomaticEditingOfTheLastNote() {
        val app = context.applicationContext
        start(app.filesDir.path)
        val prefs = app.getSharedPreferences("vaults", 0)
        val saved = listOf("last", "file:$tree", "trees", "document:$tree").associateWith { prefs.getString(it, null) }
        val preferences = Preferences()
        val previous = preferences.opening.mode
        val folder = Folder(app, tree)
        val path = "$root.md"
        val target = "$root-other.md"
        try {
            folder.create(path, false, body.toByteArray())
            folder.create(target, false, "Link destination".toByteArray())
            folder.list()
            val id = requireNotNull(folder.identity(path, body))
            val trees = org.json.JSONArray().put(org.json.JSONArray().put(tree.toString()).put(folder.name))
            prefs.edit().putString("last", tree.toString()).putString("trees", trees.toString())
                .putString("file:$tree", path).putString("document:$tree", id).apply()
            preferences.opening(OpeningMode.EDITING)
            val url = requireNotNull(datalithLink(folder.name, target))
            val intent = android.content.Intent(android.content.Intent.ACTION_VIEW, url.toUri(), app, MainActivity::class.java)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
            androidx.test.core.app.ActivityScenario.launch<MainActivity>(intent).use {
                await {
                    compose.onAllNodesWithText("Link destination").fetchSemanticsNodes().isNotEmpty() ||
                        compose.onAllNodesWithText(text(TextKey.OPEN_LINK)).fetchSemanticsNodes().isNotEmpty()
                }
                compose.onAllNodesWithText(text(TextKey.OPEN_LINK)).assertCountEquals(0)
                compose.onAllNodes(hasSetTextAction()).assertCountEquals(0)
                assertEquals(target, prefs.getString("file:$tree", null))
            }
        } finally {
            preferences.opening(previous)
            prefs.edit().apply { saved.forEach { (key, value) -> putString(key, value) } }.apply()
            folder.delete(path, body.toByteArray())
            folder.delete(target, "Link destination".toByteArray())
        }
    }

    @Test fun openingAndClosingSettingsCancelsAutomaticEditing() = autoEdit {
        visible()
        main { vault.settings = true }
        compose.waitForIdle()
        main { vault.settings = false }
        finish()
        assertFalse(vault.editing)
    }

    @Test fun drawerCanSwitchFoldersBeforeTheProviderReturns() = launch {
        visible()
        main { vault.beginEditing(4) }
        compose.onRoot().performTouchInput {
            swipe(centerLeft + androidx.compose.ui.geometry.Offset(width * .15f, 0f), centerRight, 300)
        }
        compose.onNodeWithText(folder.name).performClick()
        compose.onNodeWithText(text(TextKey.DOCUMENTATION)).performClick()
        await { !vault.busy }
        assertEquals(openDocumentation().vault, vault.name)
        assertFalse(vault.editing)
        release.countDown()
    }
}
