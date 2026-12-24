package build.mycelium.datalith

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.view.KeyEvent
import android.view.KeyEvent.*
import android.view.KeyboardShortcutGroup
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.core.net.toUri
import androidx.test.platform.app.InstrumentationRegistry
import build.mycelium.datalith.core.*
import java.util.UUID
import org.junit.Assert.*
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import org.junit.runner.RunWith
import org.junit.runners.Parameterized

@RunWith(Parameterized::class)
class HardwareTest(private val tree: Uri) {
    companion object {
        @JvmStatic @Parameterized.Parameters
        fun grants() = listOfNotNull(InstrumentationRegistry.getArguments().getString("scratchTree")?.toUri())
    }
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private val prefs = context.getSharedPreferences("vaults", Context.MODE_PRIVATE)
    private val previous = prefs.getString("last", null)
    private val previousFile = prefs.getString("file:$tree", null)
    private val title = "Keys-" + UUID.randomUUID().toString().take(7)
    private val path = "$title.md"
    private val phrase = "we walk through the forest and see a red fox"
    private val folder = Folder(context, tree)

    @get:Rule(order = 0) val scratch: TestWatcher = object : TestWatcher() {
        override fun starting(description: Description) {
            folder.create(path, false, byteArrayOf())
            prefs.edit().putString("last", tree.toString()).putString("file:$tree", path).commit()
        }
        override fun finished(description: Description) {
            prefs.edit().putString("last", previous).putString("file:$tree", previousFile).commit()
            if (folder.list().any { it.path == path }) folder.delete(path, folder.read(path))
        }
    }
    @get:Rule(order = 1) val compose = createAndroidComposeRule<MainActivity>()

    private fun help() = compose.runOnIdle {
        val groups = mutableListOf<KeyboardShortcutGroup>()
        compose.activity.onProvideKeyboardShortcuts(groups, null, -1)
        val items = groups.last().items
        assertEquals(items.size, items.distinctBy { it.keycode to it.modifiers }.size)
        items.map { it.label.toString() }
    }
    private fun press(code: Int, modifiers: Int = META_CTRL_ON) {
        compose.runOnIdle {
            for (action in listOf(ACTION_DOWN, ACTION_UP)) {
                assertTrue(compose.activity.window.callback.dispatchKeyEvent(KeyEvent(0, 0, action, code, 0, modifiers)))
            }
        }
        compose.waitForIdle()
    }

    @Test fun windowForwardsSystemShortcutRequest() {
        compose.waitUntil(20_000) { compose.onAllNodesWithText(title).fetchSemanticsNodes().isNotEmpty() }
        compose.runOnIdle {
            val groups = mutableListOf<KeyboardShortcutGroup>()
            compose.activity.window.callback.onProvideKeyboardShortcuts(groups, null, -1)
            assertTrue(groups.flatMap { it.items }.any { it.label.toString() == text(TextKey.SEARCH) })
        }
    }

    @Test fun missingShareFolderAfterRestartStillAllowsEditing() {
        compose.waitUntil(20_000) { compose.onAllNodesWithText(title).fetchSemanticsNodes().isNotEmpty() }
        val journal = ShareJournal(context)
        val lost = "$title-folder"
        assertFalse(journal.pending)
        folder.create(lost, true, byteArrayOf())
        try {
            val request = Share(SharedContent("A map for the trip", "Map", null, true), tree, lost, "Map")
            assertThrows(java.io.IOException::class.java) {
                journal.save(request) { if (it == "share-confirmed") throw java.io.IOException() }
            }
            folder.delete(lost, null)
            compose.activityRule.scenario.recreate()
            compose.waitUntil(20_000) {
                compose.onAllNodesWithText(text(TextKey.UNAVAILABLE)).fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNode(hasText(text(TextKey.SAVE)) and hasClickAction()).assertIsNotEnabled()
            compose.onNodeWithText(text(TextKey.LATER)).performClick()
            compose.waitUntil(20_000) {
                compose.onAllNodesWithContentDescription(text(TextKey.EDIT)).fetchSemanticsNodes().isNotEmpty()
            }
            compose.onNodeWithContentDescription(text(TextKey.EDIT)).performClick()
            compose.waitUntil(10_000) { compose.onAllNodes(hasSetTextAction() and isFocused()).fetchSemanticsNodes().isNotEmpty() }
            assertEquals(request, ShareJournal(context).read())
        } finally {
            if (journal.pending && journal.read().folder == lost) journal.clear()
            if (folder.list().any { it.path == lost }) folder.delete(lost, null)
        }
    }

    @Test fun hardwarePhraseAndNewIntent() {
        compose.waitUntil(20_000) { compose.onAllNodesWithText(title).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(text(TextKey.SEARCH) in help())
        assertFalse(text(TextKey.INDENT) in help())
        press(KEYCODE_E)
        compose.waitUntil(10_000) { compose.onAllNodes(hasSetTextAction() and isFocused()).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(text(TextKey.INDENT) in help())
        assertFalse(text(TextKey.BACK) in help())
        for (c in phrase) instrumentation.sendKeyDownUpSync(if (c == ' ') KEYCODE_SPACE else KEYCODE_A + (c - 'a'))
        compose.waitUntil(10_000) { compose.onAllNodesWithText(phrase).fetchSemanticsNodes().isNotEmpty() }
        press(KEYCODE_E)
        compose.waitUntil(10_000) { compose.onAllNodesWithText(title).fetchSemanticsNodes().isNotEmpty() }
        assertArrayEquals(phrase.toByteArray(), folder.read(path))
        val activity = compose.activity
        val link = requireNotNull(datalithLink(openDocumentation().vault, "Basics.md"))
        activity.startActivity(Intent(Intent.ACTION_VIEW, link.toUri(), activity, MainActivity::class.java))
        compose.waitUntil(10_000) { compose.onAllNodes(hasText("Basics") and hasClickAction()).fetchSemanticsNodes().isNotEmpty() }
        assertSame(activity, compose.activity)
        compose.onNodeWithContentDescription(text(TextKey.EDIT)).assertDoesNotExist()
        press(KEYCODE_F, META_CTRL_ON or META_SHIFT_ON)
        compose.waitUntil(10_000) { compose.onAllNodes(hasSetTextAction()).fetchSemanticsNodes().isNotEmpty() }
    }
}
